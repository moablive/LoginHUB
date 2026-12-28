//! Biometria da conta de app (passkeys / WebAuthn), biometria do celular liberado, entrada pelo cofre e digital do master: porte do
//! `PasskeyService`, do `BiometriaAparelhoService`, do `MasterPasskeyService` e dos controllers `passkeys`, `entradas` e `masterPasskeys`.
//!
//! A digital ou o rosto libera uma chave guardada no aparelho; o hub guarda só a chave pública e confere a assinatura. Com verificação do
//! usuário exigida a passkey já são dois fatores, então ela entra no lugar de senha + código. Cadastrar exige SESSÃO COMPLETA, e o desafio
//! vale uma vez só (passe de 5 minutos com `jti` queimado). A conta de CPF fica de fora da passkey de conta: ela tem as vagas de aparelho.

use crate::{
    aparelho::{self, normalizar, tipo_de, AparelhoDoLogin},
    erro::{ApiErro, Dom},
    limite, login, passe,
    principal::Dono,
    sessao::SessaoNormal,
    vinculo::{config_do_app, dividir_url, ConfigDoApp},
    webauthn, Estado,
};
use axum::{
    body::Bytes,
    extract::{ConnectInfo, Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Row};
use std::{collections::HashMap, net::SocketAddr};

const MAX_PASSKEYS_POR_CONTA: usize = 10;
const MAX_ENTRADAS_POR_CONTA: i64 = 10;
const MAX_PASSKEYS_DO_MASTER: usize = 10;

fn iso(c: &str) -> String {
    format!("to_char({c}, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')")
}

fn resp(status: StatusCode, error: &str, message: &str) -> ApiErro {
    ApiErro::Resposta(status, json!({ "error": error, "message": message }))
}

fn interno(quem: &str, acao: &str, d: &Dom) -> ApiErro {
    eprintln!("[{quem}] {acao}: {}", d.codigo);
    ApiErro::Interno
}

fn violacao_unica(e: &sqlx::Error) -> bool {
    e.as_database_error().and_then(|d| d.code().map(|c| c == "23505")).unwrap_or(false)
}

/// `String(v ?? '')` do JavaScript para o que o cliente manda como nome.
fn js_texto(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(_) => "[object Object]".into(),
    }
}

fn nome_limpo(v: Option<&Value>, padrao: &str) -> String {
    let n: String = js_texto(v).trim().chars().take(120).collect();
    if n.is_empty() { padrao.into() } else { n }
}

/// `Number(v)` do JavaScript como id inteiro de app; `v` ausente, `NaN`, fracionário ou fora do inteiro de 32 bits é erro do banco na Node (500).
fn id_do_app(v: Option<&Value>) -> Result<i32, Dom> {
    let f = v.and_then(login::numero_js).ok_or_else(|| Dom::novo("ERRO_INTERNO"))?;
    if f.fract() != 0.0 || f.abs() > i32::MAX as f64 {
        return Err(Dom::novo("ERRO_INTERNO"));
    }
    Ok(f as i32)
}

/// `String(Number(v))`, o que o passe guarda em `app_id`.
fn app_como_texto(v: Option<&Value>) -> String {
    match v.and_then(login::numero_js) {
        Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
        Some(f) => f.to_string(),
        None => "NaN".into(),
    }
}

/// `Number(texto)` de um parâmetro de rota como id inteiro (outro valor é erro do banco na Node, 500).
fn id_da_rota(t: &str) -> Result<i32, Dom> {
    id_do_app(Some(&Value::String(t.to_string())))
}

fn texto_do_passe(passe: &Value, campo: &str) -> String {
    passe::campo(passe, campo).unwrap_or_default().to_string()
}

fn linha_da_passkey(l: &sqlx::postgres::PgRow) -> Value {
    json!({ "id": l.get::<i32, _>("id"), "nome": l.get::<String, _>("nome"), "criado_em": l.get::<Option<String>, _>("criado_em"), "ultimo_uso": l.get::<Option<String>, _>("ultimo_uso") })
}

fn transports_texto(c: &webauthn::Credencial) -> Option<String> {
    let t: String = c.transports.join(",").chars().take(255).collect();
    if t.is_empty() { None } else { Some(t) }
}

// ------------------------------------------------------------------ a conta

struct Conta {
    id: i32,
    nome: Option<String>,
    email: String,
    app_id: i32,
}

/// A conta da sessão: de app, ativa e que não é de CPF. `sub` 0 (a sessão master do painel) não é linha de `usuarios`.
async fn conta(pg: &PgPool, usuario_id: &str) -> Result<Conta, Dom> {
    let id: i32 = usuario_id.trim().parse().map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let l = sqlx::query("SELECT id, nome, email, app_id, status FROM usuarios WHERE id = $1").bind(id).fetch_optional(pg).await?;
    let Some(l) = l else { return Err(Dom::novo("USUARIO_INVALIDO")) };
    let Some(app_id) = l.get::<Option<i32>, _>("app_id").filter(|a| *a != 0) else { return Err(Dom::novo("USUARIO_INVALIDO")) };
    if l.get::<Option<String>, _>("status").as_deref() != Some("ativo") {
        return Err(Dom::novo("USUARIO_BLOQUEADO"));
    }
    let email: String = l.get("email");
    if aparelho::eh_conta_de_cpf(&email) {
        return Err(Dom::novo("PASSKEY_INDISPONIVEL"));
    }
    Ok(Conta { id, nome: l.get("nome"), email, app_id })
}

fn nome_de_exibicao(c: &Conta) -> String {
    c.nome.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| c.email.clone())
}

struct Ativa {
    credential_id: String,
}

async fn ativas(pg: &PgPool, usuario_id: i32) -> Result<Vec<Ativa>, Dom> {
    let l = sqlx::query("SELECT credential_id FROM usuarios_passkeys WHERE usuario_id = $1 AND revogada_em IS NULL ORDER BY criado_em DESC").bind(usuario_id).fetch_all(pg).await?;
    Ok(l.iter().map(|r| Ativa { credential_id: r.get("credential_id") }).collect())
}

// ------------------------------------------------------------------ cadastro

/// Opções para `navigator.credentials.create`. Exige sessão completa (rota).
async fn opcoes_de_registro(e: &Estado, usuario_id: &str) -> Result<Value, Dom> {
    let u = conta(&e.pg, usuario_id).await?;
    let cfg = config_do_app(&e.pg, u.app_id).await?;
    let existentes = ativas(&e.pg, u.id).await?;
    if existentes.len() >= MAX_PASSKEYS_POR_CONTA {
        return Err(Dom::novo("PASSKEY_LIMITE"));
    }
    let excluir: Vec<String> = existentes.into_iter().map(|a| a.credential_id).collect();
    let (opcoes, desafio) = webauthn::opcoes_de_registro(&cfg.app_nome, &cfg.rp_id, u.id.to_string().as_bytes(), &u.email, &nome_de_exibicao(&u), &excluir, webauthn::selecao_da_conta());
    let dados = crate::jwt::mapa(vec![("action", json!("passkey-registro")), ("ch", json!(desafio)), ("sub", json!(u.id.to_string()))]);
    Ok(json!({ "opcoes": opcoes, "challengeToken": passe::emitir(e, dados)? }))
}

