//! Admin de usuários: convite (com link mágico ou código de artista), operador por CPF, reset de senha e o código de acesso do artista.
//! Porte do `UserService.addUser/resetUserPassword`, do `OperadorService`, do `CodigoArtistaService` (lado do admin) e do `UserController`.

use crate::{
    admin::{corpo, erro_interno, guarda_app, guarda_usuario, id_js, js_texto, Escopo},
    aparelho::eh_conta_de_cpf,
    codigoartista, doisfatores,
    erro::{ApiErro, Dom},
    jwt::{self, mapa},
    login::impressao_da_senha,
    email, Estado,
};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};
use sqlx::Row;

const LINK_MAGICO_TTL_S: i64 = 24 * 60 * 60;

fn resp(status: StatusCode, corpo: Value) -> ApiErro {
    ApiErro::Resposta(status, corpo)
}

fn com_mensagem(codigo: &'static str, msg: &str) -> Dom {
    Dom::com(codigo, json!({ "message": msg }))
}

fn mensagem(d: &Dom) -> String {
    d.extra.as_ref().and_then(|e| e.get("message")).and_then(|m| m.as_str()).unwrap_or_default().to_string()
}

/// `v` é "verdadeiro" no JavaScript.
fn verdade(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
        _ => false,
    }
}

fn texto(v: Option<&Value>) -> Option<String> {
    verdade(v).then(|| js_texto(v))
}

/// `html.replace(/([^:])\/\/+setup-password/g, '$1/setup-password')`: a barra dupla nasce de uma `platform_url` cadastrada com `/` no fim.
pub fn normalizar_barra_dupla(html: &str) -> String {
    const ALVO: &str = "setup-password";
    let b = html.as_bytes();
    let mut saida = String::with_capacity(html.len());
    let mut i = 0;
    let mut ultimo = 0;
    while let Some(p) = html[i..].find(ALVO) {
        let pos = i + p;
        let mut ini = pos;
        while ini > 0 && b[ini - 1] == b'/' {
            ini -= 1;
        }
        // Precisa de ao menos duas barras e de um caractere (que não seja `:`) antes delas.
        if pos - ini >= 2 && ini > 0 && b[ini - 1] != b':' && html.is_char_boundary(ini) {
            saida.push_str(&html[ultimo..ini]);
            saida.push('/');
            ultimo = pos;
        }
        i = pos + ALVO.len();
    }
    saida.push_str(&html[ultimo..]);
    saida
}

fn link_magico(e: &Estado, mut claims: serde_json::Map<String, Value>) -> Result<String, Dom> {
    let seg = e.jwt_secret.as_deref().unwrap_or("secret");
    claims.insert("action".into(), json!("setup-password"));
    Ok(jwt::assinar(seg, claims, LINK_MAGICO_TTL_S))
}

fn senha_aleatoria() -> Result<String, Dom> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn violacao(e: &sqlx::Error, codigo: &str) -> bool {
    e.as_database_error().and_then(|d| d.code().map(|c| c == codigo)).unwrap_or(false)
}

pub struct Convidado {
    pub link: Option<String>,
    pub email_enviado: bool,
    pub usuario: Value,
}

