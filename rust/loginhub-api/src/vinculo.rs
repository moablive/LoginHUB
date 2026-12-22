//! Aprovação por QR e biometria da conta de CPF (porte do lado do LOGIN do `VinculoService` e do `configDoApp` do `PasskeyService`).
//! Aqui: se a conta entra pela biometria, a origem de WebAuthn do app, a criação do QR do computador e a troca do QR aprovado por
//! sessão. APROVAR no celular exige conferir a assinatura da biometria (WebAuthn): isso é a fase 5.

use crate::{
    aparelho::{self, eh_conta_de_cpf, normalizar, AparelhoDoLogin},
    erro::{ApiErro, Dom},
    login, passe, webauthn, Estado,
};
use axum::{
    body::Bytes,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::net::SocketAddr;

const QR_TTL_S: i64 = 2 * 60;

/// Esta conta entra pelo fluxo da biometria? Só conta de CPF: ou o app já virou (`biometria_obrigatoria`), ou ela tem um aparelho vinculado.
/// Devolve `(ativa, vinculada)`.
pub async fn biometria_ativa(pg: &PgPool, usuario_id: i32, email: &str, app_id: Option<i32>) -> Result<(bool, bool), Dom> {
    let Some(app_id) = app_id.filter(|a| *a != 0 && eh_conta_de_cpf(email)) else { return Ok((false, false)) };
    let obrigatoria: Option<bool> = sqlx::query_scalar("SELECT biometria_obrigatoria FROM aplicativos WHERE id = $1").bind(app_id).fetch_optional(pg).await?;
    let vinculada: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM usuarios_passkeys WHERE usuario_id = $1 AND revogada_em IS NULL AND vaga IS NOT NULL)").bind(usuario_id).fetch_one(pg).await?;
    Ok((vinculada || obrigatoria.unwrap_or(false), vinculada))
}

pub struct ConfigDoApp {
    pub app_id: i32,
    pub app_nome: String,
    pub rp_id: String,
    pub origem: String,
}

/// Divide `https://host:porta/...` em (esquema, `host:porta`, nome do host em minúsculas).
pub fn dividir_url(url: &str) -> Option<(String, String, String)> {
    let (esquema, resto) = url.trim().split_once("://")?;
    let autoridade = resto.split(['/', '?', '#']).next().unwrap_or("");
    let host = autoridade.rsplit_once('@').map(|(_, h)| h).unwrap_or(autoridade);
    let hostname = host.split(':').next().unwrap_or("").to_lowercase();
    Some((esquema.to_lowercase(), host.to_lowercase(), hostname))
}

/// A configuração de WebAuthn do app: o RP e a origem (`https://<host>`) da página dele. Lança `PASSKEY_INDISPONIVEL` ou `APP_BLOQUEADO`.
pub async fn config_do_app(pg: &PgPool, app_id: i32) -> Result<ConfigDoApp, Dom> {
    let indisponivel = || Dom::novo("PASSKEY_INDISPONIVEL");
    let l = sqlx::query("SELECT nome, status, platform_url, webauthn_rp_id, usa_login_hub FROM aplicativos WHERE id = $1").bind(app_id).fetch_optional(pg).await?;
    let Some(l) = l else { return Err(indisponivel()) };
    let (nome, status, url, rp, usa): (String, Option<String>, Option<String>, Option<String>, bool) = (l.get("nome"), l.get("status"), l.get("platform_url"), l.get("webauthn_rp_id"), l.get("usa_login_hub"));
    let (Some(rp), Some(url)) = (rp.filter(|r| !r.is_empty()), url.filter(|u| !u.is_empty())) else { return Err(indisponivel()) };
    if !usa {
        return Err(indisponivel());
    }
    if status.as_deref() != Some("ativo") {
        return Err(Dom::novo("APP_BLOQUEADO"));
    }
    let (esquema, host, hostname) = dividir_url(&url).ok_or_else(indisponivel)?;
    let dentro = hostname == rp || hostname.ends_with(&format!(".{rp}"));
    if esquema != "https" || hostname.is_empty() || !dentro {
        return Err(indisponivel());
    }
    Ok(ConfigDoApp { app_id, app_nome: nome, rp_id: rp, origem: format!("https://{host}") })
}

pub async fn passkey_disponivel(pg: &PgPool, app_id: Option<i32>) -> bool {
    match app_id {
        Some(id) => config_do_app(pg, id).await.is_ok(),
        None => false,
    }
}

