//! Admin das organizações (admins de organização, db/012) e digital do master no painel. Porte do `OrganizacaoService` (gaveta "Admins"),
//! do `OrganizacaoController` e das rotas de `/admin/master-passkeys` do `MasterPasskeyController`.

use crate::{
    admin::{corpo, guarda_organizacao, id_js, iso, js_texto, Escopo, SoMaster},
    admin_usuarios::{adicionar_usuario, redefinir_senha, FalhaDoReset},
    erro::{ApiErro, Dom},
    passkey, Estado,
};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

fn resp(status: StatusCode, corpo: Value) -> ApiErro {
    ApiErro::Resposta(status, corpo)
}

fn interno(onde: &str, x: &dyn std::fmt::Display) -> ApiErro {
    eprintln!("[OrganizacaoController] {onde}: {x}");
    resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno" }))
}

fn com_mensagem(codigo: &'static str, msg: &str) -> Dom {
    Dom::com(codigo, json!({ "message": msg }))
}

fn mensagem(d: &Dom) -> String {
    d.extra.as_ref().and_then(|e| e.get("message")).and_then(|m| m.as_str()).unwrap_or_default().to_string()
}

/// `^[^\s@]+@[^\s@]+\.[^\s@]{2,}$`: algo, um `@`, algo, um ponto e ao menos dois caracteres no fim, sem espaço nem outro `@`.
fn email_valido(e: &str) -> bool {
    let Some((local, resto)) = e.split_once('@') else { return false };
    let limpo = |s: &str| !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == '@');
    if !limpo(local) || !limpo(resto) {
        return false;
    }
    let c: Vec<char> = resto.chars().collect();
    (1..c.len()).any(|i| c[i] == '.' && c.len() - i - 1 >= 2)
}

async fn id_do_painel(pg: &PgPool) -> Result<i32, Dom> {
    sqlx::query_scalar::<_, i32>("SELECT id FROM aplicativos WHERE painel_do_hub = true LIMIT 1").fetch_optional(pg).await?.ok_or_else(|| com_mensagem("PAINEL_AUSENTE", "O app do painel não existe. Aplique db/012_admins_organizacao.sql."))
}

fn admin_json(l: &sqlx::postgres::PgRow) -> Value {
    json!({
        "usuario_id": l.get::<i32, _>("usuario_id"), "nome": l.get::<String, _>("nome"), "email": l.get::<String, _>("email"), "status": l.get::<Option<String>, _>("status"),
        "dois_fatores_ativo": l.get::<Option<bool>, _>("dois_fatores_ativo").unwrap_or(false), "convidado_por": l.get::<String, _>("convidado_por"), "criado_em": l.get::<String, _>("criado_em"),
    })
}

async fn listar_admins_da(pg: &PgPool, categoria: i32) -> Result<Vec<Value>, Dom> {
    let l = sqlx::query(&format!(
        "SELECT u.id AS usuario_id, u.nome, u.email, u.status, f.ativo AS dois_fatores_ativo, o.convidado_por, {} AS criado_em
         FROM admins_organizacao o JOIN usuarios u ON u.id = o.usuario_id LEFT JOIN usuarios_2fa f ON f.usuario_id = u.id WHERE o.categoria_id = $1 ORDER BY o.criado_em ASC",
        iso("o.criado_em")
    ))
    .bind(categoria)
    .fetch_all(pg)
    .await?;
    Ok(l.iter().map(admin_json).collect())
}

/// GET /admin/organizacoes/:categoriaId/admins
pub async fn listar_admins(State(e): State<Estado>, esc: Escopo, Path(cat): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_organizacao(&esc, id_js(&cat))?;
    let Some(c) = id_js(&cat) else { return Err(interno("listarAdmins", &"categoria ilegível")) };
    listar_admins_da(&e.pg, c).await.map(|v| Json(Value::Array(v))).map_err(|d| interno("listarAdmins", &d.codigo))
}