/// Cria a conta do convite. Sem `password`, a pessoa define a senha pelo link mágico (ou, em app de código de artista, recebe o código).
pub async fn adicionar_usuario(e: &Estado, d: &Value) -> Result<Convidado, Dom> {
    if !verdade(d.get("app_id")) {
        return Err(com_mensagem("VALIDATION", "Aplicativo é obrigatória"));
    }
    if !verdade(d.get("email")) {
        return Err(com_mensagem("VALIDATION", "E-mail é obrigatório"));
    }
    let papel = texto(d.get("role")).unwrap_or_else(|| "user".into());
    let nivel: Option<i32> = sqlx::query_scalar("SELECT id FROM niveis_acesso WHERE nome = $1 LIMIT 1").bind(&papel).fetch_optional(&e.pg).await?;
    let Some(nivel) = nivel else { return Err(com_mensagem("VALIDATION", &format!("Nível de acesso '{papel}' inválido."))) };

    let senha_dada = texto(d.get("password"));
    let gera_link = senha_dada.is_none();
    let senha = match senha_dada {
        Some(s) => s,
        None => senha_aleatoria()?,
    };
    let hash = bcrypt::hash(&senha, 10).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let app_id = d.get("app_id").and_then(crate::login::numero_js).filter(|f| f.fract() == 0.0 && f.abs() <= i32::MAX as f64).map(|f| f as i32).ok_or(Dom::novo("ERRO_INTERNO"))?;
    let email_conta = js_texto(d.get("email"));
    let nome = if verdade(d.get("nome")) { js_texto(d.get("nome")) } else { String::new() };
    let telefone = texto(d.get("telefone"));

    let ins = sqlx::query_scalar::<_, i32>("INSERT INTO usuarios (app_id, nivel_acesso_id, nome, email, senha_hash, telefone) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id")
        .bind(app_id)
        .bind(nivel)
        .bind(&nome)
        .bind(&email_conta)
        .bind(&hash)
        .bind(&telefone)
        .fetch_one(&e.pg)
        .await;
    let novo = match ins {
        Ok(i) => i,
        Err(x) if violacao(&x, "23505") => return Err(com_mensagem("DUPLICATE_ENTRY", "E-mail já está em uso neste aplicativo.")),
        Err(x) if violacao(&x, "23503") => return Err(com_mensagem("RELATION_ERROR", "A app informada não existe.")),
        Err(x) => return Err(x.into()),
    };

    let app = sqlx::query("SELECT nome, logo, platform_url, usa_login_hub, login_por_codigo FROM aplicativos WHERE id = $1").bind(app_id).fetch_optional(&e.pg).await?;
    let (usa_hub, por_codigo) = app.as_ref().map(|a| (a.get::<bool, _>("usa_login_hub"), a.get::<bool, _>("login_por_codigo"))).unwrap_or((true, false));
    // O TOTP só é exigido da conta de CPF (a de e-mail tem o código do e-mail como segundo fator).
    if usa_hub && eh_conta_de_cpf(&email_conta) {
        doisfatores::marcar_obrigatorio(e, novo).await?;
    }
    let usuario = json!({ "id": novo.to_string(), "nome": nome, "email": email_conta, "app_id": d.get("app_id").map(|v| js_texto(Some(v))).unwrap_or_default(), "role": papel });

    // Código de artista: o convite gera o código único e o envia (o código NÃO volta na resposta).
    if por_codigo && gera_link {
        let g = codigoartista::gerar(e, novo, app_id, Some("convite")).await?;
        let enviado = codigoartista::enviar(e, novo, g["codigo"].as_str().unwrap_or_default(), texto(d.get("emailHtml")).as_deref()).await?;
        return Ok(Convidado { link: None, email_enviado: enviado, usuario });
    }

    let mut link = None;
    let mut enviado = false;
    if gera_link {
        let t = link_magico(e, mapa(vec![("sub", json!(novo)), ("email", json!(email_conta)), ("app_id", json!(js_texto(d.get("app_id")))), ("pwf", json!(impressao_da_senha(&hash)))]))?;
        let app_nome = app.as_ref().map(|a| a.get::<String, _>("nome")).filter(|n| !n.is_empty()).unwrap_or_else(|| "nosso sistema".into());
        let destino = app.as_ref().and_then(|a| a.get::<Option<String>, _>("platform_url")).filter(|u| !u.is_empty()).or_else(|| Some(e.cfg.ui_url.clone()).filter(|u| !u.is_empty())).unwrap_or_default();
        let html = texto(d.get("emailHtml")).or_else(|| {
            (!destino.is_empty()).then(|| email::convite(&app_nome, &destino, app.as_ref().and_then(|a| a.get::<Option<String>, _>("logo")).as_deref(), Some(&nome).filter(|n| !n.is_empty()).map(|s| s.as_str()), false))
        });
        match html {
            None => eprintln!("[UserService] Convite de {email_conta} criado sem e-mail: o app {} não tem platform_url cadastrada.", js_texto(d.get("app_id"))),
            Some(h) => {
                let final_html = normalizar_barra_dupla(&h.replace("__MAGIC_LINK__", &t));
                enviado = email::enviar(&email_conta, &format!("Seu acesso ao {app_nome} foi liberado!"), &final_html, email::Remetente { app_id: Some(app_id), app_nome: Some(app_nome.clone()) }).await;
            }
        }
        link = Some(t);
    }
    Ok(Convidado { link: if enviado { None } else { link }, email_enviado: enviado, usuario })
}

