//! Painel admin do hub: a credencial de `/admin` (chave master, sessão master ou admin de organização), apps, categorias e a lista de
//! usuários. Porte do `adminMiddleware`, das guardas de escopo, do `AppService`, do `CategoriaService` e dos controllers.
//!
//! Dois níveis, como na Node: `Escopo` abre o que o admin de organização também usa (cada rota confere o alvo dele com as guardas
//! `app_no_escopo`/`usuario_no_escopo`) e `SoMaster` abre o resto. Diferença de propósito: as respostas de usuário não devolvem o
//! `senhaHash` (a Node o mandava junto no `PUT /admin/users/:id` e no `PATCH .../status`; nenhuma tela o usa).

use crate::{
    erro::{ApiErro, Dom},
    jwt, login,
    principal::{impressao_da_chave, MASTER_LOGIN_EMAIL, MASTER_SUB},
    Estado,
};
use axum::{
    body::Bytes,
    extract::{FromRequestParts, Path, Query, State},
    http::{request::Parts, StatusCode},
    Json,
};
use serde_json::{json, Map, Value};
use sqlx::{postgres::PgRow, PgPool, Postgres, QueryBuilder, Row};
use std::collections::HashMap;

pub fn iso(c: &str) -> String {
    format!("to_char({c}, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')")
}

fn resp(status: StatusCode, corpo: Value) -> ApiErro {
    ApiErro::Resposta(status, corpo)
}

pub fn erro_interno() -> ApiErro {
    resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno" }))
}

/// Erro do banco no meio de uma rota: só o código vai para o log.
pub fn log_e_500<E: std::fmt::Display>(onde: &str, e: E) -> ApiErro {
    eprintln!("[{onde}] {e}");
    erro_interno()
}

/// `Number(t)` do JavaScript para um id que chegou como texto; `None` quando não é inteiro de 32 bits (na Node, erro do banco: 500).
pub fn id_js(t: &str) -> Option<i32> {
    let t = t.trim();
    let f: f64 = if t.is_empty() { 0.0 } else { t.parse().ok().filter(|f: &f64| f.is_finite())? };
    (f.fract() == 0.0 && f.abs() <= i32::MAX as f64).then_some(f as i32)
}

// ------------------------------------------------------------------ credencial

#[derive(Clone, Debug)]
pub struct Escopo {
    pub master: bool,
    pub usuario_id: Option<i32>,
    pub nome: Option<String>,
    pub email: Option<String>,
    pub categorias: Vec<i32>,
}

/// Só o master.
pub struct SoMaster(pub Escopo);

fn so_master_negado() -> ApiErro {
    resp(StatusCode::FORBIDDEN, json!({ "error": "SO_MASTER", "message": "Só o master do hub faz isto." }))
}

fn fora_do_escopo() -> ApiErro {
    resp(StatusCode::FORBIDDEN, json!({ "error": "FORA_DA_ORGANIZACAO", "message": "Isto não pertence a uma organização sua." }))
}

/// Admin de organização: conta comum do app do painel, ativa, sem cair no piso de sessão e com ao menos uma organização.
async fn escopo_da_organizacao(pg: &PgPool, c: &Value) -> Result<Option<Escopo>, sqlx::Error> {
    if c.get("action").map(|a| !a.is_null() && a.as_str() != Some("")).unwrap_or(false) {
        return Ok(None);
    }
    let num = |k: &str| c.get(k).and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))).and_then(|n| i32::try_from(n).ok()).filter(|n| *n > 0);
    let (Some(usuario), Some(app)) = (num("sub"), num("app_id")) else { return Ok(None) };
    let l = sqlx::query(
        "SELECT u.nome, u.email, u.status, a.status AS app_status, a.painel_do_hub, floor(extract(epoch FROM f.sessoes_validas_desde))::bigint AS piso
         FROM usuarios u JOIN aplicativos a ON a.id = u.app_id LEFT JOIN usuarios_2fa f ON f.usuario_id = u.id WHERE u.id = $1 AND u.app_id = $2",
    )
    .bind(usuario)
    .bind(app)
    .fetch_optional(pg)
    .await?;
    let Some(l) = l else { return Ok(None) };
    if !l.get::<bool, _>("painel_do_hub") || l.get::<Option<String>, _>("app_status").as_deref() != Some("ativo") || l.get::<Option<String>, _>("status").as_deref() != Some("ativo") {
        return Ok(None);
    }
    if let (Some(piso), Some(iat)) = (l.get::<Option<i64>, _>("piso"), c.get("iat").and_then(|i| i.as_i64())) {
        if iat < piso {
            return Ok(None);
        }
    }
    let orgs: Vec<i32> = sqlx::query_scalar("SELECT categoria_id FROM admins_organizacao WHERE usuario_id = $1").bind(usuario).fetch_all(pg).await?;
    if orgs.is_empty() {
        return Ok(None);
    }
    Ok(Some(Escopo { master: false, usuario_id: Some(usuario), nome: Some(l.get("nome")), email: Some(l.get("email")), categorias: orgs }))
}

impl FromRequestParts<Estado> for Escopo {
    type Rejection = ApiErro;

