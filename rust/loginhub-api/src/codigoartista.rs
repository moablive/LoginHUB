//! Código de acesso do artista (db/034; porte do lado do LOGIN do `CodigoArtistaService`): 12 caracteres Crockford (60 bits, `AW-XXXX-XXXX-XXXX`),
//! a conta é achada pelo HMAC (nunca por comparação de texto) e o primeiro uso vale por 7 dias; depois de usado não expira (o aparelho liberado manda).
//! Gerar, mostrar ao admin, reenviar e revogar são do admin (fase 6).

use crate::{auth::hex, email, erro::Dom, Estado};
use aes_gcm::{aead::{Aead, KeyInit}, Aes256Gcm, Nonce};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use sqlx::Row;

const ALFABETO: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const TAMANHO: usize = 12;

fn hmac_bytes(chave: &[u8], texto: &str) -> Vec<u8> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(chave).expect("hmac");
    mac.update(texto.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// Texto digitado → os 12 caracteres canônicos (ou `None`). Aceita minúsculas, espaços, hífens e o prefixo AW.
pub fn normalizar_codigo(texto: &str) -> Option<String> {
    if texto.chars().count() > 40 {
        return None;
    }
    let mut t: String = texto.to_uppercase().chars().filter(|c| c.is_ascii_digit() || c.is_ascii_uppercase()).map(|c| match c { 'O' => '0', 'I' | 'L' => '1', c => c }).collect();
    if t.len() == TAMANHO + 2 && t.starts_with("AW") {
        t = t[2..].to_string();
    }
    (t.len() == TAMANHO && t.chars().all(|c| ALFABETO.contains(c))).then_some(t)
}

fn hash_do_codigo(e: &Estado, corpo: &str) -> Result<String, Dom> {
    let chave = hmac_bytes(e.jwt_secret.as_deref().ok_or(Dom::novo("ERRO_INTERNO"))?.as_bytes(), "codigo-artista-hmac-v1");
    Ok(hex(&hmac_bytes(&chave, &format!("codigo:{corpo}"))))
}

pub struct Achado {
    pub id: String,
    pub usuario_id: i32,
    pub primeiro_uso: bool,
}

/// Acha a conta do código digitado. `None` = inexistente, revogado, ou nunca usado e vencido (o chamador responde sempre `CODIGO_INVALIDO`).
pub async fn achar(e: &Estado, texto: Option<&str>) -> Result<Option<Achado>, Dom> {
    let Some(corpo) = texto.and_then(normalizar_codigo) else { return Ok(None) };
    let l = sqlx::query(
        "SELECT id::text AS id, usuario_id, primeiro_uso_em IS NULL AS primeiro, (expira_em < (now() AT TIME ZONE 'utc')) AS vencido
         FROM codigos_acesso WHERE codigo_hash = $1 AND revogado_em IS NULL LIMIT 1",
    )
    .bind(hash_do_codigo(e, &corpo)?)
    .fetch_optional(&e.pg)
    .await?;
    Ok(l.and_then(|l| {
        let (primeiro, vencido): (bool, bool) = (l.get("primeiro"), l.get("vencido"));
        (!(primeiro && vencido)).then(|| Achado { id: l.get("id"), usuario_id: l.get("usuario_id"), primeiro_uso: primeiro })
    }))
}

pub async fn marcar_uso(e: &Estado, id: &str) -> Result<(), Dom> {
    sqlx::query("UPDATE codigos_acesso SET primeiro_uso_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND primeiro_uso_em IS NULL").bind(id).execute(&e.pg).await?;
    Ok(())
}

// ------------------------------------------------------------------ o lado do admin: gerar, mostrar, reenviar, revogar

/// Dias do primeiro uso (`CODIGO_ARTISTA_DIAS`, 7 por padrão).
pub fn dias() -> i64 {
    std::env::var("CODIGO_ARTISTA_DIAS").ok().and_then(|v| v.trim().parse::<f64>().ok()).filter(|d| *d > 0.0).map(|d| d as i64).unwrap_or(7)
}

fn chave_aes(e: &Estado) -> Result<Vec<u8>, Dom> {
    Ok(hmac_bytes(e.jwt_secret.as_deref().ok_or(Dom::novo("ERRO_INTERNO"))?.as_bytes(), "codigo-artista-aes-v1"))
}

/// `iv.tag.dados`, cada parte em base64url (a tag vem separada, como o `crypto` da Node a entrega).
fn cifrar(e: &Estado, texto: &str) -> Result<String, Dom> {
    let mut iv = [0u8; 12];
    getrandom::fill(&mut iv).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let cifra = Aes256Gcm::new_from_slice(&chave_aes(e)?).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let saida = cifra.encrypt(Nonce::from_slice(&iv), texto.as_bytes()).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let (ct, tag) = saida.split_at(saida.len() - 16);
    Ok([&iv[..], tag, ct].iter().map(|b| URL_SAFE_NO_PAD.encode(b)).collect::<Vec<_>>().join("."))
}

fn decifrar(e: &Estado, guardado: &str) -> Result<String, Dom> {
    let ruim = || Dom::novo("ERRO_INTERNO");
    let p: Vec<Vec<u8>> = guardado.split('.').map(|x| URL_SAFE_NO_PAD.decode(x).unwrap_or_default()).collect();
    if p.len() != 3 || p[0].len() != 12 || p[1].len() != 16 {
        return Err(ruim());
    }
    let mut ct = p[2].clone();
    ct.extend_from_slice(&p[1]);
    let cifra = Aes256Gcm::new_from_slice(&chave_aes(e)?).map_err(|_| ruim())?;
    String::from_utf8(cifra.decrypt(Nonce::from_slice(&p[0]), ct.as_ref()).map_err(|_| ruim())?).map_err(|_| ruim())
}

fn formatar(corpo: &str) -> String {
    format!("AW-{}-{}-{}", &corpo[0..4], &corpo[4..8], &corpo[8..12])
}

fn sortear() -> Result<String, Dom> {
    let mut out = String::new();
    let alfabeto = ALFABETO.as_bytes();
    while out.len() < TAMANHO {
        let mut b = [0u8; TAMANHO * 2];
        getrandom::fill(&mut b).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
        for x in b {
            // 224 = 7 × 32: sem viés.
            if x < 224 && out.len() < TAMANHO {
                out.push(alfabeto[(x % 32) as usize] as char);
            }
        }
    }
    Ok(out)
}

const ISO: &str = "to_char({c}, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')";

fn iso(c: &str) -> String {
    ISO.replace("{c}", c)
}

fn codigo_da_linha(e: &Estado, l: &sqlx::postgres::PgRow, com_usuario: bool) -> Result<Value, Dom> {
    let mut v = json!({
        "id": l.get::<String, _>("id"),
        "codigo": formatar(&decifrar(e, &l.get::<String, _>("codigo_cifrado"))?),
        "final": l.get::<String, _>("final"),
        "criadoEm": l.get::<String, _>("criado_em"),
        "expiraEm": l.get::<String, _>("expira_em"),
        "enviadoEm": l.get::<Option<String>, _>("enviado_em"),
        "primeiroUsoEm": l.get::<Option<String>, _>("primeiro_uso_em"),
    });
    if com_usuario {
        v["usuarioId"] = json!(l.get::<i32, _>("usuario_id"));
    }
    Ok(v)
}

fn colunas() -> String {
    format!("id::text AS id, usuario_id, codigo_cifrado, final, {} AS criado_em, {} AS expira_em, {} AS enviado_em, {} AS primeiro_uso_em", iso("criado_em"), iso("expira_em"), iso("enviado_em"), iso("primeiro_uso_em"))
}

/// Gera um código novo para o usuário e revoga o ativo (se houver). Devolve o código em texto UMA vez.
pub async fn gerar(e: &Estado, usuario: i32, app: i32, por: Option<&str>) -> Result<Value, Dom> {
    let corpo = sortear()?;
    let hash = hash_do_codigo(e, &corpo)?;
    let cifrado = cifrar(e, &corpo)?;
    let mut tx = e.pg.begin().await?;
    sqlx::query("UPDATE codigos_acesso SET revogado_em = (now() AT TIME ZONE 'utc'), revogado_por = $2 WHERE usuario_id = $1 AND revogado_em IS NULL").bind(usuario).bind(por.unwrap_or("troca de código")).execute(&mut *tx).await?;
    let l = sqlx::query(&format!(
        "INSERT INTO codigos_acesso (id, usuario_id, app_id, codigo_hash, codigo_cifrado, final, expira_em)
         VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, (now() AT TIME ZONE 'utc') + make_interval(days => $6::int)) RETURNING {}",
        colunas()
    ))
    .bind(usuario)
    .bind(app)
    .bind(hash)
    .bind(cifrado)
    .bind(&corpo[corpo.len() - 4..])
    .bind(dias() as i32)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut v = codigo_da_linha(e, &l, false)?;
    // O que a Node devolve ao gerar: sem envio nem primeiro uso.
    v["enviadoEm"] = Value::Null;
    v["primeiroUsoEm"] = Value::Null;
    Ok(v)
}

