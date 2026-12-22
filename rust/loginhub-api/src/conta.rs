//! Conta do cofre, cofre compartilhado, máquinas aprovadas e digitais: o resto de `cofre.ts` + `CofreService.ts`.
//! Quem gerencia é a conta com o cofre aberto no navegador; a máquina do CLI (`aparelho_id`) é recusada nas rotas
//! que a Node recusa, com as mesmas mensagens.

use crate::{
    auth::ip_de,
    erro::ApiErro,
    limite,
    item::acesso_ao_cofre,
    principal::{dono_da_pessoa, Dono, MASTER_LOGIN_EMAIL},
    validar, Estado,
};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction};
use std::{collections::HashMap, net::SocketAddr};

const ISO: &str = "to_char({c}, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')";

fn iso(c: &str) -> String {
    ISO.replace("{c}", c)
}

fn ok() -> Json<Value> {
    Json(json!({ "ok": true }))
}

fn sem_cache() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h
}

/// A máquina do CLI não faz isto: 403 com o código e a mensagem da rota.
fn so_navegador(a: &Dono, codigo: &'static str, msg: &'static str) -> Result<(), ApiErro> {
    if a.aparelho_id.is_some() {
        return Err(ApiErro::Resposta(StatusCode::FORBIDDEN, json!({ "error": codigo, "message": msg })));
    }
    Ok(())
}

fn compartilha(a: &Dono) -> Result<(), ApiErro> {
    so_navegador(a, "APARELHO_NAO_COMPARTILHA", "Compartilhe pelo navegador.")
}

/// Buscar pessoa e convidar passam pelos dois limites (por dono e por IP), como na Node.
fn limites_de_convite(e: &Estado, a: &Dono, h: &HeaderMap, peer: SocketAddr) -> Result<(), ApiErro> {
    e.limites.conferir(&limite::CONVITE_DONO, &a.dono)?;
    e.limites.conferir(&limite::CONVITE_IP, &ip_de(h, peer).unwrap_or_else(|| "sem-ip".into()))
}

fn nao_acha_convidado() -> ApiErro {
    ApiErro::NaoEncontrado("Não encontramos esta conta com cofre. Confira o e-mail (ela precisa já ter aberto o cofre) e tente de novo.".into())
}

async fn tem_conta(e: &Estado, dono: &str) -> Result<bool, ApiErro> {
    Ok(sqlx::query_scalar::<_, String>("SELECT dono FROM cofre_contas WHERE dono = $1").bind(dono).fetch_optional(&e.pg).await?.is_some())
}

fn eh_violacao_unica(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some("23505"))
}

// ------------------------------------------------------------ conta

/// POST /cofre/conta `{ kdf, chave_por_senha, chave_por_kit }` — cria o cofre (uma vez).
pub async fn criar_conta(State(e): State<Estado>, a: Dono, Json(c): Json<Value>) -> Result<(StatusCode, Json<Value>), ApiErro> {
    let kdf = validar::kdf(c.get("kdf"))?;
    let por_senha = validar::envelope(c.get("chave_por_senha"), "chave_por_senha")?;
    let por_kit = validar::envelope(c.get("chave_por_kit"), "chave_por_kit")?;
    let n = sqlx::query("INSERT INTO cofre_contas (dono, kdf, chave_por_senha, chave_por_kit) VALUES ($1, $2::text::jsonb, $3, $4) ON CONFLICT DO NOTHING")
        .bind(&a.dono)
        .bind(kdf.to_string())
        .bind(&por_senha)
        .bind(&por_kit)
        .execute(&e.pg)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiErro::Duplicado("O cofre já existe.".into()));
    }
    Ok((StatusCode::CREATED, ok()))
}

/// PUT /cofre/conta `{ kdf, chave_por_senha }` — palavra-passe nova (só o embrulho da chave da conta muda).
pub async fn trocar_senha(State(e): State<Estado>, a: Dono, Json(c): Json<Value>) -> Result<Json<Value>, ApiErro> {
    // Máquina do CLI não troca a palavra-passe: regravar o embrulho trancaria o dono do lado de fora.
    so_navegador(&a, "APARELHO_NAO_TROCA_SENHA", "Troque a palavra-passe pelo navegador.")?;
    let kdf = validar::kdf(c.get("kdf"))?;
    let por_senha = validar::envelope(c.get("chave_por_senha"), "chave_por_senha")?;
    let n = sqlx::query("UPDATE cofre_contas SET kdf = $2::text::jsonb, chave_por_senha = $3, atualizado_em = (now() AT TIME ZONE 'utc') WHERE dono = $1")
        .bind(&a.dono)
        .bind(kdf.to_string())
        .bind(&por_senha)
        .execute(&e.pg)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiErro::NaoEncontrado("Cofre não encontrado.".into()));
    }
    Ok(ok())
}