/// POST /admin/organizacoes/:categoriaId/admins `{ nome, email }` — convida (ou acrescenta) um admin à organização.
pub async fn convidar_admin(State(e): State<Estado>, esc: Escopo, Path(cat): Path<String>, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    guarda_organizacao(&esc, id_js(&cat))?;
    let Some(categoria) = id_js(&cat) else { return Err(interno("convidar", &"categoria ilegível")) };
    let por: String = if esc.master { "master".into() } else { esc.email.clone().filter(|m| !m.is_empty()).unwrap_or_else(|| "admin".into()) };
    let c = corpo(&b);
    let r: Result<Value, Dom> = async {
        let nome: String = js_texto(c.get("nome")).trim().chars().take(255).collect();
        let email: String = js_texto(c.get("email")).trim().to_lowercase().chars().take(255).collect();
        if nome.is_empty() {
            return Err(com_mensagem("VALIDATION", "Informe o nome."));
        }
        if !email_valido(&email) {
            return Err(com_mensagem("VALIDATION", "E-mail inválido."));
        }
        let cat_existe: Option<i32> = sqlx::query_scalar("SELECT id FROM categorias WHERE id = $1").bind(categoria).fetch_optional(&e.pg).await?;
        if cat_existe.is_none() {
            return Err(com_mensagem("NOT_FOUND", "Organização não encontrada."));
        }
        let painel = id_do_painel(&e.pg).await?;
        let existente: Option<i32> = sqlx::query_scalar("SELECT id FROM usuarios WHERE app_id = $1 AND lower(email) = $2 LIMIT 1").bind(painel).bind(&email).fetch_optional(&e.pg).await?;
        let (usuario, conta_nova, enviado, link) = match existente {
            Some(u) => {
                let ja: Option<i32> = sqlx::query_scalar("SELECT usuario_id FROM admins_organizacao WHERE usuario_id = $1 AND categoria_id = $2").bind(u).bind(categoria).fetch_optional(&e.pg).await?;
                if ja.is_some() {
                    return Err(com_mensagem("DUPLICATE_ENTRY", "Esta pessoa já é admin desta organização."));
                }
                (u, false, false, None)
            }
            None => {
                // Sem `emailHtml` e sem `password` de propósito: o convite sai pelo modelo do hub e a senha é a pessoa quem define.
                let r = adicionar_usuario(&e, &json!({ "app_id": painel.to_string(), "nome": nome, "email": email, "role": "admin" })).await?;
                let u: i32 = r.usuario["id"].as_str().and_then(|s| s.parse().ok()).ok_or(Dom::novo("ERRO_INTERNO"))?;
                (u, true, r.email_enviado, r.link)
            }
        };
        sqlx::query("INSERT INTO admins_organizacao (usuario_id, categoria_id, convidado_por) VALUES ($1, $2, $3)").bind(usuario).bind(categoria).bind(por.chars().take(255).collect::<String>()).execute(&e.pg).await?;
        let admin = listar_admins_da(&e.pg, categoria).await?.into_iter().find(|a| a["usuario_id"].as_i64() == Some(usuario as i64)).ok_or_else(|| com_mensagem("ERRO_INTERNO", "Falha ao registrar o admin."))?;
        let mut v = json!({ "admin": admin, "contaNova": conta_nova, "emailSent": enviado });
        if let Some(l) = link {
            v["magicLinkToken"] = json!(l);
        }
        Ok(v)
    }
    .await;
    match r {
        Ok(v) => Ok((StatusCode::CREATED, Json(v))),
        Err(d) => Err(match d.codigo {
            "VALIDATION" => resp(StatusCode::BAD_REQUEST, json!({ "error": "Dados Inválidos", "message": mensagem(&d) })),
            "NOT_FOUND" => resp(StatusCode::NOT_FOUND, json!({ "message": mensagem(&d) })),
            "DUPLICATE_ENTRY" => resp(StatusCode::CONFLICT, json!({ "error": "Conflito de Dados", "message": mensagem(&d) })),
            _ => interno("convidar", &format!("{} {}", d.codigo, mensagem(&d))),
        }),
    }
}

fn nao_e_admin() -> ApiErro {
    resp(StatusCode::NOT_FOUND, json!({ "message": "Admin não encontrado nesta organização." }))
}