/// Confere a resposta do cadastro; qualquer falha vira `PASSKEY_INVALIDA`.
fn conferir_cadastro(resposta: &Value, p: &Value, cfg: &ConfigDoApp, quem: &str) -> Result<webauthn::Credencial, Dom> {
    webauthn::verificar_registro(resposta, &texto_do_passe(p, "ch"), &cfg.origem, &cfg.rp_id).map_err(|m| {
        eprintln!("[{quem}] cadastro recusado: {m}");
        Dom::novo("PASSKEY_INVALIDA")
    })
}

async fn verificar_registro(e: &Estado, usuario_id: &str, token: Option<&Value>, resposta: Option<&Value>, nome: Option<&Value>) -> Result<Value, Dom> {
    let p = passe::ler(e, token, &["passkey-registro"])?;
    if passe::campo(&p, "sub") != Some(usuario_id) {
        return Err(Dom::novo("CHALLENGE_INVALIDO"));
    }
    let u = conta(&e.pg, usuario_id).await?;
    let cfg = config_do_app(&e.pg, u.app_id).await?;
    let Some(resposta) = resposta.filter(|r| r.is_object() || r.is_array()) else { return Err(Dom::novo("PASSKEY_INVALIDA")) };
    passe::queimar(&p)?;
    let c = conferir_cadastro(resposta, &p, &cfg, "PasskeyService")?;
    let r = sqlx::query(&format!(
        "INSERT INTO usuarios_passkeys (usuario_id, rp_id, credential_id, public_key, counter, transports, nome) VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id, nome, {} AS criado_em, {} AS ultimo_uso",
        iso("criado_em"),
        iso("ultimo_uso")
    ))
    .bind(u.id)
    .bind(&cfg.rp_id)
    .bind(&c.id)
    .bind(webauthn::b64(&c.chave_cose))
    .bind(c.contador as i64)
    .bind(transports_texto(&c))
    .bind(nome_limpo(nome, "Aparelho"))
    .fetch_one(&e.pg)
    .await;
    match r {
        Ok(l) => Ok(linha_da_passkey(&l)),
        Err(x) if violacao_unica(&x) => Err(Dom::novo("PASSKEY_JA_CADASTRADA")),
        Err(x) => Err(x.into()),
    }
}

// ------------------------------------------------------------------ login

/// Opções para `navigator.credentials.get`: sem lista de credenciais, o aparelho mostra as passkeys que tem para o domínio. Público.
async fn opcoes_de_login(e: &Estado, app_id: Option<&Value>) -> Result<Value, Dom> {
    let cfg = config_do_app(&e.pg, id_do_app(app_id)?).await?;
    let (opcoes, desafio) = webauthn::opcoes_de_login(&cfg.rp_id, None);
    let dados = crate::jwt::mapa(vec![("action", json!("passkey-login")), ("ch", json!(desafio)), ("app_id", json!(cfg.app_id.to_string()))]);
    Ok(json!({ "opcoes": opcoes, "challengeToken": passe::emitir(e, dados)? }))
}

struct Entrada {
    usuario_id: i32,
    aparelho_id: Option<String>,
    vaga: Option<String>,
    nome: String,
}

/// Confere a assinatura e devolve a conta e o aparelho da passkey (a sessão quem emite é o login).
async fn verificar_login(e: &Estado, app_id: Option<&Value>, token: Option<&Value>, resposta: Option<&Value>) -> Result<Entrada, Dom> {
    let p = passe::ler(e, token, &["passkey-login"])?;
    if passe::campo(&p, "app_id") != Some(app_como_texto(app_id).as_str()) {
        return Err(Dom::novo("CHALLENGE_INVALIDO"));
    }
    let cfg = config_do_app(&e.pg, id_do_app(app_id)?).await?;
    let Some(cred_id) = resposta.and_then(|r| r.get("id")).and_then(|i| i.as_str()).filter(|i| !i.is_empty()) else { return Err(Dom::novo("PASSKEY_INVALIDA")) };
    passe::queimar(&p)?;
    let l = sqlx::query(
        "SELECT k.id, k.usuario_id, k.rp_id, k.public_key, k.counter, k.aparelho_id, k.vaga, k.nome, u.app_id
         FROM usuarios_passkeys k JOIN usuarios u ON u.id = k.usuario_id WHERE k.credential_id = $1 AND k.revogada_em IS NULL LIMIT 1",
    )
    .bind(cred_id)
    .fetch_optional(&e.pg)
    .await?;
    // Passkey de outro app (ou revogada) recebe a mesma resposta de assinatura errada.
    let Some(l) = l.filter(|l| l.get::<Option<i32>, _>("app_id") == Some(cfg.app_id) && l.get::<String, _>("rp_id") == cfg.rp_id) else { return Err(Dom::novo("PASSKEY_INVALIDA")) };
    let (id, chave, contador): (i32, String, i64) = (l.get("id"), l.get("public_key"), l.get("counter"));
    let novo = webauthn::de_b64(&chave)
        .and_then(|c| webauthn::verificar_autenticacao(resposta.unwrap_or(&Value::Null), &texto_do_passe(&p, "ch"), &cfg.origem, &cfg.rp_id, &c, contador as u32))
        .map_err(|m| {
            eprintln!("[PasskeyService] login recusado (passkey {id}): {m}");
            Dom::novo("PASSKEY_INVALIDA")
        })?;
    sqlx::query("UPDATE usuarios_passkeys SET counter = $1, ultimo_uso = (now() AT TIME ZONE 'utc') WHERE id = $2").bind(novo as i64).bind(id).execute(&e.pg).await?;
    Ok(Entrada { usuario_id: l.get("usuario_id"), aparelho_id: l.get("aparelho_id"), vaga: l.get("vaga"), nome: l.get("nome") })
}

// ------------------------------------------------------------------ biometria do celular liberado

struct Celular {
    usuario_id: i32,
    aparelho_id: String,
    aparelho_nome: Option<String>,
    nome: Option<String>,
    email: String,
    app_id: i32,
}

/// A sessão é de um celular liberado e ainda não removido desta conta?
async fn celular_da_sessao(pg: &PgPool, sessao: &crate::sessao::Sessao) -> Result<Celular, Dom> {
    let nao = || Dom::novo("APARELHO_NAO_LIBERADO");
    let usuario_id = sessao.sub.trim().parse::<i32>().ok().filter(|i| *i > 0).ok_or_else(nao)?;
    let apa = sessao.claims.get("apa").and_then(|a| a.as_str()).filter(|a| !a.is_empty()).ok_or_else(nao)?;
    let l = sqlx::query(
        "SELECT u.id, u.nome, u.email, u.app_id, u.status, l.aparelho_id, l.aparelho_nome, l.tipo
         FROM aparelhos_liberados l JOIN usuarios u ON u.id = l.usuario_id
         WHERE l.usuario_id = $1 AND l.aparelho_id = $2 AND l.removido_em IS NULL LIMIT 1",
    )
    .bind(usuario_id)
    .bind(apa)
    .fetch_optional(pg)
    .await?;
    let Some(l) = l else { return Err(nao()) };
    let app_id = l.get::<Option<i32>, _>("app_id").filter(|a| *a != 0).ok_or_else(nao)?;
    if l.get::<Option<String>, _>("tipo").as_deref() != Some("celular") {
        return Err(nao());
    }
    if l.get::<Option<String>, _>("status").as_deref() != Some("ativo") {
        return Err(Dom::novo("USUARIO_BLOQUEADO"));
    }
    Ok(Celular { usuario_id, aparelho_id: l.get("aparelho_id"), aparelho_nome: l.get("aparelho_nome"), nome: l.get("nome"), email: l.get("email"), app_id })
}