/// POST /admin/users `{ app_id, nome, email, password?, telefone?, role?, emailHtml? }`
pub async fn convidar(State(e): State<Estado>, esc: Escopo, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    let mut c = corpo(&b);
    guarda_app(&e.pg, &esc, c.get("app_id").and_then(|v| id_js(&js_texto(Some(v))))).await?;
    // Admin de organização não manda HTML de e-mail nem senha: o convite sai pelo modelo do hub e a senha é a pessoa quem define.
    if !esc.master {
        if let Some(o) = c.as_object_mut() {
            o.remove("emailHtml");
            o.remove("password");
        }
    }
    match adicionar_usuario(&e, &c).await {
        Ok(r) => {
            let mut v = json!({
                "message": if r.email_enviado { "Convite enviado por e-mail com sucesso." } else { "Usuário criado, mas o e-mail de convite não pôde ser enviado." },
                "emailSent": r.email_enviado, "user": r.usuario,
            });
            if let Some(l) = r.link {
                v["magicLinkToken"] = json!(l);
            }
            Ok((StatusCode::CREATED, Json(v)))
        }
        Err(d) => {
            eprintln!("[UserController] addUser: {} {}", d.codigo, mensagem(&d));
            Err(match d.codigo {
                "DUPLICATE_ENTRY" => resp(StatusCode::CONFLICT, json!({ "error": "Conflito de Dados", "message": mensagem(&d) })),
                "RELATION_ERROR" | "VALIDATION" => resp(StatusCode::BAD_REQUEST, json!({ "error": "Dados Inválidos", "message": mensagem(&d) })),
                _ => erro_interno(),
            })
        }
    }
}

// ------------------------------------------------------------------ reset de senha

pub enum FalhaDoReset {
    NaoEncontrado,
    Interno(String),
}

/// Redefine a senha (valor que ninguém conhece) e manda o link para a pessoa criar a nova. `modelo_padrao`: sem HTML próprio, usa o
/// modelo do hub (o admin de organização não manda HTML). Devolve `(link, enviado)`; o link só volta quando o e-mail não saiu.
pub async fn redefinir_senha(e: &Estado, id: &str, n: i32, html_do_corpo: Option<String>, modelo_padrao: bool) -> Result<(Option<String>, bool), FalhaDoReset> {
    let f = |x: &dyn std::fmt::Display| FalhaDoReset::Interno(x.to_string());
    let u = sqlx::query("SELECT u.email, u.app_id, u.nome, a.usa_login_hub FROM usuarios u LEFT JOIN aplicativos a ON a.id = u.app_id WHERE u.id = $1").bind(n).fetch_optional(&e.pg).await.map_err(|x| f(&x))?;
    let Some(u) = u else { return Err(FalhaDoReset::NaoEncontrado) };
    let (email_conta, app_id): (String, Option<i32>) = (u.get("email"), u.get("app_id"));

    // Invalida a senha atual com um valor que ninguém conhece; a pessoa define a nova pelo link.
    let hash = bcrypt::hash(senha_aleatoria().map_err(|x| f(&x.codigo))?, 10).map_err(|x| f(&x))?;
    sqlx::query("UPDATE usuarios SET senha_hash = $1 WHERE id = $2").bind(&hash).bind(n).execute(&e.pg).await.map_err(|x| f(&x))?;
    if u.get::<Option<bool>, _>("usa_login_hub") != Some(false) && eh_conta_de_cpf(&email_conta) {
        doisfatores::marcar_obrigatorio(e, n).await.map_err(|x| f(&x.codigo))?;
    }
    let mut claims = mapa(vec![("sub", json!(id)), ("email", json!(email_conta)), ("pwf", json!(impressao_da_senha(&hash)))]);
    if let Some(a) = app_id.filter(|a| *a != 0) {
        claims.insert("app_id".into(), json!(a.to_string()));
    }
    let token = link_magico(e, claims).map_err(|x| f(&x.codigo))?;

    let mut html = html_do_corpo;
    let app = match app_id {
        Some(a) => sqlx::query("SELECT nome, logo, platform_url FROM aplicativos WHERE id = $1").bind(a).fetch_optional(&e.pg).await.map_err(|x| f(&x))?,
        None => None,
    };
    if html.is_none() && modelo_padrao && app_id.is_some() {
        let destino = app.as_ref().and_then(|a| a.get::<Option<String>, _>("platform_url")).filter(|u| !u.is_empty()).or_else(|| Some(e.cfg.ui_url.clone()).filter(|u| !u.is_empty())).unwrap_or_default();
        if !destino.is_empty() {
            let nome: String = u.get("nome");
            html = Some(email::convite(
                &app.as_ref().map(|a| a.get::<String, _>("nome")).filter(|n| !n.is_empty()).unwrap_or_else(|| "nosso sistema".into()),
                &destino,
                app.as_ref().and_then(|a| a.get::<Option<String>, _>("logo")).as_deref(),
                Some(nome.as_str()).filter(|n| !n.is_empty()),
                true,
            ));
        }
    }
    let mut enviado = false;
    if let Some(h) = html {
        let app_nome = app.as_ref().map(|a| a.get::<String, _>("nome")).unwrap_or_else(|| "nosso sistema".into());
        let final_html = normalizar_barra_dupla(&h.replace("__MAGIC_LINK__", &token));
        enviado = email::enviar(&email_conta, &format!("Sua senha do {app_nome} foi redefinida!"), &final_html, email::Remetente { app_id, app_nome: Some(app_nome.clone()) }).await;
    }
    Ok((if enviado { None } else { Some(token) }, enviado))
}

