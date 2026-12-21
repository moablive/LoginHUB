//! 2FA por código (TOTP, RFC 6238), porte de `lerTotp`/`codigoTotp`/`segundosRestantes` do `cripto.ts`.

use crate::cripto::{de_base32, Erro};
use hmac::{Hmac, Mac};
use sha1::Sha1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totp {
    pub segredo: Vec<u8>,
    pub digitos: u32,
    pub periodo: u64,
}

/// Aceita a chave base32 ("JBSW Y3DP…") ou a URI inteira do QR ("otpauth://totp/…?secret=…").
pub fn ler_totp(entrada: &str) -> Option<Totp> {
    let s = entrada.trim();
    if s.is_empty() {
        return None;
    }
    if s.to_lowercase().starts_with("otpauth://") {
        let u = url::Url::parse(s).ok()?;
        let param = |nome: &str| u.query_pairs().find(|(k, _)| k == nome).map(|(_, v)| v.into_owned());
        let segredo = param("secret").filter(|v| !v.is_empty())?;
        let numero = |nome: &str, padrao: i64| match param(nome).filter(|v| !v.is_empty()) {
            None => padrao,
            Some(v) => v.trim().parse::<i64>().unwrap_or(-1),
        };
        let digitos = if numero("digits", 6) == 8 { 8 } else { 6 };
        let periodo = numero("period", 30);
        let periodo = if periodo > 0 && periodo <= 300 { periodo as u64 } else { 30 };
        return Some(Totp { segredo: de_base32(&segredo).ok()?, digitos, periodo });
    }
    let segredo = de_base32(s).ok()?;
    (segredo.len() >= 10).then_some(Totp { segredo, digitos: 6, periodo: 30 })
}

pub fn codigo_totp(t: &Totp, agora_ms: u64) -> Result<String, Erro> {
    let contador = agora_ms / 1000 / t.periodo;
    let mut mac = Hmac::<Sha1>::new_from_slice(&t.segredo).map_err(|_| Erro::ChaveInvalida)?;
    mac.update(&contador.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let o = (h[h.len() - 1] & 15) as usize;
    let bin = (u32::from(h[o] & 0x7f) << 24) | (u32::from(h[o + 1]) << 16) | (u32::from(h[o + 2]) << 8) | u32::from(h[o + 3]);
    Ok(format!("{:0>width$}", u64::from(bin) % 10u64.pow(t.digitos), width = t.digitos as usize))
}

pub fn segundos_restantes(t: &Totp, agora_ms: u64) -> u64 {
    t.periodo - (agora_ms / 1000) % t.periodo
}
