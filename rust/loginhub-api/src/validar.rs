//! Validadores iguais aos do `CofreService.ts` (mesmas regras, sem depender de regex).

use crate::erro::ApiErro;
use serde_json::Value;

pub const MAX_DADOS: usize = 64 * 1024;
pub const MAX_COFRES: i64 = 100;
pub const MAX_ITENS: i64 = 5000;
pub const MAX_ITENS_COMPARTILHADO: i64 = 1000;
pub const MAX_PEDIDOS: i64 = 50;
pub const MAX_APARELHOS: i64 = 20;
pub const MAX_DIGITAIS: i64 = 20;
pub const MAX_MEMBROS: i64 = 20;
pub const MAX_COMPARTILHADOS_POR_MEMBRO: i64 = 50;

fn base64_basico(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

/// `^v1\.[A-Za-z0-9+/=]{20,64}\.[A-Za-z0-9+/=]{16,}$` e até 64 KiB.
pub fn envelope(valor: Option<&Value>, campo: &str) -> Result<String, ApiErro> {
    let invalido = || ApiErro::Validacao(format!("{campo} inválido (esperado texto cifrado v1)."));
    let s = valor.and_then(Value::as_str).ok_or_else(invalido)?;
    if s.len() > MAX_DADOS {
        return Err(invalido());
    }
    let mut p = s.split('.');
    match (p.next(), p.next(), p.next(), p.next()) {
        (Some("v1"), Some(nonce), Some(cifra), None) if (20..=64).contains(&nonce.len()) && cifra.len() >= 16 && base64_basico(nonce) && base64_basico(cifra) => Ok(s.to_string()),
        _ => Err(invalido()),
    }
}

/// UUID versão 1 a 8, variante 89ab, em minúsculas.
pub fn uuid(valor: Option<&str>, campo: &str) -> Result<String, ApiErro> {
    let invalido = || ApiErro::Validacao(format!("{campo} inválido."));
    let s = valor.ok_or_else(invalido)?;
    let b = s.as_bytes();
    if b.len() != 36 {
        return Err(invalido());
    }
    for (i, c) in b.iter().enumerate() {
        let ok = match i {
            8 | 13 | 18 | 23 => *c == b'-',
            14 => matches!(c, b'1'..=b'8'),
            19 => matches!(c.to_ascii_lowercase(), b'8' | b'9' | b'a' | b'b'),
            _ => c.is_ascii_hexdigit(),
        };
        if !ok {
            return Err(invalido());
        }
    }
    Ok(s.to_lowercase())
}

/// `^[A-Za-z0-9+/]{43}=$` (32 bytes em base64).
pub fn chave_publica(valor: Option<&Value>) -> Option<String> {
    let s = valor?.as_str()?;
    (s.len() == 44 && s.ends_with('=') && s[..43].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')).then(|| s.to_string())
}

/// `^[0-9a-f]{64}$`.
pub fn hash_sha256(valor: Option<&Value>) -> Option<String> {
    let s = valor?.as_str()?;
    (s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then(|| s.to_string())
}

/// Texto aparado e cortado em `max` caracteres; vazio vira o padrão.
pub fn nome(valor: Option<&Value>, max: usize, padrao: &str) -> String {
    let t: String = valor.and_then(Value::as_str).unwrap_or("").trim().chars().take(max).collect();
    if t.is_empty() { padrao.to_string() } else { t }
}

fn b64_43(s: &str) -> bool {
    s.len() == 44 && s.ends_with('=') && s[..43].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

fn invalido(msg: impl Into<String>) -> ApiErro {
    ApiErro::Validacao(msg.into())
}

/// `chave_publica` obrigatória (32 bytes em base64), com o nome do campo na mensagem.
pub fn chave_publica_de(v: Option<&Value>, campo: &str) -> Result<String, ApiErro> {
    v.and_then(Value::as_str).filter(|s| b64_43(s)).map(str::to_string).ok_or_else(|| invalido(format!("{campo} inválida (32 bytes em base64).")))
}

/// HMAC em base64 (`prova`).
pub fn prova(v: Option<&Value>) -> Result<String, ApiErro> {
    v.and_then(Value::as_str).filter(|s| b64_43(s)).map(str::to_string).ok_or_else(|| invalido("prova inválida (HMAC em base64)."))
}

/// `prf_sal`: 32 bytes em base64.
pub fn sal_prf(v: Option<&Value>) -> Result<String, ApiErro> {
    v.and_then(Value::as_str).filter(|s| b64_43(s)).map(str::to_string).ok_or_else(|| invalido("prf_sal inválido (32 bytes em base64)."))
}

/// `^[A-Za-z0-9_-]{16,1400}$`.
pub fn credencial(v: Option<&Value>) -> Result<String, ApiErro> {
    v.and_then(Value::as_str).filter(|s| (16..=1400).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')).map(str::to_string).ok_or_else(|| invalido("credencial_id inválido."))
}

/// `x1.<chave efêmera>.<nonce>.<cifra>`: o selo X25519.
pub fn selo(v: Option<&Value>) -> Result<String, ApiErro> {
    let falha = || invalido("selo inválido (esperado texto cifrado x1).");
    let s = v.and_then(Value::as_str).ok_or_else(falha)?;
    if s.len() > MAX_DADOS {
        return Err(falha());
    }
    let mut p = s.split('.');
    match (p.next(), p.next(), p.next(), p.next(), p.next()) {
        (Some("x1"), Some(e), Some(n), Some(c), None) if b64_43(e) && (20..=64).contains(&n.len()) && c.len() >= 16 && base64_basico(n) && base64_basico(c) => Ok(s.to_string()),
        _ => Err(falha()),
    }
}

pub fn papel(v: Option<&Value>) -> Result<String, ApiErro> {
    match v.and_then(Value::as_str) {
        Some(p @ ("leitura" | "escrita")) => Ok(p.to_string()),
        _ => Err(invalido("papel inválido (use 'leitura' ou 'escrita').")),
    }
}

/// `^[A-Za-z0-9:_-]{1,64}$`.
pub fn dono_id(v: Option<&Value>, campo: &str) -> Result<String, ApiErro> {
    v.and_then(Value::as_str).filter(|s| (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))).map(str::to_string).ok_or_else(|| invalido(format!("{campo} inválido.")))
}

/// Parâmetros do Argon2id da conta: `{ alg: 'argon2id', t 2-10, m 19456-1048576, p 1-4, salt base64 16-64 }`.
pub fn kdf(v: Option<&Value>) -> Result<Value, ApiErro> {
    let falha = || invalido("Parâmetros do Argon2id inválidos.");
    let k = v.filter(|x| x.is_object()).ok_or_else(falha)?;
    let num = |c: &str| k.get(c).and_then(Value::as_i64);
    let (t, m, p) = (num("t").ok_or_else(falha)?, num("m").ok_or_else(falha)?, num("p").ok_or_else(falha)?);
    let salt = k.get("salt").and_then(Value::as_str).filter(|s| (16..=64).contains(&s.len()) && base64_basico(s)).ok_or_else(falha)?;
    if k.get("alg").and_then(Value::as_str) != Some("argon2id") || !(2..=10).contains(&t) || !(19456..=1048576).contains(&m) || !(1..=4).contains(&p) {
        return Err(falha());
    }
    Ok(serde_json::json!({ "alg": "argon2id", "t": t, "m": m, "p": p, "salt": salt }))
}

/// Lista de até 10 uuids sem repetição (`anexos` do item), ou `None` quando o cliente não mandou.
pub fn ids_de_anexos(v: Option<&Value>) -> Result<Option<Vec<String>>, ApiErro> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) if a.len() <= 10 => {
            let mut ids: Vec<String> = Vec::new();
            for x in a {
                let id = uuid(x.as_str(), "anexos")?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            Ok(Some(ids))
        }
        _ => Err(invalido("anexos inválido.")),
    }
}

/// `se_versao` opcional: inteiro de 0 a 2^31-1 (ausente ou nulo = escrita sem condição).
pub fn se_versao(v: Option<&Value>) -> Result<Option<i32>, ApiErro> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x.as_i64().filter(|n| (0..=i32::MAX as i64).contains(n)).map(|n| Some(n as i32)).ok_or_else(|| ApiErro::Validacao("se_versao inválido.".into())),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn envelope_aceita_o_formato_v1() {
        let ok = format!("v1.{}.{}", "A".repeat(32), "B".repeat(20));
        assert!(envelope(Some(&json!(ok)), "dados").is_ok());
        assert!(envelope(Some(&json!("v2.x.y")), "dados").is_err());
        assert!(envelope(Some(&json!(format!("v1.{}.{}", "A".repeat(19), "B".repeat(20)))), "dados").is_err());
        assert!(envelope(Some(&json!(format!("v1.{}.{}", "A".repeat(32), "B".repeat(15)))), "dados").is_err());
        assert!(envelope(Some(&json!(format!("v1.{}.{}.x", "A".repeat(32), "B".repeat(20)))), "dados").is_err());
        assert!(envelope(Some(&json!(format!("v1.{}.{}!", "A".repeat(32), "B".repeat(20)))), "dados").is_err());
        assert!(envelope(Some(&json!(format!("v1.{}.{}", "A".repeat(32), "B".repeat(MAX_DADOS)))), "dados").is_err());
        assert!(envelope(None, "dados").is_err());
        assert!(envelope(Some(&json!(7)), "dados").is_err());
    }

    #[test]
    fn uuid_confere_versao_variante_e_minusculas() {
        assert_eq!(uuid(Some("7C1D2E3F-0000-4000-8000-000000000001"), "id").unwrap(), "7c1d2e3f-0000-4000-8000-000000000001");
        assert!(uuid(Some("7c1d2e3f-0000-9000-8000-000000000001"), "id").is_err()); // versão 9
        assert!(uuid(Some("7c1d2e3f-0000-4000-c000-000000000001"), "id").is_err()); // variante c
        assert!(uuid(Some("7c1d2e3f00004000800000000000001"), "id").is_err());
        assert!(uuid(Some("zzzzzzzz-0000-4000-8000-000000000001"), "id").is_err());
        assert!(uuid(None, "id").is_err());
    }

    #[test]
    fn chave_publica_hash_e_nome() {
        assert!(chave_publica(Some(&json!(format!("{}=", "A".repeat(43))))).is_some());
        assert!(chave_publica(Some(&json!("A".repeat(44)))).is_none());
        assert!(hash_sha256(Some(&json!("a".repeat(64)))).is_some());
        assert!(hash_sha256(Some(&json!("A".repeat(64)))).is_none());
        assert_eq!(nome(Some(&json!("  ")), 120, "Aparelho"), "Aparelho");
        assert_eq!(nome(Some(&json!("  máquina ")), 120, "Aparelho"), "máquina");
        assert_eq!(nome(Some(&json!("x".repeat(200))), 120, "Aparelho").chars().count(), 120);
    }

    #[test]
    fn se_versao_aceita_so_inteiro_nao_negativo() {
        assert!(matches!(se_versao(None), Ok(None)));
        assert!(matches!(se_versao(Some(&json!(null))), Ok(None)));
        assert!(matches!(se_versao(Some(&json!(3))), Ok(Some(3))));
        assert!(se_versao(Some(&json!(-1))).is_err());
        assert!(se_versao(Some(&json!("3"))).is_err());
        assert!(se_versao(Some(&json!(1.5))).is_err());
    }
}