pub struct Aprovacao {
    pub id: String,
    pub numero: i32,
    pub url: String,
    pub expires_in: i64,
}

/// Cria a aprovação que o computador mostra em QR (CPF + senha já conferidos).
pub async fn criar_aprovacao(pg: &PgPool, usuario_id: i32, app_id: i32, aparelho: &AparelhoDoLogin) -> Result<Aprovacao, Dom> {
    let cfg = config_do_app(pg, app_id).await?;
    let mut b = [0u8; 1];
    getrandom::fill(&mut b).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let numero = 10 + (b[0] as i32 % 90);
    let id: String = sqlx::query_scalar(
        "INSERT INTO aprovacoes_qr (id, usuario_id, app_id, numero, aparelho_nome, tipo, ip, expira_em)
         VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, (now() AT TIME ZONE 'utc') + make_interval(secs => $7)) RETURNING id::text",
    )
    .bind(usuario_id)
    .bind(app_id)
    .bind(numero as i16)
    .bind(&aparelho.nome)
    .bind(&aparelho.tipo)
    .bind(&aparelho.ip)
    .bind(QR_TTL_S as f64)
    .fetch_one(pg)
    .await?;
    // Limpeza fora do caminho: aprovação vencida há mais de um dia não serve a nada.
    let pg2 = pg.clone();
    tokio::spawn(async move {
        let _ = sqlx::query("DELETE FROM aprovacoes_qr WHERE expira_em < (now() AT TIME ZONE 'utc') - interval '1 day'").execute(&pg2).await;
    });
    Ok(Aprovacao { url: format!("{}/aprovar?q={id}", cfg.origem), id, numero, expires_in: QR_TTL_S })
}

/// O computador pergunta: aprovado vira sessão UMA vez. Pendente → `QR_PENDENTE`; recusado → `QR_RECUSADO`; vencido ou já usado → `CHALLENGE_INVALIDO`.
pub async fn consumir_aprovacao(pg: &PgPool, qid: Option<&str>, usuario_id: i32) -> Result<(), Dom> {
    let invalido = || Dom::novo("CHALLENGE_INVALIDO");
    let Some(qid) = qid.filter(|q| q.len() == 36 && q.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })) else { return Err(invalido()) };
    let qid = qid.to_lowercase();
    let a = sqlx::query(
        "SELECT usuario_id, consumido_em IS NOT NULL AS consumido,
                CASE WHEN recusado_em IS NOT NULL THEN 'recusado' WHEN aprovado_em IS NOT NULL THEN 'aprovado'
                     WHEN expira_em <= (now() AT TIME ZONE 'utc') THEN 'vencido' ELSE 'pendente' END AS estado
         FROM aprovacoes_qr WHERE id = $1::uuid",
    )
    .bind(&qid)
    .fetch_optional(pg)
    .await?;
    let Some(a) = a else { return Err(invalido()) };
    if a.get::<i32, _>("usuario_id") != usuario_id || a.get::<bool, _>("consumido") {
        return Err(invalido());
    }
    match a.get::<String, _>("estado").as_str() {
        "recusado" => return Err(Dom::novo("QR_RECUSADO")),
        "pendente" => return Err(Dom::novo("QR_PENDENTE")),
        "vencido" => return Err(invalido()),
        _ => {}
    }
    let ok = sqlx::query("UPDATE aprovacoes_qr SET consumido_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND consumido_em IS NULL RETURNING id").bind(&qid).fetch_optional(pg).await?;
    if ok.is_none() {
        return Err(invalido());
    }
    Ok(())
}

// ------------------------------------------------------------------ vincular dispositivo (o link) e aprovação por QR

const CONVITE_MAX_TENTATIVAS: i16 = 5;

fn iso(c: &str) -> String {
    format!("to_char({c}, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')")
}

fn eh_uuid(t: &str) -> bool {
    t.len() == 36 && t.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
}