/// DELETE /cofre/cofres/:id — apaga o cofre e os itens dele (cascata do banco).
pub async fn apagar_cofre(State(e): State<Estado>, a: Dono, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    if a.permitidos.is_some() {
        return Err(ApiErro::SemAlcance("Esta máquina só tem acesso a cofres escolhidos: não apaga cofre.".into()));
    }
    let id = validar::uuid(Some(&id), "id")?;
    let n = sqlx::query("DELETE FROM cofre_cofres WHERE id = $1::uuid AND dono = $2").bind(&id).bind(&a.dono).execute(&e.pg).await?.rows_affected();
    if n == 0 {
        if acesso_ao_cofre(&e, &a.dono, &id, false).await?.is_some() {
            return Err(ApiErro::SemPermissao("Só o dono do cofre pode apagá-lo. Para sair dele, use \"Sair do cofre\".".into()));
        }
        return Err(ApiErro::NaoEncontrado("Cofre não encontrado.".into()));
    }
    Ok(ok())
}

// ------------------------------------------------------------ cofre compartilhado

/// PUT /cofre/pessoa `{ chave_publica, chave_privada }` — guarda o par X25519 da conta (uma vez; 409 se já existe).
pub async fn salvar_pessoa(State(e): State<Estado>, a: Dono, Json(c): Json<Value>) -> Result<(StatusCode, Json<Value>), ApiErro> {
    compartilha(&a)?;
    let publica = validar::chave_publica_de(c.get("chave_publica"), "chave_publica")?;
    let privada = validar::envelope(c.get("chave_privada"), "chave_privada")?;
    if !tem_conta(&e, &a.dono).await? {
        return Err(ApiErro::NaoEncontrado("Crie o cofre primeiro.".into()));
    }
    let n = sqlx::query("INSERT INTO cofre_chaves_pessoa (dono, chave_publica, chave_privada) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING").bind(&a.dono).bind(&publica).bind(&privada).execute(&e.pg).await?.rows_affected();
    if n > 0 {
        return Ok((StatusCode::CREATED, ok()));
    }
    // Já existe: só vale regravar a PRIVADA da mesma chave pública. Chave pública diferente é 409.
    let mesma = sqlx::query("UPDATE cofre_chaves_pessoa SET chave_privada = $3 WHERE dono = $1 AND chave_publica = $2").bind(&a.dono).bind(&publica).bind(&privada).execute(&e.pg).await?.rows_affected();
    if mesma == 0 {
        return Err(ApiErro::Duplicado("Esta conta já tem o par de chaves.".into()));
    }
    Ok((StatusCode::CREATED, ok()))
}

/// GET /cofre/pessoas?email= — a chave pública de outra conta com cofre (404 igual para "não existe" e "sem cofre").
pub async fn buscar_pessoa(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, a: Dono, Query(q): Query<HashMap<String, String>>) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    limites_de_convite(&e, &a, &h, peer)?;
    compartilha(&a)?;
    let email = q.get("email").map(|s| s.trim().to_lowercase()).unwrap_or_default();
    // E-mail fora do formato responde igual a "não existe": nada a distinguir.
    let formato = email.len() <= 254 && email.split_once('@').is_some_and(|(l, d)| !l.is_empty() && !d.is_empty() && !email.chars().any(char::is_whitespace) && d.contains('.') && !d.starts_with('.') && !d.ends_with('.') && !d.contains('@'));
    if !formato {
        return Err(nao_acha_convidado());
    }
    let alvo = if email == MASTER_LOGIN_EMAIL { "master".to_string() } else { dono_da_pessoa(&email) };
    let chave: Option<String> = sqlx::query_scalar("SELECT chave_publica FROM cofre_chaves_pessoa WHERE dono = $1").bind(&alvo).fetch_optional(&e.pg).await?;
    let chave = chave.ok_or_else(nao_acha_convidado)?;
    Ok((sem_cache(), Json(json!({ "dono": alvo, "chave_publica": chave }))))
}

async fn exige_dono(e: &Estado, dono: &str, cofre_id: &str) -> Result<(), ApiErro> {
    let ok: Option<String> = sqlx::query_scalar("SELECT id::text FROM cofre_cofres WHERE id = $1::uuid AND dono = $2").bind(cofre_id).bind(dono).fetch_optional(&e.pg).await?;
    ok.map(|_| ()).ok_or_else(|| ApiErro::NaoEncontrado("Cofre não encontrado.".into()))
}