/// POST /admin/users/:id/reset-password `{ emailHtml? }`
pub async fn reiniciar_senha(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let da_organizacao = !esc.master;
    let html_do_corpo = if da_organizacao { None } else { texto(corpo(&b).get("emailHtml")) };
    let falha = |x: &dyn std::fmt::Display| {
        eprintln!("[UserController] resetPassword (ID: {id}): {x}");
        resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno", "message": "Falha ao redefinir a senha do usuário." }))
    };
    let Some(n) = id_js(&id) else { return Err(falha(&"id ilegível")) };
    match redefinir_senha(&e, &id, n, html_do_corpo, da_organizacao).await {
        Ok((link, enviado)) => {
            let mut v = json!({
                "message": if enviado { "Link de acesso enviado por e-mail com sucesso." } else { "Link de acesso gerado, mas o e-mail não pôde ser enviado." },
                "emailSent": enviado,
            });
            if let Some(l) = link {
                v["magicLinkToken"] = json!(l);
            }
            Ok(Json(v))
        }
        Err(FalhaDoReset::NaoEncontrado) => Err(resp(StatusCode::NOT_FOUND, json!({ "message": "Usuário não encontrado." }))),
        Err(FalhaDoReset::Interno(x)) => Err(falha(&x)),
    }
}

// ------------------------------------------------------------------ operador por CPF

/// CPF com os dois dígitos verificadores certos e sem sequência repetida.
pub fn cpf_valido(bruto: &str) -> bool {
    let c: Vec<u32> = bruto.chars().filter(|c| c.is_ascii_digit()).map(|c| c.to_digit(10).unwrap_or(0)).collect();
    if c.len() != 11 || c.iter().all(|d| *d == c[0]) {
        return false;
    }
    let dv = |n: usize| {
        let soma: u32 = (0..n).map(|i| c[i] * (n as u32 + 1 - i as u32)).sum();
        let r = (soma * 10) % 11;
        if r == 10 { 0 } else { r }
    };
    dv(9) == c[9] && dv(10) == c[10]
}

fn formatar_cpf(c: &str) -> String {
    format!("{}.{}.{}-{}", &c[0..3], &c[3..6], &c[6..9], &c[9..])
}