async fn opcoes_do_aparelho(e: &Estado, sessao: &crate::sessao::Sessao) -> Result<Value, Dom> {
    let c = celular_da_sessao(&e.pg, sessao).await?;
    let cfg = config_do_app(&e.pg, c.app_id).await?;
    let exibicao = c.nome.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| c.email.clone());
    let (opcoes, desafio) = webauthn::opcoes_de_registro(&cfg.app_nome, &cfg.rp_id, c.usuario_id.to_string().as_bytes(), &c.email, &exibicao, &[], webauthn::selecao_do_celular());
    let dados = crate::jwt::mapa(vec![
        ("action", json!("biometria-aparelho")),
        ("ch", json!(desafio)),
        ("sub", json!(c.usuario_id.to_string())),
        ("app_id", json!(c.app_id.to_string())),
        ("apa", json!(c.aparelho_id)),
    ]);
    Ok(json!({ "opcoes": opcoes, "challengeToken": passe::emitir(e, dados)? }))
}

async fn concluir_do_aparelho(e: &Estado, sessao: &crate::sessao::Sessao, token: Option<&Value>, resposta: Option<&Value>, ip: &str) -> Result<(), Dom> {
    let p = passe::ler(e, token, &["biometria-aparelho"])?;
    let c = celular_da_sessao(&e.pg, sessao).await?;
    if passe::campo(&p, "sub") != Some(c.usuario_id.to_string().as_str()) || passe::campo(&p, "apa") != Some(c.aparelho_id.as_str()) {
        return Err(Dom::novo("CHALLENGE_INVALIDO"));
    }
    let cfg = config_do_app(&e.pg, c.app_id).await?;
    let Some(resposta) = resposta.filter(|r| r.is_object() || r.is_array()) else { return Err(Dom::novo("PASSKEY_INVALIDA")) };
    passe::queimar(&p)?;
    let cred = conferir_cadastro(resposta, &p, &cfg, "BiometriaAparelho")?;

    let nome: String = c.aparelho_nome.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "Celular".into()).chars().take(120).collect();
    let mut tx = e.pg.begin().await?;
    // Uma biometria por aparelho: a anterior deste celular deixa de valer.
    sqlx::query("UPDATE usuarios_passkeys SET revogada_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND aparelho_id = $2 AND vaga IS NULL AND revogada_em IS NULL")
        .bind(c.usuario_id)
        .bind(&c.aparelho_id)
        .execute(&mut *tx)
        .await?;
    let ins = sqlx::query("INSERT INTO usuarios_passkeys (usuario_id, rp_id, credential_id, public_key, counter, transports, nome, aparelho_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind(c.usuario_id)
        .bind(&cfg.rp_id)
        .bind(&cred.id)
        .bind(webauthn::b64(&cred.chave_cose))
        .bind(cred.contador as i64)
        .bind(transports_texto(&cred))
        .bind(&nome)
        .bind(&c.aparelho_id)
        .execute(&mut *tx)
        .await;
    if let Err(x) = ins {
        return Err(if violacao_unica(&x) { Dom::novo("PASSKEY_JA_CADASTRADA") } else { x.into() });
    }
    tx.commit().await?;
    let ap = AparelhoDoLogin { id: Some(c.aparelho_id.clone()), nome: c.aparelho_nome.clone(), ip: Some(ip.chars().take(64).collect()), tipo: "celular".into() };
    aparelho::registrar(&e.pg, aparelho::Evento { app_id: c.app_id, usuario_id: Some(c.usuario_id), conta: None, evento: "liberado", aparelho: Some(&ap), detalhe: Some("biometria cadastrada no celular liberado") }).await;
    Ok(())
}

// ------------------------------------------------------------------ gestão

async fn listar(pg: &PgPool, usuario_id: &str) -> Result<Value, Dom> {
    let id: i32 = usuario_id.trim().parse().map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let l = sqlx::query(&format!(
        "SELECT id, nome, {} AS criado_em, {} AS ultimo_uso FROM usuarios_passkeys WHERE usuario_id = $1 AND revogada_em IS NULL ORDER BY criado_em DESC",
        iso("criado_em"),
        iso("ultimo_uso")
    ))
    .bind(id)
    .fetch_all(pg)
    .await?;
    Ok(Value::Array(l.iter().map(linha_da_passkey).collect()))
}

async fn revogar(pg: &PgPool, usuario_id: &str, id: i32) -> Result<(), Dom> {
    let uid: i32 = usuario_id.trim().parse().map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let r = sqlx::query("UPDATE usuarios_passkeys SET revogada_em = (now() AT TIME ZONE 'utc') WHERE id = $1 AND usuario_id = $2 AND revogada_em IS NULL RETURNING id").bind(id).bind(uid).fetch_optional(pg).await?;
    if r.is_none() {
        return Err(Dom::novo("PASSKEY_NAO_ENCONTRADA"));
    }
    Ok(())
}

// ------------------------------------------------------------------ rotas da passkey

/// Os erros do `passkeys.ts`.
fn responder(d: Dom, acao: &str) -> ApiErro {
    use StatusCode as S;
    match d.codigo {
        "PASSKEY_INDISPONIVEL" => resp(S::NOT_FOUND, d.codigo, "O login por biometria não está disponível para esta conta."),
        "CHALLENGE_INVALIDO" => resp(S::UNAUTHORIZED, d.codigo, "A janela da biometria expirou. Tente de novo."),
        "PASSKEY_INVALIDA" => resp(S::UNAUTHORIZED, d.codigo, "Não foi possível confirmar a biometria. Entre com e-mail e senha."),
        "PASSKEY_JA_CADASTRADA" => resp(S::CONFLICT, d.codigo, "Este aparelho já está cadastrado."),
        "PASSKEY_LIMITE" => resp(S::CONFLICT, d.codigo, "Limite de aparelhos com biometria atingido. Remova um para cadastrar outro."),
        "PASSKEY_NAO_ENCONTRADA" => resp(S::NOT_FOUND, d.codigo, "Aparelho não encontrado."),
        "USUARIO_INVALIDO" => resp(S::UNAUTHORIZED, d.codigo, "Sessão inválida."),
        "USUARIO_BLOQUEADO" | "APP_BLOQUEADO" | "APP_NAO_AUTENTICA_NO_HUB" => resp(S::FORBIDDEN, d.codigo, "Acesso bloqueado. Fale com o suporte."),
        "APARELHO_NAO_LIBERADO" => resp(S::FORBIDDEN, d.codigo, "Este celular não está liberado. Entre com o CPF e a senha para pedir a liberação."),
        "APARELHO_EM_USO" => resp(S::CONFLICT, d.codigo, "A vaga deste celular está com outro aparelho. Peça ao escritório um link novo."),
        _ => interno("PasskeyController", acao, &d),
    }
}

