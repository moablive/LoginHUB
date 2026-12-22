//! Login por e-mail e senha, sessão (emitir, renovar, encerrar, piso), delegação para o bot e link de senha: porte do
//! `AuthController` e do `AuthService`.
//!
//! Portado aqui: o login da conta de e-mail (senha + 2FA TOTP/recuperação), a sessão master, refresh, logout, piso de sessão,
//! delegação e setup-password. Ainda NÃO portado e respondendo 501 (`Dom::nao_portado`): conta de CPF (vagas, liberação,
//! confiança, QR), código de artista, código de login por e-mail e o desafio por e-mail, que dependem de aparelhos e do
//! envio de e-mail (fases 4b, 4c e 7 do MIGRACAO.md).

use crate::{
    aparelho::{self, eh_conta_de_cpf, AparelhoDoLogin},
    auth::hex,
    bloqueio,
    doisfatores,
    erro::{resposta_nao_portado, ApiErro, Dom},
    jwt::{self, mapa},
    limite,
    principal::{impressao_da_chave, MASTER_LOGIN_EMAIL, MASTER_SUB},
    Estado,
};
use axum::{
    body::Bytes,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::net::SocketAddr;

const CHALLENGE_TTL_SEGUNDOS: i64 = 300;
const SESSAO_TTL_SEGUNDOS: i64 = 86_400;
const GRACE_SEGUNDOS: i64 = 7 * 24 * 60 * 60;

// ------------------------------------------------------------------ utilidades

/// Corpo JSON como o Express o entrega: ausente ou ilegível vira `{}` (os campos que faltam respondem 400 depois).
pub fn corpo(b: &Bytes) -> Value {
    match serde_json::from_slice::<Value>(b) {
        Ok(v @ Value::Object(_)) => v,
        _ => json!({}),
    }
}

/// O valor, se for "verdadeiro" no JavaScript, como texto (`String(v)`): texto não vazio, número diferente de zero, `true`.
pub fn texto_se_verdade(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) if n.as_f64().map(|f| f != 0.0).unwrap_or(true) => Some(n.to_string()),
        Value::Bool(true) => Some("true".into()),
        _ => None,
    }
}

/// `Number(v)` do JavaScript para o que chega do cliente; `None` quando dá `NaN`.
fn numero_js(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) if s.trim().is_empty() => Some(0.0),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Null => Some(0.0),
        _ => None,
    }
}

/// `Number(v) || 0` (id do app que o cliente informa; ilegível ou zero vira 0).
fn app_id_ou_zero(v: Option<&Value>) -> i32 {
    v.and_then(numero_js).map(|f| f as i64).and_then(|n| i32::try_from(n).ok()).unwrap_or(0)
}

/// IP de quem tenta entrar (`ipDoCliente`): `cf-connecting-ip`, `x-real-ip`, primeiro do `x-forwarded-for`, por fim o do socket.
pub fn ip_do_cliente(h: &HeaderMap, peer: SocketAddr) -> String {
    let cab = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let ip = cab("cf-connecting-ip")
        .or_else(|| cab("x-real-ip"))
        .or_else(|| cab("x-forwarded-for").and_then(|v| v.split(',').next().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())))
        .unwrap_or_else(|| peer.ip().to_string());
    ip.trim_start_matches("::ffff:").chars().take(64).collect()
}

fn igual(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Resposta de quem está na lista negra: o mesmo aviso para o atacante e para o funcionário que errou a senha.
pub fn responder_bloqueado() -> ApiErro {
    ApiErro::Resposta(StatusCode::LOCKED, json!({ "error": "ACESSO_BLOQUEADO", "message": "Acesso bloqueado após muitas tentativas. Fale com o escritório para liberar." }))
}

/// Um aparelho por conta de CPF: 409, com o nome do aparelho que ocupa a vaga.
pub fn responder_aparelho(d: &Dom) -> ApiErro {
    if d.codigo == "APARELHO_DESCONHECIDO" {
        return ApiErro::Resposta(StatusCode::CONFLICT, json!({ "error": "APARELHO_DESCONHECIDO", "message": "Atualize o aplicativo para entrar (toque em \"Reload\" ou feche e abra de novo)." }));
    }
    let nome = d.extra.as_ref().and_then(|e| e.get("aparelhoNome")).and_then(|v| v.as_str());
    let tipo = d.extra.as_ref().and_then(|e| e.get("tipo")).and_then(|v| v.as_str());
    let onde = nome.map(|n| format!(" ({n})")).unwrap_or_default();
    let vaga = match tipo {
        Some("computador") => "computador",
        Some("celular") => "celular",
        Some("celular2") => "segundo celular",
        Some("telegram") => "Telegram",
        Some("cofre") => "navegador (cofre do LoginHUB)",
        _ => "aparelho",
    };
    ApiErro::Resposta(
        StatusCode::CONFLICT,
        json!({ "error": "APARELHO_EM_USO", "aparelhoNome": nome, "tipo": tipo, "message": format!("Este CPF já está conectado em outro {vaga}{onde}. Saia nele ou peça ao escritório para liberar.") }),
    )
}

fn segredo(e: &Estado) -> Result<&str, Dom> {
    e.jwt_secret.as_deref().ok_or_else(|| {
        eprintln!("JWT_SECRET missing in .env");
        Dom::novo("ERRO_INTERNO")
    })
}

fn bearer(h: &HeaderMap) -> Option<String> {
    let v = h.get("authorization")?.to_str().ok()?;
    let partes: Vec<&str> = v.split(' ').collect();
    (partes.len() == 2 && !partes[1].is_empty()).then(|| partes[1].to_string())
}

// ------------------------------------------------------------------ contas

/// A conta com o app e o nível de acesso, como o login a lê.
#[derive(Clone)]
pub struct Usuario {
    pub id: i32,
    pub nome: String,
    pub email: String,
    pub senha_hash: String,
    pub app_id: Option<i32>,
    pub app_nome: String,
    pub app_status: Option<String>,
    pub usa_login_hub: bool,
    pub aparelho_confiavel: bool,
    pub liberacao_aparelho: bool,
    pub status: Option<String>,
    pub role_nome: Option<String>,
}

const SELECT_USUARIO: &str = "SELECT u.id, u.nome, u.email, u.senha_hash, u.app_id, a.nome AS app_nome, a.status AS app_status, a.usa_login_hub,
        a.aparelho_confiavel, a.liberacao_aparelho, u.status, n.nome AS role_nome
    FROM usuarios u JOIN aplicativos a ON a.id = u.app_id JOIN niveis_acesso n ON n.id = u.nivel_acesso_id";

fn usuario_da_linha(l: &sqlx::postgres::PgRow) -> Usuario {
    Usuario {
        id: l.get("id"),
        nome: l.get("nome"),
        email: l.get("email"),
        senha_hash: l.get("senha_hash"),
        app_id: l.get("app_id"),
        app_nome: l.get("app_nome"),
        app_status: l.get("app_status"),
        usa_login_hub: l.get("usa_login_hub"),
        aparelho_confiavel: l.get("aparelho_confiavel"),
        liberacao_aparelho: l.get("liberacao_aparelho"),
        status: l.get("status"),
        role_nome: l.get("role_nome"),
    }
}

async fn usuario_por_id(e: &Estado, id: i32) -> Result<Option<Usuario>, Dom> {
    let l = sqlx::query(&format!("{SELECT_USUARIO} WHERE u.id = $1")).bind(id).fetch_optional(&e.pg).await?;
    Ok(l.as_ref().map(usuario_da_linha))
}

fn id_numerico(v: Option<&Value>) -> Option<i32> {
    let v = v?;
    let n = v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))?;
    i32::try_from(n).ok()
}

