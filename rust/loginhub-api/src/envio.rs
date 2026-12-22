//! Envio de senha por link com validade (db/028). O navegador cifra o que vai no link com uma chave que só existe no
//! fragmento (#) do endereço; aqui ficam o texto cifrado, a validade e o contador. Abrir é PÚBLICO e responde igual para
//! tudo que nega acesso (expirado, revogado, já aberto, inexistente). Porte de `CofreEnvioService.ts`.

use crate::{auth::ip_de, erro::ApiErro, limite, principal::Dono, validar, Estado};
use axum::{
    extract::{ConnectInfo, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    Json,
};
use serde_json::{json, Value};
use sqlx::Row;
use std::{collections::HashMap, net::SocketAddr};

const MAX_CIFRA: usize = 16384;
const MAX_ATIVOS_POR_DONO: i64 = 200;

const ISO: &str = "to_char({c}, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')";

fn iso(c: &str) -> String {
    ISO.replace("{c}", c)
}

/// 404 dos envios: `{ error: 'NAO_ENCONTRADO', message }` (diferente do `{ message }` do resto do cofre).
fn nao_achou(msg: &str) -> ApiErro {
    ApiErro::Resposta(StatusCode::NOT_FOUND, json!({ "error": "NAO_ENCONTRADO", "message": msg }))
}

fn sem_cache() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h
}

/// O cofre existe e `quem` o lê (dono ou membro, também só leitura).
async fn pode_ler(e: &Estado, a: &Dono, cofre_id: &str) -> Result<(), ApiErro> {
    if a.permitidos.as_ref().is_some_and(|p| !p.iter().any(|x| x == cofre_id)) {
        return Err(nao_achou("Item não encontrado."));
    }
    let dono: String = sqlx::query_scalar("SELECT dono FROM cofre_cofres WHERE id = $1::uuid").bind(cofre_id).fetch_optional(&e.pg).await?.ok_or_else(|| nao_achou("Item não encontrado."))?;
    if dono == a.dono {
        return Ok(());
    }
    if a.aparelho_id.is_none() {
        let m: Option<String> = sqlx::query_scalar("SELECT papel FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(cofre_id).bind(&a.dono).fetch_optional(&e.pg).await?;
        if m.is_some() {
            return Ok(());
        }
    }
    Err(nao_achou("Item não encontrado."))
}

fn duracao(v: Option<&Value>) -> Option<(&'static str, bool)> {
    match v.and_then(Value::as_str)? {
        "30m" => Some(("30 minutes", false)),
        "24h" => Some(("24 hours", false)),
        "7d" => Some(("7 days", false)),
        "unico" => Some(("7 days", true)),
        _ => None,
    }
}

fn cifra_valida(s: &str) -> bool {
    let mut p = s.split('.');
    let b64 = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
    matches!((p.next(), p.next(), p.next(), p.next()), (Some("v1"), Some(n), Some(c), None) if b64(n) && b64(c)) && s.len() <= MAX_CIFRA
}

/// POST /cofre/envios `{ id, cofre_id, item_id, cifra, duracao: '30m'|'24h'|'7d'|'unico' }`
pub async fn criar(State(e): State<Estado>, a: Dono, Json(c): Json<Value>) -> Result<(StatusCode, HeaderMap, Json<Value>), ApiErro> {
    e.limites.conferir(&limite::ENVIO, &a.dono)?;
    let id = validar::uuid(c.get("id").and_then(Value::as_str), "id")?;
    let cofre_id = validar::uuid(c.get("cofre_id").and_then(Value::as_str), "cofre_id")?;
    let item_id = validar::uuid(c.get("item_id").and_then(Value::as_str), "item_id")?;
    let (intervalo, uso_unico) = duracao(c.get("duracao")).ok_or_else(|| ApiErro::Validacao("Validade inválida.".into()))?;
    let cifra = c.get("cifra").and_then(Value::as_str).filter(|s| cifra_valida(s)).ok_or_else(|| ApiErro::Validacao("Conteúdo cifrado inválido.".into()))?;

    pode_ler(&e, &a, &cofre_id).await?;
    // O item, se existe, tem de estar NESTE cofre.
    let item: Option<String> = sqlx::query_scalar("SELECT cofre_id::text FROM cofre_itens WHERE id = $1::uuid").bind(&item_id).fetch_optional(&e.pg).await?;
    if item.as_deref() != Some(cofre_id.as_str()) {
        return Err(nao_achou("Item não encontrado."));
    }
    // Faxina do dono: histórico vencido há mais de 7 dias sai.
    sqlx::query("DELETE FROM cofre_envios WHERE dono = $1 AND expira_em < (now() AT TIME ZONE 'utc') - interval '7 days'").bind(&a.dono).execute(&e.pg).await?;
    let ativos: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_envios WHERE dono = $1 AND cifra IS NOT NULL AND expira_em > (now() AT TIME ZONE 'utc')").bind(&a.dono).fetch_one(&e.pg).await?;
    if ativos >= MAX_ATIVOS_POR_DONO {
        return Err(ApiErro::Validacao("Muitos links ativos. Revogue os que não precisa mais.".into()));
    }
    let sql = format!(
        "INSERT INTO cofre_envios (id, dono, cofre_id, item_id, cifra, uso_unico, expira_em) VALUES ($1::uuid, $2, $3::uuid, $4::uuid, $5, $6, (now() AT TIME ZONE 'utc') + $7::interval) ON CONFLICT DO NOTHING RETURNING {}",
        iso("expira_em")
    );
    let expira: Option<String> = sqlx::query_scalar(&sql).bind(&id).bind(&a.dono).bind(&cofre_id).bind(&item_id).bind(cifra).bind(uso_unico).bind(intervalo).fetch_optional(&e.pg).await?;
    let expira = expira.ok_or_else(|| ApiErro::Duplicado("Este link já existe.".into()))?;
    Ok((StatusCode::CREATED, sem_cache(), Json(json!({ "expira_em": expira }))))
}

/// GET /cofre/envios?item=<id> — os links do item (sem a cifra). O dono do cofre vê todos; membro vê os dele.
pub async fn listar(State(e): State<Estado>, a: Dono, Query(q): Query<HashMap<String, String>>) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    e.limites.conferir(&limite::ENVIO, &a.dono)?;
    let item_id = validar::uuid(q.get("item").map(String::as_str), "item")?;
    let cofre_id: String = sqlx::query_scalar("SELECT cofre_id::text FROM cofre_itens WHERE id = $1::uuid").bind(&item_id).fetch_optional(&e.pg).await?.ok_or_else(|| nao_achou("Item não encontrado."))?;
    pode_ler(&e, &a, &cofre_id).await?;
    let dono: Option<String> = sqlx::query_scalar("SELECT dono FROM cofre_cofres WHERE id = $1::uuid").bind(&cofre_id).fetch_optional(&e.pg).await?;
    let eh_dono = dono.as_deref() == Some(a.dono.as_str());
    let sql = format!(
        "SELECT id::text AS id, {} AS criado_em, {} AS expira_em, uso_unico, aberturas,
                CASE WHEN revogado_em IS NOT NULL THEN 'revogado'
                     WHEN uso_unico AND aberturas > 0 THEN 'aberto'
                     WHEN expira_em <= (now() AT TIME ZONE 'utc') THEN 'expirado' ELSE 'ativo' END AS estado
           FROM cofre_envios WHERE item_id = $1::uuid AND cofre_id = $2::uuid AND ($3 OR dono = $4) ORDER BY criado_em DESC LIMIT 50",
        iso("criado_em"),
        iso("expira_em")
    );
    let envios: Vec<Value> = sqlx::query(&sql)
        .bind(&item_id)
        .bind(&cofre_id)
        .bind(eh_dono)
        .bind(&a.dono)
        .fetch_all(&e.pg)
        .await?
        .iter()
        .map(|l| json!({ "id": l.get::<String, _>("id"), "criado_em": l.get::<String, _>("criado_em"), "expira_em": l.get::<String, _>("expira_em"), "uso_unico": l.get::<bool, _>("uso_unico"), "aberturas": l.get::<i32, _>("aberturas"), "estado": l.get::<String, _>("estado") }))
        .collect();
    Ok((sem_cache(), Json(json!({ "envios": envios }))))
}

