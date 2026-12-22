//! Erros da API com os MESMOS códigos HTTP e corpos da API Node (`responder` do `controllers/cofre.ts`).

use axum::{http::StatusCode, response::{IntoResponse, Response}, Json};
use serde_json::json;

#[derive(Debug)]
pub enum ApiErro {
    Validacao(String),
    NaoEncontrado(String),
    SemAlcance(String),
    Duplicado(String),
    SemPermissao(String),
    /// Escrita condicional (`se_versao`) recusada: o item mudou no servidor desde a versão em que o app se baseou.
    Conflito(i32),
    SemCredencial,
    AparelhoRevogado,
    NaoRevogaOutro,
    /// Resposta pronta (status e corpo), para os erros das credenciais de sessão que a API Node devolve em formatos próprios.
    Resposta(StatusCode, serde_json::Value),
    /// 409 CHAVE_GIRADA: o dono girou a chave do cofre no meio; sincronize e tente de novo.
    ChaveGirada(String),
    /// 409 CONFLITO com mensagem (giro de chave: itens ou pessoas mudaram no meio).
    ConflitoMsg(String),
    /// 429 com `Retry-After` (segundos).
    MuitasTentativas(u64),
    Interno,
}

impl IntoResponse for ApiErro {
    fn into_response(self) -> Response {
        if let ApiErro::MuitasTentativas(espera) = self {
            let corpo = json!({ "error": "MUITAS_TENTATIVAS", "message": format!("Limite de tentativas excedido. Tente novamente em {espera}s.") });
            return (StatusCode::TOO_MANY_REQUESTS, [(axum::http::header::RETRY_AFTER, espera.to_string())], Json(corpo)).into_response();
        }
        let (status, corpo) = match self {
            ApiErro::Validacao(m) => (StatusCode::BAD_REQUEST, json!({ "error": "Dados Inválidos", "message": m })),
            ApiErro::NaoEncontrado(m) => (StatusCode::NOT_FOUND, json!({ "message": m })),
            ApiErro::SemAlcance(m) => (StatusCode::FORBIDDEN, json!({ "error": "APARELHO_SEM_ALCANCE", "message": m })),
            ApiErro::Duplicado(m) => (StatusCode::CONFLICT, json!({ "message": m })),
            ApiErro::SemPermissao(m) => (StatusCode::FORBIDDEN, json!({ "error": "SEM_PERMISSAO", "message": m })),
            ApiErro::Conflito(v) => (StatusCode::CONFLICT, json!({ "error": "CONFLITO", "message": "O item mudou no servidor depois da sua cópia.", "versao": v })),
            ApiErro::SemCredencial => (StatusCode::UNAUTHORIZED, json!({ "error": "COFRE_SEM_CREDENCIAL", "message": "Entre de novo para usar o cofre." })),
            ApiErro::AparelhoRevogado => (StatusCode::UNAUTHORIZED, json!({ "error": "APARELHO_REVOGADO", "message": "Este aparelho não está mais aprovado. Rode hub-pass login." })),
            ApiErro::NaoRevogaOutro => (StatusCode::FORBIDDEN, json!({ "error": "APARELHO_NAO_REVOGA_OUTRO", "message": "Revogue outras máquinas pelo navegador." })),
            ApiErro::Resposta(status, corpo) => (status, corpo),
            ApiErro::ChaveGirada(m) => (StatusCode::CONFLICT, json!({ "error": "CHAVE_GIRADA", "message": m })),
            ApiErro::ConflitoMsg(m) => (StatusCode::CONFLICT, json!({ "error": "CONFLITO", "message": m })),
            ApiErro::MuitasTentativas(_) => unreachable!(),
            ApiErro::Interno => (StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno" })),
        };
        (status, Json(corpo)).into_response()
    }
}

/// Erro do banco: só o código vai para o log (a mensagem do driver pode trazer parâmetros, inclusive um blob cifrado).
impl From<sqlx::Error> for ApiErro {
    fn from(e: sqlx::Error) -> Self {
        let codigo = e.as_database_error().and_then(|d| d.code().map(|c| c.to_string())).unwrap_or_else(|| "sem código".into());
        eprintln!("[api] erro do banco {codigo}");
        ApiErro::Interno
    }
}

/// Erro de domínio do login e do 2FA: o mesmo código de texto que os serviços da API Node lançam (`throw new Error('CODIGO_INVALIDO')`),
/// que cada rota traduz em HTTP do seu jeito. `extra` leva dados do erro (a lista de apps do `AMBIGUOUS_EMAIL`, o nome do aparelho).
#[derive(Debug)]
pub struct Dom {
    pub codigo: &'static str,
    pub extra: Option<serde_json::Value>,
}

impl Dom {
    pub fn novo(codigo: &'static str) -> Self {
        Dom { codigo, extra: None }
    }

    pub fn com(codigo: &'static str, extra: serde_json::Value) -> Self {
        Dom { codigo, extra: Some(extra) }
    }

    /// Caminho da API Node que ainda não foi portado (aparelhos, liberação, QR, código por e-mail): 501, nunca um acerto silencioso.
    pub fn nao_portado(o_que: &str) -> Self {
        Dom::com("NAO_PORTADO", json!({ "o_que": o_que }))
    }
}

impl From<sqlx::Error> for Dom {
    fn from(e: sqlx::Error) -> Self {
        let codigo = e.as_database_error().and_then(|d| d.code().map(|c| c.to_string())).unwrap_or_else(|| "sem código".into());
        eprintln!("[api] erro do banco {codigo}");
        Dom::novo("ERRO_INTERNO")
    }
}

/// 501 para os caminhos ainda não portados.
pub fn resposta_nao_portado(d: &Dom) -> ApiErro {
    let o_que = d.extra.as_ref().and_then(|e| e.get("o_que")).and_then(|v| v.as_str()).unwrap_or("?");
    ApiErro::Resposta(StatusCode::NOT_IMPLEMENTED, json!({ "error": "NAO_PORTADO", "message": format!("Ainda não portado para a API Rust: {o_que}.") }))
}