    async fn from_request_parts(parts: &mut Parts, e: &Estado) -> Result<Self, ApiErro> {
        let Some(chave) = &e.master_key else {
            eprintln!("❌ FATAL: MASTER_API_KEY ausente no .env");
            return Err(resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro de configuração do servidor." })));
        };
        let master = || Escopo { master: true, usuario_id: None, nome: None, email: None, categorias: vec![] };
        if parts.headers.get("x-api-key").and_then(|v| v.to_str().ok()) == Some(chave.as_str()) {
            return Ok(master());
        }
        let token = parts.headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(|t| t.trim().to_string()).unwrap_or_default();
        if !token.is_empty() {
            let Some(segredo) = &e.jwt_secret else {
                eprintln!("❌ FATAL: JWT_SECRET ausente no .env");
                return Err(resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro de configuração do servidor." })));
            };
            match jwt::ler(segredo, &token, false) {
                Err(jsonwebtoken::errors::ErrorKind::ExpiredSignature) => {
                    return Err(resp(StatusCode::UNAUTHORIZED, json!({ "error": "TOKEN_EXPIRADO", "message": "Sessão expirada. Renove o token." })));
                }
                Err(_) => {}
                Ok(c) => {
                    let s = |k: &str| c.get(k).and_then(|v| v.as_str());
                    let sem_acao = c.get("action").map(|a| a.is_null() || a.as_str() == Some("")).unwrap_or(true);
                    if sem_acao && s("sub") == Some(MASTER_SUB) && s("email") == Some(MASTER_LOGIN_EMAIL) && s("role") == Some("admin") && s("mk").map(|m| !m.is_empty() && m == impressao_da_chave(chave)).unwrap_or(false) {
                        return Ok(master());
                    }
                    match escopo_da_organizacao(&e.pg, &c).await {
                        Ok(Some(esc)) => return Ok(esc),
                        Ok(None) => {}
                        Err(x) => return Err(log_e_500("AdminAuth", x)),
                    }
                }
            }
        }
        eprintln!("[AdminAuth] Acesso negado.");
        Err(resp(StatusCode::FORBIDDEN, json!({ "error": "Acesso Proibido", "message": "Credencial mestre inválida ou ausente." })))
    }
}

impl FromRequestParts<Estado> for SoMaster {
    type Rejection = ApiErro;

    async fn from_request_parts(parts: &mut Parts, e: &Estado) -> Result<Self, ApiErro> {
        let esc = Escopo::from_request_parts(parts, e).await?;
        if esc.master { Ok(SoMaster(esc)) } else { Err(so_master_negado()) }
    }
}

async fn app_no_escopo(pg: &PgPool, esc: &Escopo, app: Option<i32>) -> Result<bool, ApiErro> {
    let Some(app) = app.filter(|a| *a > 0) else { return Ok(false) };
    let l = sqlx::query("SELECT categoria_id, painel_do_hub FROM aplicativos WHERE id = $1").bind(app).fetch_optional(pg).await.map_err(|x| log_e_500("escopo", x))?;
    Ok(l.map(|l| !l.get::<bool, _>("painel_do_hub") && l.get::<Option<i32>, _>("categoria_id").map(|c| esc.categorias.contains(&c)).unwrap_or(false)).unwrap_or(false))
}

/// O app do pedido é de uma organização do admin (o master passa direto).
pub async fn guarda_app(pg: &PgPool, esc: &Escopo, app: Option<i32>) -> Result<(), ApiErro> {
    if esc.master || app_no_escopo(pg, esc, app).await? { Ok(()) } else { Err(fora_do_escopo()) }
}

/// O usuário `id` é de um app de uma organização do admin.
pub async fn guarda_usuario(pg: &PgPool, esc: &Escopo, usuario: Option<i32>) -> Result<(), ApiErro> {
    if esc.master {
        return Ok(());
    }
    let Some(u) = usuario.filter(|u| *u > 0) else { return Err(fora_do_escopo()) };
    let app: Option<Option<i32>> = sqlx::query_scalar("SELECT app_id FROM usuarios WHERE id = $1").bind(u).fetch_optional(pg).await.map_err(|x| log_e_500("escopo", x))?;
    match app.flatten() {
        Some(a) if app_no_escopo(pg, esc, Some(a)).await? => Ok(()),
        _ => Err(fora_do_escopo()),
    }
}

/// A organização (categoria) é do admin.
pub fn guarda_organizacao(esc: &Escopo, categoria: Option<i32>) -> Result<(), ApiErro> {
    if esc.master || categoria.map(|c| esc.categorias.contains(&c)).unwrap_or(false) { Ok(()) } else { Err(fora_do_escopo()) }
}

// ------------------------------------------------------------------ corpo

pub fn corpo(b: &Bytes) -> Value {
    login::corpo(b)
}

/// O valor como texto de coluna: `Some(None)` = NULL; objeto ou lista não cabe numa coluna de texto (erro do banco na Node).
fn texto_de_coluna(v: &Value) -> Result<Option<String>, ()> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        Value::Number(n) => Ok(Some(n.to_string())),
        Value::Bool(b) => Ok(Some(b.to_string())),
        _ => Err(()),
    }
}

/// `v || null` do JavaScript sobre um texto.
fn ou_nulo(v: &Value) -> Result<Option<String>, ()> {
    match texto_de_coluna(v)? {
        Some(s) if !s.is_empty() && s != "0" && s != "false" => Ok(Some(s)),
        _ => Ok(None),
    }
}

fn verdadeiro(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
        _ => false,
    }
}

/// `limpo = v.trim().replace(/\/+$/, ''); limpo || null`.
fn url_base(v: &Value) -> Result<Option<String>, ()> {
    let t = texto_de_coluna(v)?.unwrap_or_default();
    let l = t.trim().trim_end_matches('/').to_string();
    Ok(if l.is_empty() { None } else { Some(l) })
}

/// `categoriaIdOuNull`: vazio, 0 e o que não é número positivo viram "sem categoria".
fn categoria_ou_nulo(v: Option<&Value>) -> Option<i32> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(x) => x.as_f64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())).filter(|f| f.is_finite() && *f > 0.0).map(|f| f as i32),
    }
}

// ------------------------------------------------------------------ apps

const COLUNAS_APP: &str = "a.id, a.nome, a.documento, a.email, a.telefone, a.logo, a.bot_url, a.platform_url, a.status, a.usa_login_hub, a.webauthn_rp_id,
    a.painel_do_hub, a.cofre_liberado, a.aparelho_confiavel, a.biometria_obrigatoria, a.liberacao_aparelho, a.computador_so_app, a.login_por_codigo,
    a.categoria_id, a.ordem, {CAD} AS data_cadastro, {ATU} AS data_atualizacao";

fn colunas_app() -> String {
    COLUNAS_APP.replace("{CAD}", &iso("a.data_cadastro")).replace("{ATU}", &iso("a.data_atualizacao"))
}

/// A linha do app como o drizzle a devolve (nomes em camelCase).
fn app_camel(l: &PgRow) -> Map<String, Value> {
    let mut m = Map::new();
    let mut p = |k: &str, v: Value| {
        m.insert(k.to_string(), v);
    };
    p("id", json!(l.get::<i32, _>("id")));
    p("nome", json!(l.get::<String, _>("nome")));
    p("documento", json!(l.get::<Option<String>, _>("documento")));
    p("email", json!(l.get::<Option<String>, _>("email")));
    p("telefone", json!(l.get::<Option<String>, _>("telefone")));
    p("logo", json!(l.get::<Option<String>, _>("logo")));
    p("botUrl", json!(l.get::<Option<String>, _>("bot_url")));
    p("platformUrl", json!(l.get::<Option<String>, _>("platform_url")));
    p("status", json!(l.get::<Option<String>, _>("status")));
    p("usaLoginHub", json!(l.get::<bool, _>("usa_login_hub")));
    p("webauthnRpId", json!(l.get::<Option<String>, _>("webauthn_rp_id")));
    p("painelDoHub", json!(l.get::<bool, _>("painel_do_hub")));
    p("cofreLiberado", json!(l.get::<bool, _>("cofre_liberado")));
    p("aparelhoConfiavel", json!(l.get::<bool, _>("aparelho_confiavel")));
    p("biometriaObrigatoria", json!(l.get::<bool, _>("biometria_obrigatoria")));
    p("liberacaoAparelho", json!(l.get::<bool, _>("liberacao_aparelho")));
    p("computadorSoApp", json!(l.get::<bool, _>("computador_so_app")));
    p("loginPorCodigo", json!(l.get::<bool, _>("login_por_codigo")));
    p("categoriaId", json!(l.get::<Option<i32>, _>("categoria_id")));
    p("ordem", json!(l.get::<i32, _>("ordem")));
    p("dataCadastro", json!(l.get::<Option<String>, _>("data_cadastro")));
    p("dataAtualizacao", json!(l.get::<Option<String>, _>("data_atualizacao")));
    m
}

