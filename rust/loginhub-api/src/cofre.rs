//! Rotas do cofre para a máquina aprovada (CLI/app): estado, gravar e apagar item, criar/renomear cofre, pedir e
//! revogar aprovação. Porte do `CofreService.ts`/`cofre.ts`; o que a API Node faz para master e usuário de app entra depois.

use crate::{auth::Aparelho, erro::ApiErro, principal::Dono, validar, Estado};
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue},
    Json,
};
use loginhub_core::pareamento::codigo_do_pedido;
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use std::collections::HashMap;

/// ISO-8601 com milissegundos e `Z`, como o `Date` do JavaScript.
const ISO: &str = "to_char({c}, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')";

fn iso(coluna: &str) -> String {
    ISO.replace("{c}", coluna)
}

fn ok() -> Json<Value> {
    Json(json!({ "ok": true }))
}

// ------------------------------------------------------------ estado

/// GET /cofre — conta, cofres e itens, tudo cifrado, do jeito que a API Node entrega à máquina aprovada.
pub async fn estado(State(e): State<Estado>, a: Dono) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    let mut h = HeaderMap::new();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok((h, Json(montar_estado(&e, &a).await?)))
}

async fn montar_estado(e: &Estado, a: &Dono) -> Result<Value, ApiErro> {
    let Some(conta) = sqlx::query("SELECT kdf::text AS kdf, chave_por_senha, chave_por_kit FROM cofre_contas WHERE dono = $1").bind(&a.dono).fetch_optional(&e.pg).await? else {
        return Ok(json!({ "dono": a.dono, "conta": null, "cofres": [], "itens": [] }));
    };
    let kdf: Value = serde_json::from_str(&conta.get::<String, _>("kdf")).map_err(|_| ApiErro::Interno)?;

    let extra_cofre = format!("{}{}", if e.tem_geracao { ", geracao" } else { "" }, if e.tem_versao { ", versao" } else { "" });
    let linhas = sqlx::query(&format!("SELECT id::text AS id, dados, {} AS atualizado_em{extra_cofre} FROM cofre_cofres WHERE dono = $1", iso("atualizado_em")))
        .bind(&a.dono)
        .fetch_all(&e.pg)
        .await?;
    let mut cofres = Vec::new();
    let mut ids = Vec::new();
    for l in &linhas {
        let id: String = l.get("id");
        let mut o = Map::new();
        o.insert("id".into(), json!(id));
        o.insert("dados".into(), json!(l.get::<String, _>("dados")));
        o.insert("atualizado_em".into(), json!(l.get::<String, _>("atualizado_em")));
        if e.tem_geracao {
            o.insert("geracao".into(), json!(l.get::<i32, _>("geracao")));
        }
        if e.tem_versao {
            o.insert("versao".into(), json!(l.get::<i32, _>("versao")));
        }
        ids.push(id);
        cofres.push(Value::Object(o));
    }
    let extra_item = if e.tem_versao { ", versao" } else { "" };
    let itens: Vec<Value> = if ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query(&format!("SELECT id::text AS id, cofre_id::text AS cofre_id, dados, {} AS atualizado_em{extra_item} FROM cofre_itens WHERE cofre_id = ANY($1::uuid[])", iso("atualizado_em")))
            .bind(&ids)
            .fetch_all(&e.pg)
            .await?
            .iter()
            .map(|l| {
                let mut o = Map::new();
                o.insert("id".into(), json!(l.get::<String, _>("id")));
                o.insert("cofre_id".into(), json!(l.get::<String, _>("cofre_id")));
                o.insert("dados".into(), json!(l.get::<String, _>("dados")));
                o.insert("atualizado_em".into(), json!(l.get::<String, _>("atualizado_em")));
                if e.tem_versao {
                    o.insert("versao".into(), json!(l.get::<i32, _>("versao")));
                }
                Value::Object(o)
            })
            .collect()
    };

    let ap = match &a.aparelho_id {
        Some(id) => {
            sqlx::query("SELECT chave_por_aparelho, selo, cofres::text AS cofres FROM cofre_aparelhos WHERE id = $1::uuid AND dono = $2 AND revogado_em IS NULL")
                .bind(id)
                .bind(&a.dono)
                .fetch_optional(&e.pg)
                .await?
        }
        None => None,
    };
    let mut aparelho = None;
    if let (Some(l), Some(id)) = (&ap, &a.aparelho_id) {
        let selo: Option<String> = l.get("selo");
        let chave: Option<String> = l.get("chave_por_aparelho");
        if let Some(selo) = selo.filter(|s| !s.is_empty()) {
            let cofres_json: Option<Value> = l.get::<Option<String>, _>("cofres").and_then(|c| serde_json::from_str(&c).ok());
            aparelho = Some(json!({ "id": id, "selo": selo, "cofres": cofres_json.unwrap_or(Value::Null) }));
        } else if let Some(chave) = chave.filter(|c| !c.is_empty()) {
            aparelho = Some(json!({ "id": id, "chave_por_aparelho": chave }));
        }
    }

    // Máquina com alcance por cofre: só recebe o que é dos cofres dela e nada que sirva para tentar a palavra-passe.
    if let (Some(aparelho), Some(pode)) = (&aparelho, &a.permitidos) {
        let dos_cofres = |v: &Value, campo: &str| v[campo].as_str().is_some_and(|x| pode.iter().any(|p| p == x));
        return Ok(json!({
            "dono": a.dono,
            "conta": { "kdf": kdf, "chave_por_senha": "", "chave_por_kit": "" },
            "aparelho": aparelho,
            "digitais": [],
            "cofres": cofres.iter().filter(|c| dos_cofres(c, "id")).collect::<Vec<_>>(),
            "itens": itens.iter().filter(|i| dos_cofres(i, "cofre_id")).collect::<Vec<_>>(),
        }));
    }

    let digitais: Vec<Value> = sqlx::query("SELECT id::text AS id, credencial_id, prf_sal, chave_por_digital FROM cofre_digitais WHERE dono = $1 AND revogado_em IS NULL AND chave_por_digital IS NOT NULL")
        .bind(&a.dono)
        .fetch_all(&e.pg)
        .await?
        .iter()
        .map(|d| json!({ "id": d.get::<String, _>("id"), "credencial_id": d.get::<String, _>("credencial_id"), "prf_sal": d.get::<String, _>("prf_sal"), "chave_por_digital": d.get::<String, _>("chave_por_digital") }))
        .collect();
    let mut saida = json!({
        "dono": a.dono,
        "conta": { "kdf": kdf, "chave_por_senha": conta.get::<String, _>("chave_por_senha"), "chave_por_kit": conta.get::<String, _>("chave_por_kit") },
        "digitais": digitais,
        "cofres": cofres,
        "itens": itens,
    });
    if let Some(ap) = aparelho {
        saida["aparelho"] = ap;
    }
    Ok(saida)
}