fn token_valido(t: &str) -> bool {
    t.len() == 32 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn so_digitos(t: &str) -> String {
    t.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// O que a pessoa digitou é a conta? CPF compara só os dígitos; e-mail, sem caixa.
fn mesmo_login(digitado: Option<&Value>, conta: &str) -> bool {
    let Some(d) = digitado.and_then(|d| d.as_str()).filter(|d| !d.trim().is_empty()) else { return false };
    if eh_conta_de_cpf(conta) {
        return so_digitos(d) == conta;
    }
    d.trim().to_lowercase() == conta.to_lowercase()
}

struct Conta {
    id: i32,
    nome: Option<String>,
    email: String,
    status: Option<String>,
}

async fn conta(pg: &PgPool, usuario_id: i32) -> Result<Conta, Dom> {
    let l = sqlx::query("SELECT id, nome, email, app_id, status FROM usuarios WHERE id = $1").bind(usuario_id).fetch_optional(pg).await?;
    let Some(l) = l.filter(|l| l.get::<Option<i32>, _>("app_id").map(|a| a != 0).unwrap_or(false)) else { return Err(Dom::novo("USUARIO_INVALIDO")) };
    Ok(Conta { id: l.get("id"), nome: l.get("nome"), email: l.get("email"), status: l.get("status") })
}

async fn app_descrito(pg: &PgPool, app_id: i32) -> Result<Value, Dom> {
    let l = sqlx::query("SELECT nome, logo FROM aplicativos WHERE id = $1").bind(app_id).fetch_optional(pg).await?;
    let (nome, logo) = match l {
        Some(l) => (l.get::<String, _>("nome"), l.get::<Option<String>, _>("logo")),
        None => ("Aplicativo".to_string(), None),
    };
    Ok(json!({ "id": app_id, "nome": nome, "logo": logo }))
}

struct Convite {
    id: String,
    usuario_id: i32,
    app_id: i32,
    vaga: String,
    motivo: Option<&'static str>,
    expira_em: String,
}

async fn convite_do_token(pg: &PgPool, token: Option<&Value>) -> Result<Option<Convite>, Dom> {
    let Some(t) = token.and_then(|t| t.as_str()).filter(|t| token_valido(t)) else { return Ok(None) };
    let hash = crate::auth::hex(&Sha256::digest(t.as_bytes()));
    convite_onde(pg, "token_hash = $1", &hash).await
}

async fn convite_onde(pg: &PgPool, onde: &str, valor: &str) -> Result<Option<Convite>, Dom> {
    let cast = if onde.starts_with("id") { "$1::uuid" } else { "$1" };
    let onde = onde.replace("$1", cast);
    let l = sqlx::query(&format!(
        "SELECT id::text AS id, usuario_id, app_id, vaga, tentativas, usado_em IS NOT NULL AS usado, cancelado_em IS NOT NULL AS cancelado,
                expira_em <= (now() AT TIME ZONE 'utc') AS vencido, {} AS expira_em FROM convites_aparelho WHERE {onde}",
        iso("expira_em")
    ))
    .bind(valor)
    .fetch_optional(pg)
    .await?;
    Ok(l.map(|l| {
        let motivo = if l.get::<bool, _>("usado") {
            Some("usado")
        } else if l.get::<bool, _>("cancelado") {
            Some("cancelado")
        } else if l.get::<i16, _>("tentativas") >= CONVITE_MAX_TENTATIVAS {
            Some("tentativas")
        } else if l.get::<bool, _>("vencido") {
            Some("vencido")
        } else {
            None
        };
        Convite { id: l.get("id"), usuario_id: l.get("usuario_id"), app_id: l.get("app_id"), vaga: l.get("vaga"), motivo, expira_em: l.get("expira_em") }
    }))
}

/// Público: a página do link mostra o app e o primeiro nome antes de pedir o CPF.
async fn descrever_convite(pg: &PgPool, token: Option<&Value>) -> Result<Value, Dom> {
    let Some(c) = convite_do_token(pg, token).await? else { return Ok(json!({ "valido": false, "motivo": "inexistente" })) };
    if let Some(m) = c.motivo {
        return Ok(json!({ "valido": false, "motivo": m }));
    }
    let u = conta(pg, c.usuario_id).await?;
    let mut r = json!({ "valido": true, "app": app_descrito(pg, c.app_id).await? });
    if let Some(p) = u.nome.as_deref().unwrap_or("").split_whitespace().next() {
        r["primeiro_nome"] = json!(p);
    }
    r["expira_em"] = json!(c.expira_em);
    Ok(r)
}

/// Público: confere o CPF digitado e devolve as opções de cadastro da passkey. CPF errado soma tentativa (5 queimam o link).
async fn opcoes_do_vinculo(e: &Estado, token: Option<&Value>, login: Option<&Value>, ap: &AparelhoDoLogin) -> Result<Value, Dom> {
    let c = convite_do_token(&e.pg, token).await?.filter(|c| c.motivo.is_none()).ok_or_else(|| Dom::novo("CONVITE_INVALIDO"))?;
    let u = conta(&e.pg, c.usuario_id).await?;
    if !mesmo_login(login, &u.email) {
        sqlx::query("UPDATE convites_aparelho SET tentativas = tentativas + 1 WHERE id = $1::uuid").bind(&c.id).execute(&e.pg).await?;
        aparelho::registrar(&e.pg, aparelho::Evento { app_id: c.app_id, usuario_id: Some(u.id), conta: None, evento: "recusado", aparelho: Some(ap), detalhe: Some("link Vincular dispositivo: CPF não confere") }).await;
        return Err(Dom::novo("CPF_NAO_CONFERE"));
    }
    if u.status.as_deref() != Some("ativo") {
        return Err(Dom::novo("USUARIO_BLOQUEADO"));
    }
    let Some(apa) = ap.id.as_deref() else { return Err(Dom::novo("APARELHO_DESCONHECIDO")) };
    let cfg = config_do_app(&e.pg, c.app_id).await?;
    let exibicao = u.nome.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| u.email.clone());
    let (opcoes, desafio) = webauthn::opcoes_de_registro(&cfg.app_nome, &cfg.rp_id, u.id.to_string().as_bytes(), &u.email, &exibicao, &[], webauthn::selecao_do_celular());
    let mut dados = crate::jwt::mapa(vec![("action", json!("vinculo")), ("ch", json!(desafio)), ("sub", json!(u.id.to_string())), ("app_id", json!(c.app_id.to_string())), ("cv", json!(c.id)), ("apa", json!(apa))]);
    if let Some(n) = ap.nome.as_deref().filter(|n| !n.is_empty()) {
        dados.insert("apn".into(), json!(n));
    }
    Ok(json!({ "opcoes": opcoes, "challengeToken": passe::emitir(e, dados)? }))
}

fn violacao_unica(e: &sqlx::Error) -> bool {
    e.as_database_error().and_then(|d| d.code().map(|c| c == "23505")).unwrap_or(false)
}

/// Público: confere a passkey e vincula. Numa transação: queima o convite (só um aparelho conclui), revoga a passkey anterior da vaga e
/// prende a vaga a este aparelho. Devolve o id da conta e o aparelho; a sessão quem emite é o login.
async fn concluir_vinculo(e: &Estado, token: Option<&Value>, resposta: Option<&Value>, ip: &str) -> Result<(i32, AparelhoDoLogin), Dom> {
    let p = passe::ler(e, token, &["vinculo"])?;
    let (Some(cv), Some(sub), Some(apa)) = (passe::campo(&p, "cv"), passe::campo(&p, "sub"), passe::campo(&p, "apa")) else { return Err(Dom::novo("CHALLENGE_INVALIDO")) };
    if !eh_uuid(cv) {
        return Err(Dom::novo("ERRO_INTERNO"));
    }
    let c = convite_onde(&e.pg, "id = $1", cv).await?.filter(|c| c.motivo.is_none() && c.usuario_id.to_string() == sub).ok_or_else(|| Dom::novo("CONVITE_INVALIDO"))?;
    let u = conta(&e.pg, c.usuario_id).await?;
    if u.status.as_deref() != Some("ativo") {
        return Err(Dom::novo("USUARIO_BLOQUEADO"));
    }
    let cfg = config_do_app(&e.pg, c.app_id).await?;
    let Some(resposta) = resposta.filter(|r| r.is_object() || r.is_array()) else { return Err(Dom::novo("PASSKEY_INVALIDA")) };
    passe::queimar(&p)?;
    let cred = webauthn::verificar_registro(resposta, passe::campo(&p, "ch").unwrap_or_default(), &cfg.origem, &cfg.rp_id).map_err(|m| {
        eprintln!("[VinculoService] cadastro recusado: {m}");
        Dom::novo("PASSKEY_INVALIDA")
    })?;

    let apn = passe::campo(&p, "apn");
    let nome: String = apn.filter(|n| !n.is_empty()).unwrap_or("Celular").chars().take(120).collect();
    let ap = AparelhoDoLogin { id: Some(apa.to_string()), nome: apn.map(str::to_string), ip: if ip.is_empty() { None } else { Some(ip.chars().take(64).collect()) }, tipo: c.vaga.clone() };
    let transports: String = cred.transports.join(",").chars().take(255).collect();

    let mut tx = e.pg.begin().await?;
    let queimou = sqlx::query("UPDATE convites_aparelho SET usado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND usado_em IS NULL AND cancelado_em IS NULL RETURNING id").bind(&c.id).fetch_optional(&mut *tx).await?;
    if queimou.is_none() {
        return Err(Dom::novo("CONVITE_INVALIDO"));
    }
    // O aparelho anterior desta vaga perde a biometria.
    sqlx::query("UPDATE usuarios_passkeys SET revogada_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND vaga = $2 AND revogada_em IS NULL").bind(u.id).bind(&c.vaga).execute(&mut *tx).await?;
    let ins = sqlx::query("INSERT INTO usuarios_passkeys (usuario_id, rp_id, credential_id, public_key, counter, transports, nome, aparelho_id, vaga) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)")
        .bind(u.id)
        .bind(&cfg.rp_id)
        .bind(&cred.id)
        .bind(webauthn::b64(&cred.chave_cose))
        .bind(cred.contador as i64)
        .bind(if transports.is_empty() { None } else { Some(transports) })
        .bind(&nome)
        .bind(apa)
        .bind(&c.vaga)
        .execute(&mut *tx)
        .await;
    if let Err(x) = ins {
        return Err(if violacao_unica(&x) { Dom::novo("PASSKEY_JA_CADASTRADA") } else { x.into() });
    }
    // A vaga passa para este aparelho, tomando-a de quem estava (o convite é a autorização). Este aparelho sai de outra vaga da conta, se estava nela.
    sqlx::query("DELETE FROM usuarios_aparelho WHERE usuario_id = $1 AND aparelho_id = $2").bind(u.id).bind(apa).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO usuarios_aparelho (usuario_id, tipo, app_id, aparelho_id, aparelho_nome, ip, desde, ultimo_acesso)
         VALUES ($1, $2, $3, $4, $5, $6, (now() AT TIME ZONE 'utc'), (now() AT TIME ZONE 'utc'))
         ON CONFLICT (usuario_id, tipo) DO UPDATE SET app_id = $3, aparelho_id = $4, aparelho_nome = $5, ip = $6, desde = (now() AT TIME ZONE 'utc'), ultimo_acesso = (now() AT TIME ZONE 'utc'), confianca_hash = NULL",
    )
    .bind(u.id)
    .bind(&c.vaga)
    .bind(c.app_id)
    .bind(apa)
    .bind(&ap.nome)
    .bind(&ap.ip)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    aparelho::registrar(&e.pg, aparelho::Evento { app_id: c.app_id, usuario_id: Some(u.id), conta: None, evento: "entrou", aparelho: Some(&ap), detalhe: Some("biometria vinculada pelo link Vincular dispositivo") }).await;
    Ok((u.id, ap))
}

