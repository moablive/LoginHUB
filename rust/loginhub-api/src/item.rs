//! Escrita de itens, com o cofre compartilhado: dono, membro `escrita` (com a prova do selo e da geração de hoje) e
//! membro `leitura` (só lê). Porte de `salvarItem`/`apagarItem`/`exigeEscrita` do `CofreService.ts`, mais a escrita
//! condicional `se_versao` (db/035).

use crate::{erro::ApiErro, principal::Dono, validar, Estado};
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde_json::{json, Value};
use sqlx::{Postgres, Row, Transaction};
use std::collections::HashMap;

type Tx<'a> = Transaction<'a, Postgres>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Papel {
    Dono,
    Leitura,
    Escrita,
}

/// O papel de quem pede num cofre, com o selo e a geração de hoje (para a prova de escrita).
pub struct Acesso {
    pub papel: Papel,
    pub dono: String,
    pub selo: Option<String>,
    pub geracao: Option<i32>,
}

pub fn pode_no_cofre(a: &Dono, cofre_id: &str) -> bool {
    a.permitidos.as_ref().is_none_or(|p| p.iter().any(|x| x == cofre_id))
}

fn papel_de(texto: &str) -> Papel {
    if texto == "escrita" { Papel::Escrita } else { Papel::Leitura }
}