fn gestao(e: &Estado, s: &crate::sessao::Sessao) -> Result<(), ApiErro> {
    e.limites.conferir(&limite::GESTAO_2FA, &format!("u{}", s.sub))
}

fn passkey_ip(e: &Estado, h: &HeaderMap, peer: SocketAddr) -> Result<String, ApiErro> {
    let ip = login::ip_do_cliente(h, peer);
    e.limites.conferir(&limite::PASSKEY, &ip)?;
    Ok(ip)
}

/// GET /auth/passkey/disponivel?app_id= — a tela de login decide se mostra o botão.
pub async fn disponivel(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiErro> {
    passkey_ip(&e, &h, peer)?;
    let app = q.get("app_id").map(|v| Value::String(v.clone()));
    let disponivel = match id_do_app(app.as_ref()) {
        Ok(id) => config_do_app(&e.pg, id).await.is_ok(),
        Err(_) => false,
    };
    let so_app = match id_do_app(app.as_ref()) {
        Ok(id) if id > 0 => sqlx::query_scalar::<_, bool>("SELECT computador_so_app FROM aplicativos WHERE id = $1").bind(id).fetch_optional(&e.pg).await.ok().flatten().unwrap_or(false),
        _ => false,
    };
    Ok(Json(json!({ "disponivel": disponivel, "computador_so_app": so_app })))
}

/// POST /auth/passkey/login/opcoes — público; não diz se alguma conta existe.
pub async fn login_opcoes(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    passkey_ip(&e, &h, peer)?;
    let c = login::corpo(&b);
    opcoes_de_login(&e, c.get("app_id")).await.map(Json).map_err(|d| responder(d, "opcoesDeLogin"))
}

/// POST /auth/passkey/login/verificar — devolve a mesma sessão do login normal.
pub async fn login_verificar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let ip = passkey_ip(&e, &h, peer)?;
    let c = login::corpo(&b);
    let r = verificar_login(&e, c.get("app_id"), c.get("challengeToken"), c.get("resposta")).await.map_err(|d| responder(d, "verificarLogin"))?;
    let mut feito = async {
        let uid = r.usuario_id.to_string();
        // Passkey de celular vinculado: a sessão sai presa ao aparelho dela.
        if let (Some(apa), Some(vaga)) = (&r.aparelho_id, r.vaga.as_deref().filter(|v| matches!(*v, "celular" | "celular2"))) {
            let ap = AparelhoDoLogin { id: Some(apa.clone()), nome: Some(r.nome.clone()), ip: Some(ip.clone()), tipo: vaga.to_string() };
            let mut s = login::emitir_sessao_com_aparelho(&e, &uid, &ap).await?;
            s["aparelho_id"] = json!(apa);
            return Ok(s);
        }
        // Passkey de celular liberado: vale só com a chave daquele aparelho liberado.
        if r.aparelho_id.is_some() {
            let cab = |n: &str| h.get(n).and_then(|v| v.to_str().ok());
            let tipo = tipo_de(cab("user-agent"), cab("sec-ch-ua-mobile"), c.get("aparelho_nome").and_then(|n| n.as_str()));
            let ap = normalizar(c.get("aparelho_id"), c.get("aparelho_nome"), Some(&ip), tipo);
            let chave = c.get("aparelho_confianca").and_then(|k| k.as_str());
            return login::sessao_por_biometria_liberada(&e, &uid, &ap, chave).await;
        }
        login::emitir_sessao_para_usuario(&e, &uid).await
    }
    .await;
    if let Err(d) = feito.as_mut() {
        return Err(responder(Dom { codigo: d.codigo, extra: d.extra.take() }, "verificarLogin"));
    }
    feito.map(Json).map_err(|d| responder(d, "verificarLogin"))
}

/// POST /auth/passkey/registro/opcoes — só com sessão completa (senha + 2FA).
pub async fn registro_opcoes(State(e): State<Estado>, SessaoNormal(s): SessaoNormal) -> Result<Json<Value>, ApiErro> {
    gestao(&e, &s)?;
    opcoes_de_registro(&e, &s.usuario()).await.map(Json).map_err(|d| responder(d, "opcoesDeRegistro"))
}

/// POST /auth/passkey/registro/verificar
pub async fn registro_verificar(State(e): State<Estado>, SessaoNormal(s): SessaoNormal, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    gestao(&e, &s)?;
    let c = login::corpo(&b);
    verificar_registro(&e, &s.usuario(), c.get("challengeToken"), c.get("resposta"), c.get("nome")).await.map(|v| (StatusCode::CREATED, Json(v))).map_err(|d| responder(d, "verificarRegistro"))
}

/// POST /auth/aparelho/biometria/opcoes — sessão de um celular liberado.
pub async fn aparelho_opcoes(State(e): State<Estado>, SessaoNormal(s): SessaoNormal) -> Result<Json<Value>, ApiErro> {
    gestao(&e, &s)?;
    opcoes_do_aparelho(&e, &s).await.map(Json).map_err(|d| responder(d, "opcoesDoAparelho"))
}

/// POST /auth/aparelho/biometria/concluir `{ challengeToken, resposta }`
pub async fn aparelho_concluir(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, SessaoNormal(s): SessaoNormal, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    gestao(&e, &s)?;
    let c = login::corpo(&b);
    let ip = login::ip_do_cliente(&h, peer);
    concluir_do_aparelho(&e, &s, c.get("challengeToken"), c.get("resposta"), &ip).await.map(|_| (StatusCode::CREATED, Json(json!({ "ok": true })))).map_err(|d| responder(d, "concluirDoAparelho"))
}

/// GET /auth/passkey — os aparelhos com biometria da própria conta.
pub async fn lista(State(e): State<Estado>, SessaoNormal(s): SessaoNormal) -> Result<Json<Value>, ApiErro> {
    listar(&e.pg, &s.usuario()).await.map(Json).map_err(|d| responder(d, "listar"))
}

/// DELETE /auth/passkey/:id — remove a biometria de um aparelho da própria conta.
pub async fn remover(State(e): State<Estado>, SessaoNormal(s): SessaoNormal, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    gestao(&e, &s)?;
    let r = match id_da_rota(&id) {
        Ok(i) => revogar(&e.pg, &s.usuario(), i).await,
        Err(d) => Err(d),
    };
    r.map(|_| Json(json!({ "message": "Biometria removida deste aparelho." }))).map_err(|d| responder(d, "revogar"))
}

// ------------------------------------------------------------------ entrada pelo cofre

fn eh_uuid(t: &str) -> bool {
    t.len() == 36 && t.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
}

