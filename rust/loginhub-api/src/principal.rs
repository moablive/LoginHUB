//! Quem é o dono do cofre neste pedido: as três credenciais do `cofreAuth` da API Node.
//!
//!   1. `x-cofre-aparelho: <id>.<token>` — máquina aprovada (CLI/app), em `auth.rs`;
//!   2. sessão master — `x-api-key` igual à `MASTER_API_KEY`, ou JWT master (`sub` 0, com a impressão da chave `mk`);
//!   3. sessão de usuário de app (JWT) cujo app tem `cofre_liberado` → dono `p:<sha256 do e-mail>` (a pessoa).

use crate::{auth::{hex, Aparelho}, erro::ApiErro, Estado};
use axum::{extract::FromRequestParts, http::{request::Parts, StatusCode}};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{decode, errors::ErrorKind, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;

pub const MASTER_LOGIN_EMAIL: &str = "master@infra.local";
pub const MASTER_SUB: &str = "0";

#[derive(Debug, Clone)]
pub struct Dono {
    pub dono: String,
    /// Preenchido quando a credencial é uma máquina aprovada.
    pub aparelho_id: Option<String>,
    /// Máquina com alcance por cofre: os ids liberados. `None` = a conta inteira.
    pub permitidos: Option<Vec<String>>,
    /// Sessão de usuário de app (não master, não máquina): a conta dele.
    pub usuario_id: Option<i64>,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    email: Option<String>,
    app_id: Option<Value>,
    action: Option<String>,
    mk: Option<String>,
    apa: Option<String>,
    iat: Option<i64>,
}

/// Impressão da chave master, a mesma de `masterKeyFingerprint` (sha256 em hex, 16 primeiros caracteres).
pub fn impressao_da_chave(chave: &str) -> String {
    hex(&Sha256::digest(chave.as_bytes())).chars().take(16).collect()
}

/// Dono do cofre de uma pessoa: o mesmo para todas as contas dela (mesmo e-mail) nos apps.
pub fn dono_da_pessoa(email: &str) -> String {
    format!("p:{}", URL_SAFE_NO_PAD.encode(Sha256::digest(email.trim().to_lowercase().as_bytes())))
}

fn igual(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn resposta(status: StatusCode, corpo: Value) -> ApiErro {
    ApiErro::Resposta(status, corpo)
}

fn master() -> Dono {
    Dono { dono: "master".into(), aparelho_id: None, permitidos: None, usuario_id: None }
}

impl FromRequestParts<Estado> for Dono {
    type Rejection = ApiErro;

    async fn from_request_parts(parts: &mut Parts, e: &Estado) -> Result<Self, ApiErro> {
        if parts.headers.contains_key("x-cofre-aparelho") {
            let a = Aparelho::from_request_parts(parts, e).await?;
            return Ok(Dono { dono: a.dono, aparelho_id: Some(a.id), permitidos: a.permitidos, usuario_id: None });
        }
        let cab = |n: &str| parts.headers.get(n).and_then(|v| v.to_str().ok()).map(str::to_string);

        if let (Some(chave), Some(enviada)) = (&e.master_key, cab("x-api-key")) {
            if igual(chave.as_bytes(), enviada.as_bytes()) {
                return Ok(master());
            }
        }
        let token = cab("authorization").and_then(|a| a.strip_prefix("Bearer ").map(|t| t.trim().to_string())).filter(|t| !t.is_empty());
        let (Some(token), Some(segredo)) = (token, &e.jwt_secret) else { return Err(ApiErro::SemCredencial) };
        let mut regras = Validation::new(Algorithm::HS256);
        regras.leeway = 0;
        regras.validate_aud = false;
        let claims = match decode::<Claims>(&token, &DecodingKey::from_secret(segredo.as_bytes()), &regras) {
            Ok(d) => d.claims,
            Err(err) if matches!(err.kind(), ErrorKind::ExpiredSignature) => {
                return Err(resposta(StatusCode::UNAUTHORIZED, json!({ "error": "TOKEN_EXPIRADO", "message": "Sessão expirada. Renove o token." })))
            }
            Err(_) => return Err(ApiErro::SemCredencial),
        };

        if let Some(chave) = &e.master_key {
            if claims.action.is_none() && claims.sub == MASTER_SUB && claims.email.as_deref() == Some(MASTER_LOGIN_EMAIL) && claims.mk.as_deref() == Some(impressao_da_chave(chave).as_str()) {
                return Ok(master());
            }
        }
        sessao_de_usuario(e, &claims).await
    }
}

/// As checagens do `authMiddleware` (app ativo, piso de sessão, vaga do aparelho) e a do `cofre_liberado`.
async fn sessao_de_usuario(e: &Estado, c: &Claims) -> Result<Dono, ApiErro> {
    if c.action.is_some() {
        return Err(resposta(StatusCode::UNAUTHORIZED, json!({ "error": "TOKEN_NAO_E_SESSAO", "message": "Este token serve a uma etapa do login, não à sessão. Conclua o login." })));
    }
    let app_id = c.app_id.as_ref().and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).ok_or(ApiErro::SemCredencial)?;
    let usuario: i64 = c.sub.parse().map_err(|_| ApiErro::SemCredencial)?;
    let (app_id, usuario32) = (i32::try_from(app_id).map_err(|_| ApiErro::SemCredencial)?, i32::try_from(usuario).map_err(|_| ApiErro::SemCredencial)?);

    let app = sqlx::query("SELECT status FROM aplicativos WHERE id = $1").bind(app_id).fetch_optional(&e.pg).await?;
    let Some(app) = app else { return Err(resposta(StatusCode::UNAUTHORIZED, json!({ "error": "Aplicativo vinculada não encontrada." }))) };
    if app.get::<Option<String>, _>("status").as_deref() != Some("ativo") {
        return Err(resposta(StatusCode::FORBIDDEN, json!({ "error": "Acesso Bloqueado", "message": "O acesso da sua organização foi suspenso." })));
    }
    // Piso de sessão, comparado em SEGUNDOS (o `iat` do JWT é truncado para segundo).
    let piso: Option<i64> = sqlx::query_scalar("SELECT floor(extract(epoch FROM sessoes_validas_desde))::bigint FROM usuarios_2fa WHERE usuario_id = $1").bind(usuario32).fetch_optional(&e.pg).await?.flatten();
    if let (Some(piso), Some(iat)) = (piso, c.iat) {
        if iat < piso {
            return Err(resposta(StatusCode::UNAUTHORIZED, json!({ "error": "SESSAO_REVOGADA", "message": "Sessão encerrada por alteração de segurança. Faça login novamente." })));
        }
    }
    if let Some(apa) = c.apa.as_deref().filter(|a| !a.is_empty()) {
        let vaga: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM usuarios_aparelho WHERE usuario_id = $1 AND aparelho_id = $2)
                 OR EXISTS (SELECT 1 FROM aparelhos_liberados WHERE usuario_id = $1 AND aparelho_id = $2 AND removido_em IS NULL)",
        )
        .bind(usuario32)
        .bind(apa)
        .fetch_one(&e.pg)
        .await?;
        if !vaga {
            return Err(resposta(StatusCode::UNAUTHORIZED, json!({ "error": "SESSAO_REVOGADA", "message": "Este aparelho foi desconectado da conta. Faça login novamente." })));
        }
    }
    let linha = sqlx::query("SELECT a.cofre_liberado, u.email FROM usuarios u JOIN aplicativos a ON a.id = u.app_id WHERE u.id = $1 AND a.id = $2").bind(usuario32).bind(app_id).fetch_optional(&e.pg).await?;
    match linha {
        Some(l) if l.get::<Option<bool>, _>("cofre_liberado").unwrap_or(false) => {
            Ok(Dono { dono: dono_da_pessoa(&l.get::<String, _>("email")), aparelho_id: None, permitidos: None, usuario_id: Some(usuario) })
        }
        _ => Err(resposta(StatusCode::FORBIDDEN, json!({ "error": "COFRE_NAO_LIBERADO", "message": "O cofre não está liberado para o seu aplicativo. Fale com o administrador." }))),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn dono_da_pessoa_ignora_caixa_e_espacos() {
        assert_eq!(dono_da_pessoa("  Ana@Exemplo.com "), dono_da_pessoa("ana@exemplo.com"));
        assert!(dono_da_pessoa("a@b.c").starts_with("p:"));
        assert!(!dono_da_pessoa("a@b.c").contains('='));
    }

    #[test]
    fn impressao_tem_16_hex() {
        let i = impressao_da_chave("qualquer");
        assert_eq!(i.len(), 16);
        assert!(i.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