// ------------------------------------------------------------ itens

fn pode_no_cofre(a: &Dono, cofre_id: &str) -> bool {
    a.permitidos.as_ref().is_none_or(|p| p.iter().any(|x| x == cofre_id))
}

/// PUT /cofre/itens/:id `{ cofre_id, dados }` — cria ou atualiza. A máquina só alcança cofres do próprio dono.
pub async fn salvar_item(State(e): State<Estado>, a: Dono, Path(id): Path<String>, Json(corpo): Json<Value>) -> Result<Json<Value>, ApiErro> {
    let id = validar::uuid(Some(&id), "id")?;
    let cofre_id = validar::uuid(corpo.get("cofre_id").and_then(Value::as_str), "cofre_id")?;
    let dados = validar::envelope(corpo.get("dados"), "dados")?;
    if corpo.get("anexos").is_some_and(|v| !v.is_null()) {
        return Err(ApiErro::Validacao("anexos ainda não são suportados nesta API (Rust).".into()));
    }
    let se_versao = validar::se_versao(corpo.get("se_versao"))?;
    if !pode_no_cofre(&a, &cofre_id) {
        return Err(ApiErro::NaoEncontrado("Cofre não encontrado.".into()));
    }
    let mut tx = e.pg.begin().await?;
    // FOR SHARE na linha do cofre: o girar-chave (FOR UPDATE) nunca passa no meio da escrita.
    let alvo = travar_cofre(&mut tx, &cofre_id).await?;
    if alvo.as_deref() != Some(a.dono.as_str()) {
        return Err(ApiErro::NaoEncontrado("Cofre não encontrado.".into()));
    }
    let existente: Option<String> = sqlx::query_scalar("SELECT cofre_id::text FROM cofre_itens WHERE id = $1::uuid").bind(&id).fetch_optional(&mut *tx).await?;
    if let Some(origem) = existente {
        if !pode_no_cofre(&a, &origem) {
            return Err(ApiErro::NaoEncontrado("Item não encontrado.".into()));
        }
        conferir_versao(&mut tx, &e, &id, se_versao).await?;
        if origem != cofre_id {
            let dono_origem = travar_cofre(&mut tx, &origem).await?;
            if dono_origem.as_deref() != Some(a.dono.as_str()) {
                return Err(ApiErro::NaoEncontrado("Item não encontrado.".into()));
            }
        }
        sqlx::query("UPDATE cofre_itens SET cofre_id = $2::uuid, dados = $3, atualizado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid")
            .bind(&id)
            .bind(&cofre_id)
            .bind(&dados)
            .execute(&mut *tx)
            .await?;
        if origem != cofre_id {
            // O item mudou de cofre: os anexos vão junto (o blob não depende da chave do cofre).
            sqlx::query("UPDATE cofre_anexos SET cofre_id = $2::uuid WHERE item_id = $1::uuid AND cofre_id = $3::uuid").bind(&id).bind(&cofre_id).bind(&origem).execute(&mut *tx).await?;
        }
    } else {
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_itens i JOIN cofre_cofres c ON c.id = i.cofre_id WHERE c.dono = $1").bind(&a.dono).fetch_one(&mut *tx).await?;
        if total >= validar::MAX_ITENS {
            return Err(ApiErro::Validacao("Limite de itens atingido.".into()));
        }
        let membros: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_membros WHERE cofre_id = $1::uuid").bind(&cofre_id).fetch_one(&mut *tx).await.unwrap_or(0);
        if membros > 0 {
            let do_cofre: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_itens WHERE cofre_id = $1::uuid").bind(&cofre_id).fetch_one(&mut *tx).await?;
            if do_cofre >= validar::MAX_ITENS_COMPARTILHADO {
                return Err(ApiErro::Validacao(format!("Cofre compartilhado cheio ({} itens). Mova itens para outro cofre.", validar::MAX_ITENS_COMPARTILHADO)));
            }
        }
        sqlx::query("INSERT INTO cofre_itens (id, cofre_id, dados) VALUES ($1::uuid, $2::uuid, $3)").bind(&id).bind(&cofre_id).bind(&dados).execute(&mut *tx).await?;
    }
    let versao = versao_do_item(&mut tx, &e, &id).await?;
    tx.commit().await?;
    Ok(Json(match versao {
        Some(v) => json!({ "ok": true, "versao": v }),
        None => json!({ "ok": true }),
    }))
}