/// A linha do app mais os nomes em snake_case que a lista acrescenta.
fn app_da_lista(l: &PgRow, com_categoria: bool) -> Value {
    let mut m = app_camel(l);
    m.insert("data_cadastro".into(), m["dataCadastro"].clone());
    m.insert("data_atualizacao".into(), m["dataAtualizacao"].clone());
    m.insert("bot_url".into(), m["botUrl"].clone());
    m.insert("platform_url".into(), m["platformUrl"].clone());
    m.insert("categoria_id".into(), m["categoriaId"].clone());
    if com_categoria {
        m.insert("categoria_nome".into(), json!(l.get::<Option<String>, _>("categoria_nome")));
    }
    m.insert("total_usuarios".into(), json!(l.get::<i64, _>("total_usuarios")));
    Value::Object(m)
}

/// GET /admin/apps — na ordem da tela: categoria (pela `ordem` dela, "Sem categoria" por último), a `ordem` do app e o id.
pub async fn listar_apps(State(e): State<Estado>, esc: Escopo) -> Result<Json<Value>, ApiErro> {
    let l = sqlx::query(&format!(
        "SELECT {}, c.nome AS categoria_nome, (SELECT count(*) FROM usuarios u WHERE u.app_id = a.id) AS total_usuarios
         FROM aplicativos a LEFT JOIN categorias c ON c.id = a.categoria_id ORDER BY c.ordem ASC NULLS LAST, c.id ASC, a.ordem ASC, a.id ASC",
        colunas_app()
    ))
    .fetch_all(&e.pg)
    .await
    .map_err(|x| log_e_500("AppController] getAllApps", x))?;
    let todas = l.iter().map(|r| app_da_lista(r, true));
    let v: Vec<Value> = if esc.master {
        todas.collect()
    } else {
        l.iter().zip(todas).filter(|(r, _)| !r.get::<bool, _>("painel_do_hub") && r.get::<Option<i32>, _>("categoria_id").map(|c| esc.categorias.contains(&c)).unwrap_or(false)).map(|(_, v)| v).collect()
    };
    Ok(Json(Value::Array(v)))
}

/// GET /admin/apps/:id
pub async fn app_por_id(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_app(&e.pg, &esc, id_js(&id)).await?;
    let Some(n) = id_js(&id) else { return Err(erro_interno()) };
    let l = sqlx::query(&format!("SELECT {}, (SELECT count(*) FROM usuarios u WHERE u.app_id = a.id) AS total_usuarios FROM aplicativos a WHERE a.id = $1", colunas_app()))
        .bind(n)
        .fetch_optional(&e.pg)
        .await
        .map_err(|x| log_e_500("AppController] getById", x))?;
    match l {
        Some(l) => Ok(Json(app_da_lista(&l, false))),
        None => Err(resp(StatusCode::NOT_FOUND, json!({ "error": "Aplicativo não encontrada" }))),
    }
}

async fn app_depois(pg: &PgPool, id: i32) -> Result<Option<PgRow>, sqlx::Error> {
    sqlx::query(&format!("SELECT {} FROM aplicativos a WHERE a.id = $1", colunas_app())).bind(id).fetch_optional(pg).await
}