/// App que só aceita o código de artista (db/034): senha, código de e-mail e link de senha não valem para ele.
async fn exige_codigo(e: &Estado, app_id: Option<i32>) -> Result<bool, Dom> {
    let Some(id) = app_id.filter(|i| *i > 0) else { return Ok(false) };
    let v: Option<bool> = sqlx::query_scalar("SELECT login_por_codigo FROM aplicativos WHERE id = $1").bind(id).fetch_optional(&e.pg).await?;
    Ok(v.unwrap_or(false))
}

// ------------------------------------------------------------------ sessão

fn resposta_da_sessao(u: &Usuario, token: String, ttl: i64) -> Value {
    json!({
        "token": token,
        "expiresIn": ttl,
        "usuario": { "id": u.id.to_string(), "nome": u.nome, "email": u.email, "role": u.role_nome },
        "app": { "id": u.app_id.map(|i| i.to_string()).unwrap_or_else(|| "0".into()), "nome": u.app_nome, "status": u.app_status.clone().unwrap_or_else(|| "ativo".into()) },
    })
}

/// A sessão do master, emitida pelo login e renovada pelo refresh. Presa à chave vigente pela claim `mk`: trocar a chave derruba todas.
fn emitir_sessao_master(e: &Estado, chave: &str) -> Result<Value, Dom> {
    let claims = mapa(vec![("sub", json!(MASTER_SUB)), ("email", json!(MASTER_LOGIN_EMAIL)), ("app_id", json!("0")), ("role", json!("admin")), ("mk", json!(impressao_da_chave(chave)))]);
    let token = jwt::assinar(segredo(e)?, claims, SESSAO_TTL_SEGUNDOS);
    Ok(json!({
        "token": token,
        "expiresIn": SESSAO_TTL_SEGUNDOS,
        "usuario": { "id": MASTER_SUB, "nome": "Super Admin", "email": MASTER_LOGIN_EMAIL, "role": "admin" },
        "app": { "id": "0", "nome": "LoginHub Central", "status": "ativo" },
    }))
}

/// O JWT de sessão e a marca do último acesso (gravada à parte: o acesso só conta no login completo).
async fn emitir_sessao(e: &Estado, u: &Usuario, ttl: i64, apa: Option<&str>) -> Result<Value, Dom> {
    let (pg, id) = (e.pg.clone(), u.id);
    tokio::spawn(async move {
        if sqlx::query("UPDATE usuarios SET ultimo_acesso = (now() AT TIME ZONE 'utc') WHERE id = $1").bind(id).execute(&pg).await.is_err() {
            eprintln!("[AuthService] Update last_login failed");
        }
    });
    let mut claims = mapa(vec![
        ("sub", json!(u.id.to_string())),
        ("email", json!(u.email)),
        ("app_id", json!(u.app_id.map(|i| i.to_string()).unwrap_or_else(|| "0".into()))),
        ("role", json!(u.role_nome.clone().filter(|r| !r.is_empty()).unwrap_or_else(|| "user".into()))),
    ]);
    if let Some(a) = apa {
        claims.insert("apa".into(), json!(a));
    }
    Ok(resposta_da_sessao(u, jwt::assinar(segredo(e)?, claims, ttl), ttl))
}

/// Sessão para quem já se autenticou por outro meio (o fim do enrolamento do 2FA, que acabou de derrubar o token em uso).
pub async fn emitir_sessao_para_usuario(e: &Estado, usuario: &str) -> Result<Value, Dom> {
    let id: i32 = usuario.parse().map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let u = usuario_por_id(e, id).await?.ok_or(Dom::novo("USUARIO_INVALIDO"))?;
    checar_conta(&u)?;
    if exige_codigo(e, u.app_id).await? {
        return Err(Dom::novo("USE_O_CODIGO"));
    }
    if !u.usa_login_hub {
        return Err(Dom::novo("APP_NAO_AUTENTICA_NO_HUB"));
    }
    emitir_sessao(e, &u, SESSAO_TTL_SEGUNDOS, None).await
}

fn checar_conta(u: &Usuario) -> Result<(), Dom> {
    if u.app_status.as_deref() != Some("ativo") {
        return Err(Dom::novo("APP_BLOQUEADO"));
    }
    if u.status.as_deref() != Some("ativo") {
        return Err(Dom::novo("USUARIO_BLOQUEADO"));
    }
    Ok(())
}

