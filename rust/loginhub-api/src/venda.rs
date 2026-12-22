//! Venda de app por assinatura mensal (db/009, 011, 029): plano e preço, afiliados e comissões, checkout e estado pelo Mercado Pago, módulos
//! liberados no app vendido. Porte do `AssinaturaService` e dos controllers `VendaPublicaController`, `VendaServicoController` e
//! `VendaAdminController`.
//!
//! O dinheiro cai na conta do Mercado Pago (`MP_ACCESS_TOKEN`) por cartão automático: uma assinatura sem plano associado, criada `pending`,
//! cujo `init_point` é a página onde a pessoa cadastra o cartão. O aviso do Mercado Pago nunca é fonte de verdade: ele só diz "olhe esta
//! assinatura" e o estado vem de consultar a API de lá pelo id (`sincronizar`), a mesma função do aviso, da volta do checkout e da
//! conferência periódica. A conferência de 30 minutos só liga com `VENDA_CONFERENCIA=1` (enquanto a Node a roda, o Rust não age em paralelo).

use crate::{
    admin::{corpo, iso, js_texto, Escopo, SoMaster},
    admin_usuarios::{adicionar_usuario, redefinir_senha},
    email::{self, AssinaturaEmail},
    erro::{ApiErro, Dom},
    limite, login, Estado,
};
use axum::{
    body::Bytes,
    extract::{ConnectInfo, Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::{json, Value};
use sqlx::{postgres::PgRow, Row};
use std::{collections::HashMap, net::SocketAddr};
use unicode_normalization::UnicodeNormalization;

const PREFIXO_REF: &str = "LH";
const DIAS_CHECKOUT_ABERTO: i64 = 3;
const CARENCIA_DIAS: i64 = 3;
const DIA_MS: i64 = 24 * 60 * 60 * 1000;

fn erro(codigo: &'static str, msg: &str) -> Dom {
    Dom::com(codigo, json!({ "message": msg }))
}

fn mensagem(d: &Dom) -> String {
    d.extra.as_ref().and_then(|e| e.get("message")).and_then(|m| m.as_str()).unwrap_or_default().to_string()
}

fn resp(status: StatusCode, corpo: Value) -> ApiErro {
    ApiErro::Resposta(status, corpo)
}

/// Os erros do `assinaturas.ts`.
fn responder(d: Dom, acao: &str) -> ApiErro {
    let m = mensagem(&d);
    match d.codigo {
        "NOT_FOUND" => resp(StatusCode::NOT_FOUND, json!({ "message": m })),
        "VALIDATION" => resp(StatusCode::BAD_REQUEST, json!({ "message": m })),
        "DUPLICATE_ENTRY" => resp(StatusCode::CONFLICT, json!({ "error": "Conflito de Dados", "message": m })),
        "MP_ERRO" | "MP_INDISPONIVEL" => resp(StatusCode::BAD_GATEWAY, json!({ "message": m })),
        _ => {
            eprintln!("[AssinaturaController] {acao}: {} {m}", d.codigo);
            resp(StatusCode::INTERNAL_SERVER_ERROR, json!({ "message": "Erro Interno" }))
        }
    }
}

// ------------------------------------------------------------------ leitura de valores

fn num(v: &str) -> f64 {
    v.trim().parse::<f64>().ok().filter(|f| f.is_finite()).unwrap_or(0.0)
}

fn centavos(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// "49,90", "49.90" ou 49.9 → 49.9 (com vírgula, o ponto é separador de milhar).
fn ler_dinheiro(v: Option<&Value>, campo: &str) -> Result<f64, Dom> {
    let ruim = || erro("VALIDATION", &format!("{campo}: valor inválido."));
    let n = match v {
        Some(Value::Number(n)) => n.as_f64().ok_or_else(ruim)?,
        other => {
            let t = js_texto(other);
            let t = t.trim();
            let bruto = if t.contains(',') { t.replace('.', "").replace(',', ".") } else { t.to_string() };
            if bruto.is_empty() { return Err(ruim()) } else { bruto.parse::<f64>().map_err(|_| ruim())? }
        }
    };
    if !n.is_finite() {
        return Err(ruim());
    }
    Ok(centavos(n))
}

fn ler_pct(v: Option<&Value>, campo: &str) -> Result<f64, Dom> {
    let n = ler_dinheiro(v, campo)?;
    if !(0.0..=100.0).contains(&n) {
        return Err(erro("VALIDATION", &format!("{campo}: use um valor entre 0 e 100.")));
    }
    Ok(n)
}

/// `^[^\s@]+@[^\s@]+\.[^\s@]{2,}$`
fn email_valido(e: &str) -> bool {
    let Some((local, resto)) = e.split_once('@') else { return false };
    let limpo = |s: &str| !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == '@');
    if !limpo(local) || !limpo(resto) {
        return false;
    }
    let c: Vec<char> = resto.chars().collect();
    (1..c.len()).any(|i| c[i] == '.' && c.len() - i - 1 >= 2)
}

/// Sem acentos, minúsculas, o resto vira `-`, sem `-` nas pontas, no máximo 40.
pub fn normalizar_codigo(v: &str) -> String {
    let sem: String = v.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect::<String>().to_lowercase();
    let mut saida = String::new();
    let mut hifen = false;
    for c in sem.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if hifen && !saida.is_empty() {
                saida.push('-');
            }
            hifen = false;
            saida.push(c);
        } else {
            hifen = true;
        }
    }
    saida.chars().take(40).collect()
}

fn digitos_repetidos(d: &[u32]) -> bool {
    d.iter().all(|x| *x == d[0])
}

fn cpf_valido(d: &str) -> bool {
    let n: Vec<u32> = d.chars().filter_map(|c| c.to_digit(10)).collect();
    if n.len() != 11 || digitos_repetidos(&n) {
        return false;
    }
    let dig = |ate: usize| {
        let soma: u32 = (0..ate).map(|i| n[i] * (ate as u32 + 1 - i as u32)).sum();
        let r = (soma * 10) % 11;
        if r == 10 { 0 } else { r }
    };
    dig(9) == n[9] && dig(10) == n[10]
}

fn cnpj_valido(d: &str) -> bool {
    let n: Vec<u32> = d.chars().filter_map(|c| c.to_digit(10)).collect();
    if n.len() != 14 || digitos_repetidos(&n) {
        return false;
    }
    let dig = |ate: usize| {
        let pesos: &[u32] = if ate == 12 { &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2] } else { &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2] };
        let soma: u32 = (0..ate).map(|i| n[i] * pesos[i]).sum();
        let r = soma % 11;
        if r < 2 { 0 } else { 11 - r }
    };
    dig(12) == n[12] && dig(13) == n[13]
}