struct Aprovacao2 {
    id: String,
    usuario_id: i32,
    app_id: i32,
    numero: i32,
    aparelho_nome: Option<String>,
    tipo: Option<String>,
    estado: &'static str,
    expira_em: String,
}

async fn aprovacao(pg: &PgPool, qid: Option<&Value>) -> Result<Option<Aprovacao2>, Dom> {
    let Some(q) = qid.and_then(|q| q.as_str()).filter(|q| eh_uuid(q)) else { return Ok(None) };
    let l = sqlx::query(&format!(
        "SELECT id::text AS id, usuario_id, app_id, numero, aparelho_nome, tipo, {} AS expira_em,
                CASE WHEN recusado_em IS NOT NULL THEN 'recusado' WHEN aprovado_em IS NOT NULL THEN 'aprovado'
                     WHEN expira_em <= (now() AT TIME ZONE 'utc') THEN 'vencido' ELSE 'pendente' END AS estado
         FROM aprovacoes_qr WHERE id = $1::uuid",
        iso("expira_em")
    ))
    .bind(q)
    .fetch_optional(pg)
    .await?;
    Ok(l.map(|l| Aprovacao2 {
        id: l.get("id"),
        usuario_id: l.get("usuario_id"),
        app_id: l.get("app_id"),
        numero: l.get::<i16, _>("numero") as i32,
        aparelho_nome: l.get("aparelho_nome"),
        tipo: l.get("tipo"),
        estado: match l.get::<String, _>("estado").as_str() {
            "recusado" => "recusado",
            "aprovado" => "aprovado",
            "vencido" => "vencido",
            _ => "pendente",
        },
        expira_em: l.get("expira_em"),
    }))
}

