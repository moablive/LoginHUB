//! Anexos cifrados do cofre (db/026): o servidor guarda e devolve bytes que o navegador já cifrou. Confere só a forma
//! (tamanho, versão do envelope, sha256), o acesso ao cofre e as cotas. Porte de `CofreAnexoService.ts`.

use crate::{erro::ApiErro, limite, principal::Dono, validar, Estado};
use axum::{
    body::{to_bytes, Body},
    extract::{Path, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::HashMap;

/// Arquivo de 10 MiB + versão (1) + nonce (24) + etiqueta (16).
pub const MAX_ANEXO_BYTES: usize = 10 * 1024 * 1024 + 64;
const MIN_ANEXO_BYTES: usize = 41;
const MAX_ANEXOS_POR_ITEM: i64 = 10;
const COTA_POR_DONO: i64 = 500 * 1024 * 1024;
const VERSAO_BLOB: u8 = 1;
/// Teto do corpo lido (o `express.raw` da Node: 10 MiB + 128).
const LIMITE_CORPO: usize = 10 * 1024 * 1024 + 128;

fn nao_cofre() -> ApiErro {
    ApiErro::NaoEncontrado("Cofre não encontrado.".into())
}

#[derive(PartialEq, Eq)]
enum Papel {
    Dono,
    Leitura,
    Escrita,
}

struct Alvo {
    papel: Papel,
    dono: String,
}

/// Quem pode o quê neste cofre. A máquina do CLI só alcança cofre do próprio dono e, com alcance por cofre, só os liberados.
async fn alvo(e: &Estado, a: &Dono, cofre_id: &str) -> Result<Alvo, ApiErro> {
    if a.permitidos.as_ref().is_some_and(|p| !p.iter().any(|x| x == cofre_id)) {
        return Err(nao_cofre());
    }
    let dono: String = sqlx::query_scalar("SELECT dono FROM cofre_cofres WHERE id = $1::uuid").bind(cofre_id).fetch_optional(&e.pg).await?.ok_or_else(nao_cofre)?;
    if dono == a.dono {
        return Ok(Alvo { papel: Papel::Dono, dono });
    }
    if a.aparelho_id.is_none() {
        let m: Option<String> = sqlx::query_scalar("SELECT papel FROM cofre_membros WHERE cofre_id = $1::uuid AND membro = $2").bind(cofre_id).bind(&a.dono).fetch_optional(&e.pg).await?;
        if let Some(p) = m {
            return Ok(Alvo { papel: if p == "escrita" { Papel::Escrita } else { Papel::Leitura }, dono });
        }
    }
    Err(nao_cofre())
}

fn so_leitura() -> ApiErro {
    ApiErro::SemPermissao("Você só pode ler este cofre.".into())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// PUT /cofre/anexos/:id?cofre_id=&item_id=&sha256= — corpo `application/octet-stream`: o arquivo JÁ cifrado.
/// O acesso é conferido ANTES de ler o corpo (o servidor não engole 10 MiB para dar 404 depois).
pub async fn enviar(State(e): State<Estado>, a: Dono, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>, req: Request) -> Result<Json<Value>, ApiErro> {
    e.limites.conferir(&limite::ANEXO_ENVIO, &a.dono)?;
    let tamanho = req.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<usize>().ok());
    if tamanho.is_some_and(|t| t > MAX_ANEXO_BYTES) {
        return Err(ApiErro::Resposta(StatusCode::PAYLOAD_TOO_LARGE, json!({ "error": "ARQUIVO_GRANDE", "message": "Arquivo acima de 10 MiB." })));
    }
    let cofre_id = validar::uuid(q.get("cofre_id").map(String::as_str), "cofre_id")?;
    if alvo(&e, &a, &cofre_id).await?.papel == Papel::Leitura {
        return Err(so_leitura());
    }
    let e_octet = req.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("application/octet-stream"));
    let corpo = if e_octet { to_bytes(req.into_body(), LIMITE_CORPO).await.map_err(|_| ApiErro::Resposta(StatusCode::PAYLOAD_TOO_LARGE, json!({ "error": "ARQUIVO_GRANDE", "message": "Arquivo acima de 10 MiB." })))? } else { Default::default() };

    let id = validar::uuid(Some(&id), "id")?;
    let item_id = validar::uuid(q.get("item_id").map(String::as_str), "item_id")?;
    if corpo.len() < MIN_ANEXO_BYTES || corpo.len() > MAX_ANEXO_BYTES {
        return Err(ApiErro::Validacao("Arquivo cifrado com tamanho inválido (máximo 10 MiB por arquivo).".into()));
    }
    if corpo[0] != VERSAO_BLOB {
        return Err(ApiErro::Validacao("Formato de anexo desconhecido.".into()));
    }
    let sha = hex(&Sha256::digest(&corpo));
    if let Some(informado) = q.get("sha256") {
        if validar::hash_sha256(Some(&json!(informado.to_lowercase()))).is_none() || informado.to_lowercase() != sha {
            return Err(ApiErro::Validacao("O arquivo chegou diferente do que foi enviado. Tente de novo.".into()));
        }
    }
    let al = alvo(&e, &a, &cofre_id).await?;
    if al.papel == Papel::Leitura {
        return Err(so_leitura());
    }
    // O item, se já existe, tem de estar NESTE cofre.
    let do_cofre: Option<String> = sqlx::query_scalar("SELECT cofre_id::text FROM cofre_itens WHERE id = $1::uuid").bind(&item_id).fetch_optional(&e.pg).await?;
    if do_cofre.is_some_and(|c| c != cofre_id) {
        return Err(ApiErro::Validacao("Este item não está neste cofre.".into()));
    }
    let existente = sqlx::query("SELECT cofre_id::text AS cofre_id, sha256 FROM cofre_anexos WHERE id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?;
    if let Some(x) = existente {
        if x.get::<String, _>("cofre_id") == cofre_id && x.get::<String, _>("sha256") == sha {
            return Ok(Json(json!({ "ok": true })));
        }
        return Err(ApiErro::Duplicado("Este anexo já existe.".into()));
    }
    // Faxina: blob que nenhum item gravado citou em 24 h (upload abandonado) sai daqui, de TODOS os cofres do dono.
    sqlx::query("DELETE FROM cofre_anexos WHERE cofre_id IN (SELECT id FROM cofre_cofres WHERE dono = $1) AND ligado_em IS NULL AND criado_em < (now() AT TIME ZONE 'utc') - interval '24 hours'").bind(&al.dono).execute(&e.pg).await?;
    let do_item: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_anexos WHERE item_id = $1::uuid AND cofre_id = $2::uuid").bind(&item_id).bind(&cofre_id).fetch_one(&e.pg).await?;
    if do_item >= MAX_ANEXOS_POR_ITEM {
        return Err(ApiErro::Validacao(format!("Um item aceita até {MAX_ANEXOS_POR_ITEM} arquivos.")));
    }
    let usado: i64 = sqlx::query_scalar("SELECT coalesce(sum(a.tamanho), 0)::bigint FROM cofre_anexos a JOIN cofre_cofres c ON c.id = a.cofre_id WHERE c.dono = $1").bind(&al.dono).fetch_one(&e.pg).await?;
    if usado + corpo.len() as i64 > COTA_POR_DONO {
        return Err(ApiErro::Validacao("Espaço de arquivos do cofre cheio (500 MiB). Apague anexos antigos.".into()));
    }
    let gravado = sqlx::query("INSERT INTO cofre_anexos (id, cofre_id, item_id, tamanho, sha256, blob) VALUES ($1::uuid, $2::uuid, $3::uuid, $4, $5, $6) ON CONFLICT DO NOTHING")
        .bind(&id)
        .bind(&cofre_id)
        .bind(&item_id)
        .bind(corpo.len() as i32)
        .bind(&sha)
        .bind(corpo.as_ref())
        .execute(&e.pg)
        .await?
        .rows_affected();
    if gravado == 0 {
        // Dois envios do mesmo id ao mesmo tempo: confere se é o mesmo conteúdo e segue.
        let r = sqlx::query("SELECT cofre_id::text AS cofre_id, sha256 FROM cofre_anexos WHERE id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?;
        if !r.is_some_and(|r| r.get::<String, _>("cofre_id") == cofre_id && r.get::<String, _>("sha256") == sha) {
            return Err(ApiErro::Duplicado("Este anexo já existe.".into()));
        }
    }
    Ok(Json(json!({ "ok": true })))
}

fn anexo_nao_achado() -> ApiErro {
    ApiErro::NaoEncontrado("Anexo não encontrado.".into())
}

/// GET /cofre/anexos/:id — os bytes cifrados. Nunca em cache, nunca interpretado pelo navegador.
pub async fn baixar(State(e): State<Estado>, a: Dono, Path(id): Path<String>) -> Result<Response, ApiErro> {
    e.limites.conferir(&limite::ANEXO_BAIXA, &a.dono)?;
    let id = validar::uuid(Some(&id), "id")?;
    let cofre_id: String = sqlx::query_scalar("SELECT cofre_id::text FROM cofre_anexos WHERE id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?.ok_or_else(anexo_nao_achado)?;
    alvo(&e, &a, &cofre_id).await.map_err(|_| anexo_nao_achado())?;
    let b = sqlx::query("SELECT blob, sha256 FROM cofre_anexos WHERE id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?.ok_or_else(anexo_nao_achado)?;
    let mut h = HeaderMap::new();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment; filename=\"anexo.bin\""));
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    if let Ok(v) = HeaderValue::from_str(&b.get::<String, _>("sha256")) {
        h.insert("x-anexo-sha256", v);
    }
    Ok((StatusCode::OK, h, Body::from(b.get::<Vec<u8>, _>("blob"))).into_response())
}

/// DELETE /cofre/anexos/:id — desfaz um envio cujo item não chegou a ser gravado (só o que nenhum item citou).
pub async fn apagar(State(e): State<Estado>, a: Dono, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    e.limites.conferir(&limite::ANEXO_ENVIO, &a.dono)?;
    let id = validar::uuid(Some(&id), "id")?;
    let cofre_id: String = sqlx::query_scalar("SELECT cofre_id::text FROM cofre_anexos WHERE id = $1::uuid").bind(&id).fetch_optional(&e.pg).await?.ok_or_else(anexo_nao_achado)?;
    let al = alvo(&e, &a, &cofre_id).await.map_err(|_| anexo_nao_achado())?;
    if al.papel == Papel::Leitura {
        return Err(so_leitura());
    }
    sqlx::query("DELETE FROM cofre_anexos WHERE id = $1::uuid AND ligado_em IS NULL").bind(&id).execute(&e.pg).await?;
    Ok(Json(json!({ "ok": true })))
}