fn limpar_espacos(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn so_digitos(t: &str) -> String {
    t.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// `Number(t)` do JavaScript para um id de app ou de usuário que veio na rota; `NaN` e fracionário viram erro do banco (500).
fn id_da_rota(t: &str) -> Result<i32, Dom> {
    crate::admin::id_js(t).ok_or(Dom::novo("ERRO_INTERNO"))
}

// ------------------------------------------------------------------ Mercado Pago

fn mp_base() -> String {
    std::env::var("MP_API_URL").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| "https://api.mercadopago.com".into())
}

/// Chama a API do Mercado Pago (20 s); resposta fora de 2xx vira `MP_ERRO`, sem token `MP_INDISPONIVEL`.
async fn mp(metodo: &'static str, caminho: String, corpo_http: Option<Value>) -> Result<Value, Dom> {
    let Some(token) = std::env::var("MP_ACCESS_TOKEN").ok().filter(|t| !t.is_empty()) else { return Err(erro("MP_INDISPONIVEL", "Mercado Pago não configurado (MP_ACCESS_TOKEN).")) };
    let url = format!("{}{}", mp_base(), caminho);
    let curto = caminho.split('?').next().unwrap_or("").to_string();
    let r = tokio::task::spawn_blocking(move || {
        let req = ureq::request(metodo, &url).set("Authorization", &format!("Bearer {token}")).timeout(std::time::Duration::from_secs(20));
        let res = match corpo_http {
            Some(c) => req.send_json(c),
            None => req.call(),
        };
        match res {
            Ok(r) => Ok((r.status(), r.into_string().unwrap_or_default())),
            Err(ureq::Error::Status(s, r)) => Ok((s, r.into_string().unwrap_or_default())),
            Err(e) => Err(e.to_string()),
        }
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    match r {
        Ok((s, texto)) if (200..300).contains(&s) => Ok(if texto.trim().is_empty() { json!({}) } else { serde_json::from_str(&texto).map_err(|_| erro("MP_ERRO", "O Mercado Pago recusou a operação. Tente de novo em instantes."))? }),
        Ok((s, texto)) => {
            eprintln!("[AssinaturaService] Mercado Pago {metodo} {curto} → {s}: {}", texto.chars().take(500).collect::<String>());
            Err(erro("MP_ERRO", "O Mercado Pago recusou a operação. Tente de novo em instantes."))
        }
        Err(x) => {
            eprintln!("[AssinaturaService] Mercado Pago {metodo} {curto}: {x}");
            Err(erro("MP_ERRO", "O Mercado Pago recusou a operação. Tente de novo em instantes."))
        }
    }
}

/// Data do Mercado Pago (ISO 8601 com fuso) como `timestamp` UTC em texto; `None` quando não dá para ler.
fn data_utc(t: &str) -> Option<String> {
    let d = chrono::DateTime::parse_from_rfc3339(t).or_else(|_| chrono::DateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S%.f%z")).ok()?;
    Some(d.with_timezone(&chrono::Utc).format("%Y-%m-%d %H:%M:%S%.3f").to_string())
}

// ------------------------------------------------------------------ plano

struct AppVenda {
    id: i32,
    nome: String,
    logo: Option<String>,
    platform_url: Option<String>,
    bot_url: Option<String>,
}

async fn app(e: &Estado, id: i32) -> Result<AppVenda, Dom> {
    let l = sqlx::query("SELECT id, nome, logo, platform_url, bot_url FROM aplicativos WHERE id = $1").bind(id).fetch_optional(&e.pg).await?;
    let Some(l) = l else { return Err(erro("NOT_FOUND", "Aplicativo não encontrado.")) };
    Ok(AppVenda { id: l.get("id"), nome: l.get("nome"), logo: l.get("logo"), platform_url: l.get("platform_url"), bot_url: l.get("bot_url") })
}

struct Plano {
    valor: f64,
    comissao: f64,
    descricao: String,
    ativo: bool,
    atualizado_em: Option<String>,
    meses_ano: i32,
}

async fn plano(e: &Estado, app: i32) -> Result<Option<Plano>, Dom> {
    let l = sqlx::query(&format!("SELECT valor::text AS valor, comissao_padrao_pct::text AS comissao, descricao, ativo, {} AS atualizado_em, meses_ano FROM planos_app WHERE app_id = $1", iso("atualizado_em"))).bind(app).fetch_optional(&e.pg).await?;
    Ok(l.map(|l| Plano { valor: num(&l.get::<String, _>("valor")), comissao: num(&l.get::<String, _>("comissao")), descricao: l.get("descricao"), ativo: l.get("ativo"), atualizado_em: l.get("atualizado_em"), meses_ano: l.get("meses_ano") }))
}

fn plano_json(app: i32, p: &Plano) -> Value {
    json!({ "app_id": app, "valor": p.valor, "comissao_padrao_pct": p.comissao, "descricao": p.descricao, "ativo": p.ativo, "atualizado_em": p.atualizado_em, "meses_ano": p.meses_ano })
}

struct Modulo {
    id: String,
    nome: String,
    mensal: f64,
}

/// Módulos à venda do app (db/029). Vazio = app de plano único.
async fn modulos_do_app(e: &Estado, app: i32) -> Result<Vec<Modulo>, Dom> {
    let l = sqlx::query("SELECT modulo, nome, mensal::text AS mensal FROM planos_modulos WHERE app_id = $1 AND ativo = true ORDER BY ordem").bind(app).fetch_all(&e.pg).await?;
    Ok(l.iter().map(|m| Modulo { id: m.get("modulo"), nome: m.get("nome"), mensal: num(&m.get::<String, _>("mensal")) }).collect())
}

async fn salvar_plano(e: &Estado, app_id: i32, d: &Value) -> Result<Value, Dom> {
    app(e, app_id).await?;
    let valor = ler_dinheiro(d.get("valor"), "Preço")?;
    if valor <= 0.0 {
        return Err(erro("VALIDATION", "Preço: informe um valor maior que zero."));
    }
    let atual = plano(e, app_id).await?;
    let comissao = match d.get("comissao_padrao_pct") {
        None | Some(Value::Null) => atual.as_ref().map(|p| p.comissao).unwrap_or(5.0),
        Some(Value::String(s)) if s.is_empty() => atual.as_ref().map(|p| p.comissao).unwrap_or(5.0),
        v => ler_pct(v, "Comissão padrão")?,
    };
    let descricao: String = match d.get("descricao") {
        None | Some(Value::Null) => atual.as_ref().map(|p| p.descricao.clone()).unwrap_or_else(|| "Assinatura mensal".into()),
        v => js_texto(v),
    };
    let descricao: String = descricao.trim().chars().take(120).collect();
    let descricao = if descricao.is_empty() { "Assinatura mensal".to_string() } else { descricao };
    let ativo = match d.get("ativo") {
        Some(Value::Bool(b)) => *b,
        _ => atual.as_ref().map(|p| p.ativo).unwrap_or(true),
    };
    sqlx::query(
        "INSERT INTO planos_app (app_id, valor, comissao_padrao_pct, descricao, ativo, atualizado_em) VALUES ($1, $2::numeric, $3::numeric, $4, $5, (now() AT TIME ZONE 'utc'))
         ON CONFLICT (app_id) DO UPDATE SET valor = excluded.valor, comissao_padrao_pct = excluded.comissao_padrao_pct, descricao = excluded.descricao, ativo = excluded.ativo, atualizado_em = excluded.atualizado_em",
    )
    .bind(app_id)
    .bind(format!("{valor:.2}"))
    .bind(format!("{comissao:.2}"))
    .bind(descricao)
    .bind(ativo)
    .execute(&e.pg)
    .await?;
    Ok(plano_json(app_id, &plano(e, app_id).await?.ok_or(Dom::novo("ERRO_INTERNO"))?))
}

async fn afiliado_por_codigo(e: &Estado, app: i32, codigo: &str) -> Result<Option<(i32, String)>, Dom> {
    let limpo = normalizar_codigo(codigo);
    if limpo.is_empty() {
        return Ok(None);
    }
    let l = sqlx::query("SELECT id, nome FROM afiliados WHERE app_id = $1 AND lower(codigo) = $2 AND ativo = true LIMIT 1").bind(app).bind(&limpo).fetch_optional(&e.pg).await?;
    Ok(l.map(|l| (l.get("id"), l.get("nome"))))
}

async fn plano_publico(e: &Estado, app_id: i32, r: Option<&str>) -> Result<Value, Dom> {
    let p = plano(e, app_id).await?.filter(|p| p.ativo).ok_or_else(|| erro("NOT_FOUND", "Este aplicativo não está à venda."))?;
    let a = app(e, app_id).await?;
    let afiliado = match r {
        Some(r) if !r.is_empty() => afiliado_por_codigo(e, app_id, r).await?,
        _ => None,
    };
    let modulos = modulos_do_app(e, a.id).await?;
    let mut v = json!({ "app_id": a.id, "app_nome": a.nome, "valor": p.valor, "descricao": p.descricao, "afiliado": afiliado.map(|a| a.1), "comissao_afiliado_pct": p.comissao });
    if !modulos.is_empty() {
        v["modulos"] = Value::Array(modulos.iter().map(|m| json!({ "id": m.id, "nome": m.nome, "mensal": m.mensal })).collect());
        v["meses_ano"] = json!(p.meses_ano);
    }
    Ok(v)
}

// ------------------------------------------------------------------ afiliados

fn link_do_afiliado(base: &str, codigo: &str) -> String {
    format!("{}/assine?ref={}", base.trim_end_matches('/'), crate::doisfatores::codificar_componente(codigo))
}

async fn listar_afiliados(e: &Estado, app_id: i32) -> Result<Value, Dom> {
    let a = app(e, app_id).await?;
    let padrao = plano(e, app_id).await?.map(|p| p.comissao).unwrap_or(5.0);
    let base = a.platform_url.clone().unwrap_or_default();
    let l = sqlx::query(&format!(
        "SELECT f.id, f.app_id, f.nome, f.email, f.chave_pix, f.telefone, f.documento, f.origem, f.codigo, f.comissao_pct::text AS comissao_pct, f.ativo, {} AS criado_em,
                coalesce((SELECT count(*) FROM assinaturas s WHERE s.app_id = $1 AND s.status = 'ativa' AND s.afiliado_id = f.id), 0) AS ativos,
                coalesce((SELECT sum(p.valor) FROM assinatura_pagamentos p WHERE p.afiliado_id = f.id AND p.status = 'approved'), 0)::text AS vendido,
                coalesce((SELECT sum(p.comissao_valor) FROM assinatura_pagamentos p WHERE p.afiliado_id = f.id AND p.status = 'approved' AND p.comissao_paga_em IS NULL), 0)::text AS a_pagar,
                coalesce((SELECT sum(p.comissao_valor) FROM assinatura_pagamentos p WHERE p.afiliado_id = f.id AND p.status = 'approved' AND p.comissao_paga_em IS NOT NULL), 0)::text AS paga
         FROM afiliados f WHERE f.app_id = $1 ORDER BY f.nome",
        iso("f.criado_em")
    ))
    .bind(app_id)
    .fetch_all(&e.pg)
    .await?;
    Ok(Value::Array(
        l.iter()
            .map(|a| {
                let pct = a.get::<Option<String>, _>("comissao_pct").map(|p| num(&p));
                let codigo: String = a.get("codigo");
                json!({
                    "id": a.get::<i32, _>("id"), "app_id": a.get::<i32, _>("app_id"), "nome": a.get::<String, _>("nome"), "email": a.get::<Option<String>, _>("email"),
                    "chave_pix": a.get::<Option<String>, _>("chave_pix"), "telefone": a.get::<Option<String>, _>("telefone"), "documento": a.get::<Option<String>, _>("documento"),
                    "origem": a.get::<String, _>("origem"), "codigo": codigo, "comissao_pct": pct, "comissao_efetiva_pct": pct.unwrap_or(padrao), "ativo": a.get::<bool, _>("ativo"),
                    "criado_em": a.get::<Option<String>, _>("criado_em"), "link": link_do_afiliado(&base, &codigo),
                    "assinantes_ativos": a.get::<i64, _>("ativos"), "total_vendido": num(&a.get::<String, _>("vendido")), "comissao_a_pagar": num(&a.get::<String, _>("a_pagar")), "comissao_paga": num(&a.get::<String, _>("paga")),
                })
            })
            .collect(),
    ))
}

/// Cadastro de afiliado pela página de venda (público): sai com o link e a comissão padrão; repetir o e-mail devolve o link que já tinha.
async fn cadastrar_afiliado(e: &Estado, app_id: i32, d: &Value) -> Result<(bool, Value), Dom> {
    let p = plano(e, app_id).await?.filter(|p| p.ativo).ok_or_else(|| erro("NOT_FOUND", "Este aplicativo não está à venda."))?;
    let a = app(e, app_id).await?;
    let base = a.platform_url.clone().unwrap_or_default();
    let nome: String = limpar_espacos(js_texto(d.get("nome")).trim()).chars().take(255).collect();
    let email = js_texto(d.get("email")).trim().to_lowercase();
    let telefone: String = so_digitos(&js_texto(d.get("telefone"))).chars().take(20).collect();
    let documento = so_digitos(&js_texto(d.get("documento")));
    if nome.split(' ').count() < 2 || nome.chars().count() < 5 {
        return Err(erro("VALIDATION", "Informe o seu nome completo."));
    }
    if !email_valido(&email) || email.chars().count() > 255 {
        return Err(erro("VALIDATION", "Informe um e-mail válido."));
    }
    if telefone.chars().count() < 10 {
        return Err(erro("VALIDATION", "Informe o seu WhatsApp com DDD."));
    }
    if !(if documento.len() == 14 { cnpj_valido(&documento) } else { cpf_valido(&documento) }) {
        return Err(erro("VALIDATION", "CPF inválido. Confira os números."));
    }
    let existente = sqlx::query("SELECT codigo, ativo, comissao_pct::text AS comissao_pct FROM afiliados WHERE app_id = $1 AND lower(email) = $2 LIMIT 1").bind(a.id).bind(&email).fetch_optional(&e.pg).await?;
    if let Some(x) = existente {
        if !x.get::<bool, _>("ativo") {
            return Err(erro("VALIDATION", "Este cadastro de afiliado está desativado. Fale com o suporte."));
        }
        let pct = x.get::<Option<String>, _>("comissao_pct").map(|p| num(&p)).unwrap_or(p.comissao);
        let codigo: String = x.get("codigo");
        return Ok((false, json!({ "codigo": codigo, "link": link_do_afiliado(&base, &codigo), "comissao_pct": pct, "ja_existia": true })));
    }
    // Código do link: primeiro e último nome; se já houver, ganha um número.
    let partes: Vec<&str> = nome.split(' ').collect();
    let raiz: String = normalizar_codigo(&format!("{} {}", partes[0], partes[partes.len() - 1])).chars().take(34).collect();
    let raiz = if raiz.is_empty() { "afiliado".to_string() } else { raiz };
    let mut codigo = raiz.clone();
    let mut tentativa = 2;
    loop {
        let r = sqlx::query("INSERT INTO afiliados (app_id, nome, email, telefone, documento, codigo, origem) VALUES ($1, $2, $3, $4, $5, $6, 'pagina')").bind(a.id).bind(&nome).bind(&email).bind(&telefone).bind(&documento).bind(&codigo).execute(&e.pg).await;
        match r {
            Ok(_) => break,
            Err(x) if x.as_database_error().and_then(|d| d.code().map(|c| c == "23505")).unwrap_or(false) && tentativa <= 50 => {
                codigo = format!("{raiz}-{tentativa}");
                tentativa += 1;
            }
            Err(x) => return Err(x.into()),
        }
    }
    let html = email::afiliado(&a.nome, a.logo.as_deref(), &nome, &link_do_afiliado(&base, &codigo), p.comissao, p.valor);
    if !email::enviar(&email, &format!("Seu link de afiliado do {}", a.nome), &html, email::Remetente { app_id: Some(a.id), app_nome: Some(a.nome.clone()) }).await {
        eprintln!("[AssinaturaService] E-mail do link de afiliado NÃO saiu para {email}.");
    }
    Ok((true, json!({ "codigo": codigo, "link": link_do_afiliado(&base, &codigo), "comissao_pct": p.comissao, "ja_existia": false })))
}

struct AfiliadoLido {
    nome: String,
    email: Option<String>,
    chave_pix: Option<String>,
    codigo: String,
    comissao: Option<String>,
    ativo: bool,
}

fn ler_afiliado(d: &Value) -> Result<AfiliadoLido, Dom> {
    let nome = js_texto(d.get("nome")).trim().to_string();
    if nome.is_empty() {
        return Err(erro("VALIDATION", "Nome do afiliado é obrigatório."));
    }
    let email = js_texto(d.get("email")).trim().to_lowercase();
    let email = if email.is_empty() { None } else { Some(email) };
    if email.as_deref().map(|m| !email_valido(m)).unwrap_or(false) {
        return Err(erro("VALIDATION", "E-mail do afiliado inválido."));
    }
    let bruto = js_texto(d.get("codigo")).trim().to_string();
    let codigo = normalizar_codigo(if bruto.is_empty() { &nome } else { &bruto });
    if codigo.chars().count() < 2 {
        return Err(erro("VALIDATION", "Código do link: use pelo menos 2 letras ou números."));
    }
    let comissao = match d.get("comissao_pct") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        v => Some(format!("{:.2}", ler_pct(v, "Comissão")?)),
    };
    let pix = js_texto(d.get("chave_pix")).trim().chars().take(255).collect::<String>();
    Ok(AfiliadoLido { nome: nome.chars().take(255).collect(), email, chave_pix: if pix.is_empty() { None } else { Some(pix) }, codigo, comissao, ativo: !matches!(d.get("ativo"), Some(Value::Bool(false))) })
}

fn duplicado(x: &sqlx::Error) -> bool {
    x.as_database_error().and_then(|d| d.code().map(|c| c == "23505")).unwrap_or(false)
}

async fn criar_afiliado(e: &Estado, app_id: i32, d: &Value) -> Result<(), Dom> {
    app(e, app_id).await?;
    let a = ler_afiliado(d)?;
    let r = sqlx::query("INSERT INTO afiliados (app_id, nome, email, chave_pix, codigo, comissao_pct, ativo) VALUES ($1, $2, $3, $4, $5, $6::numeric, $7)").bind(app_id).bind(&a.nome).bind(&a.email).bind(&a.chave_pix).bind(&a.codigo).bind(&a.comissao).bind(a.ativo).execute(&e.pg).await;
    match r {
        Ok(_) => Ok(()),
        Err(x) if duplicado(&x) => Err(erro("DUPLICATE_ENTRY", "Já existe um afiliado com esse código de link.")),
        Err(x) => Err(x.into()),
    }
}

async fn atualizar_afiliado(e: &Estado, id: i32, d: &Value) -> Result<(), Dom> {
    let a = ler_afiliado(d)?;
    let r = sqlx::query("UPDATE afiliados SET nome = $2, email = $3, chave_pix = $4, codigo = $5, comissao_pct = $6::numeric, ativo = $7 WHERE id = $1 RETURNING id").bind(id).bind(&a.nome).bind(&a.email).bind(&a.chave_pix).bind(&a.codigo).bind(&a.comissao).bind(a.ativo).fetch_optional(&e.pg).await;
    match r {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(erro("NOT_FOUND", "Afiliado não encontrado.")),
        Err(x) if duplicado(&x) => Err(erro("DUPLICATE_ENTRY", "Já existe um afiliado com esse código de link.")),
        Err(x) => Err(x.into()),
    }
}

/// Só apaga quem nunca vendeu: com venda no histórico, apagar levaria junto a conta do que se deve.
async fn apagar_afiliado(e: &Estado, id: i32) -> Result<(), Dom> {
    let vendas: i64 = sqlx::query_scalar("SELECT count(*) FROM assinaturas WHERE afiliado_id = $1").bind(id).fetch_one(&e.pg).await?;
    if vendas > 0 {
        return Err(erro("VALIDATION", "Este afiliado já tem indicações. Desative em vez de apagar, para não perder o histórico de comissões."));
    }
    let r = sqlx::query("DELETE FROM afiliados WHERE id = $1 RETURNING id").bind(id).fetch_optional(&e.pg).await?;
    r.map(|_| ()).ok_or_else(|| erro("NOT_FOUND", "Afiliado não encontrado."))
}

/// Marca como paga toda a comissão em aberto do afiliado e devolve o total.
async fn pagar_comissoes(e: &Estado, id: i32) -> Result<Value, Dom> {
    let l = sqlx::query("UPDATE assinatura_pagamentos SET comissao_paga_em = (now() AT TIME ZONE 'utc') WHERE afiliado_id = $1 AND status = 'approved' AND comissao_paga_em IS NULL RETURNING comissao_valor::text AS valor").bind(id).fetch_all(&e.pg).await?;
    let total: f64 = l.iter().map(|r| num(&r.get::<String, _>("valor"))).sum();
    Ok(json!({ "total": centavos(total), "mensalidades": l.len() }))
}

// ------------------------------------------------------------------ assinantes e resumo

async fn listar_assinaturas(e: &Estado, app_id: i32) -> Result<Value, Dom> {
    let l = sqlx::query(&format!(
        "SELECT s.id, s.app_id, s.usuario_id, s.nome, s.email, s.telefone, s.valor::text AS valor, s.status, s.afiliado_id, f.nome AS afiliado_nome, {} AS criado_em, {} AS ativada_em, {} AS cancelada_em, {} AS proxima_cobranca,
                coalesce((SELECT count(*) FROM assinatura_pagamentos p WHERE p.assinatura_id = s.id AND p.status = 'approved'), 0) AS qtd,
                coalesce((SELECT sum(p.valor) FROM assinatura_pagamentos p WHERE p.assinatura_id = s.id AND p.status = 'approved'), 0)::text AS total
         FROM assinaturas s LEFT JOIN afiliados f ON f.id = s.afiliado_id WHERE s.app_id = $1 AND s.status <> 'iniciada' ORDER BY s.ativada_em DESC NULLS LAST",
        iso("s.criado_em"),
        iso("s.ativada_em"),
        iso("s.cancelada_em"),
        iso("s.proxima_cobranca")
    ))
    .bind(app_id)
    .fetch_all(&e.pg)
    .await?;
    Ok(Value::Array(
        l.iter()
            .map(|a| {
                json!({
                    "id": a.get::<i32, _>("id"), "app_id": a.get::<i32, _>("app_id"), "usuario_id": a.get::<Option<i32>, _>("usuario_id"), "nome": a.get::<String, _>("nome"), "email": a.get::<String, _>("email"),
                    "telefone": a.get::<Option<String>, _>("telefone"), "valor": num(&a.get::<String, _>("valor")), "status": a.get::<String, _>("status"), "afiliado_id": a.get::<Option<i32>, _>("afiliado_id"),
                    "afiliado_nome": a.get::<Option<String>, _>("afiliado_nome"), "criado_em": a.get::<Option<String>, _>("criado_em"), "ativada_em": a.get::<Option<String>, _>("ativada_em"),
                    "cancelada_em": a.get::<Option<String>, _>("cancelada_em"), "proxima_cobranca": a.get::<Option<String>, _>("proxima_cobranca"),
                    "mensalidades_pagas": a.get::<i64, _>("qtd"), "total_pago": num(&a.get::<String, _>("total")),
                })
            })
            .collect(),
    ))
}

async fn resumo(e: &Estado, app_id: i32) -> Result<Value, Dom> {
    let a = sqlx::query("SELECT count(*) AS qtd, coalesce(sum(valor), 0)::text AS mensal FROM assinaturas WHERE app_id = $1 AND status = 'ativa'").bind(app_id).fetch_one(&e.pg).await?;
    let p = sqlx::query(
        "SELECT coalesce(sum(p.valor), 0)::text AS recebido,
                coalesce(sum(p.comissao_valor) FILTER (WHERE p.comissao_paga_em IS NULL), 0)::text AS a_pagar,
                coalesce(sum(p.comissao_valor) FILTER (WHERE p.comissao_paga_em IS NOT NULL), 0)::text AS paga
         FROM assinatura_pagamentos p JOIN assinaturas s ON s.id = p.assinatura_id WHERE s.app_id = $1 AND p.status = 'approved'",
    )
    .bind(app_id)
    .fetch_one(&e.pg)
    .await?;
    Ok(json!({
        "assinantes_ativos": a.get::<i64, _>("qtd"), "receita_mensal": num(&a.get::<String, _>("mensal")), "total_recebido": num(&p.get::<String, _>("recebido")),
        "comissao_a_pagar": num(&p.get::<String, _>("a_pagar")), "comissao_paga": num(&p.get::<String, _>("paga")),
    }))
}

// ------------------------------------------------------------------ checkout

fn aleatorio_hex(n: usize) -> Result<String, Dom> {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Abre o checkout: grava a linha `iniciada` ANTES de falar com o Mercado Pago (o aviso de lá precisa achar a quem pertence).
async fn iniciar(e: &Estado, app_id: i32, d: &Value, troca_do_usuario: Option<i32>) -> Result<Value, Dom> {
    let p = plano(e, app_id).await?.filter(|p| p.ativo).ok_or_else(|| erro("NOT_FOUND", "Este aplicativo não está à venda."))?;
    let a = app(e, app_id).await?;
    let Some(plataforma) = a.platform_url.clone().filter(|u| !u.is_empty()) else { return Err(erro("VALIDATION", "Aplicativo sem endereço cadastrado.")) };
    let mut d = d.clone();
    // Troca de plano: quem pede já é cliente (o app autenticou a conta), então os dados saem do cadastro dele.
    if let Some(uid) = troca_do_usuario {
        let u = sqlx::query("SELECT nome, email, telefone FROM usuarios WHERE id = $1 AND app_id = $2").bind(uid).bind(a.id).fetch_optional(&e.pg).await?;
        let Some(u) = u else { return Err(erro("NOT_FOUND", "Conta não encontrada.")) };
        d["nome"] = json!(u.get::<String, _>("nome"));
        d["email"] = json!(u.get::<String, _>("email"));
        d["telefone"] = json!(u.get::<Option<String>, _>("telefone"));
    }
    let nome: String = js_texto(d.get("nome")).trim().chars().take(255).collect();
    let email = js_texto(d.get("email")).trim().to_lowercase();
    let telefone: String = so_digitos(&js_texto(d.get("telefone"))).chars().take(20).collect();
    let telefone = if telefone.is_empty() { None } else { Some(telefone) };
    if nome.chars().count() < 2 {
        return Err(erro("VALIDATION", "Informe o seu nome."));
    }
    if !email_valido(&email) || email.chars().count() > 255 {
        return Err(erro("VALIDATION", "Informe um e-mail válido."));
    }
    if troca_do_usuario.is_none() {
        let ja: Option<i32> = sqlx::query_scalar("SELECT id FROM assinaturas WHERE app_id = $1 AND lower(email) = $2 AND status IN ('ativa', 'pausada') LIMIT 1").bind(a.id).bind(&email).fetch_optional(&e.pg).await?;
        if ja.is_some() {
            return Err(erro("DUPLICATE_ENTRY", "Este e-mail já tem uma assinatura. Entre no aplicativo com ele."));
        }
        // Conta que existe sem nunca ter assinado foi criada à mão pelo admin: não é o checkout que mexe nela.
        let conta: Option<i32> = sqlx::query_scalar("SELECT id FROM usuarios WHERE app_id = $1 AND lower(email) = $2 LIMIT 1").bind(a.id).bind(&email).fetch_optional(&e.pg).await?;
        if let Some(c) = conta {
            let ja_assinou: Option<i32> = sqlx::query_scalar("SELECT id FROM assinaturas WHERE app_id = $1 AND usuario_id = $2 LIMIT 1").bind(a.id).bind(c).fetch_optional(&e.pg).await?;
            if ja_assinou.is_none() {
                return Err(erro("DUPLICATE_ENTRY", "Este e-mail já tem conta no aplicativo. Entre com ele."));
            }
        }
    }
    // App vendido por módulo: o preço sai do banco (a soma dos módulos, limitada ao Completo), nunca do que o visitante manda.
    let catalogo = modulos_do_app(e, a.id).await?;
    let anual = d.get("ciclo").and_then(|c| c.as_str()) == Some("anual");
    let ciclo = if anual { "anual" } else { "mensal" };
    let mut valor = p.valor;
    let mut modulos: Option<Vec<String>> = None;
    let mut descricao = p.descricao.clone();
    if !catalogo.is_empty() {
        let mut pedidos: Vec<String> = Vec::new();
        for m in d.get("modulos").and_then(|m| m.as_array()).cloned().unwrap_or_default() {
            let s = js_texto(Some(&m));
            if !pedidos.contains(&s) {
                pedidos.push(s);
            }
        }
        let escolhidos: Vec<&Modulo> = catalogo.iter().filter(|m| pedidos.contains(&m.id)).collect();
        if escolhidos.is_empty() || escolhidos.len() != pedidos.len() {
            return Err(erro("VALIDATION", "Escolha pelo menos um módulo válido."));
        }
        let soma = centavos(escolhidos.iter().map(|m| m.mensal).sum());
        let completo = escolhidos.len() == catalogo.len() || soma >= p.valor;
        let mensal = if completo { p.valor } else { soma };
        modulos = Some(if completo { catalogo.iter().map(|m| m.id.clone()).collect() } else { escolhidos.iter().map(|m| m.id.clone()).collect() });
        valor = if anual { centavos(mensal * p.meses_ano as f64) } else { mensal };
        descricao = if completo { "Plano Completo".into() } else { escolhidos.iter().map(|m| m.nome.clone()).collect::<Vec<_>>().join(", ") };
    }
    let afiliado = match d.get("ref") {
        Some(r) if verdadeiro(Some(r)) => afiliado_por_codigo(e, a.id, &js_texto(Some(r))).await?,
        _ => None,
    };
    let r#ref = format!("{PREFIXO_REF}-{}-{}", a.id, aleatorio_hex(12)?);
    let base = plataforma.trim_end_matches('/').to_string();
    let criada: i32 = sqlx::query_scalar("INSERT INTO assinaturas (app_id, afiliado_id, nome, email, telefone, valor, ref, modulos, ciclo) VALUES ($1, $2, $3, $4, $5, $6::numeric, $7, $8, $9) RETURNING id")
        .bind(a.id)
        .bind(afiliado.as_ref().map(|x| x.0))
        .bind(&nome)
        .bind(&email)
        .bind(&telefone)
        .bind(format!("{valor:.2}"))
        .bind(&r#ref)
        .bind(&modulos)
        .bind(ciclo)
        .fetch_one(&e.pg)
        .await?;
    let pre = mp(
        "POST",
        "/preapproval".into(),
        Some(json!({
            "reason": format!("{} — {}{}", a.nome, descricao, if anual { " (anual)" } else { "" }),
            "external_reference": r#ref,
            "payer_email": email,
            "auto_recurring": { "frequency": if anual { 12 } else { 1 }, "frequency_type": "months", "transaction_amount": valor, "currency_id": "BRL" },
            "back_url": format!("{base}/assine/obrigado?pedido={}", r#ref),
            "status": "pending",
        })),
    )
    .await?;
    let (Some(pid), Some(init)) = (pre.get("id").filter(|i| verdadeiro(Some(i))).map(|i| js_texto(Some(i))), pre.get("init_point").and_then(|i| i.as_str()).filter(|i| !i.is_empty())) else {
        return Err(erro("MP_ERRO", "O Mercado Pago não devolveu a página de pagamento."));
    };
    sqlx::query("UPDATE assinaturas SET mp_preapproval_id = $1 WHERE id = $2").bind(&pid).bind(criada).execute(&e.pg).await?;
    Ok(json!({ "url": init, "ref": r#ref }))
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

/// Volta do checkout: a página de obrigado pergunta se o cartão já entrou.
async fn confirmar(e: &Estado, r#ref: &str) -> Result<Value, Dom> {
    let ref_cortado: String = r#ref.chars().take(64).collect();
    let l = sqlx::query("SELECT id, mp_preapproval_id, status FROM assinaturas WHERE ref = $1").bind(&ref_cortado).fetch_optional(&e.pg).await?;
    let Some(l) = l else { return Err(erro("NOT_FOUND", "Pedido não encontrado.")) };
    let id: i32 = l.get("id");
    if let (Some(pre), "iniciada") = (l.get::<Option<String>, _>("mp_preapproval_id"), l.get::<String, _>("status").as_str()) {
        if let Err(x) = sincronizar(e, &pre).await {
            eprintln!("[AssinaturaService] confirmar: {} {}", x.codigo, mensagem(&x));
        }
    }
    let atual = sqlx::query("SELECT status, email FROM assinaturas WHERE id = $1").bind(id).fetch_one(&e.pg).await?;
    let status: String = atual.get("status");
    Ok(json!({ "status": status, "email": atual.get::<String, _>("email"), "acesso_liberado": status == "ativa" }))
}

// ------------------------------------------------------------------ estado (Mercado Pago)

/// Aviso do Mercado Pago. Qualquer tipo termina em `sincronizar`.
async fn webhook(e: &Estado, tipo: &str, id: &str) -> Result<(), Dom> {
    if id.is_empty() {
        return Ok(());
    }
    let cod = crate::doisfatores::codificar_componente(id);
    match tipo {
        "subscription_preapproval" => sincronizar(e, id).await?,
        "subscription_authorized_payment" => {
            let f = mp("GET", format!("/authorized_payments/{cod}"), None).await?;
            if let Some(p) = f.get("preapproval_id").filter(|p| verdadeiro(Some(p))) {
                sincronizar(e, &js_texto(Some(p))).await?;
            }
        }
        "payment" => {
            let p = mp("GET", format!("/v1/payments/{cod}"), None).await?;
            let r = js_texto(p.get("external_reference"));
            if !r.starts_with(&format!("{PREFIXO_REF}-")) {
                return Ok(());
            }
            let pre: Option<Option<String>> = sqlx::query_scalar("SELECT mp_preapproval_id FROM assinaturas WHERE ref = $1").bind(&r).fetch_optional(&e.pg).await?;
            if let Some(Some(pre)) = pre {
                sincronizar(e, &pre).await?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Lê a assinatura no Mercado Pago e põe a nossa linha (e a conta do usuário) no mesmo estado. Idempotente.
pub async fn sincronizar(e: &Estado, preapproval_id: &str) -> Result<(), Dom> {
    let pre = mp("GET", format!("/preapproval/{}", crate::doisfatores::codificar_componente(preapproval_id)), None).await?;
    let pid = js_texto(pre.get("id"));
    let ext = pre.get("external_reference").filter(|x| verdadeiro(Some(x))).map(|x| js_texto(Some(x)));
    let linha = match &ext {
        Some(x) => sqlx::query("SELECT id, ref, app_id FROM assinaturas WHERE mp_preapproval_id = $1 OR ref = $2 LIMIT 1").bind(&pid).bind(x).fetch_optional(&e.pg).await?,
        None => sqlx::query("SELECT id, ref, app_id FROM assinaturas WHERE mp_preapproval_id = $1 LIMIT 1").bind(&pid).fetch_optional(&e.pg).await?,
    };
    // Assinatura de outro produto da mesma conta do Mercado Pago: não é nossa.
    let Some(linha) = linha else { return Ok(()) };
    let (id, r#ref, app_id): (i32, String, i32) = (linha.get("id"), linha.get("ref"), linha.get("app_id"));
    let proxima = pre.get("next_payment_date").and_then(|d| d.as_str()).and_then(data_utc);
    sqlx::query("UPDATE assinaturas SET mp_preapproval_id = $2, conferida_em = (now() AT TIME ZONE 'utc'), proxima_cobranca = COALESCE($3::timestamp, proxima_cobranca) WHERE id = $1").bind(id).bind(&pid).bind(&proxima).execute(&e.pg).await?;
    let status = pre.get("status").and_then(|s| s.as_str()).unwrap_or_default();
    match status {
        "authorized" => ativar(e, id).await?,
        "paused" => suspender(e, id, "pausada").await?,
        "cancelled" => suspender(e, id, "cancelada").await?,
        _ => {}
    }
    if status != "pending" {
        registrar_pagamentos(e, id, &pid, &r#ref).await?;
    }
    // Conta e módulos do app seguem o estado novo (idempotente; a conferência de 30 min corrige avisos perdidos).
    let uid: Option<i32> = sqlx::query_scalar("SELECT usuario_id FROM assinaturas WHERE id = $1").bind(id).fetch_one(&e.pg).await?;
    liberar_modulos(e, app_id, uid).await;
    Ok(())
}

// ------------------------------------------------------------------ módulos no app cliente

fn entitlement(app: i32) -> Option<(String, String)> {
    let url = std::env::var(format!("ENTITLEMENT_URL_{app}")).ok().filter(|u| !u.is_empty())?;
    let chave = std::env::var(format!("ENTITLEMENT_KEY_{app}")).ok().filter(|c| !c.is_empty())?;
    Some((url.trim_end_matches('/').to_string(), chave))
}

struct Linha {
    status: String,
    ativada_ms: i64,
    proxima_ms: Option<i64>,
    modulos: Option<Vec<String>>,
}

async fn agora_ms(e: &Estado) -> Result<i64, Dom> {
    Ok(sqlx::query_scalar("SELECT floor(extract(epoch FROM now()) * 1000)::bigint").fetch_one(&e.pg).await?)
}

/// Diz ao app quais módulos a conta tem agora: vale a assinatura ativa mais recente; sem ela, a cancelada ainda dentro do período pago.
async fn liberar_modulos(e: &Estado, app_id: i32, usuario: Option<i32>) {
    let (Some((url, chave)), Some(uid)) = (entitlement(app_id), usuario) else { return };
    let r: Result<Value, Dom> = async {
        let todas = sqlx::query("SELECT status, coalesce(floor(extract(epoch FROM ativada_em) * 1000)::bigint, 0) AS ativada, floor(extract(epoch FROM proxima_cobranca) * 1000)::bigint AS proxima, modulos FROM assinaturas WHERE app_id = $1 AND usuario_id = $2").bind(app_id).bind(uid).fetch_all(&e.pg).await?;
        let linhas: Vec<Linha> = todas.iter().map(|l| Linha { status: l.get("status"), ativada_ms: l.get("ativada"), proxima_ms: l.get("proxima"), modulos: l.get("modulos") }).collect();
        let agora = agora_ms(e).await?;
        let ativa = linhas.iter().filter(|a| a.status == "ativa").max_by_key(|a| a.ativada_ms);
        let encerrando = linhas.iter().filter(|a| a.status == "cancelada" && a.proxima_ms.unwrap_or(0) > agora).max_by_key(|a| a.proxima_ms.unwrap_or(0));
        let Some(escolhida) = ativa.or(encerrando) else { return Ok(json!({ "modulos": [], "ativo": false, "origem": "hub" })) };
        let ids = match &escolhida.modulos {
            Some(m) => m.clone(),
            None => modulos_do_app(e, app_id).await?.into_iter().map(|m| m.id).collect(),
        };
        let fim = if ativa.is_some() { escolhida.proxima_ms.unwrap_or(agora + 35 * DIA_MS) + CARENCIA_DIAS * DIA_MS } else { escolhida.proxima_ms.unwrap_or(0) };
        let ate: String = sqlx::query_scalar("SELECT to_char(to_timestamp($1::double precision / 1000) AT TIME ZONE 'utc', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')").bind(fim as f64).fetch_one(&e.pg).await?;
        Ok(json!({ "modulos": ids, "ativo": true, "ate": ate, "origem": "hub" }))
    }
    .await;
    let corpo_http = match r {
        Ok(c) => c,
        Err(x) => {
            eprintln!("[AssinaturaService] módulos do usuário {uid}: {}", x.codigo);
            return;
        }
    };
    let alvo = format!("{url}/api/bot/modulos/{uid}");
    let res = tokio::task::spawn_blocking(move || match ureq::put(&alvo).set("x-api-key", &chave).timeout(std::time::Duration::from_secs(10)).send_json(corpo_http) {
        Ok(r) => Ok(r.status()),
        Err(ureq::Error::Status(s, _)) => Ok(s),
        Err(x) => Err(x.to_string()),
    })
    .await
    .unwrap_or_else(|x| Err(x.to_string()));
    match res {
        Ok(s) if !(200..300).contains(&s) => eprintln!("[AssinaturaService] app {app_id} recusou os módulos do usuário {uid}: {s}"),
        Err(x) => eprintln!("[AssinaturaService] não consegui avisar o app {app_id} (usuário {uid}): {x}"),
        _ => {}
    }
}

/// Troca de plano: ao ativar a nova assinatura, as outras ativas da mesma conta deixam de cobrar.
async fn substituir_antigas(e: &Estado, nova: i32, app_id: i32, usuario: i32) -> Result<(), Dom> {
    if entitlement(app_id).is_none() {
        return Ok(());
    }
    let antigas = sqlx::query("SELECT id, mp_preapproval_id FROM assinaturas WHERE app_id = $1 AND usuario_id = $2 AND status = 'ativa' AND id <> $3").bind(app_id).bind(usuario).bind(nova).fetch_all(&e.pg).await?;
    for a in antigas {
        let Some(pre) = a.get::<Option<String>, _>("mp_preapproval_id") else { continue };
        let id: i32 = a.get("id");
        match mp("PUT", format!("/preapproval/{}", crate::doisfatores::codificar_componente(&pre)), Some(json!({ "status": "cancelled" }))).await {
            Ok(_) => {
                sqlx::query("UPDATE assinaturas SET status = 'cancelada', cancelada_em = (now() AT TIME ZONE 'utc') WHERE id = $1").bind(id).execute(&e.pg).await?;
            }
            Err(x) => eprintln!("[AssinaturaService] não consegui cancelar a assinatura antiga {id}: {}", mensagem(&x)),
        }
    }
    Ok(())
}

/// Resumo do plano de uma conta, para a tela "Meu plano" do app (chamada de serviço).
async fn plano_do_usuario(e: &Estado, app_id: i32, usuario: i32) -> Result<Value, Dom> {
    let l = sqlx::query(&format!(
        "SELECT status, ciclo, valor::text AS valor, modulos, {} AS proxima_cobranca, {} AS cancelada_em FROM assinaturas
         WHERE app_id = $1 AND usuario_id = $2 AND status IN ('ativa', 'pausada', 'cancelada') ORDER BY ativada_em DESC NULLS LAST LIMIT 1",
        iso("proxima_cobranca"),
        iso("cancelada_em")
    ))
    .bind(app_id)
    .bind(usuario)
    .fetch_optional(&e.pg)
    .await?;
    Ok(match l {
        None => json!({ "assinatura": null }),
        Some(a) => json!({ "assinatura": {
            "status": a.get::<String, _>("status"), "ciclo": a.get::<String, _>("ciclo"), "valor": num(&a.get::<String, _>("valor")), "modulos": a.get::<Option<Vec<String>>, _>("modulos"),
            "proxima_cobranca": a.get::<Option<String>, _>("proxima_cobranca"), "cancelada_em": a.get::<Option<String>, _>("cancelada_em"),
        } }),
    })
}

/// Cancelamento pedido pelo próprio cliente (pelo app): para de cobrar; o acesso vai até o fim do período pago.
async fn cancelar_do_usuario(e: &Estado, app_id: i32, usuario: i32) -> Result<(), Dom> {
    let a: Option<i32> = sqlx::query_scalar("SELECT id FROM assinaturas WHERE app_id = $1 AND usuario_id = $2 AND status = 'ativa' LIMIT 1").bind(app_id).bind(usuario).fetch_optional(&e.pg).await?;
    let Some(a) = a else { return Err(erro("NOT_FOUND", "Nenhuma assinatura ativa nesta conta.")) };
    cancelar(e, a).await
}

fn chave_de_servico_valida(app: i32, chave: &str) -> bool {
    let Some((_, esperada)) = entitlement(app) else { return false };
    !chave.is_empty() && chave.len() == esperada.len() && chave.bytes().zip(esperada.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
}

// ------------------------------------------------------------------ ativar, suspender e pagamentos

/// Cartão autorizado: a conta do usuário nasce (ou volta a ficar ativa) e o e-mail sai. O UPDATE condicional garante UMA vez só.
async fn ativar(e: &Estado, id: i32) -> Result<(), Dom> {
    let mudou = sqlx::query("UPDATE assinaturas SET status = 'ativa', ativada_em = (now() AT TIME ZONE 'utc'), cancelada_em = NULL WHERE id = $1 AND status <> 'ativa' RETURNING app_id, nome, email, telefone, valor::text AS valor").bind(id).fetch_optional(&e.pg).await?;
    let Some(a) = mudou else { return Ok(()) };
    let (app_id, nome, email_a, telefone, valor): (i32, String, String, Option<String>, f64) = (a.get("app_id"), a.get("nome"), a.get("email"), a.get("telefone"), num(&a.get::<String, _>("valor")));
    let ap = app(e, app_id).await?;
    let existente: Option<i32> = sqlx::query_scalar("SELECT id FROM usuarios WHERE app_id = $1 AND lower(email) = $2 LIMIT 1").bind(app_id).bind(email_a.to_lowercase()).fetch_optional(&e.pg).await?;
    let plataforma = ap.platform_url.clone().filter(|u| !u.is_empty()).unwrap_or_else(|| e.cfg.ui_url.clone());
    let html = |reativada: bool| {
        email::assinatura(&AssinaturaEmail { app_nome: &ap.nome, plataforma_url: &plataforma, bot_url: ap.bot_url.as_deref(), app_logo: ap.logo.as_deref(), nome: Some(&nome), email: &email_a, valor, reativada })
    };
    if let Some(u) = existente {
        sqlx::query("UPDATE usuarios SET status = 'ativo' WHERE id = $1").bind(u).execute(&e.pg).await?;
        sqlx::query("UPDATE assinaturas SET usuario_id = $1 WHERE id = $2").bind(u).bind(id).execute(&e.pg).await?;
        substituir_antigas(e, id, app_id, u).await?;
        let enviado = email::enviar(&email_a, &format!("Sua assinatura do {} está ativa de novo", ap.nome), &html(true), email::Remetente { app_id: Some(app_id), app_nome: Some(ap.nome.clone()) }).await;
        if !enviado {
            eprintln!("[AssinaturaService] E-mail de reativação NÃO saiu para {email_a} (assinatura {id}).");
        }
        return Ok(());
    }
    let criado = adicionar_usuario(e, &json!({ "app_id": app_id.to_string(), "nome": nome, "email": email_a, "role": "user", "telefone": telefone, "emailHtml": html(false) })).await?;
    let uid: i32 = criado.usuario["id"].as_str().and_then(|s| s.parse().ok()).ok_or(Dom::novo("ERRO_INTERNO"))?;
    sqlx::query("UPDATE assinaturas SET usuario_id = $1 WHERE id = $2").bind(uid).bind(id).execute(&e.pg).await?;
    substituir_antigas(e, id, app_id, uid).await?;
    if !criado.email_enviado {
        eprintln!("[AssinaturaService] E-mail de boas-vindas NÃO saiu para {email_a} (assinatura {id}). Use \"Reenviar acesso\" no painel.");
    }
    Ok(())
}

/// Assinatura pausada ou cancelada: a conta para de entrar. Só mexe em conta de nível `user`.
async fn suspender(e: &Estado, id: i32, status: &str) -> Result<(), Dom> {
    let sql = if status == "cancelada" {
        "UPDATE assinaturas SET status = $2, cancelada_em = (now() AT TIME ZONE 'utc') WHERE id = $1 AND status <> $2 RETURNING usuario_id, app_id, (proxima_cobranca > (now() AT TIME ZONE 'utc')) AS dentro"
    } else {
        "UPDATE assinaturas SET status = $2 WHERE id = $1 AND status <> $2 RETURNING usuario_id, app_id, (proxima_cobranca > (now() AT TIME ZONE 'utc')) AS dentro"
    };
    let m = sqlx::query(sql).bind(id).bind(status).fetch_optional(&e.pg).await?;
    let Some(m) = m else { return Ok(()) };
    let Some(uid) = m.get::<Option<i32>, _>("usuario_id") else { return Ok(()) };
    // Cancelou, mas o período pago ainda vale: a conta segue entrando e o app corta os módulos no vencimento.
    if status == "cancelada" && entitlement(m.get("app_id")).is_some() && m.get::<Option<bool>, _>("dentro").unwrap_or(false) {
        return Ok(());
    }
    let nivel: Option<i32> = sqlx::query_scalar("SELECT id FROM niveis_acesso WHERE nome = 'user' LIMIT 1").fetch_optional(&e.pg).await?;
    let Some(nivel) = nivel else { return Ok(()) };
    sqlx::query("UPDATE usuarios SET status = 'inativo' WHERE id = $1 AND nivel_acesso_id = $2").bind(uid).bind(nivel).execute(&e.pg).await?;
    Ok(())
}

struct PagamentoMp {
    id: String,
    valor: f64,
    pago_em: Option<String>,
}

/// Mensalidades aprovadas → `assinatura_pagamentos`, com a comissão do dia. Duas fontes no Mercado Pago, as duas pela chave do PAGAMENTO.
async fn registrar_pagamentos(e: &Estado, id: i32, preapproval: &str, r#ref: &str) -> Result<(), Dom> {
    let mut achados: Vec<PagamentoMp> = Vec::new();
    let mut guardar = |p: PagamentoMp| {
        if let Some(i) = achados.iter().position(|x| x.id == p.id) {
            achados[i] = p;
        } else {
            achados.push(p);
        }
    };
    match mp("GET", format!("/authorized_payments/search?preapproval_id={}", crate::doisfatores::codificar_componente(preapproval)), None).await {
        Ok(f) => {
            for x in f.get("results").and_then(|r| r.as_array()).cloned().unwrap_or_default() {
                let pg = x.get("payment");
                if let (Some(pid), Some("approved")) = (pg.and_then(|p| p.get("id")).filter(|i| verdadeiro(Some(i))), pg.and_then(|p| p.get("status")).and_then(|s| s.as_str())) {
                    guardar(PagamentoMp { id: js_texto(Some(pid)), valor: x.get("transaction_amount").and_then(|v| v.as_f64()).unwrap_or(0.0), pago_em: x.get("debit_date").and_then(|d| d.as_str()).and_then(data_utc) });
                }
            }
        }
        Err(_) => eprintln!("[AssinaturaService] faturas da assinatura indisponíveis; seguindo pelos pagamentos."),
    }
    match mp("GET", format!("/v1/payments/search?external_reference={}&limit=50", crate::doisfatores::codificar_componente(r#ref)), None).await {
        Ok(f) => {
            for x in f.get("results").and_then(|r| r.as_array()).cloned().unwrap_or_default() {
                if x.get("status").and_then(|s| s.as_str()) == Some("approved") {
                    guardar(PagamentoMp { id: js_texto(x.get("id")), valor: x.get("transaction_amount").and_then(|v| v.as_f64()).unwrap_or(0.0), pago_em: x.get("date_approved").and_then(|d| d.as_str()).and_then(data_utc) });
                }
            }
        }
        Err(_) => eprintln!("[AssinaturaService] busca de pagamentos indisponível."),
    }
    if achados.is_empty() {
        return Ok(());
    }
    let a = sqlx::query("SELECT app_id, afiliado_id FROM assinaturas WHERE id = $1").bind(id).fetch_optional(&e.pg).await?;
    let Some(a) = a else { return Ok(()) };
    let (mut pct, mut afiliado_id): (f64, Option<i32>) = (0.0, None);
    if let Some(af_id) = a.get::<Option<i32>, _>("afiliado_id") {
        let af = sqlx::query("SELECT id, ativo, comissao_pct::text AS comissao_pct FROM afiliados WHERE id = $1").bind(af_id).fetch_optional(&e.pg).await?;
        // Afiliado desativado para de ganhar nas mensalidades seguintes.
        if let Some(af) = af.filter(|f| f.get::<bool, _>("ativo")) {
            afiliado_id = Some(af.get("id"));
            pct = match af.get::<Option<String>, _>("comissao_pct") {
                Some(p) => num(&p),
                None => plano(e, a.get("app_id")).await?.map(|p| p.comissao).unwrap_or(0.0),
            };
        }
    }
    for p in achados {
        let comissao = if afiliado_id.is_some() { centavos(p.valor * pct / 100.0) } else { 0.0 };
        sqlx::query(
            "INSERT INTO assinatura_pagamentos (assinatura_id, mp_payment_id, valor, status, pago_em, afiliado_id, comissao_pct, comissao_valor)
             VALUES ($1, $2, $3::numeric, 'approved', COALESCE($4::timestamp, (now() AT TIME ZONE 'utc')), $5, $6::numeric, $7::numeric) ON CONFLICT (mp_payment_id) DO NOTHING",
        )
        .bind(id)
        .bind(&p.id)
        .bind(format!("{:.2}", p.valor))
        .bind(&p.pago_em)
        .bind(afiliado_id)
        .bind(if afiliado_id.is_some() { Some(format!("{pct:.2}")) } else { None })
        .bind(format!("{comissao:.2}"))
        .execute(&e.pg)
        .await?;
    }
    Ok(())
}

// ------------------------------------------------------------------ ações do painel

/// Cancela no Mercado Pago (para de cobrar) e desliga o acesso.
async fn cancelar(e: &Estado, id: i32) -> Result<(), Dom> {
    let l = sqlx::query("SELECT mp_preapproval_id FROM assinaturas WHERE id = $1").bind(id).fetch_optional(&e.pg).await?;
    let Some(l) = l else { return Err(erro("NOT_FOUND", "Assinatura não encontrada.")) };
    let Some(pre) = l.get::<Option<String>, _>("mp_preapproval_id") else { return Err(erro("VALIDATION", "Assinatura sem registro no Mercado Pago.")) };
    mp("PUT", format!("/preapproval/{}", crate::doisfatores::codificar_componente(&pre)), Some(json!({ "status": "cancelled" }))).await?;
    sincronizar(e, &pre).await
}

/// Manda de novo o e-mail de boas-vindas, com link de senha novo.
async fn reenviar_acesso(e: &Estado, id: i32) -> Result<Value, Dom> {
    let l = sqlx::query("SELECT app_id, usuario_id, status, nome, email, valor::text AS valor FROM assinaturas WHERE id = $1").bind(id).fetch_optional(&e.pg).await?;
    let Some(a) = l else { return Err(erro("NOT_FOUND", "Assinatura não encontrada.")) };
    let (Some(uid), "ativa") = (a.get::<Option<i32>, _>("usuario_id"), a.get::<String, _>("status").as_str()) else { return Err(erro("VALIDATION", "Só dá para reenviar o acesso de uma assinatura ativa.")) };
    let ap = app(e, a.get("app_id")).await?;
    let plataforma = ap.platform_url.clone().filter(|u| !u.is_empty()).unwrap_or_else(|| e.cfg.ui_url.clone());
    let html = email::assinatura(&AssinaturaEmail { app_nome: &ap.nome, plataforma_url: &plataforma, bot_url: ap.bot_url.as_deref(), app_logo: ap.logo.as_deref(), nome: Some(&a.get::<String, _>("nome")), email: &a.get::<String, _>("email"), valor: num(&a.get::<String, _>("valor")), reativada: false });
    match redefinir_senha(e, &uid.to_string(), uid, Some(html), false).await {
        Ok((_, enviado)) => Ok(json!({ "emailSent": enviado })),
        Err(_) => Err(Dom::novo("ERRO_INTERNO")),
    }
}

/// Confere no Mercado Pago tudo o que pode ter mudado.
pub async fn conferir_todas(e: &Estado) -> Result<(), Dom> {
    let lista: Vec<String> = sqlx::query_scalar(
        "SELECT mp_preapproval_id FROM assinaturas WHERE mp_preapproval_id IS NOT NULL
           AND (status IN ('ativa', 'pausada') OR (status = 'iniciada' AND criado_em > (now() AT TIME ZONE 'utc') - make_interval(days => $1::int)))",
    )
    .bind(DIAS_CHECKOUT_ABERTO as i32)
    .fetch_all(&e.pg)
    .await?;
    for pre in lista {
        if let Err(x) = sincronizar(e, &pre).await {
            eprintln!("[AssinaturaService] conferência de {pre} falhou: {}", mensagem(&x));
        }
    }
    Ok(())
}

/// Rede de segurança dos avisos: a cada 30 minutos confere as assinaturas no Mercado Pago. Só liga com `MP_ACCESS_TOKEN` e `VENDA_CONFERENCIA=1`.
pub fn iniciar_conferencia(e: Estado) {
    let liga = std::env::var("VENDA_CONFERENCIA").map(|v| matches!(v.trim(), "1" | "true" | "yes" | "on")).unwrap_or(false);
    if !liga || std::env::var("MP_ACCESS_TOKEN").map(|t| t.is_empty()).unwrap_or(true) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30 * 60)).await;
            if let Err(x) = conferir_todas(&e).await {
                eprintln!("[AssinaturaService] conferência: {}", x.codigo);
            }
        }
    });
}

// ------------------------------------------------------------------ rotas públicas

fn por_ip(e: &Estado, h: &HeaderMap, peer: SocketAddr, cota: &limite::Cota) -> Result<(), ApiErro> {
    e.limites.conferir(cota, &login::ip_do_cliente(h, peer))
}

/// GET /venda/apps/:appId/plano?ref=
pub async fn rota_plano(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Path(app): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiErro> {
    por_ip(&e, &h, peer, &limite::VENDA_LEITURA)?;
    let r: Result<Value, Dom> = async { plano_publico(&e, id_da_rota(&app)?, q.get("ref").map(|s| s.as_str())).await }.await;
    r.map(Json).map_err(|d| responder(d, "plano"))
}

/// POST /venda/apps/:appId/assinar
pub async fn rota_assinar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Path(app): Path<String>, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    por_ip(&e, &h, peer, &limite::CHECKOUT)?;
    let r: Result<Value, Dom> = async { iniciar(&e, id_da_rota(&app)?, &corpo(&b), None).await }.await;
    r.map(|v| (StatusCode::CREATED, Json(v))).map_err(|d| responder(d, "assinar"))
}

/// POST /venda/apps/:appId/afiliados — o botão "link de afiliado" da página de venda.
pub async fn rota_cadastrar_afiliado(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Path(app): Path<String>, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    por_ip(&e, &h, peer, &limite::CHECKOUT)?;
    let r: Result<(bool, Value), Dom> = async { cadastrar_afiliado(&e, id_da_rota(&app)?, &corpo(&b)).await }.await;
    r.map(|(novo, v)| (if novo { StatusCode::CREATED } else { StatusCode::OK }, Json(v))).map_err(|d| responder(d, "cadastrarAfiliado"))
}

/// GET /venda/assinaturas/:ref
pub async fn rota_confirmar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Path(r): Path<String>) -> Result<Json<Value>, ApiErro> {
    por_ip(&e, &h, peer, &limite::VENDA_LEITURA)?;
    confirmar(&e, &r).await.map(Json).map_err(|d| responder(d, "confirmar"))
}

/// ALL /venda/webhook-mp — responde 200 sempre: o corpo não é confiado e a conferência periódica cobre o que se perder.
pub async fn rota_webhook(State(e): State<Estado>, Query(q): Query<HashMap<String, String>>, b: Bytes) -> Json<Value> {
    let c = corpo(&b);
    let tipo = [c.get("type"), c.get("topic")].into_iter().flatten().find(|v| verdadeiro(Some(v))).map(|v| js_texto(Some(v))).or_else(|| q.get("type").cloned()).or_else(|| q.get("topic").cloned()).unwrap_or_default();
    let id = c.get("data").and_then(|d| d.get("id")).filter(|v| verdadeiro(Some(v))).map(|v| js_texto(Some(v))).or_else(|| q.get("data.id").cloned()).or_else(|| q.get("id").cloned()).unwrap_or_default();
    if let Err(x) = webhook(&e, &tipo, &id).await {
        eprintln!("[AssinaturaController] webhookMp: {}", mensagem(&x));
    }
    Json(json!({ "ok": true }))
}

// ------------------------------------------------------------------ rotas de serviço (o backend do app vendido)

fn contexto(h: &HeaderMap, app: &str, usuario: &str) -> Result<(i32, i32), ApiErro> {
    let nao = || resp(StatusCode::UNAUTHORIZED, json!({ "message": "Não autorizado." }));
    let (Some(a), Some(u)) = (crate::admin::id_js(app), crate::admin::id_js(usuario)) else { return Err(nao()) };
    let chave = h.get("x-api-key").and_then(|v| v.to_str().ok()).unwrap_or_default();
    if !chave_de_servico_valida(a, chave) {
        return Err(nao());
    }
    Ok((a, u))
}

/// GET /venda/servico/apps/:appId/usuarios/:usuarioId/plano
pub async fn rota_servico_plano(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Path((app, usuario)): Path<(String, String)>) -> Result<Json<Value>, ApiErro> {
    por_ip(&e, &h, peer, &limite::VENDA_LEITURA)?;
    let (a, u) = contexto(&h, &app, &usuario)?;
    plano_do_usuario(&e, a, u).await.map(Json).map_err(|d| responder(d, "planoDoUsuario"))
}

/// POST /venda/servico/apps/:appId/usuarios/:usuarioId/trocar — troca de plano pela conta logada: abre um checkout novo.
pub async fn rota_servico_trocar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Path((app, usuario)): Path<(String, String)>, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    por_ip(&e, &h, peer, &limite::CHECKOUT)?;
    let (a, u) = contexto(&h, &app, &usuario)?;
    let c = corpo(&b);
    let dados = json!({ "nome": "", "email": "", "modulos": c.get("modulos").cloned().filter(|m| verdadeiro(Some(m))).unwrap_or_else(|| json!([])), "ciclo": if c.get("ciclo").and_then(|x| x.as_str()) == Some("anual") { "anual" } else { "mensal" } });
    iniciar(&e, a, &dados, Some(u)).await.map(|v| (StatusCode::CREATED, Json(v))).map_err(|d| responder(d, "trocarPlano"))
}

/// POST /venda/servico/apps/:appId/usuarios/:usuarioId/cancelar
pub async fn rota_servico_cancelar(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Path((app, usuario)): Path<(String, String)>) -> Result<Json<Value>, ApiErro> {
    por_ip(&e, &h, peer, &limite::CHECKOUT)?;
    let (a, u) = contexto(&h, &app, &usuario)?;
    cancelar_do_usuario(&e, a, u).await.map(|_| Json(json!({ "ok": true }))).map_err(|d| responder(d, "cancelarDoUsuario"))
}

// ------------------------------------------------------------------ rotas do painel (só o master)

/// GET /admin/apps/:id/vendas
pub async fn rota_painel(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    let r: Result<Value, Dom> = async {
        let app = id_da_rota(&id)?;
        let p = plano(&e, app).await?;
        Ok(json!({ "plano": p.map(|p| plano_json(app, &p)), "resumo": resumo(&e, app).await?, "afiliados": listar_afiliados(&e, app).await?, "assinaturas": listar_assinaturas(&e, app).await? }))
    }
    .await;
    r.map(Json).map_err(|d| responder(d, "painel"))
}

/// PUT /admin/apps/:id/plano
pub async fn rota_salvar_plano(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let r: Result<Value, Dom> = async { salvar_plano(&e, id_da_rota(&id)?, &corpo(&b)).await }.await;
    r.map(Json).map_err(|d| responder(d, "salvarPlano"))
}

/// POST /admin/apps/:id/afiliados
pub async fn rota_criar_afiliado(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>, b: Bytes) -> Result<(StatusCode, Json<Value>), ApiErro> {
    let r: Result<(), Dom> = async { criar_afiliado(&e, id_da_rota(&id)?, &corpo(&b)).await }.await;
    r.map(|_| (StatusCode::CREATED, Json(json!({ "message": "Afiliado criado." })))).map_err(|d| responder(d, "criarAfiliado"))
}

/// PUT /admin/afiliados/:id
pub async fn rota_atualizar_afiliado(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let r: Result<(), Dom> = async { atualizar_afiliado(&e, id_da_rota(&id)?, &corpo(&b)).await }.await;
    r.map(|_| Json(json!({ "message": "Afiliado atualizado." }))).map_err(|d| responder(d, "atualizarAfiliado"))
}

/// DELETE /admin/afiliados/:id
pub async fn rota_apagar_afiliado(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    let r: Result<(), Dom> = async { apagar_afiliado(&e, id_da_rota(&id)?).await }.await;
    r.map(|_| Json(json!({ "message": "Afiliado removido." }))).map_err(|d| responder(d, "apagarAfiliado"))
}

/// POST /admin/afiliados/:id/pagar-comissoes
pub async fn rota_pagar_comissoes(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    let r: Result<Value, Dom> = async { pagar_comissoes(&e, id_da_rota(&id)?).await }.await;
    r.map(Json).map_err(|d| responder(d, "pagarComissoes"))
}

/// POST /admin/assinaturas/:id/cancelar
pub async fn rota_cancelar(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    let r: Result<(), Dom> = async { cancelar(&e, id_da_rota(&id)?).await }.await;
    r.map(|_| Json(json!({ "message": "Assinatura cancelada." }))).map_err(|d| responder(d, "cancelar"))
}

/// POST /admin/assinaturas/:id/reenviar-acesso
pub async fn rota_reenviar(State(e): State<Estado>, _m: SoMaster, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    let r: Result<Value, Dom> = async { reenviar_acesso(&e, id_da_rota(&id)?).await }.await;
    r.map(Json).map_err(|d| responder(d, "reenviarAcesso"))
}

/// POST /admin/assinaturas/conferir
pub async fn rota_conferir(State(e): State<Estado>, _m: SoMaster) -> Result<Json<Value>, ApiErro> {
    conferir_todas(&e).await.map(|_| Json(json!({ "ok": true }))).map_err(|d| responder(d, "conferir"))
}

#[allow(dead_code)]
fn _usa(_: Escopo) {}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn dinheiro_le_virgula_ponto_e_numero() {
        assert_eq!(ler_dinheiro(Some(&json!("49,90")), "x").unwrap(), 49.9);
        assert_eq!(ler_dinheiro(Some(&json!("1.234,50")), "x").unwrap(), 1234.5);
        assert_eq!(ler_dinheiro(Some(&json!("49.9")), "x").unwrap(), 49.9);
        assert_eq!(ler_dinheiro(Some(&json!(12.345)), "x").unwrap(), 12.35);
        assert!(ler_dinheiro(Some(&json!("abc")), "x").is_err());
        assert!(ler_dinheiro(None, "x").is_err());
        assert!(ler_pct(Some(&json!("101")), "x").is_err());
    }

    #[test]
    fn codigo_do_link_sem_acento_e_com_hifen() {
        assert_eq!(normalizar_codigo("José  da Silva!"), "jose-da-silva");
        assert_eq!(normalizar_codigo("--Ação--"), "acao");
        assert_eq!(normalizar_codigo("   "), "");
        assert_eq!(normalizar_codigo(&"a".repeat(60)).len(), 40);
    }

    #[test]
    fn cpf_e_cnpj_conferem_os_digitos() {
        assert!(cpf_valido("52998224725"));
        assert!(!cpf_valido("52998224724"));
        assert!(!cpf_valido("11111111111"));
        assert!(cnpj_valido("11222333000181"));
        assert!(!cnpj_valido("11222333000182"));
    }

    #[test]
    fn data_do_mercado_pago_vira_utc() {
        assert_eq!(data_utc("2026-01-22T10:00:00.000-04:00").as_deref(), Some("2026-01-22 14:00:00.000"));
        assert_eq!(data_utc("lixo"), None);
    }

    #[test]
    fn dinheiro_br_e_numero_br() {
        assert_eq!(email::dinheiro_br(49.9), "R$\u{a0}49,90");
        assert_eq!(email::dinheiro_br(1234.5), "R$\u{a0}1.234,50");
        assert_eq!(email::dinheiro_br(0.0), "R$\u{a0}0,00");
    }
}