fn chave_publica_valida(t: &str) -> bool {
    t.len() == 43 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn assinatura_valida(t: &str) -> bool {
    t.len() == 86 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// O que a chave do cofre assina: amarra a assinatura à ação, ao app, à conta e ao desafio de uso único.
pub fn mensagem_da_entrada(acao: &str, app_id: i32, usuario_id: i32, desafio: &str) -> String {
    format!("loginhub-cofre-entrada-v1|{acao}|{app_id}|{usuario_id}|{desafio}")
}

fn assinatura_confere(chave_publica: &str, mensagem: &str, assinatura: Option<&Value>) -> bool {
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    let Some(a) = assinatura.and_then(|a| a.as_str()).filter(|a| assinatura_valida(a)) else { return false };
    if !chave_publica_valida(chave_publica) {
        return false;
    }
    let (Ok(x), Ok(sig)) = (webauthn::de_b64(chave_publica), webauthn::de_b64(a)) else { return false };
    let (Ok(x), Ok(sig)) = (<[u8; 32]>::try_from(x.as_slice()), Signature::from_slice(&sig)) else { return false };
    VerifyingKey::from_bytes(&x).map(|vk| vk.verify(mensagem.as_bytes(), &sig).is_ok()).unwrap_or(false)
}

fn url_do_cofre(e: &Estado, passe: &str) -> String {
    format!("{}/cofre/entrada?passe={passe}", e.cfg.ui_url.trim_end_matches('/'))
}

fn desafio_da_entrada() -> String {
    webauthn::desafio_novo()
}

async fn entrada_opcoes_de_registro(e: &Estado, usuario_id: &str) -> Result<Value, Dom> {
    let u = conta(&e.pg, usuario_id).await?;
    let cfg = config_do_app(&e.pg, u.app_id).await?;
    let dados = crate::jwt::mapa(vec![("action", json!("cofre-registro")), ("ch", json!(desafio_da_entrada())), ("sub", json!(u.id.to_string())), ("app_id", json!(cfg.app_id.to_string()))]);
    let passe = passe::emitir(e, dados)?;
    Ok(json!({ "url": url_do_cofre(e, &passe), "passe": passe }))
}

async fn entrada_opcoes_de_login(e: &Estado, app_id: Option<&Value>) -> Result<Value, Dom> {
    let cfg = config_do_app(&e.pg, id_do_app(app_id)?).await?;
    let dados = crate::jwt::mapa(vec![("action", json!("cofre-login")), ("ch", json!(desafio_da_entrada())), ("app_id", json!(cfg.app_id.to_string()))]);
    let passe = passe::emitir(e, dados)?;
    Ok(json!({ "url": url_do_cofre(e, &passe), "passe": passe }))
}

fn id_do_passe(p: &Value) -> Result<i32, Dom> {
    id_do_app(Some(&Value::String(texto_do_passe(p, "app_id"))))
}

/// O que o cofre mostra antes de guardar ou de assinar. Não queima o passe.
async fn descrever_entrada(e: &Estado, passe_texto: Option<&Value>) -> Result<Value, Dom> {
    let p = passe::ler(e, passe_texto, &["cofre-registro", "cofre-login"])?;
    let cfg = config_do_app(&e.pg, id_do_passe(&p)?).await?;
    let app = json!({ "id": cfg.app_id, "nome": cfg.app_nome, "origem": cfg.origem });
    if passe::campo(&p, "action") == Some("cofre-login") {
        return Ok(json!({ "acao": "entrar", "app": app }));
    }
    let u = conta(&e.pg, &texto_do_passe(&p, "sub")).await?;
    if u.app_id != cfg.app_id {
        return Err(Dom::novo("CHALLENGE_INVALIDO"));
    }
    Ok(json!({ "acao": "cadastro", "app": app, "conta": { "id": u.id, "nome": u.nome, "email": u.email } }))
}

/// Guarda a chave pública que o cofre do `dono` gerou para a conta do passe.
async fn registrar_entrada(e: &Estado, dono: &str, c: &Value) -> Result<Value, Dom> {
    let p = passe::ler(e, c.get("passe"), &["cofre-registro"])?;
    let u = conta(&e.pg, &texto_do_passe(&p, "sub")).await?;
    let cfg = config_do_app(&e.pg, id_do_passe(&p)?).await?;
    if u.app_id != cfg.app_id {
        return Err(Dom::novo("CHALLENGE_INVALIDO"));
    }
    let id = js_texto(c.get("id"));
    let chave = js_texto(c.get("chave_publica"));
    if !eh_uuid(&id) || !chave_publica_valida(&chave) {
        return Err(Dom::novo("ENTRADA_INVALIDA"));
    }
    if !assinatura_confere(&chave, &mensagem_da_entrada("cadastro", cfg.app_id, u.id, &texto_do_passe(&p, "ch")), c.get("assinatura")) {
        return Err(Dom::novo("ENTRADA_INVALIDA"));
    }
    let ativas: i64 = sqlx::query_scalar("SELECT count(*) FROM cofre_entradas WHERE usuario_id = $1 AND revogada_em IS NULL").bind(u.id).fetch_one(&e.pg).await?;
    if ativas >= MAX_ENTRADAS_POR_CONTA {
        return Err(Dom::novo("PASSKEY_LIMITE"));
    }
    passe::queimar(&p)?;
    let r = sqlx::query(&format!(
        "INSERT INTO cofre_entradas (id, dono, usuario_id, chave_publica, nome) VALUES ($1::uuid, $2, $3, $4, $5)
         RETURNING id::text AS id, nome, {} AS criado_em, {} AS ultimo_uso",
        iso("criado_em"),
        iso("ultimo_uso")
    ))
    .bind(&id)
    .bind(dono)
    .bind(u.id)
    .bind(&chave)
    .bind(nome_limpo(c.get("nome"), "Cofre do LoginHUB"))
    .fetch_one(&e.pg)
    .await;
    match r {
        Ok(l) => Ok(json!({
            "id": l.get::<String, _>("id"), "nome": l.get::<String, _>("nome"), "criado_em": l.get::<Option<String>, _>("criado_em"), "ultimo_uso": l.get::<Option<String>, _>("ultimo_uso"),
            "app": { "id": cfg.app_id, "nome": cfg.app_nome, "origem": cfg.origem },
        })),
        Err(x) if violacao_unica(&x) => Err(Dom::novo("PASSKEY_JA_CADASTRADA")),
        Err(x) => Err(x.into()),
    }
}

/// Confere a assinatura do cofre e devolve o id da conta (a sessão quem emite é o login).
async fn verificar_entrada(e: &Estado, app_id: Option<&Value>, passe_texto: Option<&Value>, entrada_id: Option<&Value>, assinatura: Option<&Value>) -> Result<String, Dom> {
    let p = passe::ler(e, passe_texto, &["cofre-login"])?;
    if passe::campo(&p, "app_id") != Some(app_como_texto(app_id).as_str()) {
        return Err(Dom::novo("CHALLENGE_INVALIDO"));
    }
    let cfg = config_do_app(&e.pg, id_do_app(app_id)?).await?;
    let Some(entrada) = entrada_id.and_then(|i| i.as_str()).filter(|i| eh_uuid(i)) else { return Err(Dom::novo("ENTRADA_INVALIDA")) };
    passe::queimar(&p)?;
    let l = sqlx::query(
        "SELECT k.id::text AS id, k.usuario_id, k.chave_publica, u.app_id FROM cofre_entradas k JOIN usuarios u ON u.id = k.usuario_id
         WHERE k.id = $1::uuid AND k.revogada_em IS NULL LIMIT 1",
    )
    .bind(entrada)
    .fetch_optional(&e.pg)
    .await?;
    let Some(l) = l.filter(|l| l.get::<Option<i32>, _>("app_id") == Some(cfg.app_id)) else { return Err(Dom::novo("ENTRADA_INVALIDA")) };
    let (id, usuario, chave): (String, i32, String) = (l.get("id"), l.get("usuario_id"), l.get("chave_publica"));
    if !assinatura_confere(&chave, &mensagem_da_entrada("entrar", cfg.app_id, usuario, &texto_do_passe(&p, "ch")), assinatura) {
        eprintln!("[PasskeyService] entrada pelo cofre recusada ({id})");
        return Err(Dom::novo("ENTRADA_INVALIDA"));
    }
    // Conta bloqueada (ou virou CPF) não entra, mesmo com a chave certa.
    conta(&e.pg, &usuario.to_string()).await?;
    sqlx::query("UPDATE cofre_entradas SET ultimo_uso = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid").bind(&id).execute(&e.pg).await?;
    Ok(usuario.to_string())
}

async fn listar_entradas(pg: &PgPool, usuario_id: &str) -> Result<Value, Dom> {
    let id: i32 = usuario_id.trim().parse().map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let l = sqlx::query(&format!(
        "SELECT id::text AS id, nome, {} AS criado_em, {} AS ultimo_uso FROM cofre_entradas WHERE usuario_id = $1 AND revogada_em IS NULL ORDER BY criado_em DESC",
        iso("criado_em"),
        iso("ultimo_uso")
    ))
    .bind(id)
    .fetch_all(pg)
    .await?;
    Ok(Value::Array(l.iter().map(|r| json!({ "id": r.get::<String, _>("id"), "nome": r.get::<String, _>("nome"), "criado_em": r.get::<Option<String>, _>("criado_em"), "ultimo_uso": r.get::<Option<String>, _>("ultimo_uso") })).collect()))
}

/// Tira uma entrada: pela conta do app (`usuario_id`) ou pelo dono do cofre (`dono`, ao apagar o item).
async fn revogar_entrada(pg: &PgPool, id: &str, usuario_id: Option<&str>, dono: Option<&str>) -> Result<(), Dom> {
    let nao = || Dom::novo("PASSKEY_NAO_ENCONTRADA");
    if !eh_uuid(id) || (usuario_id.is_none() && dono.is_none()) {
        return Err(nao());
    }
    let r = if let Some(u) = usuario_id {
        let u: i32 = u.trim().parse().map_err(|_| Dom::novo("ERRO_INTERNO"))?;
        sqlx::query("UPDATE cofre_entradas SET revogada_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND usuario_id = $2 AND revogada_em IS NULL RETURNING id").bind(id).bind(u).fetch_optional(pg).await?
    } else {
        sqlx::query("UPDATE cofre_entradas SET revogada_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND dono = $2 AND revogada_em IS NULL RETURNING id").bind(id).bind(dono).fetch_optional(pg).await?
    };
    r.map(|_| ()).ok_or_else(nao)
}

/// Os erros do `entradas.ts`.
fn responder_entrada(d: Dom, acao: &str) -> ApiErro {
    use StatusCode as S;
    match d.codigo {
        "PASSKEY_INDISPONIVEL" => resp(S::NOT_FOUND, d.codigo, "A entrada pelo cofre não está disponível para este aplicativo."),
        "CHALLENGE_INVALIDO" => resp(S::UNAUTHORIZED, d.codigo, "O pedido do cofre expirou (vale 5 minutos). Tente de novo pelo aplicativo."),
        "ENTRADA_INVALIDA" => resp(S::UNAUTHORIZED, d.codigo, "O cofre não confirmou a entrada. Entre com e-mail e senha."),
        "PASSKEY_JA_CADASTRADA" => resp(S::CONFLICT, d.codigo, "Esta entrada já está guardada."),
        "PASSKEY_LIMITE" => resp(S::CONFLICT, d.codigo, "Limite de entradas pelo cofre atingido. Tire uma para guardar outra."),
        "PASSKEY_NAO_ENCONTRADA" => resp(S::NOT_FOUND, d.codigo, "Entrada não encontrada."),
        "USUARIO_INVALIDO" => resp(S::UNAUTHORIZED, d.codigo, "Sessão inválida."),
        "USUARIO_BLOQUEADO" | "APP_BLOQUEADO" => resp(S::FORBIDDEN, d.codigo, "Acesso bloqueado. Fale com o suporte."),
        _ => interno("EntradaController", acao, &d),
    }
}

/// POST /auth/cofre-entrada/login/opcoes `{ app_id }` → `{ passe, url }`
pub async fn entrada_login_opcoes(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    passkey_ip(&e, &h, peer)?;
    entrada_opcoes_de_login(&e, login::corpo(&b).get("app_id")).await.map(Json).map_err(|d| responder_entrada(d, "opcoesDeLogin"))
}

/// POST /auth/cofre-entrada/login/verificar `{ app_id, passe, entrada_id, assinatura }` → a mesma sessão do login normal.
pub async fn entrada_login_verificar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    passkey_ip(&e, &h, peer)?;
    let c = login::corpo(&b);
    let r = match verificar_entrada(&e, c.get("app_id"), c.get("passe"), c.get("entrada_id"), c.get("assinatura")).await {
        Ok(u) => login::emitir_sessao_para_usuario(&e, &u).await,
        Err(d) => Err(d),
    };
    r.map(Json).map_err(|d| responder_entrada(d, "verificarLogin"))
}

/// POST /auth/cofre-entrada/registro/opcoes — só com sessão completa.
pub async fn entrada_registro_opcoes(State(e): State<Estado>, SessaoNormal(s): SessaoNormal) -> Result<Json<Value>, ApiErro> {
    gestao(&e, &s)?;
    entrada_opcoes_de_registro(&e, &s.usuario()).await.map(Json).map_err(|d| responder_entrada(d, "opcoesDeRegistro"))
}

/// GET /auth/cofre-entrada
pub async fn entrada_lista(State(e): State<Estado>, SessaoNormal(s): SessaoNormal) -> Result<Json<Value>, ApiErro> {
    listar_entradas(&e.pg, &s.usuario()).await.map(Json).map_err(|d| responder_entrada(d, "listar"))
}

/// DELETE /auth/cofre-entrada/:id
pub async fn entrada_remover(State(e): State<Estado>, SessaoNormal(s): SessaoNormal, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    gestao(&e, &s)?;
    revogar_entrada(&e.pg, &id, Some(&s.usuario()), None).await.map(|_| Json(json!({ "message": "Entrada pelo cofre tirada." }))).map_err(|d| responder_entrada(d, "revogar"))
}

/// POST /cofre/entradas/pedido `{ passe }` — o que o cofre mostra antes de guardar ou assinar.
pub async fn cofre_pedido(State(e): State<Estado>, d: Dono, b: Bytes) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    let _ = &d;
    let mut cab = HeaderMap::new();
    cab.insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    descrever_entrada(&e, login::corpo(&b).get("passe")).await.map(|v| (cab, Json(v))).map_err(|d| responder_entrada(d, "pedido"))
}

