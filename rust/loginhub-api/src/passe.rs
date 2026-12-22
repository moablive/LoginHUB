//! Passe do desafio da biometria (porte de `emitirPasse`/`lerPasse`/`queimarPasse` do `PasskeyService`).
//!
//! O desafio viaja num JWT de 5 minutos (sem tabela) com a ação, o desafio em si (`ch`) e um `jti`; a conferência queima o `jti`, então uma
//! resposta capturada não serve de novo. Os `jti` usados ficam em memória até vencerem: um container só, como o rate limit.

use crate::{erro::Dom, jwt, Estado};
use serde_json::{json, Map, Value};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

pub const TTL_S: i64 = 300;

fn usados() -> &'static Mutex<HashMap<String, i64>> {
    static USADOS: OnceLock<Mutex<HashMap<String, i64>>> = OnceLock::new();
    USADOS.get_or_init(Default::default)
}

fn segredo(e: &Estado) -> Result<&str, Dom> {
    e.jwt_secret.as_deref().ok_or_else(|| {
        eprintln!("JWT_SECRET missing in .env");
        Dom::novo("ERRO_INTERNO")
    })
}

/// Queima o `jti`: segunda vez com o mesmo passe lança `CHALLENGE_INVALIDO`.
pub fn queimar(passe: &Value) -> Result<(), Dom> {
    let agora_ms = jwt::agora_s() * 1000;
    let jti = passe.get("jti").and_then(|j| j.as_str()).unwrap_or_default().to_string();
    let exp_ms = passe.get("exp").and_then(|x| x.as_i64()).unwrap_or(jwt::agora_s() + TTL_S) * 1000;
    let mut m = usados().lock().unwrap_or_else(|e| e.into_inner());
    if m.len() > 2000 {
        m.retain(|_, v| *v > agora_ms);
    }
    if m.contains_key(&jti) {
        return Err(Dom::novo("CHALLENGE_INVALIDO"));
    }
    m.insert(jti, exp_ms);
    Ok(())
}

/// Assina o passe: as claims do chamador mais um `jti` sorteado.
pub fn emitir(e: &Estado, mut dados: Map<String, Value>) -> Result<String, Dom> {
    let mut b = [0u8; 12];
    getrandom::fill(&mut b).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    dados.insert("jti".into(), json!(b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    Ok(jwt::assinar(segredo(e)?, dados, TTL_S))
}

/// Lê o passe e confere a ação (uma das `acoes`), o desafio e o `jti`. Qualquer falha é `CHALLENGE_INVALIDO`.
pub fn ler(e: &Estado, token: Option<&Value>, acoes: &[&str]) -> Result<Value, Dom> {
    let invalido = || Dom::novo("CHALLENGE_INVALIDO");
    let texto = match token {
        Some(Value::String(s)) => s.as_str(),
        _ => "",
    };
    let passe = jwt::ler(segredo(e)?, texto, false).map_err(|_| invalido())?;
    let acao = passe.get("action").and_then(|a| a.as_str()).unwrap_or_default();
    let tem = |c: &str| passe.get(c).and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false);
    if !acoes.contains(&acao) || !tem("ch") || !tem("jti") {
        return Err(invalido());
    }
    Ok(passe)
}

/// Texto de uma claim do passe (`sub`, `app_id`, `qid`...).
pub fn campo<'a>(passe: &'a Value, nome: &str) -> Option<&'a str> {
    passe.get(nome).and_then(|v| v.as_str())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn passe_so_serve_uma_vez() {
        let p = json!({ "jti": "teste-uma-vez", "exp": jwt::agora_s() + 60 });
        assert!(queimar(&p).is_ok());
        assert_eq!(queimar(&p).unwrap_err().codigo, "CHALLENGE_INVALIDO");
    }
}