/// Passe de etapa única para a verificação de 2FA. Não abre nenhuma rota.
fn emitir_challenge(e: &Estado, usuario: &str, app_id: &str, aparelho: Option<&AparelhoDoLogin>) -> Result<Value, Dom> {
    let mut claims = mapa(vec![("sub", json!(usuario)), ("app_id", json!(app_id)), ("action", json!("2fa-challenge"))]);
    if let Some(a) = aparelho {
        if let Some(id) = &a.id {
            claims.insert("apa".into(), json!(id));
        }
        if let Some(n) = &a.nome {
            claims.insert("apn".into(), json!(n));
        }
        claims.insert("apt".into(), json!(a.tipo));
    }
    let token = jwt::assinar(segredo(e)?, claims, CHALLENGE_TTL_SEGUNDOS);
    Ok(json!({ "requires2FA": true, "challengeToken": token, "expiresIn": CHALLENGE_TTL_SEGUNDOS, "methods": ["totp", "backup"] }))
}

/// Sessão curta (10 min) só para concluir um enrolamento pendente; o refresh a recusa (tem `action`).
fn emitir_token_de_enrolamento(e: &Estado, u: &Usuario) -> Result<Value, Dom> {
    let claims = mapa(vec![
        ("sub", json!(u.id.to_string())),
        ("email", json!(u.email)),
        ("app_id", json!(u.app_id.map(|i| i.to_string()).unwrap_or_else(|| "0".into()))),
        ("role", json!(u.role_nome.clone().filter(|r| !r.is_empty()).unwrap_or_else(|| "user".into()))),
        ("action", json!("2fa-setup")),
    ]);
    Ok(json!({ "require2FASetup": true, "setupToken": jwt::assinar(segredo(e)?, claims, 600), "expiresIn": 600 }))
}

// ------------------------------------------------------------------ login

pub struct Navegador {
    pub user_agent: Option<String>,
    pub mobile: Option<String>,
    pub telegram: bool,
    pub cofre: bool,
}

/// Do primeiro fator provado em diante: aparelho, 2FA e sessão. Só a conta de e-mail por senha está portada.
async fn concluir_login(e: &Estado, u: &Usuario, dados: &Value, ip: &str, nav: &Navegador) -> Result<Value, Dom> {
    // A vaga sai do navegador que fez o pedido, não do nome que o app manda; Telegram e cofre só com a chave e o Origin já conferidos.
    let nome_do_app = dados.get("aparelho_nome").and_then(|n| n.as_str());
    let tipo = if nav.telegram { "telegram" } else if nav.cofre { "cofre" } else { aparelho::tipo_de(nav.user_agent.as_deref(), nav.mobile.as_deref(), nome_do_app) };
    let ap = aparelho::normalizar(dados.get("aparelho_id"), dados.get("aparelho_nome"), Some(ip), tipo);

    if eh_conta_de_cpf(&u.email) {
        return Err(Dom::nao_portado("login da conta de CPF (vagas, liberação e aprovação por QR)"));
    }
    let app = u.app_id.map(|i| i.to_string()).unwrap_or_else(|| "0".into());
    match doisfatores::estado_do_login(e, u.id).await? {
        "desafio" => emitir_challenge(e, &u.id.to_string(), &app, Some(&ap)),
        "enrolar" => emitir_token_de_enrolamento(e, u),
        // Conta de e-mail sem autenticador prova a caixa de entrada depois da senha: ainda não portado.
        _ => Err(Dom::nao_portado("código de login enviado por e-mail")),
    }
}

async fn bcrypt_confere(senha: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || bcrypt::verify(senha, &hash).unwrap_or(false)).await.unwrap_or(false)
}

async fn id_do_painel(e: &Estado) -> Result<i32, Dom> {
    sqlx::query_scalar("SELECT id FROM aplicativos WHERE painel_do_hub = true LIMIT 1").fetch_optional(&e.pg).await?.ok_or(Dom::novo("PAINEL_AUSENTE"))
}

/// `AuthService.login`: acha a conta pela senha (o mesmo e-mail existe em vários apps), confere o estado e conclui.
async fn autenticar(e: &Estado, c: &Value, email: &str, senha: &str, ip: &str, nav: &Navegador) -> Result<Value, Dom> {
    let app_filtro = match c.get("app_id").filter(|v| texto_se_verdade(Some(v)).is_some()) {
        Some(v) => Some(numero_js(v).ok_or(Dom::novo("ERRO_INTERNO"))? as i32),
        None => None,
    };
    let linhas = match app_filtro {
        Some(app) => sqlx::query(&format!("{SELECT_USUARIO} WHERE u.email = $1 AND u.app_id = $2 ORDER BY u.id")).bind(email).bind(app).fetch_all(&e.pg).await?,
        None => sqlx::query(&format!("{SELECT_USUARIO} WHERE u.email = $1 ORDER BY u.id")).bind(email).fetch_all(&e.pg).await?,
    };
    if let Some(chave) = e.master_key.as_deref() {
        if igual(senha, chave) && email == MASTER_LOGIN_EMAIL {
            return emitir_sessao_master(e, chave);
        }
    }
    if linhas.is_empty() {
        return Err(Dom::novo("CREDENCIAIS_INVALIDAS"));
    }
    // O app certo é aquele cujo hash bate com a senha: o cliente que manda só e-mail e senha continua funcionando.
    let mut acertos = Vec::new();
    for l in &linhas {
        let u = usuario_da_linha(l);
        if bcrypt_confere(senha.to_string(), u.senha_hash.clone()).await {
            acertos.push(u);
        }
    }
    if acertos.is_empty() {
        return Err(Dom::novo("CREDENCIAIS_INVALIDAS"));
    }
    if acertos.len() > 1 {
        let apps: Vec<Value> = {
            let mut v = Vec::new();
            for u in &acertos {
                let logo: Option<String> = sqlx::query_scalar("SELECT logo FROM aplicativos WHERE id = $1").bind(u.app_id).fetch_optional(&e.pg).await?.flatten();
                v.push(json!({ "id": u.app_id.map(|i| i.to_string()).unwrap_or_else(|| "0".into()), "nome": u.app_nome, "logo": logo }));
            }
            v
        };
        return Err(Dom::com("AMBIGUOUS_EMAIL", json!({ "availableApps": apps })));
    }
    let u = &acertos[0];
    checar_conta(u)?;
    if !u.usa_login_hub {
        return Err(Dom::novo("APP_NAO_AUTENTICA_NO_HUB"));
    }
    if exige_codigo(e, u.app_id).await? {
        return Err(Dom::novo("USE_O_CODIGO"));
    }
    concluir_login(e, u, c, ip, nav).await
}