/// POST /admin/apps — cria o app e, se vier `admin_email` + `password`, a conta de administrador dele (com a linha do 2FA e o e-mail de boas-vindas).
pub async fn criar_app(State(e): State<Estado>, _m: SoMaster, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    let c = corpo(&b);
    let falha = |x: &dyn std::fmt::Display| {
        eprintln!("[AppController] createApp: {x}");
        erro_interno()
    };
    let ruim = |_: ()| falha(&"valor que não cabe na coluna");
    let nome = texto_de_coluna(c.get("nome").unwrap_or(&Value::Null)).map_err(ruim)?;
    let documento = texto_de_coluna(c.get("documento").unwrap_or(&Value::Null)).map_err(ruim)?;
    let email = texto_de_coluna(c.get("email").unwrap_or(&Value::Null)).map_err(ruim)?;
    let telefone = ou_nulo(c.get("telefone").unwrap_or(&Value::Null)).map_err(ruim)?;
    let logo = ou_nulo(c.get("logo").unwrap_or(&Value::Null)).map_err(ruim)?;
    let bot_url = url_base(c.get("bot_url").unwrap_or(&Value::Null)).map_err(ruim)?;
    let platform_url = url_base(c.get("platform_url").unwrap_or(&Value::Null)).map_err(ruim)?;
    let categoria = categoria_ou_nulo(c.get("categoria_id"));
    let mut tx = e.pg.begin().await.map_err(|x| falha(&x))?;
    let ordem = proxima_ordem_do_grupo(&mut *tx, categoria).await.map_err(|x| falha(&x))?;
    let ins = sqlx::query_scalar::<_, i32>(
        "INSERT INTO aplicativos (nome, documento, email, telefone, logo, bot_url, platform_url, categoria_id, ordem) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(&nome)
    .bind(&documento)
    .bind(&email)
    .bind(&telefone)
    .bind(&logo)
    .bind(&bot_url)
    .bind(&platform_url)
    .bind(categoria)
    .bind(ordem)
    .fetch_one(&mut *tx)
    .await;
    let duplicado = |x: &sqlx::Error| x.as_database_error().and_then(|d| d.code().map(|c| c == "23505")).unwrap_or(false);
    let app_id = match ins {
        Ok(i) => i,
        Err(x) if duplicado(&x) => return Err(resp(StatusCode::CONFLICT, json!({ "error": "Conflito de Dados", "message": "Documento (CNPJ) ou E-mail já estão em uso." }))),
        Err(x) => return Err(falha(&x)),
    };
    let admin_email = c.get("admin_email").filter(|v| verdadeiro(Some(v))).map(|v| js_texto(Some(v)));
    let senha = c.get("password").filter(|v| verdadeiro(Some(v))).map(|v| js_texto(Some(v)));
    let mut a_enviar: Option<(String, String)> = None;
    if let (Some(ae), Some(senha)) = (&admin_email, &senha) {
        let hash = bcrypt::hash(senha, 10).map_err(|x| falha(&x))?;
        let nivel: Option<i32> = sqlx::query_scalar("SELECT id FROM niveis_acesso WHERE nome = 'admin' LIMIT 1").fetch_optional(&mut *tx).await.map_err(|x| falha(&x))?;
        let nivel = match nivel {
            Some(n) => n,
            None => sqlx::query_scalar("INSERT INTO niveis_acesso (nome) VALUES ('admin') RETURNING id").fetch_one(&mut *tx).await.map_err(|x| falha(&x))?,
        };
        let nome_admin = c.get("admin_nome").filter(|v| verdadeiro(Some(v))).map(|v| js_texto(Some(v))).unwrap_or_else(|| "Administrador".into());
        let tel = ou_nulo(c.get("admin_telefone").unwrap_or(&Value::Null)).map_err(ruim)?;
        let uid = sqlx::query_scalar::<_, i32>("INSERT INTO usuarios (app_id, nivel_acesso_id, nome, email, senha_hash, telefone) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id")
            .bind(app_id)
            .bind(nivel)
            .bind(&nome_admin)
            .bind(ae)
            .bind(&hash)
            .bind(&tel)
            .fetch_one(&mut *tx)
            .await
            .map_err(|x| falha(&x))?;
        // Conta de e-mail: o segundo fator é o código do e-mail, então o TOTP não nasce obrigatório (só o da conta de CPF).
        sqlx::query("INSERT INTO usuarios_2fa (usuario_id, secret_cifrado, ativo, obrigatorio) VALUES ($1, NULL, false, $2)").bind(uid).bind(crate::aparelho::eh_conta_de_cpf(ae)).execute(&mut *tx).await.map_err(|x| falha(&x))?;
        if let Some(h) = c.get("emailHtml").filter(|v| verdadeiro(Some(v))).map(|v| js_texto(Some(v))) {
            a_enviar = Some((ae.clone(), h));
        }
    }
    tx.commit().await.map_err(|x| falha(&x))?;
    if let Some((para, html)) = a_enviar {
        let n = nome.clone().unwrap_or_default();
        crate::email::enviar(&para, &format!("Boas-vindas ao {n}"), &html, crate::email::Remetente { app_id: Some(app_id), app_nome: Some(n.clone()) }).await;
    }
    let mut r = json!({ "appId": app_id, "nome": nome, "documento": documento, "email": email, "message": "Aplicativo criado com sucesso" });
    if let Some(a) = admin_email {
        r["adminEmail"] = json!(a);
    }
    Ok((StatusCode::CREATED, Json(r)))
}

/// PATCH /admin/apps/:id/status
pub async fn status_do_app(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    let status = c.get("status").and_then(|s| s.as_str()).filter(|s| matches!(*s, "ativo" | "inativo"));
    let Some(status) = status else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "Status deve ser 'ativo' ou 'inativo'." }))) };
    let Some(n) = id_js(&id) else { return Err(erro_interno()) };
    let r = sqlx::query("UPDATE aplicativos SET status = $1 WHERE id = $2 RETURNING id").bind(status).bind(n).fetch_optional(&e.pg).await.map_err(|x| log_e_500("AppController] toggleAppStatus", x))?;
    if r.is_none() {
        return Err(resp(StatusCode::NOT_FOUND, json!({ "error": "Aplicativo não encontrada" })));
    }
    let l = app_depois(&e.pg, n).await.map_err(|x| log_e_500("AppController] toggleAppStatus", x))?.ok_or_else(erro_interno)?;
    Ok(Json(json!({ "message": format!("Status atualizado para {status}."), "app": Value::Object(app_camel(&l)) })))
}

/// DELETE /admin/apps/:id
pub async fn apagar_app(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    let Some(n) = id_js(&id) else { return Err(erro_interno()) };
    let r = sqlx::query("DELETE FROM aplicativos WHERE id = $1 RETURNING id").bind(n).fetch_optional(&e.pg).await.map_err(|x| log_e_500("AppController] deleteApp", x))?;
    if r.is_none() {
        return Err(resp(StatusCode::NOT_FOUND, json!({ "error": "Aplicativo não encontrada" })));
    }
    Ok(Json(json!({ "message": "Aplicativo removida com sucesso." })))
}

fn direcao(c: &Value) -> Option<&str> {
    c.get("direcao").and_then(|d| d.as_str()).filter(|d| matches!(*d, "cima" | "baixo"))
}

/// Troca `id` de lugar com o vizinho; `false` quando já está na ponta.
fn trocar_com_vizinho(ids: &mut [i32], id: i32, d: &str) -> bool {
    let Some(i) = ids.iter().position(|x| *x == id) else { return false };
    let j = if d == "cima" { i.checked_sub(1) } else { Some(i + 1) };
    match j.filter(|j| *j < ids.len()) {
        Some(j) => {
            ids.swap(i, j);
            true
        }
        None => false,
    }
}

/// Próxima posição livre no fim do grupo de apps (max(ordem)+1, ou 1 se vazio).
async fn proxima_ordem_do_grupo<'c, E>(ex: E, categoria: Option<i32>) -> Result<i32, sqlx::Error>
where
    E: sqlx::Executor<'c, Database = Postgres>,
{
    let m: i32 = sqlx::query_scalar("SELECT coalesce(max(ordem), 0)::int FROM aplicativos WHERE categoria_id IS NOT DISTINCT FROM $1").bind(categoria).fetch_one(ex).await?;
    Ok(m + 1)
}

/// PATCH /admin/apps/:id/mover `{ direcao }` — uma posição dentro da categoria.
pub async fn mover_app(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    let Some(d) = direcao(&c) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "message": "direcao deve ser 'cima' ou 'baixo'." }))) };
    let Some(n) = id_js(&id) else { return Err(resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "message": "Erro interno ao mover app." }))) };
    let falha = |x: sqlx::Error| {
        eprintln!("[AppController] moverApp: {x}");
        resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "message": "Erro interno ao mover app." }))
    };
    let alvo: Option<Option<i32>> = sqlx::query_scalar("SELECT categoria_id FROM aplicativos WHERE id = $1").bind(n).fetch_optional(&e.pg).await.map_err(falha)?;
    let Some(grupo) = alvo else { return Err(resp(StatusCode::NOT_FOUND, json!({ "message": "Aplicativo não encontrada." }))) };
    let mut tx = e.pg.begin().await.map_err(falha)?;
    let mut ids: Vec<i32> = sqlx::query_scalar("SELECT id FROM aplicativos WHERE categoria_id IS NOT DISTINCT FROM $1 ORDER BY ordem ASC, id ASC").bind(grupo).fetch_all(&mut *tx).await.map_err(falha)?;
    let moveu = trocar_com_vizinho(&mut ids, n, d);
    if moveu {
        for (i, id) in ids.iter().enumerate() {
            sqlx::query("UPDATE aplicativos SET ordem = $1 WHERE id = $2").bind(i as i32 + 1).bind(id).execute(&mut *tx).await.map_err(falha)?;
        }
    }
    tx.commit().await.map_err(falha)?;
    Ok(Json(json!({ "moveu": moveu })))
}

