//! Envelope, chaves, base64/base32 e dados associados do cofre (porte do `cripto.ts`).

use argon2::{Algorithm, Argon2, Params, Version};
use base64::{
    alphabet,
    engine::{general_purpose::GeneralPurpose, general_purpose::GeneralPurposeConfig, DecodePaddingMode},
    Engine,
};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use hkdf::Hkdf;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

/// Erros com os mesmos nomes que o front usa (`CHAVE_ERRADA`, `ENVELOPE_DESCONHECIDO`…).
#[derive(Debug, PartialEq, Eq)]
pub enum Erro {
    ChaveErrada,
    EnvelopeDesconhecido,
    Base64Invalido,
    Base32Invalido,
    KitInvalido,
    ChaveInvalida,
    Kdf(String),
    Json(String),
    Aleatorio,
}

impl std::fmt::Display for Erro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Erro::ChaveErrada => write!(f, "CHAVE_ERRADA"),
            Erro::EnvelopeDesconhecido => write!(f, "ENVELOPE_DESCONHECIDO"),
            Erro::Base64Invalido => write!(f, "BASE64_INVALIDO"),
            Erro::Base32Invalido => write!(f, "BASE32_INVALIDO"),
            Erro::KitInvalido => write!(f, "KIT_INVALIDO"),
            Erro::ChaveInvalida => write!(f, "CHAVE_INVALIDA"),
            Erro::Kdf(m) => write!(f, "KDF: {m}"),
            Erro::Json(m) => write!(f, "JSON: {m}"),
            Erro::Aleatorio => write!(f, "SEM_ALEATORIEDADE"),
        }
    }
}

impl std::error::Error for Erro {}

// ------------------------------------------------------------ aleatório

/// Bytes do sorteio do sistema operacional.
pub fn aleatorio(n: usize) -> Result<Vec<u8>, Erro> {
    let mut v = vec![0u8; n];
    getrandom::fill(&mut v).map_err(|_| Erro::Aleatorio)?;
    Ok(v)
}

// ------------------------------------------------------------ base64 e base32

/// Igual ao `atob`: aceita com ou sem `=` no fim.
const B64_LENIENTE: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// Igual ao `btoa(...)`: base64 padrão, com `=`.
pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn de_b64(s: &str) -> Result<Vec<u8>, Erro> {
    let limpo: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    B64_LENIENTE.decode(limpo).map_err(|_| Erro::Base64Invalido)
}

