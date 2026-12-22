//! Assinatura e leitura do JWT de sessão (HS256, `JWT_SECRET`), no formato do `jsonwebtoken` da API Node:
//! as claims do chamador mais `iat` e `exp`, sem `nbf`.

use jsonwebtoken::{decode, encode, errors::ErrorKind, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde_json::{json, Map, Value};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn agora_s() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn assinar(segredo: &str, mut claims: Map<String, Value>, ttl_s: i64) -> String {
    let iat = agora_s();
    claims.insert("iat".into(), json!(iat));
    claims.insert("exp".into(), json!(iat + ttl_s));
    encode(&Header::new(Algorithm::HS256), &Value::Object(claims), &EncodingKey::from_secret(segredo.as_bytes())).expect("assinar JWT")
}

/// Lê e confere a assinatura. Com `ignorar_exp`, o token vencido ainda vale (refresh, logout, piso de sessão).
pub fn ler(segredo: &str, token: &str, ignorar_exp: bool) -> Result<Value, ErrorKind> {
    let mut regras = Validation::new(Algorithm::HS256);
    regras.leeway = 0;
    regras.validate_aud = false;
    regras.validate_exp = !ignorar_exp;
    if ignorar_exp {
        regras.required_spec_claims.clear();
    }
    decode::<Value>(token, &DecodingKey::from_secret(segredo.as_bytes()), &regras).map(|d| d.claims).map_err(|e| e.into_kind())
}

/// Atalho para montar as claims: `claims!{ "sub" => x, ... }` seria bonito, mas um `Map` direto basta.
pub fn mapa(pares: Vec<(&str, Value)>) -> Map<String, Value> {
    pares.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn assina_e_le_de_volta_com_iat_e_exp() {
        let t = assinar("segredo", mapa(vec![("sub", json!("7"))]), 60);
        let c = ler("segredo", &t, false).unwrap();
        assert_eq!(c["sub"], "7");
        assert_eq!(c["exp"].as_i64().unwrap() - c["iat"].as_i64().unwrap(), 60);
    }

    #[test]
    fn segredo_errado_e_token_vencido_sao_recusados() {
        let t = assinar("segredo", mapa(vec![("sub", json!("7"))]), -10);
        assert!(ler("outro", &t, true).is_err());
        assert!(matches!(ler("segredo", &t, false), Err(ErrorKind::ExpiredSignature)));
        assert!(ler("segredo", &t, true).is_ok());
    }
}