/// PUT /admin/apps/:id
pub async fn atualizar_app(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    let interno = |x: &dyn std::fmt::Display| {
        eprintln!("[AppController] updateApp: {x}");
        resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "message": "Erro interno ao atualizar app." }))
    };
    let Some(n) = id_js(&id) else { return Err(interno(&"id ilegível")) };
    let mut campos: Vec<(&'static str, Option<String>)> = Vec::new();
    let mut cofre: Option<bool> = None;
    let ruim = |_: ()| interno(&"valor que não cabe na coluna");
    for (chave, coluna) in [("nome", "nome"), ("email", "email"), ("documento", "documento")] {
        if let Some(v) = c.get(chave) {
            campos.push((coluna, texto_de_coluna(v).map_err(ruim)?));
        }
    }
    // `telefone || undefined` no controller: vazio deixa como está.
    if let Some(v) = c.get("telefone").filter(|v| verdadeiro(Some(v))) {
        campos.push(("telefone", ou_nulo(v).map_err(ruim)?));
    }
    if let Some(v) = c.get("logo") {
        campos.push(("logo", ou_nulo(v).map_err(ruim)?));
    }
    if let Some(v) = c.get("bot_url") {
        campos.push(("bot_url", url_base(v).map_err(ruim)?));
    }
    if let Some(v) = c.get("platform_url") {
        campos.push(("platform_url", url_base(v).map_err(ruim)?));
    }
    if let Some(Value::Bool(b)) = c.get("cofre_liberado") {
        cofre = Some(*b);
    }
    let mut categoria: Option<Option<i32>> = None;
    let mut ordem: Option<i32> = None;
    if c.get("categoria_id").is_some() {
        let atual: Option<Option<i32>> = sqlx::query_scalar("SELECT categoria_id FROM aplicativos WHERE id = $1").bind(n).fetch_optional(&e.pg).await.map_err(|x| interno(&x))?;
        let Some(atual) = atual else { return Err(resp(StatusCode::NOT_FOUND, json!({ "message": "Aplicativo não encontrada." }))) };
        let nova = categoria_ou_nulo(c.get("categoria_id"));
        if nova != atual {
            if let Some(nc) = nova {
                let existe: Option<i32> = sqlx::query_scalar("SELECT id FROM categorias WHERE id = $1").bind(nc).fetch_optional(&e.pg).await.map_err(|x| interno(&x))?;
                if existe.is_none() {
                    return Err(resp(StatusCode::UNPROCESSABLE_ENTITY, json!({ "message": "Categoria não encontrada." })));
                }
            }
            categoria = Some(nova);
            ordem = Some(proxima_ordem_do_grupo(&e.pg, nova).await.map_err(|x| interno(&x))?);
        }
    }
    if campos.is_empty() && cofre.is_none() && categoria.is_none() {
        return Ok(Json(Value::Null));
    }
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new("UPDATE aplicativos SET ");
    let mut sep = q.separated(", ");
    for (col, v) in &campos {
        sep.push(format!("{col} = ")).push_bind_unseparated(v.clone());
    }
    if let Some(v) = cofre {
        sep.push("cofre_liberado = ").push_bind_unseparated(v);
    }
    if let (Some(cat), Some(o)) = (categoria, ordem) {
        sep.push("categoria_id = ").push_bind_unseparated(cat);
        sep.push("ordem = ").push_bind_unseparated(o);
    }
    q.push(" WHERE id = ").push_bind(n).push(" RETURNING id");
    match q.build().fetch_optional(&e.pg).await {
        Ok(Some(_)) => {}
        Ok(None) => return Err(resp(StatusCode::NOT_FOUND, json!({ "message": "Aplicativo não encontrada." }))),
        Err(x) if x.as_database_error().and_then(|d| d.code().map(|c| c == "23505")).unwrap_or(false) => {
            return Err(resp(StatusCode::CONFLICT, json!({ "error": "Conflito de Dados", "message": "Documento (CNPJ) ou E-mail já estão em uso por outra app." })));
        }
        Err(x) => return Err(interno(&x)),
    }
    let l = app_depois(&e.pg, n).await.map_err(|x| interno(&x))?.ok_or_else(|| interno(&"app sumiu"))?;
    Ok(Json(Value::Object(app_camel(&l))))
}

// ------------------------------------------------------------------ categorias

fn nome_de_categoria(v: Option<&Value>) -> Result<String, ApiErro> {
    let n = js_texto(v).trim().to_string();
    let r = |m: &str| resp(StatusCode::BAD_REQUEST, json!({ "message": m }));
    if n.is_empty() {
        return Err(r("Nome da categoria é obrigatório."));
    }
    if n.encode_utf16().count() > 100 {
        return Err(r("Nome da categoria: no máximo 100 caracteres."));
    }
    Ok(n)
}

pub fn js_texto(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(_) => "[object Object]".into(),
    }
}

fn categoria_camel(l: &PgRow) -> Value {
    json!({ "id": l.get::<i32, _>("id"), "nome": l.get::<String, _>("nome"), "ordem": l.get::<i32, _>("ordem"), "criadoEm": l.get::<Option<String>, _>("criado_em") })
}

fn erro_categoria(x: sqlx::Error, acao: &str) -> ApiErro {
    if x.as_database_error().and_then(|d| d.code().map(|c| c == "23505")).unwrap_or(false) {
        return resp(StatusCode::CONFLICT, json!({ "error": "Conflito de Dados", "message": "Já existe uma categoria com esse nome." }));
    }
    eprintln!("[CategoriaController] {acao}: {x}");
    resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "message": "Erro Interno" }))
}

