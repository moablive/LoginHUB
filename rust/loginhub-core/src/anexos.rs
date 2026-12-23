//! Arquivos anexados a um item (porte de `anexosCripto.ts`): cada arquivo é cifrado no navegador com uma chave própria
//! (XChaCha20-Poly1305, formato `[versão=1][nonce 24][cifra]`, dado associado `anexo:v1:<item>:<anexo>`) e o servidor só guarda os bytes.

use crate::cripto::{aleatorio, b64, de_b64, Erro};
use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};

pub const VERSAO_BLOB: u8 = 1;
pub const MIMES: [&str; 4] = ["image/jpeg", "image/png", "image/webp", "application/pdf"];

pub fn ad_anexo(item_id: &str, anexo_id: &str) -> String {
    format!("anexo:v{VERSAO_BLOB}:{item_id}:{anexo_id}")
}

pub fn sha256_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// Confere a referência que o item guarda antes de baixar (id UUID, mime permitido, hash e chave no formato).
pub fn conferir_ref(id: &str, mime: &str, sha256: &str, chave: &str) -> bool {
    let uuid = id.len() == 36 && id.char_indices().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() });
    uuid && MIMES.contains(&mime) && sha256.len() == 64 && sha256.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) && chave.len() == 44 && chave.ends_with('=') && chave[..43].chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/')
}

/// O conteúdo é do tipo que o item diz? (assinatura dos primeiros bytes)
pub fn tipo_confere(b: &[u8], mime: &str) -> bool {
    let g = |i: usize| b.get(i).copied();
    match mime {
        "application/pdf" => b.starts_with(b"%PDF"),
        "image/jpeg" => b.starts_with(&[0xff, 0xd8, 0xff]),
        "image/png" => b.starts_with(&[0x89, 0x50, 0x4e, 0x47]),
        "image/webp" => b.starts_with(b"RIFF") && g(8) == Some(b'W') && g(9) == Some(b'E') && g(10) == Some(b'B') && g(11) == Some(b'P'),
        _ => false,
    }
}

/// (bytes cifrados, chave em base64).
pub fn cifrar_bytes(bytes: &[u8], item_id: &str, anexo_id: &str) -> Result<(Vec<u8>, String), Erro> {
    let chave = aleatorio(32)?;
    let nonce = aleatorio(24)?;
    let c = XChaCha20Poly1305::new_from_slice(&chave).map_err(|_| Erro::ChaveInvalida)?
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: bytes, aad: ad_anexo(item_id, anexo_id).as_bytes() }).map_err(|_| Erro::ChaveErrada)?;
    let mut out = vec![VERSAO_BLOB];
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&c);
    Ok((out, b64(&chave)))
}

pub fn decifrar_bytes(cifrado: &[u8], chave_b64: &str, item_id: &str, anexo_id: &str) -> Result<Vec<u8>, Erro> {
    if cifrado.first() != Some(&VERSAO_BLOB) || cifrado.len() < 41 {
        return Err(Erro::EnvelopeDesconhecido);
    }
    XChaCha20Poly1305::new_from_slice(&de_b64(chave_b64)?).map_err(|_| Erro::ChaveInvalida)?
        .decrypt(XNonce::from_slice(&cifrado[1..25]), Payload { msg: &cifrado[25..], aad: ad_anexo(item_id, anexo_id).as_bytes() }).map_err(|_| Erro::ChaveErrada)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn anexo_ida_e_volta_e_amarrado_ao_item() {
        let claro = b"%PDF-1.4 conteudo";
        let (c, chave) = cifrar_bytes(claro, "item1", "11111111-1111-4111-8111-111111111111").unwrap();
        assert_eq!(c[0], 1);
        assert_eq!(decifrar_bytes(&c, &chave, "item1", "11111111-1111-4111-8111-111111111111").unwrap(), claro);
        assert!(decifrar_bytes(&c, &chave, "item2", "11111111-1111-4111-8111-111111111111").is_err());
        assert!(tipo_confere(claro, "application/pdf") && !tipo_confere(claro, "image/png"));
        assert!(conferir_ref("11111111-1111-4111-8111-111111111111", "application/pdf", &sha256_hex(&c), &chave));
        assert!(!conferir_ref("x", "application/pdf", &sha256_hex(&c), &chave));
    }
}