/// POST /cofre/cofres/:id/membros `{ membro, chave_publica, chave_selada, papel, prova }` — só o dono do cofre.
pub async fn convidar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, a: Dono, Path(id): Path<String>, Json(c): Json<Value>) -> Result<(StatusCode, Json<Value>), ApiErro> {
    limites_de_convite(&e, &a, &h, peer)?;
    compartilha(&a)?;
    let cofre_id = validar::uuid(Some(&id), "id")?;
    exige_dono(&e, &a.dono, &cofre_id).await?;
    let membro = validar::dono_id(c.get("membro"), "membro")?;
    let papel = validar::papel(c.get("papel"))?;
    let publica = validar::chave_publica_de(c.get("chave_publica"), "chave_publica")?;
    let selado = validar::selo(c.get("chave_selada"))?;
    let prova = validar::prova(c.get("prova"))?;
    if membro == a.dono {
        return Err(ApiErro::Validacao("Este cofre já é seu.".into()));
    }
    let atual: Option<String> = sqlx::query_scalar("SELECT chave_publica FROM cofre_chaves_pessoa WHERE dono = $1").bind(&membro).fetch_optional(&e.pg).await?;
    if atual.as_deref() != Some(publica.as_str()) {
        return Err(nao_acha_convidado());
    }
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_membros WHERE cofre_id = $1::uuid").bind(&cofre_id).fetch_one(&e.pg).await?;
    if total >= validar::MAX_MEMBROS {
        return Err(ApiErro::Validacao("Limite de pessoas neste cofre atingido.".into()));
    }
    let itens: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_itens WHERE cofre_id = $1::uuid").bind(&cofre_id).fetch_one(&e.pg).await?;
    if itens > validar::MAX_ITENS_COMPARTILHADO {
        return Err(ApiErro::Validacao(format!("Este cofre tem itens demais para compartilhar (máximo {}). Divida em cofres menores.", validar::MAX_ITENS_COMPARTILHADO)));
    }
    let dele: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_membros WHERE membro = $1").bind(&membro).fetch_one(&e.pg).await?;
    if dele >= validar::MAX_COMPARTILHADOS_POR_MEMBRO {
        return Err(ApiErro::Validacao(format!("Esta conta já participa de {} cofres compartilhados e não aceita mais. Peça que ela saia de algum.", validar::MAX_COMPARTILHADOS_POR_MEMBRO)));
    }
    let r = sqlx::query("INSERT INTO cofre_membros (cofre_id, membro, chave_selada, papel, chave_publica, prova, convidado_por) VALUES ($1::uuid, $2, $3, $4, $5, $6, $7)")
        .bind(&cofre_id)
        .bind(&membro)
        .bind(&selado)
        .bind(&papel)
        .bind(&publica)
        .bind(&prova)
        .bind(&a.dono)
        .execute(&e.pg)
        .await;
    match r {
        Ok(_) => Ok((StatusCode::CREATED, ok())),
        Err(err) if eh_violacao_unica(&err) => Err(ApiErro::Duplicado("Esta pessoa já está no cofre: mude o papel dela.".into())),
        Err(err) => Err(err.into()),
    }
}