/// GET /admin/categorias
pub async fn listar_categorias(State(e): State<Estado>, esc: Escopo) -> Result<Json<Value>, ApiErro> {
    let falha = |x: sqlx::Error| {
        eprintln!("[CategoriaController] listar: {x}");
        resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "message": "Erro Interno" }))
    };
    let l = sqlx::query(&format!(
        "SELECT c.id, c.nome, c.ordem, {} AS criado_em, (SELECT count(*) FROM aplicativos a WHERE a.categoria_id = c.id) AS total_apps,
                coalesce((SELECT array_agg(u.nome ORDER BY o.criado_em) FROM admins_organizacao o JOIN usuarios u ON u.id = o.usuario_id WHERE o.categoria_id = c.id), '{{}}') AS admins
         FROM categorias c ORDER BY c.ordem ASC, c.id ASC",
        iso("c.criado_em")
    ))
    .fetch_all(&e.pg)
    .await
    .map_err(falha)?;
    let v = l
        .iter()
        .filter(|r| esc.master || esc.categorias.contains(&r.get::<i32, _>("id")))
        .map(|r| {
            let admins: Vec<String> = r.get("admins");
            json!({ "id": r.get::<i32, _>("id"), "nome": r.get::<String, _>("nome"), "ordem": r.get::<i32, _>("ordem"), "criado_em": r.get::<Option<String>, _>("criado_em"),
                    "total_apps": r.get::<i64, _>("total_apps"), "total_admins": admins.len(), "admins_nomes": admins })
        })
        .collect();
    Ok(Json(Value::Array(v)))
}

/// POST /admin/categorias `{ nome }`
pub async fn criar_categoria(State(e): State<Estado>, _m: SoMaster, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    let nome = nome_de_categoria(corpo(&b).get("nome"))?;
    let l = sqlx::query(&format!(
        "INSERT INTO categorias (nome, ordem) VALUES ($1, (SELECT coalesce(max(ordem), 0) + 1 FROM categorias)) RETURNING id, nome, ordem, {} AS criado_em",
        iso("criado_em")
    ))
    .bind(&nome)
    .fetch_one(&e.pg)
    .await
    .map_err(|x| erro_categoria(x, "criar"))?;
    let mut v = categoria_camel(&l);
    v["total_apps"] = json!(0);
    Ok((StatusCode::CREATED, Json(v)))
}

fn categoria_nao_encontrada() -> ApiErro {
    resp(StatusCode::NOT_FOUND, json!({ "message": "Categoria não encontrada." }))
}

/// PUT /admin/categorias/:id `{ nome }`
pub async fn renomear_categoria(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let nome = nome_de_categoria(corpo(&b).get("nome"))?;
    let Some(n) = id_js(&id) else { return Err(erro_categoria_id()) };
    let l = sqlx::query(&format!("UPDATE categorias SET nome = $1 WHERE id = $2 RETURNING id, nome, ordem, {} AS criado_em", iso("criado_em")))
        .bind(&nome)
        .bind(n)
        .fetch_optional(&e.pg)
        .await
        .map_err(|x| erro_categoria(x, "renomear"))?;
    l.map(|l| Json(categoria_camel(&l))).ok_or_else(categoria_nao_encontrada)
}

fn erro_categoria_id() -> ApiErro {
    resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "message": "Erro Interno" }))
}

/// DELETE /admin/categorias/:id — os apps do grupo voltam para "Sem categoria", no fim dela, na ordem que tinham.
pub async fn apagar_categoria(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    let Some(n) = id_js(&id) else { return Err(erro_categoria_id()) };
    let falha = |x: sqlx::Error| erro_categoria(x, "apagar");
    let mut tx = e.pg.begin().await.map_err(falha)?;
    let existe: Option<i32> = sqlx::query_scalar("SELECT id FROM categorias WHERE id = $1").bind(n).fetch_optional(&mut *tx).await.map_err(falha)?;
    if existe.is_none() {
        return Err(categoria_nao_encontrada());
    }
    let orfaos: Vec<i32> = sqlx::query_scalar("SELECT id FROM aplicativos WHERE categoria_id = $1 ORDER BY ordem ASC, id ASC").bind(n).fetch_all(&mut *tx).await.map_err(falha)?;
    let mut ordem = proxima_ordem_do_grupo(&mut *tx, None).await.map_err(falha)?;
    for app in orfaos {
        sqlx::query("UPDATE aplicativos SET categoria_id = NULL, ordem = $1 WHERE id = $2").bind(ordem).bind(app).execute(&mut *tx).await.map_err(falha)?;
        ordem += 1;
    }
    sqlx::query("DELETE FROM categorias WHERE id = $1").bind(n).execute(&mut *tx).await.map_err(falha)?;
    tx.commit().await.map_err(falha)?;
    Ok(Json(json!({ "message": "Categoria removida. Os apps dela voltaram para \"Sem categoria\"." })))
}

/// PATCH /admin/categorias/:id/mover `{ direcao }`
pub async fn mover_categoria(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    let Some(d) = direcao(&c) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "message": "direcao deve ser 'cima' ou 'baixo'." }))) };
    let Some(n) = id_js(&id) else { return Err(categoria_nao_encontrada()) };
    let falha = |x: sqlx::Error| erro_categoria(x, "mover");
    let mut tx = e.pg.begin().await.map_err(falha)?;
    let mut ids: Vec<i32> = sqlx::query_scalar("SELECT id FROM categorias ORDER BY ordem ASC, id ASC").fetch_all(&mut *tx).await.map_err(falha)?;
    if !ids.contains(&n) {
        return Err(categoria_nao_encontrada());
    }
    let moveu = trocar_com_vizinho(&mut ids, n, d);
    if moveu {
        for (i, id) in ids.iter().enumerate() {
            sqlx::query("UPDATE categorias SET ordem = $1 WHERE id = $2").bind(i as i32 + 1).bind(id).execute(&mut *tx).await.map_err(falha)?;
        }
    }
    tx.commit().await.map_err(falha)?;
    Ok(Json(json!({ "moveu": moveu })))
}

// ------------------------------------------------------------------ eu

/// GET /admin/eu — quem está no painel e de quais organizações cuida.
pub async fn eu(State(e): State<Estado>, esc: Escopo) -> Result<Json<Value>, ApiErro> {
    let l = sqlx::query("SELECT id, nome FROM categorias ORDER BY ordem ASC, id ASC").fetch_all(&e.pg).await.map_err(|x| log_e_500("OrganizacaoController] eu", x))?;
    let orgs: Vec<Value> = l.iter().filter(|r| esc.master || esc.categorias.contains(&r.get::<i32, _>("id"))).map(|r| json!({ "id": r.get::<i32, _>("id"), "nome": r.get::<String, _>("nome") })).collect();
    Ok(Json(json!({
        "master": esc.master,
        "nome": if esc.master { "Master".to_string() } else { esc.nome.clone().unwrap_or_default() },
        "email": if esc.master { "master".to_string() } else { esc.email.clone().unwrap_or_default() },
        "organizacoes": orgs,
    })))
}