/// POST /cofre/entradas `{ id, passe, nome, chave_publica, assinatura }` — só pelo navegador.
pub async fn cofre_registrar(State(e): State<Estado>, d: Dono, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    if d.aparelho_id.is_some() {
        return Err(resp(StatusCode::FORBIDDEN, "APARELHO_NAO_CADASTRA", "Guarde a entrada pelo navegador."));
    }
    registrar_entrada(&e, &d.dono, &login::corpo(&b)).await.map(|v| (StatusCode::CREATED, Json(v))).map_err(|x| responder_entrada(x, "registrar"))
}

/// DELETE /cofre/entradas/:id — o item da chave foi apagado do cofre.
pub async fn cofre_revogar(State(e): State<Estado>, d: Dono, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    if d.aparelho_id.is_some() {
        return Err(resp(StatusCode::FORBIDDEN, "APARELHO_NAO_REVOGA_OUTRO", "Tire a entrada pelo navegador."));
    }
    revogar_entrada(&e.pg, &id, None, Some(&d.dono)).await.map(|_| Json(json!({ "ok": true }))).map_err(|x| responder_entrada(x, "revogarPeloCofre"))
}

// ------------------------------------------------------------------ digital do master

/// O domínio e a origem do painel (`UI_PUBLIC_URL`): uma página de outro endereço não consegue pedir a digital.
fn painel(e: &Estado) -> Result<(String, String), Dom> {
    let (esquema, host, hostname) = dividir_url(&e.cfg.ui_url).ok_or_else(|| Dom::novo("ERRO_INTERNO"))?;
    if esquema != "https" {
        return Err(Dom::novo("PASSKEY_INDISPONIVEL"));
    }
    Ok((hostname, format!("https://{host}")))
}