const ALFABETO32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Base32 RFC 4648 sem `=`.
pub fn para_base32(bytes: &[u8]) -> String {
    let (mut bits, mut valor, mut out) = (0u32, 0u32, String::new());
    for &b in bytes {
        valor = (valor << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            out.push(ALFABETO32[((valor >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
        valor &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(ALFABETO32[((valor << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// Base32 tolerante: ignora espaço, hífen, `=` e caixa. Erra se tiver caractere inválido.
pub fn de_base32(s: &str) -> Result<Vec<u8>, Erro> {
    let (mut bits, mut valor, mut out) = (0u32, 0u32, Vec::new());
    for c in s.to_uppercase().chars().filter(|c| !c.is_whitespace() && *c != '=' && *c != '-') {
        let i = ALFABETO32.iter().position(|&a| a as char == c).ok_or(Erro::Base32Invalido)? as u32;
        valor = (valor << 5) | i;
        bits += 5;
        if bits >= 8 {
            out.push(((valor >> (bits - 8)) & 255) as u8);
            bits -= 8;
            valor &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

// ------------------------------------------------------------ envelope v1

fn cifra(chave: &[u8]) -> Result<XChaCha20Poly1305, Erro> {
    XChaCha20Poly1305::new_from_slice(chave).map_err(|_| Erro::ChaveInvalida)
}

/// Mesmo que `cifrar`, com o nonce de 24 bytes dado (só para os testes com vetores).
pub fn cifrar_com_nonce(chave: &[u8], nonce: &[u8; 24], dados: &[u8], associado: &str) -> Result<String, Erro> {
    let c = cifra(chave)?
        .encrypt(XNonce::from_slice(nonce), Payload { msg: dados, aad: associado.as_bytes() })
        .map_err(|_| Erro::ChaveErrada)?;
    Ok(format!("v1.{}.{}", b64(nonce), b64(&c)))
}

pub fn cifrar(chave: &[u8], dados: &[u8], associado: &str) -> Result<String, Erro> {
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).map_err(|_| Erro::Aleatorio)?;
    cifrar_com_nonce(chave, &nonce, dados, associado)
}

/// `Erro::ChaveErrada` se a chave não abre (ou se o texto foi mexido / trocado de lugar).
pub fn decifrar(chave: &[u8], envelope: &str, associado: &str) -> Result<Vec<u8>, Erro> {
    let mut partes = envelope.split('.');
    let (versao, nonce, c) = (partes.next(), partes.next(), partes.next());
    let (Some("v1"), Some(nonce), Some(c)) = (versao, nonce, c) else { return Err(Erro::EnvelopeDesconhecido) };
    if nonce.is_empty() || c.is_empty() {
        return Err(Erro::EnvelopeDesconhecido);
    }
    let nonce = de_b64(nonce).map_err(|_| Erro::ChaveErrada)?;
    let c = de_b64(c).map_err(|_| Erro::ChaveErrada)?;
    if nonce.len() != 24 {
        return Err(Erro::ChaveErrada);
    }
    cifra(chave)?
        .decrypt(XNonce::from_slice(&nonce), Payload { msg: &c, aad: associado.as_bytes() })
        .map_err(|_| Erro::ChaveErrada)
}

pub fn cifrar_json<T: Serialize>(chave: &[u8], valor: &T, associado: &str) -> Result<String, Erro> {
    let texto = serde_json::to_vec(valor).map_err(|e| Erro::Json(e.to_string()))?;
    cifrar(chave, &texto, associado)
}

pub fn decifrar_json<T: DeserializeOwned>(chave: &[u8], envelope: &str, associado: &str) -> Result<T, Erro> {
    serde_json::from_slice(&decifrar(chave, envelope, associado)?).map_err(|e| Erro::Json(e.to_string()))
}

// ------------------------------------------------------------ palavra-passe, kit e passkey

/// Parâmetros do Argon2id guardados junto da conta (mesmo formato do `CofreKdf` do schema).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Kdf {
    pub alg: String,
    pub t: u32,
    pub m: u32,
    pub p: u32,
    pub salt: String,
}

/// Argon2id: 64 MiB, 3 passadas (o mínimo recomendado pela OWASP é 19 MiB/2).
pub fn novos_parametros_kdf() -> Result<Kdf, Erro> {
    Ok(Kdf { alg: "argon2id".into(), t: 3, m: 65536, p: 1, salt: b64(&aleatorio(16)?) })
}

/// Chave mestra de 32 bytes a partir da palavra-passe (normalizada NFKC, como o front).
pub fn chave_mestra_de(palavra_passe: &str, kdf: &Kdf) -> Result<Vec<u8>, Erro> {
    if kdf.alg != "argon2id" {
        return Err(Erro::Kdf(format!("algoritmo {} não suportado", kdf.alg)));
    }
    let normalizada: String = palavra_passe.nfkc().collect();
    let params = Params::new(kdf.m, kdf.t, kdf.p, Some(32)).map_err(|e| Erro::Kdf(e.to_string()))?;
    let mut saida = vec![0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(normalizada.as_bytes(), &de_b64(&kdf.salt)?, &mut saida)
        .map_err(|e| Erro::Kdf(e.to_string()))?;
    Ok(saida)
}

/// Kit de recuperação: 256 bits sorteados, mostrados em base32 em grupos de 4.
pub fn novo_kit() -> Result<(Vec<u8>, String), Erro> {
    let bytes = aleatorio(32)?;
    let texto = para_base32(&bytes).as_bytes().chunks(4).map(|g| String::from_utf8_lossy(g).into_owned()).collect::<Vec<_>>().join("-");
    Ok((bytes, texto))
}

pub fn kit_de_texto(t: &str) -> Result<Vec<u8>, Erro> {
    let b = de_base32(t)?;
    if b.len() == 32 { Ok(b) } else { Err(Erro::KitInvalido) }
}

/// A chave que embrulha a chave da conta pelo kit (o kit cru nunca é usado direto como chave).
pub fn chave_do_kit(kit: &[u8]) -> Vec<u8> {
    let mut h = Sha256::new();
    h.update(b"loginhub-cofre-kit-v1");
    h.update(kit);
    h.finalize().to_vec()
}

/// A chave que embrulha a chave da conta pela digital: o segredo da extensão PRF passa pelo HKDF-SHA256.
pub fn chave_do_prf(prf: &[u8]) -> Vec<u8> {
    let mut saida = [0u8; 32];
    Hkdf::<Sha256>::new(None, prf).expand(b"loginhub-cofre-prf-v1", &mut saida).expect("32 bytes cabem no HKDF-SHA256");
    saida.to_vec()
}

pub fn nova_chave() -> Result<Vec<u8>, Erro> {
    aleatorio(32)
}

pub fn novo_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

// ------------------------------------------------------------ dados associados

pub fn ad_conta_senha(dono: &str) -> String { format!("cofre-conta:{dono}:senha") }
pub fn ad_conta_kit(dono: &str) -> String { format!("cofre-conta:{dono}:kit") }
pub fn ad_cofre(dono: &str, id: &str) -> String { format!("cofre:{dono}:{id}") }
pub fn ad_item(cofre_id: &str, id: &str) -> String { format!("cofre-item:{cofre_id}:{id}") }
/// Chave da conta embrulhada pela chave de uma máquina aprovada do CLI.
pub fn ad_aparelho(dono: &str, aparelho_id: &str) -> String { format!("cofre-aparelho:{dono}:{aparelho_id}") }
/// Chave da conta embrulhada pela digital de um aparelho (passkey com PRF).
pub fn ad_conta_prf(dono: &str, credencial_id: &str) -> String { format!("cofre-conta:{dono}:prf:{credencial_id}") }

// ------------------------------------------------------------ gerador de senha

const CONJUNTO: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%&*-_=+?";

/// Senha aleatória sem viés (rejeição de bytes acima do múltiplo do alfabeto).
pub fn gerar_senha(tamanho: usize) -> Result<String, Erro> {
    let limite = 256 - (256 % CONJUNTO.len());
    let mut out = String::with_capacity(tamanho);
    while out.len() < tamanho {
        for b in aleatorio(tamanho * 2)? {
            if (b as usize) < limite && out.len() < tamanho {
                out.push(CONJUNTO[b as usize % CONJUNTO.len()] as char);
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------ base64url (digital, entrada pelo cofre)

/// Igual ao `b64url` do `digital.ts`: base64 sem `=`, com `-` e `_`.
pub fn b64url(bytes: &[u8]) -> String {
    b64(bytes).replace('+', "-").replace('/', "_").trim_end_matches('=').to_string()
}

pub fn de_b64url(s: &str) -> Result<Vec<u8>, Erro> {
    de_b64(&s.replace('-', "+").replace('_', "/"))
}