/// POST /admin/users/operador `{ app_id, cpf }` — operador por CPF com o 2FA do Google gerado e guardado no servidor (o segredo não sai daqui).
pub async fn criar_operador(State(e): State<Estado>, esc: Escopo, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    let c = corpo(&b);
    guarda_app(&e.pg, &esc, c.get("app_id").and_then(|v| id_js(&js_texto(Some(v))))).await?;
    let Some(cpf_bruto) = c.get("cpf").and_then(|v| v.as_str()) else {
        return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "Dados Inválidos", "message": "Informe o CPF." })));
    };
    let r: Result<(i32, String, String), Dom> = async {
        if !cpf_valido(cpf_bruto) {
            return Err(com_mensagem("VALIDATION", "CPF inválido."));
        }
        let cpf: String = cpf_bruto.chars().filter(|c| c.is_ascii_digit()).collect();
        let app_id = c.get("app_id").and_then(crate::login::numero_js).filter(|f| f.fract() == 0.0 && f.abs() <= i32::MAX as f64).map(|f| f as i32).ok_or(Dom::novo("ERRO_INTERNO"))?;
        let app = sqlx::query("SELECT nome, aparelho_confiavel FROM aplicativos WHERE id = $1").bind(app_id).fetch_optional(&e.pg).await?;
        let Some(app) = app else { return Err(com_mensagem("RELATION_ERROR", "A app informada não existe.")) };
        if !app.get::<bool, _>("aparelho_confiavel") {
            return Err(com_mensagem("VALIDATION", "Este aplicativo não usa login por CPF."));
        }
        let criado = adicionar_usuario(&e, &json!({ "app_id": app_id.to_string(), "nome": format!("Operador {}", formatar_cpf(&cpf)), "email": cpf, "password": cpf, "role": "operador" })).await?;
        let uid: i32 = criado.usuario["id"].as_str().and_then(|s| s.parse().ok()).ok_or(Dom::novo("ERRO_INTERNO"))?;
        let (segredo, uri, backup) = doisfatores::provisionar_ativo(&e, uid).await?;
        let arquivo = gravar_operador(&e, &app.get::<String, _>("nome"), &cpf, &segredo, &uri, &backup).await?;
        Ok((uid, cpf, arquivo))
    }
    .await;
    match r {
        Ok((uid, cpf, arquivo)) => Ok((StatusCode::CREATED, Json(json!({ "message": "Operador criado.", "user": { "id": uid.to_string(), "cpf": cpf }, "arquivo": arquivo })))),
        Err(d) => {
            eprintln!("[UserController] criarOperador: {}", mensagem(&d));
            Err(match d.codigo {
                "DUPLICATE_ENTRY" => resp(StatusCode::CONFLICT, json!({ "error": "Conflito de Dados", "message": "Já existe uma conta com este CPF neste aplicativo." })),
                "RELATION_ERROR" | "VALIDATION" => resp(StatusCode::BAD_REQUEST, json!({ "error": "Dados Inválidos", "message": mensagem(&d) })),
                _ => erro_interno(),
            })
        }
    }
}

/// Grava o 2FA do operador num arquivo da pasta do servidor (fora do git); devolve o caminho relativo.
async fn gravar_operador(e: &Estado, app_nome: &str, cpf: &str, segredo: &str, uri: &str, backup: &[String]) -> Result<String, Dom> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let pasta = std::env::var("OPERADOR_2FA_DIR").ok().filter(|p| !p.is_empty()).unwrap_or_else(|| "/app/2fa-operador".into());
    let agora: String = sqlx::query_scalar("SELECT to_char(now() AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI:SS')").fetch_one(&e.pg).await?;
    let conteudo = format!(
        "Operador {app_nome} — CPF {}\nCriado em {agora}\n\nEntrada: CPF + CPF (a senha inicial é o próprio CPF) + código do Google Authenticator.\n\nSegredo do Google Authenticator (base32): {segredo}\nEndereço otpauth (para QR Code): {uri}\n\nCódigos de recuperação (uso único):\n{}\n",
        formatar_cpf(cpf),
        backup.iter().map(|c| format!("  {c}")).collect::<Vec<_>>().join("\n")
    );
    let erro = |x: std::io::Error| {
        eprintln!("[Operador] não gravou o arquivo: {x}");
        Dom::novo("ERRO_INTERNO")
    };
    std::fs::create_dir_all(&pasta).map_err(erro)?;
    let _ = std::fs::set_permissions(&pasta, std::fs::Permissions::from_mode(0o700));
    let destino = std::path::Path::new(&pasta).join(format!("{cpf}.txt"));
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&destino).map_err(erro)?;
    std::io::Write::write_all(&mut f, conteudo.as_bytes()).map_err(erro)?;
    Ok(format!("2fa-operador/{cpf}.txt"))
}

// ------------------------------------------------------------------ código de acesso do artista

fn falha_codigo<'a>(acao: &'a str, texto: &'static str) -> impl Fn(Dom) -> ApiErro + 'a {
    move |d| {
        eprintln!("[UserController] {acao}: {}", d.codigo);
        resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno", "message": texto }))
    }
}