struct DigitalDoMaster {
    id: i32,
    credential_id: String,
    public_key: String,
    counter: i64,
    nome: String,
}

async fn digitais_do_master(pg: &PgPool) -> Result<Vec<DigitalDoMaster>, Dom> {
    let l = sqlx::query("SELECT id, credential_id, public_key, counter, nome FROM master_passkeys WHERE revogada_em IS NULL ORDER BY criado_em DESC").fetch_all(pg).await?;
    Ok(l.iter().map(|r| DigitalDoMaster { id: r.get("id"), credential_id: r.get("credential_id"), public_key: r.get("public_key"), counter: r.get("counter"), nome: r.get("nome") }).collect())
}

pub async fn master_opcoes_de_registro(e: &Estado) -> Result<Value, Dom> {
    let (rp_id, _) = painel(e)?;
    let existentes = digitais_do_master(&e.pg).await?;
    if existentes.len() >= MAX_PASSKEYS_DO_MASTER {
        return Err(Dom::novo("PASSKEY_LIMITE"));
    }
    let excluir: Vec<String> = existentes.into_iter().map(|d| d.credential_id).collect();
    // Sem `userID` a biblioteca sorteia um: o do master é aleatório.
    let mut id = [0u8; 32];
    getrandom::fill(&mut id).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let (opcoes, desafio) = webauthn::opcoes_de_registro("LoginHUB", &rp_id, &id, "master", "LoginHUB · Master", &excluir, webauthn::selecao_do_master());
    let dados = crate::jwt::mapa(vec![("action", json!("master-registro")), ("ch", json!(desafio))]);
    Ok(json!({ "opcoes": opcoes, "challengeToken": passe::emitir(e, dados)? }))
}

pub async fn master_verificar_registro(e: &Estado, token: Option<&Value>, resposta: Option<&Value>, nome: Option<&Value>) -> Result<Value, Dom> {
    let p = passe::ler(e, token, &["master-registro"])?;
    let (rp_id, origem) = painel(e)?;
    let Some(resposta) = resposta.filter(|r| r.is_object() || r.is_array()) else { return Err(Dom::novo("PASSKEY_INVALIDA")) };
    passe::queimar(&p)?;
    let c = webauthn::verificar_registro(resposta, &texto_do_passe(&p, "ch"), &origem, &rp_id).map_err(|m| {
        eprintln!("[MasterPasskeyService] cadastro recusado: {m}");
        Dom::novo("PASSKEY_INVALIDA")
    })?;
    let r = sqlx::query(&format!(
        "INSERT INTO master_passkeys (credential_id, public_key, counter, transports, nome) VALUES ($1, $2, $3, $4, $5)
         RETURNING id, nome, {} AS criado_em, {} AS ultimo_uso",
        iso("criado_em"),
        iso("ultimo_uso")
    ))
    .bind(&c.id)
    .bind(webauthn::b64(&c.chave_cose))
    .bind(c.contador as i64)
    .bind(transports_texto(&c))
    .bind(nome_limpo(nome, "Aparelho"))
    .fetch_one(&e.pg)
    .await;
    match r {
        Ok(l) => {
            eprintln!("[MasterPasskeyService] digital do master cadastrada: #{} ({})", l.get::<i32, _>("id"), l.get::<String, _>("nome"));
            Ok(linha_da_passkey(&l))
        }
        Err(x) if violacao_unica(&x) => Err(Dom::novo("PASSKEY_JA_CADASTRADA")),
        Err(x) => Err(x.into()),
    }
}

pub async fn master_listar(pg: &PgPool) -> Result<Value, Dom> {
    let l = sqlx::query(&format!("SELECT id, nome, {} AS criado_em, {} AS ultimo_uso FROM master_passkeys WHERE revogada_em IS NULL ORDER BY criado_em DESC", iso("criado_em"), iso("ultimo_uso"))).fetch_all(pg).await?;
    Ok(Value::Array(l.iter().map(linha_da_passkey).collect()))
}

pub async fn master_revogar(pg: &PgPool, id: Option<&str>) -> Result<(), Dom> {
    let nao = || Dom::novo("PASSKEY_NAO_ENCONTRADA");
    let id = id.and_then(|t| t.trim().parse::<f64>().ok()).filter(|f| f.fract() == 0.0 && *f > 0.0 && *f <= i32::MAX as f64).ok_or_else(nao)? as i32;
    let r = sqlx::query("UPDATE master_passkeys SET revogada_em = (now() AT TIME ZONE 'utc') WHERE id = $1 AND revogada_em IS NULL RETURNING id").bind(id).fetch_optional(pg).await?;
    r.map(|_| ()).ok_or_else(nao)
}