// ------------------------------------------------------------------ usuários (lista, edição, estado)

const COLUNAS_USUARIO: &str = "u.id, u.app_id, u.nome, u.email, u.telefone, n.nome AS role, u.status, f.ativo AS f_ativo, f.obrigatorio AS f_obrigatorio";
const JUNTAS_USUARIO: &str = "FROM usuarios u LEFT JOIN niveis_acesso n ON n.id = u.nivel_acesso_id LEFT JOIN usuarios_2fa f ON f.usuario_id = u.id";

fn usuario_da_lista(l: &PgRow) -> Value {
    json!({
        "id": l.get::<i32, _>("id"), "app_id": l.get::<Option<i32>, _>("app_id"), "nome": l.get::<String, _>("nome"), "email": l.get::<String, _>("email"),
        "telefone": l.get::<Option<String>, _>("telefone"), "role": l.get::<Option<String>, _>("role"), "status": l.get::<Option<String>, _>("status"),
        "dois_fatores": { "ativo": l.get::<Option<bool>, _>("f_ativo").unwrap_or(false), "obrigatorio": l.get::<Option<bool>, _>("f_obrigatorio").unwrap_or(false) },
    })
}

/// GET /admin/users — todos os usuários de todos os apps.
pub async fn todos_os_usuarios(State(e): State<Estado>, _m: SoMaster) -> Result<Json<Value>, ApiErro> {
    let l = sqlx::query(&format!("SELECT {COLUNAS_USUARIO} {JUNTAS_USUARIO} ORDER BY u.id")).fetch_all(&e.pg).await.map_err(|x| log_e_500("UserController] getAllUsers", x))?;
    Ok(Json(Value::Array(l.iter().map(usuario_da_lista).collect())))
}

/// GET /admin/apps/:id/users
pub async fn usuarios_do_app(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_app(&e.pg, &esc, id_js(&id)).await?;
    let Some(n) = id_js(&id) else { return Err(erro_interno()) };
    let l = sqlx::query(&format!("SELECT {COLUNAS_USUARIO} {JUNTAS_USUARIO} WHERE u.app_id = $1 ORDER BY u.id")).bind(n).fetch_all(&e.pg).await.map_err(|x| log_e_500("UserController] getUsersByApp", x))?;
    Ok(Json(Value::Array(l.iter().map(usuario_da_lista).collect())))
}

/// A linha do usuário como o drizzle a devolve, sem o hash da senha.
fn usuario_camel(l: &PgRow) -> Value {
    json!({
        "id": l.get::<i32, _>("id"), "appId": l.get::<Option<i32>, _>("app_id"), "nivelAcessoId": l.get::<Option<i32>, _>("nivel_acesso_id"), "nome": l.get::<String, _>("nome"),
        "email": l.get::<String, _>("email"), "telefone": l.get::<Option<String>, _>("telefone"), "status": l.get::<Option<String>, _>("status"),
        "ultimoAcesso": l.get::<Option<String>, _>("ultimo_acesso"), "dataCadastro": l.get::<Option<String>, _>("data_cadastro"), "dataAtualizacao": l.get::<Option<String>, _>("data_atualizacao"),
    })
}

fn colunas_usuario_camel() -> String {
    format!("id, app_id, nivel_acesso_id, nome, email, telefone, status, {} AS ultimo_acesso, {} AS data_cadastro, {} AS data_atualizacao", iso("ultimo_acesso"), iso("data_cadastro"), iso("data_atualizacao"))
}

/// PUT /admin/users/:id `{ nome, email, password, telefone, role }`
pub async fn atualizar_usuario(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let c = corpo(&b);
    let interno = |x: &dyn std::fmt::Display| {
        eprintln!("[UserController] updateUser: {x}");
        resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "message": "Erro interno ao atualizar usuário." }))
    };
    let nao_encontrado = || resp(StatusCode::NOT_FOUND, json!({ "message": "Usuário não encontrado." }));
    let Some(n) = id_js(&id) else { return Err(interno(&"id ilegível")) };
    let email = c.get("email").filter(|v| verdadeiro(Some(v))).map(|v| js_texto(Some(v)));
    if let Some(em) = &email {
        let atual: Option<Option<i32>> = sqlx::query_scalar("SELECT app_id FROM usuarios WHERE id = $1").bind(n).fetch_optional(&e.pg).await.map_err(|x| interno(&x))?;
        let Some(app) = atual else { return Err(nao_encontrado()) };
        let outro: Option<i32> = sqlx::query_scalar("SELECT id FROM usuarios WHERE email = $1 AND app_id IS NOT DISTINCT FROM $2 AND id <> $3 LIMIT 1").bind(em).bind(app).bind(n).fetch_optional(&e.pg).await.map_err(|x| interno(&x))?;
        if outro.is_some() {
            return Err(resp(StatusCode::CONFLICT, json!({ "error": "Conflito de Dados", "message": "E-mail já está em uso por outro usuário neste aplicativo." })));
        }
    }
    let mut campos: Vec<(&'static str, Option<String>)> = Vec::new();
    if let Some(v) = c.get("nome") {
        campos.push(("nome", texto_de_coluna(v).map_err(|_| interno(&"nome"))?));
    }
    if let Some(v) = c.get("email") {
        campos.push(("email", texto_de_coluna(v).map_err(|_| interno(&"email"))?));
    }
    if let Some(v) = c.get("telefone") {
        campos.push(("telefone", ou_nulo(v).map_err(|_| interno(&"telefone"))?));
    }
    if let Some(p) = c.get("password").filter(|v| verdadeiro(Some(v))).map(|v| js_texto(Some(v))).filter(|p| !p.trim().is_empty()) {
        let hash = bcrypt::hash(&p, 10).map_err(|x| interno(&x))?;
        campos.push(("senha_hash", Some(hash)));
    }
    let mut nivel: Option<i32> = None;
    if let Some(r) = c.get("role").filter(|v| verdadeiro(Some(v))).map(|v| js_texto(Some(v))) {
        let id_nivel: Option<i32> = sqlx::query_scalar("SELECT id FROM niveis_acesso WHERE nome = $1 LIMIT 1").bind(&r).fetch_optional(&e.pg).await.map_err(|x| interno(&x))?;
        // O código VALIDATION não tem tratamento no controller: cai no 500 genérico, como na Node.
        nivel = Some(id_nivel.ok_or_else(|| interno(&format!("Nível de acesso '{r}' inválido.")))?);
    }
    if campos.is_empty() && nivel.is_none() {
        return Ok(Json(Value::Null));
    }
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new("UPDATE usuarios SET ");
    let mut sep = q.separated(", ");
    for (col, v) in &campos {
        sep.push(format!("{col} = ")).push_bind_unseparated(v.clone());
    }
    if let Some(nv) = nivel {
        sep.push("nivel_acesso_id = ").push_bind_unseparated(nv);
    }
    q.push(" WHERE id = ").push_bind(n).push(format!(" RETURNING {}", colunas_usuario_camel()));
    match q.build().fetch_optional(&e.pg).await {
        Ok(Some(l)) => Ok(Json(usuario_camel(&l))),
        Ok(None) => Err(nao_encontrado()),
        Err(x) => Err(interno(&x)),
    }
}