/// POST /admin/organizacoes/:categoriaId/admins/:usuarioId/reset-senha — e-mail com o link para a senha nova.
pub async fn resetar_senha_do_admin(State(e): State<Estado>, esc: Escopo, Path((cat, usuario)): Path<(String, String)>) -> Result<Json<Value>, ApiErro> {
    guarda_organizacao(&esc, id_js(&cat))?;
    let Some(u) = id_js(&usuario).filter(|u| *u > 0) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    let Some(c) = id_js(&cat) else { return Err(interno("resetarSenha", &"categoria ilegível")) };
    let ja: Option<i32> = sqlx::query_scalar("SELECT usuario_id FROM admins_organizacao WHERE usuario_id = $1 AND categoria_id = $2").bind(u).bind(c).fetch_optional(&e.pg).await.map_err(|x| interno("resetarSenha", &x))?;
    if ja.is_none() {
        return Err(nao_e_admin());
    }
    match redefinir_senha(&e, &u.to_string(), u, None, true).await {
        Ok((link, enviado)) => {
            let mut v = json!({ "message": if enviado { "Link para a senha nova enviado por e-mail." } else { "Link gerado, mas o e-mail não saiu." }, "emailSent": enviado });
            if let Some(l) = link {
                v["magicLinkToken"] = json!(l);
            }
            Ok(Json(v))
        }
        Err(FalhaDoReset::NaoEncontrado) => Err(interno("resetarSenha", &"usuário sumiu")),
        Err(FalhaDoReset::Interno(x)) => Err(interno("resetarSenha", &x)),
    }
}

/// DELETE /admin/organizacoes/:categoriaId/admins/:usuarioId — tira da organização (a conta fica).
pub async fn remover_admin(State(e): State<Estado>, esc: Escopo, Path((cat, usuario)): Path<(String, String)>) -> Result<Json<Value>, ApiErro> {
    guarda_organizacao(&esc, id_js(&cat))?;
    let Some(u) = id_js(&usuario).filter(|u| *u > 0) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    // Tirar a si mesmo trancaria a pessoa fora sem querer; quem faz isso é outro admin ou o master.
    if !esc.master && esc.usuario_id == Some(u) {
        return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "PROPRIO_ADMIN", "message": "Você não pode se tirar da organização. Peça a outro admin." })));
    }
    let Some(c) = id_js(&cat) else { return Err(interno("remover", &"categoria ilegível")) };
    let r = sqlx::query("DELETE FROM admins_organizacao WHERE categoria_id = $1 AND usuario_id = $2 RETURNING usuario_id").bind(c).bind(u).fetch_optional(&e.pg).await.map_err(|x| interno("remover", &x))?;
    if r.is_none() {
        return Err(nao_e_admin());
    }
    Ok(Json(json!({ "ok": true })))
}

// ------------------------------------------------------------------ digital do master (só o master)

/// POST /admin/master-passkeys/registro/opcoes
pub async fn master_registro_opcoes(State(e): State<Estado>, _m: SoMaster) -> Result<Json<Value>, ApiErro> {
    passkey::master_opcoes_de_registro(&e).await.map(Json).map_err(|d| passkey::responder_master(d, "opcoesDeRegistro"))
}

/// POST /admin/master-passkeys/registro/verificar `{ challengeToken, resposta, nome }`
pub async fn master_registro_verificar(State(e): State<Estado>, _m: SoMaster, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    let c = corpo(&b);
    passkey::master_verificar_registro(&e, c.get("challengeToken"), c.get("resposta"), c.get("nome")).await.map(|v| (StatusCode::CREATED, Json(v))).map_err(|d| passkey::responder_master(d, "verificarRegistro"))
}

/// GET /admin/master-passkeys
pub async fn master_listar(State(e): State<Estado>, _m: SoMaster) -> Result<Json<Value>, ApiErro> {
    passkey::master_listar(&e.pg).await.map(Json).map_err(|d| passkey::responder_master(d, "listar"))
}

/// DELETE /admin/master-passkeys/:id
pub async fn master_revogar(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    passkey::master_revogar(&e.pg, Some(&id)).await.map(|_| Json(json!({ "ok": true }))).map_err(|d| passkey::responder_master(d, "revogar"))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn email_valido_imita_a_regex_da_node() {
        assert!(email_valido("a@b.co"));
        assert!(email_valido("a.b+c@sub.dominio.com"));
        assert!(!email_valido("a@b"));
        assert!(!email_valido("a@b.c"));
        assert!(email_valido("a@b.c.d"));
        assert!(!email_valido("a b@c.com"));
        assert!(!email_valido("@b.com"));
        assert!(!email_valido("a@@b.com"));
    }
}