/// App do usuário e se ele usa código.
pub async fn app_do_usuario(e: &Estado, usuario: i32) -> Result<Option<(i32, bool)>, Dom> {
    let l = sqlx::query("SELECT u.app_id, a.login_por_codigo FROM usuarios u JOIN aplicativos a ON a.id = u.app_id WHERE u.id = $1").bind(usuario).fetch_optional(&e.pg).await?;
    Ok(l.and_then(|l| l.get::<Option<i32>, _>("app_id").filter(|a| *a != 0).map(|a| (a, l.get::<bool, _>("login_por_codigo")))))
}

pub async fn app_usa_codigo(e: &Estado, app: i32) -> Result<bool, Dom> {
    Ok(sqlx::query_scalar::<_, bool>("SELECT login_por_codigo FROM aplicativos WHERE id = $1").bind(app).fetch_optional(&e.pg).await?.unwrap_or(false))
}

/// O código ativo do usuário (para a ficha do admin).
pub async fn do_usuario(e: &Estado, usuario: i32) -> Result<Option<Value>, Dom> {
    let l = sqlx::query(&format!("SELECT {} FROM codigos_acesso WHERE usuario_id = $1 AND revogado_em IS NULL LIMIT 1", colunas())).bind(usuario).fetch_optional(&e.pg).await?;
    l.map(|l| codigo_da_linha(e, &l, false)).transpose()
}