/// PATCH /admin/users/:id/status `{ status }`
pub async fn estado_do_usuario(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let c = corpo(&b);
    let status = c.get("status").and_then(|s| s.as_str()).filter(|s| matches!(*s, "ativo" | "inativo" | "bloqueado"));
    let Some(status) = status else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "Status deve ser 'ativo', 'inativo' ou 'bloqueado'." }))) };
    let Some(n) = id_js(&id) else { return Err(erro_interno()) };
    let l = sqlx::query(&format!("UPDATE usuarios SET status = $1 WHERE id = $2 RETURNING {}", colunas_usuario_camel())).bind(status).bind(n).fetch_optional(&e.pg).await.map_err(|x| log_e_500("UserController] toggleUserStatus", x))?;
    match l {
        Some(l) => Ok(Json(json!({ "message": format!("Status atualizado para {status}."), "user": usuario_camel(&l) }))),
        None => Err(resp(StatusCode::NOT_FOUND, json!({ "error": "Usuário não encontrado" }))),
    }
}

/// DELETE /admin/users/:id
pub async fn remover_usuario(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let Some(n) = id_js(&id) else { return Err(erro_interno()) };
    match sqlx::query("DELETE FROM usuarios WHERE id = $1 RETURNING id").bind(n).fetch_optional(&e.pg).await {
        Ok(Some(_)) => Ok(Json(json!({ "message": "Usuário removido." }))),
        Ok(None) => Err(resp(StatusCode::NOT_FOUND, json!({ "error": "Não encontrado" }))),
        Err(x) => Err(log_e_500("UserController] removeUser", x)),
    }
}

/// POST /admin/users/:id/reset-2fa — descarta o autenticador da conta; a exigência continua e as sessões em curso caem.
pub async fn reiniciar_2fa(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let falha = |x: sqlx::Error| {
        eprintln!("[UserController] resetTwoFactor (ID: {id}): {x}");
        resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno", "message": "Falha ao reiniciar o 2FA do usuário." }))
    };
    let Some(n) = id_js(&id) else { return Err(falha(sqlx::Error::RowNotFound)) };
    let existe: Option<i32> = sqlx::query_scalar("SELECT id FROM usuarios WHERE id = $1").bind(n).fetch_optional(&e.pg).await.map_err(falha)?;
    if existe.is_none() {
        return Err(resp(StatusCode::NOT_FOUND, json!({ "message": "Usuário não encontrado." })));
    }
    let mut tx = e.pg.begin().await.map_err(falha)?;
    // Aparelhos registrados perdem a chave de confiança: o autenticador novo vale uma vez em cada aparelho de novo.
    sqlx::query("UPDATE usuarios_aparelho SET confianca_hash = NULL WHERE usuario_id = $1").bind(n).execute(&mut *tx).await.map_err(falha)?;
    let atualizou = sqlx::query(
        "UPDATE usuarios_2fa SET secret_cifrado = NULL, ativo = false, obrigatorio = true, ultimo_step = NULL, confirmado_em = NULL, sessoes_validas_desde = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1",
    )
    .bind(n)
    .execute(&mut *tx)
    .await
    .map_err(falha)?;
    if atualizou.rows_affected() == 0 {
        sqlx::query("INSERT INTO usuarios_2fa (usuario_id, secret_cifrado, ativo, obrigatorio, sessoes_validas_desde) VALUES ($1, NULL, false, true, (now() AT TIME ZONE 'utc'))").bind(n).execute(&mut *tx).await.map_err(falha)?;
    } else {
        sqlx::query("DELETE FROM usuarios_2fa_backup_codes WHERE usuario_id = $1").bind(n).execute(&mut *tx).await.map_err(falha)?;
    }
    // Quem perdeu o celular perdeu junto a biometria dele; as entradas pelo cofre caem junto.
    sqlx::query("UPDATE usuarios_passkeys SET revogada_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND revogada_em IS NULL").bind(n).execute(&mut *tx).await.map_err(falha)?;
    sqlx::query("UPDATE cofre_entradas SET revogada_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND revogada_em IS NULL").bind(n).execute(&mut *tx).await.map_err(falha)?;
    tx.commit().await.map_err(falha)?;
    Ok(Json(json!({
        "message": "2FA reiniciado. O usuário vai configurar um autenticador novo no próximo login.",
        "ativo": false, "obrigatorio": true, "sessoesAnterioresInvalidadas": true,
    })))
}

#[allow(dead_code)]
fn _usa(_: Dom, _: Query<HashMap<String, String>>) {}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn id_js_imita_number() {
        assert_eq!(id_js("12"), Some(12));
        assert_eq!(id_js(" 7 "), Some(7));
        assert_eq!(id_js("1e2"), Some(100));
        assert_eq!(id_js(""), Some(0));
        assert_eq!(id_js("abc"), None);
        assert_eq!(id_js("1.5"), None);
        assert_eq!(id_js("99999999999"), None);
    }

    #[test]
    fn trocar_com_vizinho_so_na_ponta_nao_move() {
        let mut v = [1, 2, 3];
        assert!(trocar_com_vizinho(&mut v, 2, "cima"));
        assert_eq!(v, [2, 1, 3]);
        assert!(!trocar_com_vizinho(&mut v, 2, "cima"));
        assert!(!trocar_com_vizinho(&mut v, 3, "baixo"));
        assert!(!trocar_com_vizinho(&mut v, 9, "baixo"));
    }

    #[test]
    fn categoria_ou_nulo_normaliza() {
        assert_eq!(categoria_ou_nulo(Some(&json!(""))), None);
        assert_eq!(categoria_ou_nulo(Some(&json!(0))), None);
        assert_eq!(categoria_ou_nulo(Some(&json!("5"))), Some(5));
        assert_eq!(categoria_ou_nulo(Some(&json!(null))), None);
        assert_eq!(categoria_ou_nulo(None), None);
    }

    #[test]
    fn url_base_tira_barras_do_fim() {
        assert_eq!(url_base(&json!(" https://a.b/// ")).unwrap(), Some("https://a.b".into()));
        assert_eq!(url_base(&json!("  ")).unwrap(), None);
    }
}