fn id_ou_falha(t: &str) -> Result<i32, Dom> {
    id_js(t).ok_or(Dom::novo("ERRO_INTERNO"))
}

/// GET /admin/users/:id/codigo
pub async fn ver_codigo(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let f = falha_codigo("verCodigo", "Falha ao ler o código.");
    let n = id_ou_falha(&id).map_err(&f)?;
    Ok(Json(json!({ "codigo": codigoartista::do_usuario(&e, n).await.map_err(&f)? })))
}

/// GET /admin/apps/:id/codigos
pub async fn codigos_do_app(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_app(&e.pg, &esc, id_js(&id)).await?;
    let f = falha_codigo("codigosDoApp", "Falha ao ler os códigos.");
    let n = id_ou_falha(&id).map_err(&f)?;
    let usa = codigoartista::app_usa_codigo(&e, n).await.map_err(&f)?;
    Ok(Json(json!({ "usaCodigo": usa, "codigos": codigoartista::do_app(&e, n).await.map_err(&f)? })))
}

/// POST /admin/users/:id/codigo `{ enviar? }` — gera um código NOVO (o antigo deixa de valer).
pub async fn gerar_codigo(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let f = falha_codigo("gerarCodigo", "Falha ao gerar o código.");
    let n = id_ou_falha(&id).map_err(&f)?;
    let Some((app, por_codigo)) = codigoartista::app_do_usuario(&e, n).await.map_err(&f)? else {
        return Err(resp(StatusCode::NOT_FOUND, json!({ "message": "Usuário não encontrado." })));
    };
    if !por_codigo {
        return Err(resp(StatusCode::CONFLICT, json!({ "error": "APP_SEM_CODIGO", "message": "Este app não usa código de acesso." })));
    }
    let c = codigoartista::gerar(&e, n, app, Some("admin")).await.map_err(&f)?;
    let enviado = if corpo(&b).get("enviar") == Some(&Value::Bool(true)) { codigoartista::enviar(&e, n, c["codigo"].as_str().unwrap_or_default(), None).await.map_err(&f)? } else { false };
    Ok(Json(json!({ "codigo": c, "enviado": enviado })))
}

/// POST /admin/users/:id/codigo/enviar — manda por e-mail o código ativo (gera um se não houver).
pub async fn enviar_codigo(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let f = falha_codigo("enviarCodigo", "Falha ao enviar o código.");
    let n = id_ou_falha(&id).map_err(&f)?;
    let c = match codigoartista::do_usuario(&e, n).await.map_err(&f)? {
        Some(c) => c,
        None => {
            let Some((app, _)) = codigoartista::app_do_usuario(&e, n).await.map_err(&f)? else {
                return Err(resp(StatusCode::NOT_FOUND, json!({ "message": "Usuário não encontrado." })));
            };
            codigoartista::gerar(&e, n, app, Some("admin")).await.map_err(&f)?
        }
    };
    Ok(Json(json!({ "enviado": codigoartista::enviar(&e, n, c["codigo"].as_str().unwrap_or_default(), None).await.map_err(&f)? })))
}

/// DELETE /admin/users/:id/codigo — revoga o código: só um novo volta a abrir o login por código.
pub async fn revogar_codigo(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let f = falha_codigo("revogarCodigo", "Falha ao revogar o código.");
    let n = id_ou_falha(&id).map_err(&f)?;
    Ok(Json(json!({ "revogado": codigoartista::revogar(&e, n, Some("admin")).await.map_err(&f)? })))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn barra_dupla_so_cai_antes_do_setup_password() {
        assert_eq!(normalizar_barra_dupla("https://a.b//setup-password?x"), "https://a.b/setup-password?x");
        assert_eq!(normalizar_barra_dupla("https://a.b/setup-password"), "https://a.b/setup-password");
        assert_eq!(normalizar_barra_dupla("https://a.b///setup-password e https://c.d//setup-password"), "https://a.b/setup-password e https://c.d/setup-password");
        assert_eq!(normalizar_barra_dupla("https://setup-password"), "https://setup-password");
    }

    #[test]
    fn cpf_valido_confere_os_digitos() {
        assert!(cpf_valido("529.982.247-25"));
        assert!(!cpf_valido("529.982.247-24"));
        assert!(!cpf_valido("111.111.111-11"));
        assert!(!cpf_valido("123"));
    }
}