fn chave_do_login(c: &Value, peer: SocketAddr) -> String {
    match c.get("email").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
        Some(email) => format!("e:{}", email.to_lowercase()),
        None => peer.ip().to_string(),
    }
}

/// `x-telegram-key` contra `HUB_TELEGRAM_KEY`: sem a variável (ou curta), a vaga do Telegram fica desligada.
fn chave_telegram_valida(e: &Estado, recebida: &str) -> bool {
    match e.cfg.telegram_key.as_deref() {
        Some(esperada) if esperada.len() >= 32 => Sha256::digest(recebida.as_bytes()) == Sha256::digest(esperada.as_bytes()),
        _ => false,
    }
}

/// O pedido veio da própria tela do hub? Compara o Origin com o endereço público da UI.
fn veio_da_tela_do_hub(e: &Estado, origin: Option<&str>) -> bool {
    fn origem(u: &str) -> Option<String> {
        let (esquema, resto) = u.split_once("://")?;
        Some(format!("{}://{}", esquema.to_lowercase(), resto.split('/').next()?.to_lowercase()))
    }
    match (origin.and_then(origem), origem(&e.cfg.ui_url)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// POST /auth/login
pub async fn login(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let mut c = corpo(&b);
    e.limites.conferir(&limite::LOGIN, &chave_do_login(&c, peer))?;
    let erro_geral = || ApiErro::Resposta(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno", "message": "Erro ao processar login." }));

    // Painel do hub: o tenant é o app do painel, nunca o que o navegador mandar.
    if c.get("painel") == Some(&Value::Bool(true)) {
        let app = id_do_painel(&e).await.map_err(|_| erro_geral())?;
        c["app_id"] = json!(app.to_string());
    }
    let (Some(email), Some(senha)) = (texto_se_verdade(c.get("email")), texto_se_verdade(c.get("password"))) else {
        return Err(ApiErro::Resposta(StatusCode::BAD_REQUEST, json!({ "error": "Dados incompletos", "message": "E-mail e senha são obrigatórios." })));
    };
    let ip = ip_do_cliente(&h, peer);
    let app_num = app_id_ou_zero(c.get("app_id"));
    if bloqueio::esta_bloqueado(&e.pg, app_num, &ip, Some(&email)).await.map_err(|_| erro_geral())? {
        return Err(responder_bloqueado());
    }
    let cab = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
    let mut nav = Navegador { user_agent: cab("user-agent"), mobile: cab("sec-ch-ua-mobile"), telegram: false, cofre: false };
    // Chave errada é recusada (não vira login comum) para o erro de configuração aparecer.
    if let Some(chave) = cab("x-telegram-key") {
        if !chave_telegram_valida(&e, &chave) {
            return Err(ApiErro::Resposta(StatusCode::FORBIDDEN, json!({ "error": "CHAVE_TELEGRAM_INVALIDA", "message": "Chave do bot do Telegram inválida." })));
        }
        nav.telegram = true;
    }
    if c.get("cofre") == Some(&Value::Bool(true)) && veio_da_tela_do_hub(&e, cab("origin").as_deref()) {
        nav.cofre = true;
    }
    match autenticar(&e, &c, &email, &senha, &ip, &nav).await {
        Ok(v) => {
            bloqueio::registrar_sucesso(&e.pg, app_num, &ip, Some(&email)).await.map_err(|_| erro_geral())?;
            Ok(Json(v))
        }
        Err(d) => Err(responder_login(&e, d, &c, &ip, app_num).await),
    }
}

async fn responder_login(e: &Estado, d: Dom, c: &Value, ip: &str, app_num: i32) -> ApiErro {
    use StatusCode as S;
    let r = |s: S, corpo: Value| ApiErro::Resposta(s, corpo);
    eprintln!("[AuthController] Erro: {}", d.codigo);
    match d.codigo {
        // Soma a falha; se foi a que estourou o limite, já responde bloqueado.
        "CREDENCIAIS_INVALIDAS" => {
            let email = c.get("email").and_then(|v| v.as_str());
            let novos = bloqueio::registrar_falha(&e.pg, app_num, ip, email, "senha").await.unwrap_or_else(|_| {
                eprintln!("[bloqueio] falha ao registrar");
                0
            });
            if novos > 0 {
                return responder_bloqueado();
            }
            r(S::UNAUTHORIZED, json!({ "error": "Acesso Negado", "message": "E-mail ou senha incorretos." }))
        }
        "USE_O_CODIGO" => r(S::FORBIDDEN, json!({ "error": "USE_O_CODIGO", "message": "Este aplicativo só aceita o código de artista. Digite o código que enviamos para o seu e-mail." })),
        "CODIGO_LIMITE" => r(S::TOO_MANY_REQUESTS, json!({ "error": "MUITAS_TENTATIVAS", "message": "Muitos códigos pedidos. Tente novamente em alguns minutos." })),
        "APP_BLOQUEADO" => r(S::FORBIDDEN, json!({ "error": "Acesso Suspenso", "message": "Sua app está inativa. Contate o suporte." })),
        "USUARIO_BLOQUEADO" => r(S::FORBIDDEN, json!({ "error": "Conta Inativa", "message": "Seu usuário foi desativado." })),
        "APP_NAO_AUTENTICA_NO_HUB" => r(S::FORBIDDEN, json!({ "error": "APP_NAO_AUTENTICA_NO_HUB", "message": "Este aplicativo nao usa o login do LoginHUB. Entre pelo proprio aplicativo." })),
        "APARELHO_EM_USO" | "APARELHO_DESCONHECIDO" => responder_aparelho(&d),
        "USE_BIOMETRIA" => r(S::FORBIDDEN, json!({ "error": "USE_BIOMETRIA", "message": "Neste celular você entra pela biometria. Toque em \"Entrar com biometria\"." })),
        "USE_O_APP_DO_COMPUTADOR" => r(S::FORBIDDEN, json!({ "error": "USE_O_APP_DO_COMPUTADOR", "message": "No computador, o sistema só abre pelo aplicativo instalado. Baixe o aplicativo e entre por ele." })),
        "SEM_VINCULO" => r(S::FORBIDDEN, json!({ "error": "SEM_VINCULO", "message": "Este CPF ainda não tem celular vinculado. Peça ao escritório o link de ativação." })),
        "LIBERACAO_LIMITE" => r(S::TOO_MANY_REQUESTS, json!({ "error": "LIBERACAO_LIMITE", "message": "Já há pedidos de liberação demais para esta conta. Peça ao escritório para liberar ou recusar os abertos." })),
        "AMBIGUOUS_EMAIL" => r(
            S::CONFLICT,
            json!({
                "error": "AMBIGUOUS_EMAIL",
                "message": "Este e-mail está vinculado a mais de um aplicativo. Selecione qual deseja acessar.",
                "availableApps": d.extra.as_ref().and_then(|x| x.get("availableApps")).cloned().unwrap_or_else(|| json!([])),
            }),
        ),
        "NAO_PORTADO" => resposta_nao_portado(&d),
        _ => r(S::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno", "message": "Erro ao processar login." })),
    }
}

// ------------------------------------------------------------------ 2FA: troca do desafio por sessão

/// Segunda etapa: troca o desafio por sessão de verdade, com código do autenticador ou de recuperação. O estado da conta é
/// revalidado aqui: entre a senha e o segundo fator o acesso pode ter sido revogado.
pub async fn verificar_segundo_fator(e: &Estado, desafio: &str, codigo: Option<&str>, backup: Option<&str>, ip: &str) -> Result<Value, Dom> {
    let claims = jwt::ler(segredo(e)?, desafio, false).map_err(|_| Dom::novo("CHALLENGE_INVALIDO"))?;
    let sub = claims.get("sub").and_then(|s| s.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let (true, Some(sub)) = (claims.get("action").and_then(|a| a.as_str()) == Some("2fa-challenge"), sub) else { return Err(Dom::novo("CHALLENGE_INVALIDO")) };
    let texto = |k: &str| claims.get(k).and_then(|v| v.as_str()).map(str::to_string);

    match texto("met").as_deref() {
        Some("qr") => return Err(Dom::nao_portado("aprovação por QR")),
        Some("liberacao") => return Err(Dom::nao_portado("liberação de aparelho")),
        Some("email") => return Err(Dom::nao_portado("desafio por código de e-mail")),
        _ => {}
    }
    if let Some(b) = backup {
        doisfatores::consumir_backup_code(e, &sub, b).await?;
    } else if let Some(c) = codigo {
        doisfatores::verificar_codigo(e, &sub, c).await?;
    } else {
        return Err(Dom::novo("CODIGO_AUSENTE"));
    }

    let id: i32 = sub.parse().map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let u = usuario_por_id(e, id).await?.ok_or(Dom::novo("USUARIO_INVALIDO"))?;
    checar_conta(&u)?;
    // Login completo: o aparelho fica preso à conta de CPF (ou é recusado). A vaga veio assinada no desafio (`apt`).
    let tipo = match texto("apt").as_deref() {
        Some(t @ ("computador" | "telegram" | "cofre" | "celular2")) => t.to_string(),
        _ => "celular".to_string(),
    };
    let ap = aparelho::normalizar(texto("apa").map(Value::from).as_ref(), texto("apn").map(Value::from).as_ref(), Some(ip), &tipo);
    let apa = aparelho::prender(&e.pg, u.id, &u.email, u.app_id.unwrap_or(0), &ap).await?;
    emitir_sessao(e, &u, SESSAO_TTL_SEGUNDOS, apa.as_deref()).await
}

// ------------------------------------------------------------------ logout, piso e refresh

/// POST /auth/logout: a sessão é JWT e não tem estado, mas a conta presa a aparelho solta a vaga. Falha aqui não impede sair.
pub async fn logout(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap) -> Json<Value> {
    if let (Some(token), Some(seg)) = (bearer(&h), e.jwt_secret.as_deref()) {
        if let Ok(c) = jwt::ler(seg, &token, true) {
            let apa = c.get("apa").and_then(|a| a.as_str()).filter(|a| !a.is_empty());
            let sub = id_numerico(c.get("sub"));
            if let (None, Some(apa), Some(sub)) = (c.get("action").filter(|a| texto_se_verdade(Some(a)).is_some()), apa, sub) {
                if aparelho::sair(&e.pg, sub, apa, Some(&ip_do_cliente(&h, peer))).await.is_err() {
                    eprintln!("[AuthController] logout: falha ao soltar o aparelho");
                }
            }
        }
    }
    Json(json!({ "message": "Logout realizado.", "action": "CLEAR_LOCAL_STORAGE" }))
}

/// GET /auth/session-floor: o piso de sessão desta conta, para os apps clientes enxergarem a revogação. Autentica com o próprio token
/// (assinatura conferida; expiração e piso não, porque a pergunta é justamente "este token ainda vale?").
pub async fn piso_de_sessao(State(e): State<Estado>, h: HeaderMap) -> Result<Json<Value>, ApiErro> {
    let r = |s: StatusCode, corpo: Value| ApiErro::Resposta(s, corpo);
    let Some(token) = bearer(&h) else { return Err(r(StatusCode::UNAUTHORIZED, json!({ "error": "TOKEN_AUSENTE", "message": "Token nao fornecido." }))) };
    let invalido = || r(StatusCode::UNAUTHORIZED, json!({ "error": "TOKEN_INVALIDO", "message": "Token invalido." }));
    let seg = e.jwt_secret.as_deref().ok_or_else(invalido)?;
    let c = jwt::ler(seg, &token, true).map_err(|_| invalido())?;
    let sub = texto_se_verdade(c.get("sub")).ok_or_else(invalido)?;
    let uid = sub.parse::<i32>().map_err(|_| invalido())?;
    let piso: Option<String> = sqlx::query_scalar("SELECT to_char(sessoes_validas_desde, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') FROM usuarios_2fa WHERE usuario_id = $1")
        .bind(uid)
        .fetch_optional(&e.pg)
        .await
        .map_err(|_| invalido())?
        .flatten();
    let agora = || sqlx::query_scalar::<_, String>("SELECT to_char(now() AT TIME ZONE 'utc', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')").fetch_one(&e.pg);
    let apa = c.get("apa").and_then(|a| a.as_str()).filter(|a| !a.is_empty());
    // App só-código: sessão sem aparelho (de senha, anterior à mudança) cai já.
    if apa.is_none() && exige_codigo(&e, id_numerico(c.get("app_id"))).await.map_err(|_| invalido())? {
        return Ok(Json(json!({ "sub": sub, "piso": agora().await.map_err(|_| invalido())? })));
    }
    // Revogação por aparelho: o token cujo aparelho perdeu a vaga recebe "piso = agora".
    if let Some(apa) = apa {
        if !aparelho::vinculo_existe(&e.pg, uid, apa).await.map_err(|_| invalido())? {
            return Ok(Json(json!({ "sub": sub, "piso": agora().await.map_err(|_| invalido())? })));
        }
    }
    Ok(Json(json!({ "sub": sub, "piso": piso })))
}

/// POST /auth/refresh: renova a sessão (token válido ou vencido há até 7 dias), revalidando piso, conta e aparelho.
pub async fn refresh(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap) -> Result<Json<Value>, ApiErro> {
    let r = |s: StatusCode, corpo: Value| ApiErro::Resposta(s, corpo);
    let Some(cab) = h.get("authorization").and_then(|v| v.to_str().ok()) else { return Err(r(StatusCode::UNAUTHORIZED, json!({ "error": "TOKEN_AUSENTE", "message": "Token não fornecido." }))) };
    let partes: Vec<&str> = cab.split(' ').collect();
    if partes.len() != 2 || partes[1].is_empty() {
        return Err(r(StatusCode::UNAUTHORIZED, json!({ "error": "FORMATO_INVALIDO", "message": "Formato de token inválido." })));
    }
    let ip = ip_do_cliente(&h, peer);
    match renovar(&e, partes[1], &ip).await {
        Ok(v) => Ok(Json(v)),
        Err(d) => Err(match d.codigo {
            "TOKEN_INVALIDO" => r(StatusCode::UNAUTHORIZED, json!({ "error": "TOKEN_INVALIDO", "message": "Token inválido. Faça login novamente." })),
            "TOKEN_EXPIRADO" => r(StatusCode::UNAUTHORIZED, json!({ "error": "TOKEN_EXPIRADO", "message": "Sessão expirada. Faça login novamente." })),
            "SESSAO_REVOGADA" => r(StatusCode::UNAUTHORIZED, json!({ "error": "SESSAO_REVOGADA", "message": "Sessão encerrada por alteração de segurança. Faça login novamente." })),
            "USUARIO_INVALIDO" => r(StatusCode::UNAUTHORIZED, json!({ "error": "USUARIO_INVALIDO", "message": "Usuário não encontrado." })),
            "APP_BLOQUEADO" => r(StatusCode::FORBIDDEN, json!({ "error": "APP_BLOQUEADO", "message": "Acesso da organização foi suspenso." })),
            _ => {
                eprintln!("[AuthController] refresh: {}", d.codigo);
                r(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "ERRO_INTERNO", "message": "Falha ao renovar token." }))
            }
        }),
    }
}

async fn renovar(e: &Estado, token: &str, ip: &str) -> Result<Value, Dom> {
    let seg = segredo(e)?;
    let c = jwt::ler(seg, token, true).map_err(|_| Dom::novo("TOKEN_INVALIDO"))?;
    // Só SESSÃO se renova: todo token com `action` é passe de etapa única, e trocá-lo por sessão anularia a etapa que ele guardava.
    if c.get("action").map(|a| texto_se_verdade(Some(a)).is_some()).unwrap_or(false) {
        return Err(Dom::novo("TOKEN_INVALIDO"));
    }
    let agora = jwt::agora_s();
    let apa = c.get("apa").and_then(|a| a.as_str()).filter(|a| !a.is_empty()).map(str::to_string);
    let alem_do_grace = c.get("exp").and_then(|x| x.as_i64()).map(|exp| agora - exp > GRACE_SEGUNDOS).unwrap_or(false);
    // Sessão de aparelho liberado não vence por tempo: passado o grace, ainda renova se o aparelho continua liberado (checado adiante).
    if alem_do_grace && apa.is_none() {
        return Err(Dom::novo("TOKEN_EXPIRADO"));
    }
    // Master: renova sem tocar no banco; a claim `mk` tem de continuar batendo com a chave em vigor.
    if c.get("sub").and_then(|s| s.as_str()) == Some(MASTER_SUB) && c.get("email").and_then(|s| s.as_str()) == Some(MASTER_LOGIN_EMAIL) {
        let chave = e.master_key.as_deref().ok_or(Dom::novo("ERRO_INTERNO"))?;
        if c.get("mk").and_then(|m| m.as_str()) != Some(impressao_da_chave(chave).as_str()) {
            return Err(Dom::novo("SESSAO_REVOGADA"));
        }
        return emitir_sessao_master(e, chave);
    }
    let uid = id_numerico(c.get("sub")).ok_or(Dom::novo("ERRO_INTERNO"))?;
    // Piso de sessão: o refresh não passa pelo guarda de sessão, então confere aqui, senão uma sessão revogada se lavaria em token novo.
    let piso: Option<i64> = sqlx::query_scalar("SELECT floor(extract(epoch FROM sessoes_validas_desde))::bigint FROM usuarios_2fa WHERE usuario_id = $1").bind(uid).fetch_optional(&e.pg).await?.flatten();
    if let (Some(piso), Some(iat)) = (piso, c.get("iat").and_then(|i| i.as_i64())) {
        if iat < piso {
            return Err(Dom::novo("SESSAO_REVOGADA"));
        }
    }
    let u = usuario_por_id(e, uid).await?.ok_or(Dom::novo("USUARIO_INVALIDO"))?;
    checar_conta(&u)?;
    if apa.is_none() && exige_codigo(e, u.app_id).await? {
        return Err(Dom::novo("SESSAO_REVOGADA"));
    }
    if !aparelho::sessao_valida(&e.pg, u.id, &u.email, apa.as_deref(), Some(ip)).await? {
        return Err(Dom::novo("SESSAO_REVOGADA"));
    }
    if alem_do_grace && !(match &apa { Some(a) => aparelho::liberado_ativo(&e.pg, u.id, a).await?, None => false }) {
        return Err(Dom::novo("TOKEN_EXPIRADO"));
    }
    let mut claims = mapa(vec![
        ("sub", json!(u.id.to_string())),
        ("email", json!(u.email)),
        ("app_id", json!(u.app_id.map(|i| i.to_string()).unwrap_or_else(|| "0".into()))),
        ("role", json!(u.role_nome.clone().filter(|r| !r.is_empty()).unwrap_or_else(|| "user".into()))),
    ]);
    if let Some(a) = &apa {
        claims.insert("apa".into(), json!(a));
    }
    Ok(resposta_da_sessao(&u, jwt::assinar(seg, claims, SESSAO_TTL_SEGUNDOS), SESSAO_TTL_SEGUNDOS))
}

// ------------------------------------------------------------------ delegação para o bot

/// POST /auth/service/delegate: sessão curta para um serviço confiável (o bot), no lugar do `x-user-id` confiado cego.
/// Desligada sem `HUB_DELEGATION_KEY`; a chave vem em `x-service-key` e a borda pública da Cloudflare é recusada.
pub async fn delegar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let r = |s: StatusCode, corpo: Value| ApiErro::Resposta(s, corpo);
    let Some(chave) = e.cfg.delegacao_key.as_deref() else { return Err(r(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "DELEGACAO_DESLIGADA", "message": "Emissao delegada nao configurada." }))) };
    if !e.cfg.trust_edge && (h.contains_key("cf-ray") || h.contains_key("cf-connecting-ip")) {
        eprintln!("[Delegation] borda publica recusada. IP: {}", peer.ip());
        return Err(r(StatusCode::FORBIDDEN, json!({ "error": "ACESSO_PROIBIDO" })));
    }
    if h.get("x-service-key").and_then(|v| v.to_str().ok()) != Some(chave) {
        eprintln!("[Delegation] chave invalida. IP: {}", peer.ip());
        return Err(r(StatusCode::FORBIDDEN, json!({ "error": "ACESSO_PROIBIDO", "message": "Credencial de servico invalida." })));
    }
    let c = corpo(&b);
    let usuario = c.get("userId").filter(|v| !v.is_null()).or_else(|| c.get("user_id")).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).unwrap_or_default().trim().to_string();
    let uid = usuario.parse::<f64>().ok().filter(|_| !usuario.is_empty());
    let Some(uid) = uid else { return Err(r(StatusCode::BAD_REQUEST, json!({ "error": "DADOS_INCOMPLETOS", "message": "userId obrigatorio." }))) };
    let falha = |d: Dom| match d.codigo {
        "USUARIO_INVALIDO" => r(StatusCode::NOT_FOUND, json!({ "error": "USUARIO_INVALIDO", "message": "Usuario nao encontrado." })),
        "USUARIO_BLOQUEADO" => r(StatusCode::FORBIDDEN, json!({ "error": "USUARIO_BLOQUEADO", "message": "Usuario desativado." })),
        "APP_NAO_AUTENTICA_NO_HUB" => r(StatusCode::FORBIDDEN, json!({ "error": "APP_NAO_AUTENTICA_NO_HUB", "message": "Este aplicativo nao usa o login do LoginHUB." })),
        "APP_BLOQUEADO" => r(StatusCode::FORBIDDEN, json!({ "error": "APP_BLOQUEADO", "message": "App inativo." })),
        "APP_NAO_PERMITIDO" => r(StatusCode::FORBIDDEN, json!({ "error": "APP_NAO_PERMITIDO", "message": "A chave de delegacao nao serve para o app deste usuario." })),
        "DOIS_FATORES_AUSENTE" => r(StatusCode::FORBIDDEN, json!({ "error": "DOIS_FATORES_AUSENTE", "message": "Conta sem 2FA ativo." })),
        _ => {
            eprintln!("[AuthController] delegate: {}", d.codigo);
            r(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "ERRO_INTERNO", "message": "Falha ao emitir sessao delegada." }))
        }
    };
    let id = i32::try_from(uid as i64).map_err(|_| falha(Dom::novo("ERRO_INTERNO")))?;
    let u = usuario_por_id(&e, id).await.map_err(falha)?.ok_or_else(|| falha(Dom::novo("USUARIO_INVALIDO")))?;
    checar_conta(&u).map_err(falha)?;
    // A chave pode ser restrita a certos apps: se vazar, só serve para o app do bot.
    if !e.cfg.delegacao_apps.is_empty() && !e.cfg.delegacao_apps.contains(&u.app_id.unwrap_or(0)) {
        return Err(falha(Dom::novo("APP_NAO_PERMITIDO")));
    }
    // 2FA no delegado é opt-in (HUB_DELEGATION_REQUIRE_2FA): as contas atuais do ecossistema ainda não enrolaram.
    if e.cfg.delegacao_exige_2fa && !matches!(doisfatores::estado_do_login(&e, u.id).await.map_err(falha)?, "desafio") {
        return Err(falha(Dom::novo("DOIS_FATORES_AUSENTE")));
    }
    Ok(Json(emitir_sessao(&e, &u, e.cfg.delegacao_ttl.unwrap_or(600), None).await.map_err(falha)?))
}