fn sorteio(de: u32, ate: u32) -> u32 {
    let mut b = [0u8; 4];
    let _ = getrandom::fill(&mut b);
    de + u32::from_le_bytes(b) % (ate - de)
}

/// Público (o id é o segredo do QR): o celular mostra o pedido e três números.
async fn descrever_aprovacao(pg: &PgPool, qid: Option<&Value>) -> Result<Value, Dom> {
    let Some(a) = aprovacao(pg, qid).await? else { return Ok(json!({ "estado": "vencido" })) };
    if a.estado != "pendente" {
        return Ok(json!({ "estado": a.estado }));
    }
    let mut numeros = vec![a.numero as u32];
    while numeros.len() < 3 {
        let n = sorteio(10, 100);
        if !numeros.contains(&n) {
            numeros.push(n);
        }
    }
    for i in (1..numeros.len()).rev() {
        numeros.swap(i, sorteio(0, i as u32 + 1) as usize);
    }
    Ok(json!({ "estado": a.estado, "app": app_descrito(pg, a.app_id).await?, "aparelho_nome": a.aparelho_nome, "tipo": a.tipo, "numeros": numeros, "expira_em": a.expira_em }))
}

/// Opções da biometria para aprovar: só as passkeys vinculadas da conta do pedido.
async fn opcoes_da_aprovacao(e: &Estado, qid: Option<&Value>) -> Result<Value, Dom> {
    let a = aprovacao(&e.pg, qid).await?.filter(|a| a.estado == "pendente").ok_or_else(|| Dom::novo("QR_INVALIDO"))?;
    let cfg = config_do_app(&e.pg, a.app_id).await?;
    let pks: Vec<String> = sqlx::query_scalar("SELECT credential_id FROM usuarios_passkeys WHERE usuario_id = $1 AND revogada_em IS NULL AND vaga IS NOT NULL ORDER BY criado_em DESC").bind(a.usuario_id).fetch_all(&e.pg).await?;
    if pks.is_empty() {
        return Err(Dom::novo("SEM_VINCULO"));
    }
    let (opcoes, desafio) = webauthn::opcoes_de_login(&cfg.rp_id, Some(&pks));
    let dados = crate::jwt::mapa(vec![("action", json!("qr-aprovar")), ("ch", json!(desafio)), ("sub", json!(a.usuario_id.to_string())), ("app_id", json!(a.app_id.to_string())), ("qid", json!(a.id))]);
    Ok(json!({ "opcoes": opcoes, "challengeToken": passe::emitir(e, dados)? }))
}