/// PUT /cofre/cofres/:id/membros/:membro `{ papel, chave_selada?, chave_publica?, prova? }` — só o dono do cofre.
pub async fn ajustar_membro(State(e): State<Estado>, a: Dono, Path((id, membro)): Path<(String, String)>, Json(c): Json<Value>) -> Result<Json<Value>, ApiErro> {
    compartilha(&a)?;
    let cofre_id = validar::uuid(Some(&id), "id")?;
    let membro = validar::dono_id(Some(&json!(membro)), "membro")?;
    exige_dono(&e, &a.dono, &cofre_id).await?;
    let papel = validar::papel(c.get("papel"))?;
    let n = if c.get("chave_selada").is_some() {
        let publica = validar::chave_publica_de(c.get("chave_publica"), "chave_publica")?;
        let selado = validar::selo(c.get("chave_selada"))?;
        let prova = validar::prova(c.get("prova"))?;
        let atual: Option<String> = sqlx::query_scalar("SELECT chave_publica FROM cofre_chaves_pessoa WHERE dono = $1").bind(&membro).fetch_optional(&e.pg).await?;
        let linha: Option<String> = sqlx::query_scalar("SELECT chave_publica FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(&cofre_id).bind(&membro).fetch_optional(&e.pg).await?;
        let linha = linha.ok_or_else(|| ApiErro::NaoEncontrado("Esta pessoa não está no cofre.".into()))?;
        if atual.as_deref() != Some(publica.as_str()) || linha != publica {
            return Err(ApiErro::ChaveGirada("A chave desta pessoa mudou. Tire-a do cofre e convide de novo.".into()));
        }
        sqlx::query("UPDATE cofre_membros SET papel = $3, chave_selada = $4, prova = $5 WHERE cofre_id = $1::uuid AND membro = $2").bind(&cofre_id).bind(&membro).bind(&papel).bind(&selado).bind(&prova).execute(&e.pg).await?.rows_affected()
    } else {
        sqlx::query("UPDATE cofre_membros SET papel = $3 WHERE cofre_id = $1::uuid AND membro = $2").bind(&cofre_id).bind(&membro).bind(&papel).execute(&e.pg).await?.rows_affected()
    };
    if n == 0 {
        return Err(ApiErro::NaoEncontrado("Esta pessoa não está no cofre.".into()));
    }
    Ok(ok())
}

/// DELETE /cofre/cofres/:id/membros/:membro — só o dono; corta o acesso sem girar a chave.
pub async fn remover_membro(State(e): State<Estado>, a: Dono, Path((id, membro)): Path<(String, String)>) -> Result<Json<Value>, ApiErro> {
    compartilha(&a)?;
    let cofre_id = validar::uuid(Some(&id), "id")?;
    let membro = validar::dono_id(Some(&json!(membro)), "membro")?;
    exige_dono(&e, &a.dono, &cofre_id).await?;
    let n = sqlx::query("DELETE FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(&cofre_id).bind(&membro).execute(&e.pg).await?.rows_affected();
    if n == 0 {
        return Err(ApiErro::NaoEncontrado("Esta pessoa não está no cofre.".into()));
    }
    Ok(Json(json!({ "ok": true, "chave_girada": false })))
}

/// DELETE /cofre/cofres/:id/membros/eu — o membro sai sozinho.
pub async fn sair_do_cofre(State(e): State<Estado>, a: Dono, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    compartilha(&a)?;
    let cofre_id = validar::uuid(Some(&id), "id")?;
    let n = sqlx::query("DELETE FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(&cofre_id).bind(&a.dono).execute(&e.pg).await?.rows_affected();
    if n == 0 {
        return Err(ApiErro::NaoEncontrado("Cofre não encontrado.".into()));
    }
    Ok(ok())
}

type Tx<'a> = Transaction<'a, Postgres>;

/// Milissegundos desde 1970 de um ISO-8601 (o Postgres faz a conta); `None` se o texto não é data.
async fn ms_de_iso(e: &Estado, iso: &str) -> Option<i64> {
    sqlx::query_scalar::<_, i64>("SELECT floor(extract(epoch FROM $1::timestamptz) * 1000)::bigint").bind(iso).fetch_one(&e.pg).await.ok()
}

/// POST /cofre/cofres/:id/girar-chave `{ dados, itens, membros, remover? }` — só o dono; uma transação só.
pub async fn girar_chave(State(e): State<Estado>, a: Dono, Path(id): Path<String>, Json(c): Json<Value>) -> Result<Json<Value>, ApiErro> {
    compartilha(&a)?;
    let cofre_id = validar::uuid(Some(&id), "id")?;
    let dados = validar::envelope(c.get("dados"), "dados")?;
    let itens = c.get("itens").and_then(Value::as_array).filter(|i| i.len() as i64 <= validar::MAX_ITENS).ok_or_else(|| ApiErro::Validacao("itens inválidos.".into()))?;
    let membros = c.get("membros").and_then(Value::as_array).filter(|m| m.len() as i64 <= validar::MAX_MEMBROS).ok_or_else(|| ApiErro::Validacao("membros inválidos.".into()))?;
    let remover = match c.get("remover") {
        None | Some(Value::Null) => None,
        v => Some(validar::dono_id(v, "remover")?),
    };
    let invalido = || ApiErro::Validacao("itens inválidos.".into());
    let mut itens_novos: HashMap<String, (String, i64)> = HashMap::new();
    for i in itens {
        let iid = validar::uuid(i.get("id").and_then(Value::as_str), "itens.id")?;
        let base = match i.get("atualizado_em").and_then(Value::as_str) {
            Some(t) => ms_de_iso(&e, t).await.ok_or_else(invalido)?,
            None => return Err(invalido()),
        };
        if itens_novos.contains_key(&iid) {
            return Err(invalido());
        }
        itens_novos.insert(iid, (validar::envelope(i.get("dados"), "itens.dados")?, base));
    }
    let mut membros_novos: HashMap<String, (String, String, String)> = HashMap::new();
    for m in membros {
        let mid = validar::dono_id(m.get("membro"), "membro")?;
        if membros_novos.contains_key(&mid) || remover.as_deref() == Some(mid.as_str()) {
            return Err(ApiErro::Validacao("membros inválidos.".into()));
        }
        membros_novos.insert(mid, (validar::selo(m.get("chave_selada"))?, validar::chave_publica_de(m.get("chave_publica"), "chave_publica")?, validar::prova(m.get("prova"))?));
    }
    let mut tx: Tx<'_> = e.pg.begin().await?;
    let existe: Option<String> = sqlx::query_scalar("SELECT id::text FROM cofre_cofres WHERE id = $1::uuid AND dono = $2 FOR UPDATE").bind(&cofre_id).bind(&a.dono).fetch_optional(&mut *tx).await?;
    if existe.is_none() {
        return Err(ApiErro::NaoEncontrado("Cofre não encontrado.".into()));
    }
    let atuais = sqlx::query("SELECT id::text AS id, floor(extract(epoch FROM atualizado_em) * 1000)::bigint AS ms FROM cofre_itens WHERE cofre_id = $1::uuid FOR UPDATE").bind(&cofre_id).fetch_all(&mut *tx).await?;
    if atuais.len() != itens_novos.len() || atuais.iter().any(|i| itens_novos.get(&i.get::<String, _>("id")).map(|n| n.1) != Some(i.get::<i64, _>("ms"))) {
        return Err(ApiErro::ConflitoMsg("Os itens do cofre mudaram enquanto a chave girava. Sincronize e tente de novo.".into()));
    }
    let atuais_membros: Vec<String> = sqlx::query_scalar("SELECT membro FROM cofre_membros WHERE cofre_id = $1::uuid").bind(&cofre_id).fetch_all(&mut *tx).await?;
    if let Some(r) = &remover {
        if !atuais_membros.contains(r) {
            return Err(ApiErro::NaoEncontrado("Esta pessoa não está no cofre.".into()));
        }
    }
    let ficam: Vec<&String> = atuais_membros.iter().filter(|m| Some(m.as_str()) != remover.as_deref()).collect();
    if ficam.len() != membros_novos.len() || ficam.iter().any(|m| !membros_novos.contains_key(*m)) {
        return Err(ApiErro::ConflitoMsg("As pessoas do cofre mudaram enquanto a chave girava. Sincronize e tente de novo.".into()));
    }
    for m in &ficam {
        let novo = &membros_novos[*m];
        let atual: Option<String> = sqlx::query_scalar("SELECT chave_publica FROM cofre_chaves_pessoa WHERE dono = $1").bind(m.as_str()).fetch_optional(&mut *tx).await?;
        let linha: Option<String> = sqlx::query_scalar("SELECT chave_publica FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(&cofre_id).bind(m.as_str()).fetch_optional(&mut *tx).await?;
        if atual.as_deref() != Some(novo.1.as_str()) || linha.as_deref() != Some(novo.1.as_str()) {
            return Err(ApiErro::ConflitoMsg("A chave de uma das pessoas mudou. Tire-a do cofre e convide de novo.".into()));
        }
    }
    if let Some(r) = &remover {
        sqlx::query("DELETE FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(&cofre_id).bind(r).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE cofre_cofres SET dados = $2, atualizado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid").bind(&cofre_id).bind(&dados).execute(&mut *tx).await?;
    // Quem escreveu com a chave de antes (aba velha, membro sem sincronizar) leva 409 CHAVE_GIRADA.
    if e.tem_geracao {
        sqlx::query("UPDATE cofre_cofres SET geracao = geracao + 1 WHERE id = $1::uuid").bind(&cofre_id).execute(&mut *tx).await?;
    }
    for (iid, (d, _)) in &itens_novos {
        sqlx::query("UPDATE cofre_itens SET dados = $3, atualizado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND cofre_id = $2::uuid").bind(iid).bind(&cofre_id).bind(d).execute(&mut *tx).await?;
    }
    for (m, (selo, _, prova)) in &membros_novos {
        sqlx::query("UPDATE cofre_membros SET chave_selada = $3, prova = $4 WHERE cofre_id = $1::uuid AND membro = $2").bind(&cofre_id).bind(m).bind(selo).bind(prova).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(ok())
}

// ------------------------------------------------------------ máquinas aprovadas (CLI hub-pass)

/// POST /cofre/aparelhos `{ id, nome, chave_por_aparelho }` → `{ token }` (uma vez). Só com login de verdade.
pub async fn registrar_aparelho(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, a: Dono, h: HeaderMap, Json(c): Json<Value>) -> Result<(StatusCode, HeaderMap, Json<Value>), ApiErro> {
    so_navegador(&a, "APARELHO_NAO_APROVA", "Um aparelho não aprova outro: entre com a sua conta.")?;
    let id = validar::uuid(c.get("id").and_then(Value::as_str), "id")?;
    let chave = validar::envelope(c.get("chave_por_aparelho"), "chave_por_aparelho")?;
    let nome = validar::nome(c.get("nome"), 120, "Aparelho");
    if !tem_conta(&e, &a.dono).await? {
        return Err(ApiErro::NaoEncontrado("Crie o cofre primeiro.".into()));
    }
    let ativos: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_aparelhos WHERE dono = $1 AND revogado_em IS NULL").bind(&a.dono).fetch_one(&e.pg).await?;
    if ativos >= validar::MAX_APARELHOS {
        return Err(ApiErro::Validacao("Limite de aparelhos atingido: revogue um antes.".into()));
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| ApiErro::Interno)?;
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let token_hash: String = Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let r = sqlx::query("INSERT INTO cofre_aparelhos (id, dono, nome, token_hash, chave_por_aparelho, ip) VALUES ($1::uuid, $2, $3, $4, $5, $6)").bind(&id).bind(&a.dono).bind(&nome).bind(&token_hash).bind(&chave).bind(ip_de(&h, peer)).execute(&e.pg).await;
    match r {
        Ok(_) => Ok((StatusCode::CREATED, sem_cache(), Json(json!({ "token": token })))),
        Err(err) if eh_violacao_unica(&err) => Err(ApiErro::Duplicado("Aparelho já registrado.".into())),
        Err(err) => Err(err.into()),
    }
}

/// GET /cofre/aparelhos
pub async fn listar_aparelhos(State(e): State<Estado>, a: Dono) -> Result<Json<Value>, ApiErro> {
    let sql = format!(
        "SELECT id::text AS id, nome, ip, {} AS criado_em, {} AS ultimo_uso, cofres::text AS cofres, chave_publica, prova, (revogado_em IS NOT NULL) AS revogado FROM cofre_aparelhos WHERE dono = $1 ORDER BY criado_em DESC",
        iso("criado_em"),
        iso("ultimo_uso")
    );
    let linhas = sqlx::query(&sql).bind(&a.dono).fetch_all(&e.pg).await?;
    let lista: Vec<Value> = linhas
        .iter()
        .map(|l| {
            let cofres: Value = l.get::<Option<String>, _>("cofres").and_then(|c| serde_json::from_str(&c).ok()).unwrap_or(Value::Null);
            json!({
                "id": l.get::<String, _>("id"), "nome": l.get::<String, _>("nome"), "ip": l.get::<Option<String>, _>("ip"),
                "criado_em": l.get::<String, _>("criado_em"), "ultimo_uso": l.get::<Option<String>, _>("ultimo_uso"),
                "cofres": cofres, "chave_publica": l.get::<Option<String>, _>("chave_publica"), "prova": l.get::<Option<String>, _>("prova"),
                "revogado": l.get::<bool, _>("revogado"),
            })
        })
        .collect();
    Ok(Json(Value::Array(lista)))
}

/// GET /cofre/aparelhos/pedidos/:codigo — o pedido que a pessoa digitou (aceita hífen, espaço e minúscula).
pub async fn pedido_de_aparelho(State(e): State<Estado>, a: Dono, Path(codigo): Path<String>) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    so_navegador(&a, "APARELHO_NAO_APROVA", "Um aparelho não aprova outro: abra o cofre no navegador.")?;
    let codigo: String = codigo.to_uppercase().chars().filter(|c| matches!(c, 'A'..='Z' | '2'..='7')).collect();
    if codigo.len() != 12 {
        return Err(ApiErro::Validacao("Código do pedido inválido (12 letras).".into()));
    }
    let sql = format!("SELECT id::text AS id, nome, chave_publica, ip, {} AS criado_em FROM cofre_aparelho_pedidos WHERE codigo = $1 AND expira_em > (now() AT TIME ZONE 'utc')", iso("criado_em"));
    let p = sqlx::query(&sql).bind(&codigo).fetch_optional(&e.pg).await?.ok_or_else(|| ApiErro::NaoEncontrado("Pedido não encontrado ou vencido. Rode hub-pass login de novo na máquina.".into()))?;
    Ok((sem_cache(), Json(json!({ "id": p.get::<String, _>("id"), "nome": p.get::<String, _>("nome"), "chave_publica": p.get::<String, _>("chave_publica"), "ip": p.get::<Option<String>, _>("ip"), "criado_em": p.get::<String, _>("criado_em") }))))
}

/// Confere o alcance: `None` (a conta inteira) ou uma lista de cofres que são do dono.
async fn alcance(e: &Estado, dono: &str, c: &Value) -> Result<(String, Option<Vec<String>>), ApiErro> {
    let selo = validar::selo(c.get("selo"))?;
    match c.get("cofres") {
        None | Some(Value::Null) => Ok((selo, None)),
        Some(Value::Array(a)) if !a.is_empty() && a.len() as i64 <= validar::MAX_COFRES => {
            let mut ids: Vec<String> = Vec::new();
            for x in a {
                let id = validar::uuid(x.as_str(), "cofres")?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            let meus: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_cofres WHERE dono = $1 AND id = ANY($2::uuid[])").bind(dono).bind(&ids).fetch_one(&e.pg).await?;
            if meus != ids.len() as i64 {
                return Err(ApiErro::NaoEncontrado("Cofre não encontrado.".into()));
            }
            Ok((selo, Some(ids)))
        }
        _ => Err(ApiErro::Validacao("Escolha pelo menos um cofre para a máquina.".into())),
    }
}

fn json_de(lista: &Option<Vec<String>>) -> Option<String> {
    lista.as_ref().map(|l| serde_json::to_string(l).unwrap_or_default())
}

/// POST /cofre/aparelhos/pedidos/:id/aprovar `{ selo, cofres, prova }` — o pedido vira máquina aprovada do dono.
pub async fn aprovar_pedido(State(e): State<Estado>, a: Dono, Path(id): Path<String>, Json(c): Json<Value>) -> Result<(StatusCode, Json<Value>), ApiErro> {
    so_navegador(&a, "APARELHO_NAO_APROVA", "Um aparelho não aprova outro: abra o cofre no navegador.")?;
    let id = validar::uuid(Some(&id), "id")?;
    if !tem_conta(&e, &a.dono).await? {
        return Err(ApiErro::NaoEncontrado("Crie o cofre primeiro.".into()));
    }
    let (selo, cofres) = alcance(&e, &a.dono, &c).await?;
    let prova = validar::prova(c.get("prova"))?;
    let ativos: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_aparelhos WHERE dono = $1 AND revogado_em IS NULL").bind(&a.dono).fetch_one(&e.pg).await?;
    if ativos >= validar::MAX_APARELHOS {
        return Err(ApiErro::Validacao("Limite de aparelhos atingido: revogue um antes.".into()));
    }
    let mut tx = e.pg.begin().await?;
    let pedido = sqlx::query("DELETE FROM cofre_aparelho_pedidos WHERE id = $1::uuid AND expira_em > (now() AT TIME ZONE 'utc') RETURNING nome, token_hash, chave_publica, ip")
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ApiErro::NaoEncontrado("Pedido não encontrado ou vencido. Rode hub-pass login de novo na máquina.".into()))?;
    sqlx::query("INSERT INTO cofre_aparelhos (id, dono, nome, token_hash, chave_publica, selo, cofres, prova, ip) VALUES ($1::uuid, $2, $3, $4, $5, $6, $7::text::jsonb, $8, $9)")
        .bind(&id)
        .bind(&a.dono)
        .bind(pedido.get::<String, _>("nome"))
        .bind(pedido.get::<String, _>("token_hash"))
        .bind(pedido.get::<String, _>("chave_publica"))
        .bind(&selo)
        .bind(json_de(&cofres))
        .bind(&prova)
        .bind(pedido.get::<Option<String>, _>("ip"))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, ok()))
}

/// PUT /cofre/aparelhos/:id/acesso `{ selo, cofres }` — muda os cofres de uma máquina. Só pelo navegador.
pub async fn alterar_acesso(State(e): State<Estado>, a: Dono, Path(id): Path<String>, Json(c): Json<Value>) -> Result<Json<Value>, ApiErro> {
    so_navegador(&a, "APARELHO_NAO_APROVA", "Mude o acesso das máquinas pelo navegador.")?;
    let id = validar::uuid(Some(&id), "id")?;
    let (selo, cofres) = alcance(&e, &a.dono, &c).await?;
    let n = sqlx::query("UPDATE cofre_aparelhos SET selo = $3, cofres = $4::text::jsonb WHERE id = $1::uuid AND dono = $2 AND revogado_em IS NULL AND chave_publica IS NOT NULL")
        .bind(&id)
        .bind(&a.dono)
        .bind(&selo)
        .bind(json_de(&cofres))
        .execute(&e.pg)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiErro::NaoEncontrado("Aparelho não encontrado (ou aprovado do jeito antigo: aprove de novo).".into()));
    }
    Ok(ok())
}

// ------------------------------------------------------------ digitais (passkey com PRF)

/// POST /cofre/digitais `{ id, nome, credencial_id, prf_sal, chave_por_digital }`.
pub async fn registrar_digital(State(e): State<Estado>, a: Dono, Json(c): Json<Value>) -> Result<(StatusCode, Json<Value>), ApiErro> {
    so_navegador(&a, "APARELHO_NAO_CADASTRA", "Cadastre a digital pelo navegador.")?;
    let id = validar::uuid(c.get("id").and_then(Value::as_str), "id")?;
    let chave = validar::envelope(c.get("chave_por_digital"), "chave_por_digital")?;
    let credencial = validar::credencial(c.get("credencial_id"))?;
    let sal = validar::sal_prf(c.get("prf_sal"))?;
    let nome = validar::nome(c.get("nome"), 120, "Aparelho");
    if !tem_conta(&e, &a.dono).await? {
        return Err(ApiErro::NaoEncontrado("Crie o cofre primeiro.".into()));
    }
    let ativas: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_digitais WHERE dono = $1 AND revogado_em IS NULL").bind(&a.dono).fetch_one(&e.pg).await?;
    if ativas >= validar::MAX_DIGITAIS {
        return Err(ApiErro::Validacao("Limite de digitais atingido: tire uma antes.".into()));
    }
    let r = sqlx::query("INSERT INTO cofre_digitais (id, dono, nome, credencial_id, prf_sal, chave_por_digital) VALUES ($1::uuid, $2, $3, $4, $5, $6)").bind(&id).bind(&a.dono).bind(&nome).bind(&credencial).bind(&sal).bind(&chave).execute(&e.pg).await;
    match r {
        Ok(_) => Ok((StatusCode::CREATED, ok())),
        Err(err) if eh_violacao_unica(&err) => Err(ApiErro::Duplicado("Esta digital já abre o cofre.".into())),
        Err(err) => Err(err.into()),
    }
}

/// GET /cofre/digitais
pub async fn listar_digitais(State(e): State<Estado>, a: Dono) -> Result<Json<Value>, ApiErro> {
    let sql = format!("SELECT id::text AS id, nome, {} AS criado_em, {} AS ultimo_uso FROM cofre_digitais WHERE dono = $1 AND revogado_em IS NULL ORDER BY criado_em DESC", iso("criado_em"), iso("ultimo_uso"));
    let lista: Vec<Value> = sqlx::query(&sql)
        .bind(&a.dono)
        .fetch_all(&e.pg)
        .await?
        .iter()
        .map(|l| json!({ "id": l.get::<String, _>("id"), "nome": l.get::<String, _>("nome"), "criado_em": l.get::<String, _>("criado_em"), "ultimo_uso": l.get::<Option<String>, _>("ultimo_uso") }))
        .collect();
    Ok(Json(Value::Array(lista)))
}

/// DELETE /cofre/digitais/:id — zera o embrulho; a passkey que ficou no aparelho não abre mais nada.
pub async fn revogar_digital(State(e): State<Estado>, a: Dono, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    so_navegador(&a, "APARELHO_NAO_REVOGA_OUTRO", "Tire a digital pelo navegador.")?;
    let id = validar::uuid(Some(&id), "id")?;
    let n = sqlx::query("UPDATE cofre_digitais SET revogado_em = (now() AT TIME ZONE 'utc'), chave_por_digital = NULL WHERE id = $1::uuid AND dono = $2 AND revogado_em IS NULL").bind(&id).bind(&a.dono).execute(&e.pg).await?.rows_affected();
    if n == 0 {
        return Err(ApiErro::NaoEncontrado("Digital não encontrada.".into()));
    }
    Ok(ok())
}

/// POST /cofre/digitais/:id/uso — anota o último uso (só informativo).
pub async fn usou_digital(State(e): State<Estado>, a: Dono, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    let id = validar::uuid(Some(&id), "id")?;
    sqlx::query("UPDATE cofre_digitais SET ultimo_uso = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND dono = $2 AND revogado_em IS NULL").bind(&id).bind(&a.dono).execute(&e.pg).await?;
    Ok(ok())
}