/// Todos os códigos ativos de um app, por usuário.
pub async fn do_app(e: &Estado, app: i32) -> Result<Value, Dom> {
    let l = sqlx::query(&format!("SELECT {} FROM codigos_acesso WHERE app_id = $1 AND revogado_em IS NULL", colunas())).bind(app).fetch_all(&e.pg).await?;
    Ok(Value::Array(l.iter().map(|r| codigo_da_linha(e, r, true)).collect::<Result<Vec<_>, _>>()?))
}

pub async fn revogar(e: &Estado, usuario: i32, por: Option<&str>) -> Result<bool, Dom> {
    let r = sqlx::query("UPDATE codigos_acesso SET revogado_em = (now() AT TIME ZONE 'utc'), revogado_por = $2 WHERE usuario_id = $1 AND revogado_em IS NULL RETURNING id").bind(usuario).bind(por.unwrap_or("admin")).fetch_optional(&e.pg).await?;
    Ok(r.is_some())
}

/// Envia o código por e-mail. `html` próprio do app pode trazer `__CODIGO__`; sem ele vale o modelo do hub.
pub async fn enviar(e: &Estado, usuario: i32, codigo: &str, html: Option<&str>) -> Result<bool, Dom> {
    let l = sqlx::query("SELECT u.nome, u.email, u.app_id, a.nome AS app_nome, a.logo AS app_logo FROM usuarios u JOIN aplicativos a ON a.id = u.app_id WHERE u.id = $1").bind(usuario).fetch_optional(&e.pg).await?;
    let Some(l) = l else { return Ok(false) };
    let app_nome: String = l.get("app_nome");
    let corpo = match html.filter(|h| !h.is_empty()) {
        Some(h) => h.replace("__CODIGO__", codigo),
        None => email::codigo_artista(&app_nome, l.get::<Option<String>, _>("app_logo").as_deref(), Some(&l.get::<String, _>("nome")), codigo, dias()),
    };
    let ok = email::enviar(&l.get::<String, _>("email"), &format!("Seu código de acesso ao {app_nome}"), &corpo, email::Remetente { app_id: l.get("app_id"), app_nome: Some(app_nome.clone()) }).await;
    if ok {
        sqlx::query("UPDATE codigos_acesso SET enviado_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND revogado_em IS NULL").bind(usuario).execute(&e.pg).await?;
    }
    Ok(ok)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn normaliza_o_codigo_digitado() {
        assert_eq!(normalizar_codigo("aw-0123-4567-89ab").as_deref(), Some("0123456789AB"));
        assert_eq!(normalizar_codigo("OIL0-1234-5678").as_deref(), Some("011012345678"));
        assert_eq!(normalizar_codigo("0123456789AB").as_deref(), Some("0123456789AB"));
        assert_eq!(normalizar_codigo("curto"), None);
        assert_eq!(normalizar_codigo("0123456789AU"), None);
    }
}