/// Público: a biometria de um aparelho vinculado da conta + o número certo aprovam o pedido.
async fn aprovar(e: &Estado, token: Option<&Value>, resposta: Option<&Value>, numero: Option<&Value>) -> Result<(), Dom> {
    let p = passe::ler(e, token, &["qr-aprovar"])?;
    let qid = passe::campo(&p, "qid").map(|q| Value::String(q.to_string()));
    let a = aprovacao(&e.pg, qid.as_ref()).await?.filter(|a| Some(a.usuario_id.to_string().as_str()) == passe::campo(&p, "sub") && a.estado == "pendente").ok_or_else(|| Dom::novo("QR_INVALIDO"))?;
    let cfg = config_do_app(&e.pg, a.app_id).await?;
    let Some(cred_id) = resposta.and_then(|r| r.get("id")).and_then(|i| i.as_str()).filter(|i| !i.is_empty()) else { return Err(Dom::novo("PASSKEY_INVALIDA")) };
    passe::queimar(&p)?;
    let l = sqlx::query("SELECT id, rp_id, public_key, counter FROM usuarios_passkeys WHERE credential_id = $1 AND usuario_id = $2 AND revogada_em IS NULL AND vaga IS NOT NULL LIMIT 1")
        .bind(cred_id)
        .bind(a.usuario_id)
        .fetch_optional(&e.pg)
        .await?;
    let Some(l) = l.filter(|l| l.get::<String, _>("rp_id") == cfg.rp_id) else { return Err(Dom::novo("PASSKEY_INVALIDA")) };
    let (id, chave, contador): (i32, String, i64) = (l.get("id"), l.get("public_key"), l.get("counter"));
    let novo = webauthn::de_b64(&chave)
        .and_then(|c| webauthn::verificar_autenticacao(resposta.unwrap_or(&Value::Null), passe::campo(&p, "ch").unwrap_or_default(), &cfg.origem, &cfg.rp_id, &c, contador as u32))
        .map_err(|m| {
            eprintln!("[VinculoService] aprovação recusada (passkey {id}): {m}");
            Dom::novo("PASSKEY_INVALIDA")
        })?;
    sqlx::query("UPDATE usuarios_passkeys SET counter = $1, ultimo_uso = (now() AT TIME ZONE 'utc') WHERE id = $2").bind(novo as i64).bind(id).execute(&e.pg).await?;

    // Número errado = a pessoa não está olhando para ESTE computador: recusa o pedido.
    if numero.and_then(login::numero_js) != Some(a.numero as f64) {
        sqlx::query("UPDATE aprovacoes_qr SET recusado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid").bind(&a.id).execute(&e.pg).await?;
        let onde = a.aparelho_nome.as_deref().or(a.tipo.as_deref()).unwrap_or("computador");
        aparelho::registrar(&e.pg, aparelho::Evento { app_id: a.app_id, usuario_id: Some(a.usuario_id), conta: None, evento: "recusado", aparelho: None, detalhe: Some(&format!("aprovação por QR: número errado ({onde})")) }).await;
        return Err(Dom::novo("NUMERO_ERRADO"));
    }
    let ok = sqlx::query(
        "UPDATE aprovacoes_qr SET aprovado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND aprovado_em IS NULL AND recusado_em IS NULL AND expira_em > (now() AT TIME ZONE 'utc') RETURNING id",
    )
    .bind(&a.id)
    .fetch_optional(&e.pg)
    .await?;
    if ok.is_none() {
        return Err(Dom::novo("QR_INVALIDO"));
    }
    Ok(())
}

