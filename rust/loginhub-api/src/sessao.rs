//! Guarda de sessão das rotas de login e 2FA (porte de `criarAuthMiddleware` dos `middlewares`).
//!
//! Todo token com `action` é passe de etapa única (magic link, desafio de 2FA, enrolamento) e por padrão NENHUM vale como
//! sessão. `SessaoEnrolamento` abre a exceção do `2fa-setup`, só nas rotas que existem para concluir o enrolamento.
//! Depois da assinatura: app ativo, piso de sessão (em segundos) e vaga do aparelho, nesta ordem.

use crate::{erro::ApiErro, jwt, Estado};
use axum::{extract::FromRequestParts, http::{request::Parts, StatusCode}};
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct Sessao {
    pub sub: String,
    pub claims: Value,
}

impl Sessao {
    pub fn action(&self) -> Option<&str> {
        self.claims.get("action").and_then(|a| a.as_str())
    }

    pub fn usuario(&self) -> String {
        self.sub.clone()
    }
}

/// Sessão de verdade: recusa qualquer passe de etapa única.
pub struct SessaoNormal(pub Sessao);

/// Aceita também o passe de enrolamento (`2fa-setup`).
pub struct SessaoEnrolamento(pub Sessao);

fn resp(status: StatusCode, corpo: Value) -> ApiErro {
    ApiErro::Resposta(status, corpo)
}

fn token_invalido() -> ApiErro {
    resp(StatusCode::UNAUTHORIZED, json!({ "error": "Token inválido ou expirado." }))
}

fn numero(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

async fn conferir(e: &Estado, parts: &Parts, permitidas: &[&str]) -> Result<Sessao, ApiErro> {
    let Some(cab) = parts.headers.get("authorization").and_then(|v| v.to_str().ok()) else {
        return Err(resp(StatusCode::UNAUTHORIZED, json!({ "error": "Token não fornecido." })));
    };
    let partes: Vec<&str> = cab.split(' ').collect();
    if partes.len() != 2 || partes[1].is_empty() {
        return Err(resp(StatusCode::UNAUTHORIZED, json!({ "error": "Formato de token inválido." })));
    }
    let Some(segredo) = &e.jwt_secret else {
        return Err(resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro interno de configuração." })));
    };
    let claims = jwt::ler(segredo, partes[1], false).map_err(|_| token_invalido())?;

    if let Some(action) = claims.get("action").and_then(|a| a.as_str()).filter(|a| !a.is_empty()) {
        if !permitidas.contains(&action) {
            return Err(resp(
                StatusCode::UNAUTHORIZED,
                json!({ "error": "TOKEN_NAO_E_SESSAO", "message": "Este token serve a uma etapa do login, não à sessão. Conclua o login." }),
            ));
        }
    }
    // O que a Node faz dentro do try: número ilegível no banco cai no catch geral (401 "Token inválido ou expirado.").
    let app_id = numero(claims.get("app_id")).and_then(|n| i32::try_from(n).ok()).ok_or_else(token_invalido)?;
    let usuario = numero(claims.get("sub")).and_then(|n| i32::try_from(n).ok()).ok_or_else(token_invalido)?;

    let app: Option<Option<String>> = sqlx::query_scalar("SELECT status FROM aplicativos WHERE id = $1").bind(app_id).fetch_optional(&e.pg).await.map_err(|_| token_invalido())?;
    let Some(status) = app else {
        return Err(resp(StatusCode::UNAUTHORIZED, json!({ "error": "Aplicativo vinculada não encontrada." })));
    };
    if status.as_deref() != Some("ativo") {
        return Err(resp(StatusCode::FORBIDDEN, json!({ "error": "Acesso Bloqueado", "message": "O acesso da sua organização foi suspenso." })));
    }
    // Piso de sessão, em SEGUNDOS dos dois lados: o `iat` do JWT é truncado para segundo e o piso tem milissegundos.
    let piso: Option<i64> = sqlx::query_scalar("SELECT floor(extract(epoch FROM sessoes_validas_desde))::bigint FROM usuarios_2fa WHERE usuario_id = $1")
        .bind(usuario)
        .fetch_optional(&e.pg)
        .await
        .map_err(|_| token_invalido())?
        .flatten();
    if let (Some(piso), Some(iat)) = (piso, numero(claims.get("iat"))) {
        if iat < piso {
            return Err(resp(StatusCode::UNAUTHORIZED, json!({ "error": "SESSAO_REVOGADA", "message": "Sessão encerrada por alteração de segurança. Faça login novamente." })));
        }
    }
    // Sessão presa a aparelho (CPF e artista do código): a vaga também é conferida; o aparelho liberado por admin vale do mesmo jeito.
    if let Some(apa) = claims.get("apa").and_then(|a| a.as_str()).filter(|a| !a.is_empty()) {
        let vaga = crate::aparelho::vinculo_existe(&e.pg, usuario, apa).await.map_err(|_| token_invalido())?;
        if !vaga {
            return Err(resp(StatusCode::UNAUTHORIZED, json!({ "error": "SESSAO_REVOGADA", "message": "Este aparelho foi desconectado da conta. Faça login novamente." })));
        }
    }
    let sub = claims.get("sub").map(|s| s.as_str().map(str::to_string).unwrap_or_else(|| s.to_string())).unwrap_or_default();
    Ok(Sessao { sub, claims })
}

impl FromRequestParts<Estado> for SessaoNormal {
    type Rejection = ApiErro;

    async fn from_request_parts(parts: &mut Parts, e: &Estado) -> Result<Self, ApiErro> {
        conferir(e, parts, &[]).await.map(SessaoNormal)
    }
}

impl FromRequestParts<Estado> for SessaoEnrolamento {
    type Rejection = ApiErro;

    async fn from_request_parts(parts: &mut Parts, e: &Estado) -> Result<Self, ApiErro> {
        conferir(e, parts, &["2fa-setup"]).await.map(SessaoEnrolamento)
    }
}