// ------------------------------------------------------------------ link de senha

fn impressao_da_senha(senha_hash: &str) -> String {
    hex(&Sha256::digest(senha_hash.as_bytes())).chars().take(16).collect()
}

/// POST /auth/setup-password: consome o link de senha (convite ou reset) e define a senha. O uso único vem da impressão digital do
/// hash vigente que o token carrega (`pwf`): assim que a senha muda, o link morre. 2FA ativo: devolve o desafio, nunca a sessão.
pub async fn definir_senha(State(e): State<Estado>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let r = |s: StatusCode, corpo: Value| ApiErro::Resposta(s, corpo);
    let c = corpo(&b);
    let (Some(token), Some(nova)) = (texto_se_verdade(c.get("token")), texto_se_verdade(c.get("novaSenha"))) else {
        return Err(r(StatusCode::BAD_REQUEST, json!({ "error": "Dados incompletos", "message": "O token e a nova senha são obrigatórios." })));
    };
    match definir_senha_do_link(&e, &token, &nova).await {
        Ok(v) => Ok(Json(v)),
        Err(d) => Err(match d.codigo {
            "ERRO_INTERNO" => r(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Configuração", "message": "JWT_SECRET não configurado." })),
            "TOKEN_INVALIDO" => r(StatusCode::UNAUTHORIZED, json!({ "error": "Token Inválido", "message": "O link de acesso é inválido ou expirou." })),
            "ACAO_INVALIDA" => r(StatusCode::UNAUTHORIZED, json!({ "error": "Token Inválido", "message": "O link de acesso não é válido para esta ação." })),
            "USUARIO_NAO_ENCONTRADO" => r(StatusCode::NOT_FOUND, json!({ "error": "Não Encontrado", "message": "Usuário não encontrado." })),
            "LINK_JA_UTILIZADO" => r(StatusCode::UNAUTHORIZED, json!({ "error": "Token Inválido", "message": "Este link de acesso já foi utilizado." })),
            _ => {
                eprintln!("[AuthController] setupPassword: {}", d.codigo);
                r(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno", "message": "Erro ao definir a senha." }))
            }
        }),
    }
}

async fn definir_senha_do_link(e: &Estado, token: &str, nova: &str) -> Result<Value, Dom> {
    let seg = segredo(e)?;
    let c = jwt::ler(seg, token, false).map_err(|_| Dom::novo("TOKEN_INVALIDO"))?;
    if c.get("action").and_then(|a| a.as_str()) != Some("setup-password") {
        return Err(Dom::novo("ACAO_INVALIDA"));
    }
    // Tudo o que pode falhar acontece ANTES de gravar a senha: a gravação mata o link, e um erro depois dela deixaria a pessoa sem senha nova E sem link.
    let uid = id_numerico(c.get("sub")).ok_or(Dom::novo("ERRO_INTERNO"))?;
    let u = usuario_por_id(e, uid).await?.ok_or(Dom::novo("USUARIO_NAO_ENCONTRADO"))?;
    if exige_codigo(e, u.app_id).await? {
        return Err(Dom::novo("TOKEN_INVALIDO"));
    }
    match c.get("pwf").and_then(|p| p.as_str()) {
        Some(p) if !p.is_empty() && p == impressao_da_senha(&u.senha_hash) => {}
        _ => return Err(Dom::novo("LINK_JA_UTILIZADO")),
    }
    let estado = doisfatores::estado_do_login(e, u.id).await?;
    let senha = nova.to_string();
    let novo_hash = tokio::task::spawn_blocking(move || bcrypt::hash(senha, 10)).await.map_err(|_| Dom::novo("ERRO_INTERNO"))?.map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    sqlx::query("UPDATE usuarios SET senha_hash = $2 WHERE id = $1").bind(u.id).bind(&novo_hash).execute(&e.pg).await?;
    let app = u.app_id.map(|i| i.to_string()).unwrap_or_else(|| "0".into());
    // 2FA ativo: o link prova posse do e-mail, não do segundo fator; emitir sessão aqui seria um atalho para pular o TOTP.
    if estado == "desafio" {
        let d = emitir_challenge(e, &u.id.to_string(), &app, None)?;
        return Ok(json!({ "message": "Senha definida. Confirme o código do autenticador para entrar.", "expiresIn": d["expiresIn"], "require2FASetup": false, "requires2FA": true, "challengeToken": d["challengeToken"], "methods": d["methods"] }));
    }
    // Enrolamento pendente: passe de etapa única, não sessão de 24 h.
    if estado == "enrolar" {
        let p = emitir_token_de_enrolamento(e, &u)?;
        return Ok(json!({ "message": "Senha definida. Falta configurar a verificação em duas etapas.", "token": p["setupToken"], "expiresIn": p["expiresIn"], "require2FASetup": true }));
    }
    let sessao = emitir_sessao(e, &u, SESSAO_TTL_SEGUNDOS, None).await?;
    Ok(json!({ "message": "Senha definida com sucesso.", "token": sessao["token"], "expiresIn": sessao["expiresIn"], "require2FASetup": false }))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn verdade_do_javascript() {
        assert_eq!(texto_se_verdade(Some(&json!("a"))).as_deref(), Some("a"));
        assert_eq!(texto_se_verdade(Some(&json!(5))).as_deref(), Some("5"));
        assert_eq!(texto_se_verdade(Some(&json!(""))), None);
        assert_eq!(texto_se_verdade(Some(&json!(0))), None);
        assert_eq!(texto_se_verdade(Some(&Value::Null)), None);
        assert_eq!(texto_se_verdade(None), None);
    }

    #[test]
    fn numero_de_app_ilegivel_vira_zero() {
        assert_eq!(app_id_ou_zero(Some(&json!("28"))), 28);
        assert_eq!(app_id_ou_zero(Some(&json!(28))), 28);
        assert_eq!(app_id_ou_zero(Some(&json!("abc"))), 0);
        assert_eq!(app_id_ou_zero(None), 0);
    }

    #[test]
    fn ip_prefere_cloudflare_e_tira_o_ffff() {
        let peer: SocketAddr = "172.18.0.5:1234".parse().unwrap();
        let mut h = HeaderMap::new();
        assert_eq!(ip_do_cliente(&h, peer), "172.18.0.5");
        h.insert("x-forwarded-for", "9.9.9.9, 1.1.1.1".parse().unwrap());
        assert_eq!(ip_do_cliente(&h, peer), "9.9.9.9");
        h.insert("x-real-ip", "::ffff:8.8.8.8".parse().unwrap());
        assert_eq!(ip_do_cliente(&h, peer), "8.8.8.8");
        h.insert("cf-connecting-ip", "7.7.7.7".parse().unwrap());
        assert_eq!(ip_do_cliente(&h, peer), "7.7.7.7");
    }

    #[test]
    fn corpo_ilegivel_vira_objeto_vazio() {
        assert_eq!(corpo(&Bytes::from_static(b"nao e json")), json!({}));
        assert_eq!(corpo(&Bytes::from_static(b"[1]")), json!({}));
        assert_eq!(corpo(&Bytes::from_static(br#"{"a":1}"#)), json!({"a": 1}));
    }
}