async fn master_opcoes_de_login(e: &Estado) -> Result<Value, Dom> {
    let (rp_id, _) = painel(e)?;
    let existentes = digitais_do_master(&e.pg).await?;
    if existentes.is_empty() {
        return Err(Dom::novo("PASSKEY_INDISPONIVEL"));
    }
    let permitidas: Vec<String> = existentes.into_iter().map(|d| d.credential_id).collect();
    let (opcoes, desafio) = webauthn::opcoes_de_login(&rp_id, Some(&permitidas));
    let dados = crate::jwt::mapa(vec![("action", json!("master-login")), ("ch", json!(desafio))]);
    // Digital do master que também abre o cofre (a mesma passkey, com PRF): o sal é público (db/015) e deixa a tela pedir o
    // segredo na MESMA biometria do login, sem uma segunda para abrir o cofre.
    let sais = sqlx::query("SELECT d.credencial_id, d.prf_sal FROM cofre_digitais d JOIN master_passkeys m ON m.credential_id = d.credencial_id AND m.revogada_em IS NULL WHERE d.revogado_em IS NULL AND d.chave_por_digital IS NOT NULL")
        .fetch_all(&e.pg)
        .await?;
    let prf_sais: Map<String, Value> = sais.iter().map(|r| (r.get::<String, _>("credencial_id"), json!(r.get::<String, _>("prf_sal")))).collect();
    Ok(json!({ "opcoes": opcoes, "challengeToken": passe::emitir(e, dados)?, "prfSais": prf_sais }))
}

/// Confere a assinatura. Quem emite a sessão master é o login.
async fn master_verificar_login(e: &Estado, token: Option<&Value>, resposta: Option<&Value>) -> Result<(), Dom> {
    let p = passe::ler(e, token, &["master-login"])?;
    let (rp_id, origem) = painel(e)?;
    let Some(cred_id) = resposta.and_then(|r| r.get("id")).and_then(|i| i.as_str()).filter(|i| !i.is_empty()) else { return Err(Dom::novo("PASSKEY_INVALIDA")) };
    passe::queimar(&p)?;
    let d = digitais_do_master(&e.pg).await?.into_iter().find(|d| d.credential_id == cred_id).ok_or_else(|| Dom::novo("PASSKEY_INVALIDA"))?;
    let novo = webauthn::de_b64(&d.public_key)
        .and_then(|c| webauthn::verificar_autenticacao(resposta.unwrap_or(&Value::Null), &texto_do_passe(&p, "ch"), &origem, &rp_id, &c, d.counter as u32))
        .map_err(|m| {
            eprintln!("[MasterPasskeyService] login recusado (passkey {}): {m}", d.id);
            Dom::novo("PASSKEY_INVALIDA")
        })?;
    sqlx::query("UPDATE master_passkeys SET counter = $1, ultimo_uso = (now() AT TIME ZONE 'utc') WHERE id = $2").bind(novo as i64).bind(d.id).execute(&e.pg).await?;
    eprintln!("[MasterPasskeyService] master entrou pela digital #{} ({})", d.id, d.nome);
    Ok(())
}

/// Os erros do `masterPasskeys.ts`.
pub fn responder_master(d: Dom, acao: &str) -> ApiErro {
    use StatusCode as S;
    match d.codigo {
        "PASSKEY_INDISPONIVEL" => resp(S::NOT_FOUND, d.codigo, "A digital do master não está cadastrada."),
        "CHALLENGE_INVALIDO" => resp(S::UNAUTHORIZED, d.codigo, "A janela da biometria expirou. Tente de novo."),
        "PASSKEY_INVALIDA" => resp(S::UNAUTHORIZED, d.codigo, "Não foi possível confirmar a digital. Entre com a Master Key."),
        "PASSKEY_JA_CADASTRADA" => resp(S::CONFLICT, d.codigo, "Este aparelho já está cadastrado."),
        "PASSKEY_LIMITE" => resp(S::CONFLICT, d.codigo, "Limite de aparelhos com a digital do master atingido. Tire um para cadastrar outro."),
        "PASSKEY_NAO_ENCONTRADA" => resp(S::NOT_FOUND, d.codigo, "Aparelho não encontrado."),
        _ => interno("MasterPasskeyController", acao, &d),
    }
}

/// GET /auth/master-passkey/disponivel
pub async fn master_disponivel(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap) -> Result<Json<Value>, ApiErro> {
    passkey_ip(&e, &h, peer)?;
    digitais_do_master(&e.pg).await.map(|l| Json(json!({ "disponivel": !l.is_empty() }))).map_err(|d| responder_master(d, "disponivel"))
}

/// POST /auth/master-passkey/login/opcoes
pub async fn master_login_opcoes(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap) -> Result<Json<Value>, ApiErro> {
    passkey_ip(&e, &h, peer)?;
    master_opcoes_de_login(&e).await.map(Json).map_err(|d| responder_master(d, "opcoesDeLogin"))
}

/// POST /auth/master-passkey/login/verificar `{ challengeToken, resposta }` → a sessão master.
pub async fn master_login_verificar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    passkey_ip(&e, &h, peer)?;
    let c = login::corpo(&b);
    let r = match master_verificar_login(&e, c.get("challengeToken"), c.get("resposta")).await {
        Ok(()) => match e.master_key.as_deref() {
            Some(chave) => login::emitir_sessao_master(&e, chave),
            None => Err(Dom::novo("ERRO_INTERNO")),
        },
        Err(d) => Err(d),
    };
    let mut cab = HeaderMap::new();
    cab.insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    r.map(|v| (cab, Json(v))).map_err(|d| responder_master(d, "verificarLogin"))
}

#[allow(dead_code)]
fn _usa(_: Map<String, Value>) {}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mensagem_da_entrada_amarra_acao_app_conta_e_desafio() {
        assert_eq!(mensagem_da_entrada("entrar", 3, 7, "abc"), "loginhub-cofre-entrada-v1|entrar|3|7|abc");
    }

    #[test]
    fn app_como_texto_imita_string_de_number() {
        assert_eq!(app_como_texto(Some(&json!(3))), "3");
        assert_eq!(app_como_texto(Some(&json!("3"))), "3");
        assert_eq!(app_como_texto(Some(&json!(" 3 "))), "3");
        assert_eq!(app_como_texto(None), "NaN");
        assert_eq!(app_como_texto(Some(&json!("x"))), "NaN");
    }

    #[test]
    fn uuid_e_chaves_tem_o_formato_esperado() {
        assert!(eh_uuid("0f8fad5b-d9cb-469f-a165-70867728950e"));
        assert!(!eh_uuid("0f8fad5b-d9cb-469f-a165-70867728950"));
        assert!(chave_publica_valida(&"A".repeat(43)));
        assert!(!chave_publica_valida(&"A".repeat(44)));
        assert!(assinatura_valida(&"_".repeat(86)));
    }

    #[test]
    fn assinatura_do_cofre_confere_so_para_a_mensagem_certa() {
        use ed25519_dalek::{Signer, SigningKey};
        let sk = SigningKey::from_bytes(&[5u8; 32]);
        let pub_b64 = webauthn::b64(&sk.verifying_key().to_bytes());
        let m = mensagem_da_entrada("cadastro", 1, 2, "d");
        let a = json!(webauthn::b64(&sk.sign(m.as_bytes()).to_bytes()));
        assert!(assinatura_confere(&pub_b64, &m, Some(&a)));
        assert!(!assinatura_confere(&pub_b64, &mensagem_da_entrada("entrar", 1, 2, "d"), Some(&a)));
    }
}