/// Papel sem travar a linha (leituras e apagar): a máquina do CLI só alcança o que é do dono.
pub async fn acesso_ao_cofre(e: &Estado, quem: &str, cofre_id: &str, via_aparelho: bool) -> Result<Option<Acesso>, ApiErro> {
    let Some(dono) = sqlx::query_scalar::<_, String>("SELECT dono FROM cofre_cofres WHERE id = $1::uuid").bind(cofre_id).fetch_optional(&e.pg).await? else { return Ok(None) };
    if dono == quem {
        return Ok(Some(Acesso { papel: Papel::Dono, dono, selo: None, geracao: None }));
    }
    if via_aparelho {
        return Ok(None);
    }
    let m = sqlx::query("SELECT papel, chave_selada FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(cofre_id).bind(quem).fetch_optional(&e.pg).await?;
    Ok(m.map(|m| Acesso { papel: papel_de(&m.get::<String, _>("papel")), dono, selo: Some(m.get("chave_selada")), geracao: None }))
}

/// Dentro da transação: trava a linha do cofre com FOR SHARE (o girar-chave pega FOR UPDATE nela) e devolve o papel.
async fn travar_cofre(tx: &mut Tx<'_>, e: &Estado, quem: &str, cofre_id: &str, aparelho: bool) -> Result<Option<Acesso>, ApiErro> {
    let sql = if e.tem_geracao { "SELECT dono, geracao FROM cofre_cofres WHERE id = $1::uuid FOR SHARE" } else { "SELECT dono, 0 AS geracao FROM cofre_cofres WHERE id = $1::uuid FOR SHARE" };
    let Some(c) = sqlx::query(sql).bind(cofre_id).fetch_optional(&mut **tx).await? else { return Ok(None) };
    let dono: String = c.get("dono");
    let geracao = e.tem_geracao.then(|| c.get::<i32, _>("geracao"));
    if dono == quem {
        return Ok(Some(Acesso { papel: Papel::Dono, dono, selo: None, geracao }));
    }
    if aparelho {
        return Ok(None);
    }
    let m = sqlx::query("SELECT papel, chave_selada FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(cofre_id).bind(quem).fetch_optional(&mut **tx).await?;
    Ok(m.map(|m| Acesso { papel: papel_de(&m.get::<String, _>("papel")), dono, selo: Some(m.get("chave_selada")), geracao }))
}

/// Prova de que quem escreve usa a chave de hoje (senão o dono girou no meio).
struct Prova<'a> {
    selo: Option<&'a Value>,
    geracao: Option<&'a Value>,
}

async fn exige_escrita(tx: &mut Tx<'_>, a: &Acesso, cofre_id: &str, p: Prova<'_>, aparelho: bool) -> Result<(), ApiErro> {
    if a.papel == Papel::Leitura {
        return Err(ApiErro::SemPermissao("Você só pode ler este cofre.".into()));
    }
    if aparelho {
        return Ok(());
    }
    let velha = || ApiErro::ChaveGirada("A chave deste cofre mudou. Sincronize e tente de novo.".into());
    let g: Option<i64> = p.geracao.and_then(|v| if v.is_number() { Some(v.as_i64().unwrap_or(-1)) } else { None });
    if a.papel == Papel::Escrita {
        let mandou = p.selo.and_then(Value::as_str);
        if mandou.is_none() || mandou != a.selo.as_deref() {
            return Err(velha());
        }
        if let Some(atual) = a.geracao {
            if g != Some(atual as i64) {
                return Err(velha());
            }
        }
        return Ok(());
    }
    let Some(atual) = a.geracao else { return Ok(()) };
    if let Some(g) = g {
        return if g == atual as i64 { Ok(()) } else { Err(velha()) };
    }
    let membros: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_membros WHERE cofre_id = $1::uuid").bind(cofre_id).fetch_one(&mut **tx).await?;
    if membros > 0 { Err(velha()) } else { Ok(()) }
}

async fn versao_do_item(tx: &mut Tx<'_>, e: &Estado, id: &str) -> Result<Option<i32>, ApiErro> {
    if !e.tem_versao {
        return Ok(None);
    }
    Ok(sqlx::query_scalar("SELECT versao FROM cofre_itens WHERE id = $1::uuid FOR UPDATE").bind(id).fetch_optional(&mut **tx).await?)
}

/// Escrita condicional: com `se_versao`, só passa se o item ainda está na versão em que o app se baseou.
async fn conferir_versao(tx: &mut Tx<'_>, e: &Estado, id: &str, se_versao: Option<i32>) -> Result<(), ApiErro> {
    let Some(esperada) = se_versao else { return Ok(()) };
    match versao_do_item(tx, e, id).await? {
        Some(atual) if atual != esperada => Err(ApiErro::Conflito(atual)),
        _ => Ok(()),
    }
}

/// Marca como ligados os anexos citados (só os que já estão neste item e cofre) e apaga os do item que saíram da lista.
async fn ligar_anexos(tx: &mut Tx<'_>, item_id: &str, cofre_id: &str, ids: Option<Vec<String>>) -> Result<(), ApiErro> {
    let Some(ids) = ids else { return Ok(()) };
    let do_item: Vec<String> = sqlx::query_scalar("SELECT id::text FROM cofre_anexos WHERE item_id = $1::uuid AND cofre_id = $2::uuid").bind(item_id).bind(cofre_id).fetch_all(&mut **tx).await?;
    if ids.iter().any(|a| !do_item.contains(a)) {
        return Err(ApiErro::Validacao("Anexo citado não foi enviado. Anexe o arquivo de novo.".into()));
    }
    let sobra: Vec<String> = do_item.iter().filter(|a| !ids.contains(a)).cloned().collect();
    if !sobra.is_empty() {
        sqlx::query("DELETE FROM cofre_anexos WHERE id = ANY($1::uuid[])").bind(&sobra).execute(&mut **tx).await?;
    }
    if !ids.is_empty() {
        sqlx::query("UPDATE cofre_anexos SET ligado_em = (now() AT TIME ZONE 'utc') WHERE id = ANY($1::uuid[])").bind(&ids).execute(&mut **tx).await?;
    }
    Ok(())
}

fn nao_cofre() -> ApiErro {
    ApiErro::NaoEncontrado("Cofre não encontrado.".into())
}

/// PUT /cofre/itens/:id `{ cofre_id, dados, se_versao?, selo?, geracao?, origem_selo?, origem_geracao?, anexos? }`.
pub async fn salvar_item(State(e): State<Estado>, a: Dono, Path(id): Path<String>, Json(corpo): Json<Value>) -> Result<Json<Value>, ApiErro> {
    let id = validar::uuid(Some(&id), "id")?;
    let cofre_id = validar::uuid(corpo.get("cofre_id").and_then(Value::as_str), "cofre_id")?;
    let dados = validar::envelope(corpo.get("dados"), "dados")?;
    let se_versao = validar::se_versao(corpo.get("se_versao"))?;
    let anexos = validar::ids_de_anexos(corpo.get("anexos"))?;
    if !pode_no_cofre(&a, &cofre_id) {
        return Err(nao_cofre());
    }
    let aparelho = a.aparelho_id.is_some();
    let mut tx = e.pg.begin().await?;
    let alvo = travar_cofre(&mut tx, &e, &a.dono, &cofre_id, aparelho).await?.ok_or_else(nao_cofre)?;
    exige_escrita(&mut tx, &alvo, &cofre_id, Prova { selo: corpo.get("selo"), geracao: corpo.get("geracao") }, aparelho).await?;
    let existente: Option<String> = sqlx::query_scalar("SELECT cofre_id::text FROM cofre_itens WHERE id = $1::uuid").bind(&id).fetch_optional(&mut *tx).await?;
    if let Some(origem) = existente {
        if !pode_no_cofre(&a, &origem) {
            return Err(ApiErro::NaoEncontrado("Item não encontrado.".into()));
        }
        conferir_versao(&mut tx, &e, &id, se_versao).await?;
        if origem != cofre_id {
            // Tirar o item de um cofre compartilhado é escrever nele: mesmo selo e mesma geração, na ORIGEM.
            let o = travar_cofre(&mut tx, &e, &a.dono, &origem, aparelho).await?.ok_or_else(|| ApiErro::NaoEncontrado("Item não encontrado.".into()))?;
            exige_escrita(&mut tx, &o, &origem, Prova { selo: corpo.get("origem_selo"), geracao: corpo.get("origem_geracao") }, aparelho).await?;
        }
        sqlx::query("UPDATE cofre_itens SET cofre_id = $2::uuid, dados = $3, atualizado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid").bind(&id).bind(&cofre_id).bind(&dados).execute(&mut *tx).await?;
        if origem != cofre_id {
            // O item mudou de cofre: os anexos vão junto (o blob não depende da chave do cofre).
            sqlx::query("UPDATE cofre_anexos SET cofre_id = $2::uuid WHERE item_id = $1::uuid AND cofre_id = $3::uuid").bind(&id).bind(&cofre_id).bind(&origem).execute(&mut *tx).await?;
        }
        ligar_anexos(&mut tx, &id, &cofre_id, anexos).await?;
    } else {
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_itens i JOIN cofre_cofres c ON c.id = i.cofre_id WHERE c.dono = $1").bind(&alvo.dono).fetch_one(&mut *tx).await?;
        if total >= validar::MAX_ITENS {
            return Err(ApiErro::Validacao("Limite de itens atingido.".into()));
        }
        // Cofre com gente dentro tem teto de itens: todo membro o baixa inteiro a cada GET /cofre.
        let membros: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_membros WHERE cofre_id = $1::uuid").bind(&cofre_id).fetch_one(&mut *tx).await?;
        if membros > 0 {
            let do_cofre: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_itens WHERE cofre_id = $1::uuid").bind(&cofre_id).fetch_one(&mut *tx).await?;
            if do_cofre >= validar::MAX_ITENS_COMPARTILHADO {
                return Err(ApiErro::Validacao(format!("Cofre compartilhado cheio ({} itens). Mova itens para outro cofre.", validar::MAX_ITENS_COMPARTILHADO)));
            }
        }
        sqlx::query("INSERT INTO cofre_itens (id, cofre_id, dados) VALUES ($1::uuid, $2::uuid, $3)").bind(&id).bind(&cofre_id).bind(&dados).execute(&mut *tx).await?;
        ligar_anexos(&mut tx, &id, &cofre_id, anexos).await?;
    }
    let versao = versao_do_item(&mut tx, &e, &id).await?;
    tx.commit().await?;
    Ok(Json(match versao {
        Some(v) => json!({ "ok": true, "versao": v }),
        None => json!({ "ok": true }),
    }))
}

/// DELETE /cofre/itens/:id[?se_versao=N]
pub async fn apagar_item(State(e): State<Estado>, a: Dono, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiErro> {
    let id = validar::uuid(Some(&id), "id")?;
    let se_versao = validar::se_versao(q.get("se_versao").map(|v| json!(v.parse::<i64>().unwrap_or(-1))).as_ref())?;
    let nao = || ApiErro::NaoEncontrado("Item não encontrado.".into());
    let cofre_id: String = sqlx::query_scalar("SELECT cofre_id::text FROM cofre_itens WHERE id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?.ok_or_else(nao)?;
    let acesso = acesso_ao_cofre(&e, &a.dono, &cofre_id, a.aparelho_id.is_some()).await?.ok_or_else(nao)?;
    if !pode_no_cofre(&a, &cofre_id) {
        return Err(nao());
    }
    if acesso.papel == Papel::Leitura {
        return Err(ApiErro::SemPermissao("Você só pode ler este cofre.".into()));
    }
    let mut tx = e.pg.begin().await?;
    conferir_versao(&mut tx, &e, &id, se_versao).await?;
    sqlx::query("DELETE FROM cofre_anexos WHERE item_id = $1::uuid").bind(&id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM cofre_itens WHERE id = $1::uuid").bind(&id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}