/// DELETE /cofre/envios/:id — revoga (a cifra some na hora). Quem criou ou o dono do cofre.
pub async fn revogar(State(e): State<Estado>, a: Dono, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    e.limites.conferir(&limite::ENVIO, &a.dono)?;
    let id = validar::uuid(Some(&id), "id")?;
    let env = sqlx::query("SELECT dono, cofre_id::text AS cofre_id FROM cofre_envios WHERE id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?.ok_or_else(|| nao_achou("Link não encontrado."))?;
    let cofre_id: String = env.get("cofre_id");
    pode_ler(&e, &a, &cofre_id).await?;
    let dono_cofre: Option<String> = sqlx::query_scalar("SELECT dono FROM cofre_cofres WHERE id = $1::uuid").bind(&cofre_id).fetch_optional(&e.pg).await?;
    if env.get::<String, _>("dono") != a.dono && dono_cofre.as_deref() != Some(a.dono.as_str()) {
        return Err(nao_achou("Link não encontrado."));
    }
    sqlx::query("UPDATE cofre_envios SET cifra = NULL, revogado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid").bind(&id).execute(&e.pg).await?;
    Ok(Json(json!({ "ok": true })))
}

/// POST /cofre/envios/:id/abrir — PÚBLICO. POST de propósito: abrir gasta o link de uso único, e um GET seria
/// disparado por pré-visualização de WhatsApp/Telegram ou antivírus. Atômico: uso único e validade no próprio UPDATE.
pub async fn abrir(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Path(id): Path<String>) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    e.limites.conferir(&limite::ENVIO_ABRIR, &ip_de(&h, peer).unwrap_or_else(|| "sem-ip".into()))?;
    let nao = || nao_achou("Link inválido, vencido ou já usado.");
    let id = validar::uuid(Some(&id), "id").map_err(|_| nao())?;
    let sql = format!(
        "WITH antes AS (
            SELECT id, cifra FROM cofre_envios
             WHERE id = $1::uuid AND cifra IS NOT NULL AND revogado_em IS NULL AND expira_em > (now() AT TIME ZONE 'utc')
               AND (uso_unico = FALSE OR aberturas = 0)
               FOR UPDATE
        )
        UPDATE cofre_envios e
           SET aberturas = e.aberturas + 1,
               aberto_em = (now() AT TIME ZONE 'utc'),
               cifra = CASE WHEN e.uso_unico THEN NULL ELSE e.cifra END
          FROM antes
         WHERE e.id = antes.id
     RETURNING antes.cifra AS cifra, {} AS expira_em, e.uso_unico AS uso_unico",
        iso("e.expira_em")
    );
    let l = sqlx::query(&sql).bind(&id).fetch_optional(&e.pg).await?.ok_or_else(nao)?;
    let mut h = sem_cache();
    h.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    Ok((h, Json(json!({ "cifra": l.get::<String, _>("cifra"), "expira_em": l.get::<String, _>("expira_em"), "uso_unico": l.get::<bool, _>("uso_unico") }))))
}
