//! Código de acesso do artista (db/034; porte do lado do LOGIN do `CodigoArtistaService`): 12 caracteres Crockford (60 bits, `AW-XXXX-XXXX-XXXX`),
//! a conta é achada pelo HMAC (nunca por comparação de texto) e o primeiro uso vale por 7 dias; depois de usado não expira (o aparelho liberado manda).
//! Gerar, mostrar ao admin, reenviar e revogar são do admin (fase 6).

use crate::{auth::hex, erro::Dom, Estado};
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