/// Versão atual do item (coluna do db/035); `None` quando o banco ainda não tem a coluna.
async fn versao_do_item(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, e: &Estado, id: &str) -> Result<Option<i32>, ApiErro> {
    if !e.tem_versao {
        return Ok(None);
    }
    Ok(sqlx::query_scalar("SELECT versao FROM cofre_itens WHERE id = $1::uuid FOR UPDATE").bind(id).fetch_optional(&mut **tx).await?)
}

/// Escrita condicional: com `se_versao`, só passa se o item ainda está na versão em que o app se baseou.
async fn conferir_versao(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, e: &Estado, id: &str, se_versao: Option<i32>) -> Result<(), ApiErro> {
    let Some(esperada) = se_versao else { return Ok(()) };
    match versao_do_item(tx, e, id).await? {
        Some(atual) if atual != esperada => Err(ApiErro::Conflito(atual)),
        _ => Ok(()),
    }
}

async fn travar_cofre(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, cofre_id: &str) -> Result<Option<String>, ApiErro> {
    Ok(sqlx::query_scalar("SELECT dono FROM cofre_cofres WHERE id = $1::uuid FOR SHARE").bind(cofre_id).fetch_optional(&mut **tx).await?)
}

/// DELETE /cofre/itens/:id
pub async fn apagar_item(State(e): State<Estado>, a: Dono, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiErro> {
    let id = validar::uuid(Some(&id), "id")?;
    let se_versao = validar::se_versao(q.get("se_versao").map(|v| json!(v.parse::<i64>().unwrap_or(-1))).as_ref())?;
    let nao = || ApiErro::NaoEncontrado("Item não encontrado.".into());
    let item = sqlx::query("SELECT i.cofre_id::text AS cofre_id, c.dono FROM cofre_itens i JOIN cofre_cofres c ON c.id = i.cofre_id WHERE i.id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?.ok_or_else(nao)?;
    // A máquina só alcança cofres do próprio dono.
    if item.get::<String, _>("dono") != a.dono || !pode_no_cofre(&a, &item.get::<String, _>("cofre_id")) {
        return Err(nao());
    }
    let mut tx = e.pg.begin().await?;
    sqlx::query_scalar::<_, String>("SELECT id::text FROM cofre_itens WHERE id = $1::uuid FOR UPDATE").bind(&id).fetch_optional(&mut *tx).await?;
    conferir_versao(&mut tx, &e, &id, se_versao).await?;
    sqlx::query("DELETE FROM cofre_anexos WHERE item_id = $1::uuid").bind(&id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM cofre_itens WHERE id = $1::uuid").bind(&id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(ok())
}

// ------------------------------------------------------------ cofres

/// PUT /cofre/cofres/:id `{ dados }` — cria ou renomeia. Máquina com alcance por cofre não cria nem altera.
pub async fn salvar_cofre(State(e): State<Estado>, a: Dono, Path(id): Path<String>, Json(corpo): Json<Value>) -> Result<Json<Value>, ApiErro> {
    if a.permitidos.is_some() {
        return Err(ApiErro::SemAlcance("Esta máquina só tem acesso a cofres escolhidos: não cria nem altera cofre.".into()));
    }
    let id = validar::uuid(Some(&id), "id")?;
    let dados = validar::envelope(corpo.get("dados"), "dados")?;
    if sqlx::query_scalar::<_, String>("SELECT dono FROM cofre_contas WHERE dono = $1").bind(&a.dono).fetch_optional(&e.pg).await?.is_none() {
        return Err(ApiErro::NaoEncontrado("Crie o cofre primeiro.".into()));
    }
    let existente: Option<String> = sqlx::query_scalar("SELECT dono FROM cofre_cofres WHERE id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?;
    match existente {
        Some(dono) if dono == a.dono => {
            sqlx::query("UPDATE cofre_cofres SET dados = $2, atualizado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid").bind(&id).bind(&dados).execute(&e.pg).await?;
        }
        Some(_) => {
            // Membro vê o cofre mas não o renomeia; quem não tem nada com ele recebe 404.
            let membro: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(&id).bind(&a.dono).fetch_one(&e.pg).await.unwrap_or(0);
            return Err(if membro > 0 { ApiErro::SemPermissao("Só o dono do cofre pode alterá-lo.".into()) } else { ApiErro::NaoEncontrado("Cofre não encontrado.".into()) });
        }
        None => {
            let total: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_cofres WHERE dono = $1").bind(&a.dono).fetch_one(&e.pg).await?;
            if total >= validar::MAX_COFRES {
                return Err(ApiErro::Validacao("Limite de cofres atingido.".into()));
            }
            sqlx::query("INSERT INTO cofre_cofres (id, dono, dados) VALUES ($1::uuid, $2, $3)").bind(&id).bind(&a.dono).bind(&dados).execute(&e.pg).await?;
        }
    }
    Ok(ok())
}

// ------------------------------------------------------------ aprovação da máquina

/// POST /cofre/aparelhos/pedidos (sem credencial) `{ id, nome, chave_publica, token_hash }` → `{ codigo, expira_em }`.
pub async fn pedir_aparelho(State(e): State<Estado>, headers: HeaderMap, Json(corpo): Json<Value>) -> Result<(axum::http::StatusCode, HeaderMap, Json<Value>), ApiErro> {
    let id = validar::uuid(corpo.get("id").and_then(Value::as_str), "id")?;
    let publica = validar::chave_publica(corpo.get("chave_publica")).ok_or_else(|| ApiErro::Validacao("chave_publica inválida (32 bytes em base64).".into()))?;
    let token_hash = validar::hash_sha256(corpo.get("token_hash")).ok_or_else(|| ApiErro::Validacao("token_hash inválido (sha256 em hex).".into()))?;
    let nome = validar::nome(corpo.get("nome"), 120, "Aparelho");
    sqlx::query("DELETE FROM cofre_aparelho_pedidos WHERE expira_em < (now() AT TIME ZONE 'utc')").execute(&e.pg).await?;
    let pendentes: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_aparelho_pedidos").fetch_one(&e.pg).await?;
    if pendentes >= validar::MAX_PEDIDOS {
        return Err(ApiErro::Validacao("Há pedidos demais esperando aprovação. Tente em alguns minutos.".into()));
    }
    if sqlx::query_scalar::<_, String>("SELECT id::text FROM cofre_aparelhos WHERE id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?.is_some() {
        return Err(ApiErro::Duplicado("Aparelho já registrado.".into()));
    }
    let codigo = codigo_do_pedido(&id, &publica);
    let ip = headers.get("cf-connecting-ip").or_else(|| headers.get("x-forwarded-for")).and_then(|v| v.to_str().ok()).and_then(|v| v.split(',').next()).map(|s| s.trim().chars().take(64).collect::<String>());
    let expira: String = match sqlx::query_scalar(&format!(
        "INSERT INTO cofre_aparelho_pedidos (id, nome, chave_publica, token_hash, codigo, ip, expira_em) VALUES ($1::uuid, $2, $3, $4, $5, $6, (now() AT TIME ZONE 'utc') + interval '10 minutes') RETURNING {}",
        iso("expira_em")
    ))
    .bind(&id)
    .bind(&nome)
    .bind(&publica)
    .bind(&token_hash)
    .bind(&codigo)
    .bind(ip)
    .fetch_one(&e.pg)
    .await
    {
        Ok(x) => x,
        Err(sqlx::Error::Database(d)) if d.code().as_deref() == Some("23505") => return Err(ApiErro::Duplicado("Pedido já registrado.".into())),
        Err(outro) => return Err(outro.into()),
    };
    let mut h = HeaderMap::new();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok((axum::http::StatusCode::CREATED, h, Json(json!({ "codigo": codigo, "expira_em": expira }))))
}

/// DELETE /cofre/aparelhos/:id — a máquina revoga só a si mesma (as outras, pelo navegador).
pub async fn revogar_aparelho(State(e): State<Estado>, a: Aparelho, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    if a.id != id.to_lowercase() {
        return Err(ApiErro::NaoRevogaOutro);
    }
    let id = validar::uuid(Some(&id), "id")?;
    let n = sqlx::query("UPDATE cofre_aparelhos SET revogado_em = (now() AT TIME ZONE 'utc'), chave_por_aparelho = NULL, selo = NULL WHERE id = $1::uuid AND dono = $2 AND revogado_em IS NULL")
        .bind(&id)
        .bind(&a.dono)
        .execute(&e.pg)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiErro::NaoEncontrado("Aparelho não encontrado.".into()));
    }
    Ok(ok())
}

#[allow(dead_code)]
fn _usa_pg(_: &PgPool) {}