/// Público: "Não fui eu". Quem tem o QR pode recusar; aprovar exige a biometria.
async fn recusar(pg: &PgPool, qid: Option<&Value>) -> Result<(), Dom> {
    let Some(a) = aprovacao(pg, qid).await?.filter(|a| a.estado == "pendente") else { return Ok(()) };
    sqlx::query("UPDATE aprovacoes_qr SET recusado_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND aprovado_em IS NULL").bind(&a.id).execute(pg).await?;
    let onde = a.aparelho_nome.as_deref().or(a.tipo.as_deref()).unwrap_or("computador");
    aparelho::registrar(pg, aparelho::Evento { app_id: a.app_id, usuario_id: Some(a.usuario_id), conta: None, evento: "recusado", aparelho: None, detalhe: Some(&format!("aprovação por QR recusada no celular ({onde})")) }).await;
    Ok(())
}

// ------------------------------------------------------------------ rotas

/// Os erros do `vinculos.ts`.
fn responder(d: Dom, acao: &str) -> ApiErro {
    use StatusCode as S;
    let r = |s: S, corpo: Value| ApiErro::Resposta(s, corpo);
    let m = |s: S, msg: &str| r(s, json!({ "error": d.codigo, "message": msg }));
    match d.codigo {
        "CONVITE_INVALIDO" => m(S::GONE, "Este link não vale mais (já usado, vencido ou cancelado). Peça outro ao escritório."),
        "CPF_NAO_CONFERE" => m(S::UNAUTHORIZED, "O CPF não é o desta ativação. Confira e tente de novo."),
        "APARELHO_DESCONHECIDO" => m(S::CONFLICT, "Atualize o aplicativo e abra o link de novo."),
        "PASSKEY_INVALIDA" => m(S::UNAUTHORIZED, "Não foi possível confirmar a biometria. Tente de novo."),
        "PASSKEY_JA_CADASTRADA" => m(S::CONFLICT, "Esta biometria já está cadastrada."),
        "PASSKEY_INDISPONIVEL" => m(S::NOT_FOUND, "A biometria não está disponível para este aplicativo."),
        "CHALLENGE_INVALIDO" => m(S::UNAUTHORIZED, "O pedido expirou. Comece de novo."),
        "QR_INVALIDO" => m(S::GONE, "Este QR não vale mais. Gere outro no computador."),
        "QR_RECUSADO" => m(S::FORBIDDEN, "A entrada foi recusada no celular."),
        "NUMERO_ERRADO" => m(S::FORBIDDEN, "O número não confere com o do computador. A entrada foi cancelada."),
        "SEM_VINCULO" => m(S::FORBIDDEN, "Esta conta ainda não tem celular vinculado. Peça o link ao escritório."),
        "USUARIO_INVALIDO" => m(S::NOT_FOUND, "Conta não encontrada."),
        "USUARIO_BLOQUEADO" | "APP_BLOQUEADO" | "APP_NAO_AUTENTICA_NO_HUB" => m(S::FORBIDDEN, "Acesso bloqueado. Fale com o escritório."),
        "APARELHO_EM_USO" => r(
            S::CONFLICT,
            json!({ "error": d.codigo, "aparelhoNome": d.extra.as_ref().and_then(|x| x.get("aparelhoNome")).cloned(), "tipo": d.extra.as_ref().and_then(|x| x.get("tipo")).cloned(), "message": "A vaga deste celular está com outro aparelho. Peça ao escritório um link novo." }),
        ),
        _ => {
            eprintln!("[VinculoController] {acao}: {}", d.codigo);
            ApiErro::Interno
        }
    }
}

fn por_ip(e: &Estado, h: &HeaderMap, peer: SocketAddr) -> Result<String, ApiErro> {
    let ip = login::ip_do_cliente(h, peer);
    e.limites.conferir(&crate::limite::PASSKEY, &ip)?;
    Ok(ip)
}

fn sem_cache() -> HeaderMap {
    let mut c = HeaderMap::new();
    c.insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    c
}

/// POST /auth/vinculo/descrever `{ c }`
pub async fn rota_descrever(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    por_ip(&e, &h, peer)?;
    descrever_convite(&e.pg, login::corpo(&b).get("c")).await.map(|v| (sem_cache(), Json(v))).map_err(|d| responder(d, "descrever"))
}

/// POST /auth/vinculo/opcoes `{ c, login, aparelho_id, aparelho_nome }`
pub async fn rota_opcoes(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let ip = por_ip(&e, &h, peer)?;
    let c = login::corpo(&b);
    let ap = normalizar(c.get("aparelho_id"), c.get("aparelho_nome"), Some(&ip), "celular");
    opcoes_do_vinculo(&e, c.get("c"), c.get("login"), &ap).await.map(Json).map_err(|d| responder(d, "opcoes"))
}

/// POST /auth/vinculo/concluir `{ challengeToken, resposta }` → sessão já presa ao aparelho.
pub async fn rota_concluir(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let ip = por_ip(&e, &h, peer)?;
    let c = login::corpo(&b);
    let r = match concluir_vinculo(&e, c.get("challengeToken"), c.get("resposta"), &ip).await {
        Ok((uid, ap)) => login::emitir_sessao_com_aparelho(&e, &uid.to_string(), &ap).await.map(|mut s| {
            s["aparelho_id"] = json!(ap.id);
            s
        }),
        Err(d) => Err(d),
    };
    r.map(Json).map_err(|d| responder(d, "concluir"))
}

/// POST /auth/qr/descrever `{ q }`
pub async fn rota_qr_descrever(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    por_ip(&e, &h, peer)?;
    descrever_aprovacao(&e.pg, login::corpo(&b).get("q")).await.map(|v| (sem_cache(), Json(v))).map_err(|d| responder(d, "descreverQr"))
}

/// POST /auth/qr/opcoes `{ q }`
pub async fn rota_qr_opcoes(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    por_ip(&e, &h, peer)?;
    opcoes_da_aprovacao(&e, login::corpo(&b).get("q")).await.map(Json).map_err(|d| responder(d, "opcoesQr"))
}

/// POST /auth/qr/aprovar `{ challengeToken, resposta, numero }`
pub async fn rota_qr_aprovar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    por_ip(&e, &h, peer)?;
    let c = login::corpo(&b);
    aprovar(&e, c.get("challengeToken"), c.get("resposta"), c.get("numero")).await.map(|_| Json(json!({ "ok": true }))).map_err(|d| responder(d, "aprovarQr"))
}

/// POST /auth/qr/recusar `{ q }` — "Não fui eu".
pub async fn rota_qr_recusar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    por_ip(&e, &h, peer)?;
    recusar(&e.pg, login::corpo(&b).get("q")).await.map(|_| Json(json!({ "ok": true }))).map_err(|d| responder(d, "recusarQr"))
}
