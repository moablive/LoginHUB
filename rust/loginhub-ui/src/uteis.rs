//! Auxiliares das telas de usuários: leitura de campos do JSON, datas "há 5 min", cópia para a área de transferência e chamadas à API
//! com o desfecho entregue a um callback (status 0 = sem conexão).

use crate::api;
use leptos::{prelude::*, task::spawn_local};
use serde_json::{json, Value};
use wasm_bindgen::JsValue;

pub fn txt(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

pub fn opt(v: &Value, k: &str) -> Option<String> {
    Some(txt(v, k)).filter(|s| !s.is_empty())
}

pub fn num(v: &Value, k: &str) -> i64 {
    match v.get(k) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

pub fn flag(v: &Value, k: &str) -> bool {
    v.get(k) == Some(&Value::Bool(true))
}

pub fn lista(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(|l| l.as_array()).cloned().unwrap_or_default()
}

/// Conta de CPF: o "e-mail" são 11 dígitos.
pub fn eh_cpf(login: &str) -> bool {
    login.len() == 11 && login.chars().all(|c| c.is_ascii_digit())
}

/// CPF com os dois dígitos verificadores certos e sem sequência repetida (a mesma regra da API).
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

fn data(iso: &str) -> Option<js_sys::Date> {
    let d = js_sys::Date::new(&JsValue::from_str(iso));
    if d.get_time().is_nan() { None } else { Some(d) }
}

#[derive(Clone, Copy)]
pub enum Formato {
    /// dd/mm
    Curto,
    /// dd/mm hh:mm
    Hora,
    /// dd/mm/aa hh:mm
    Longo,
}

/// "agora", "há 5 min", "há 3 h" e, de um dia em diante, a data no formato pedido.
pub fn quando(iso: &str, f: Formato) -> String {
    let Some(d) = data(iso) else { return String::new() };
    let min = ((js_sys::Date::now() - d.get_time()) / 60000.0).round() as i64;
    if min < 1 { return "agora".into() }
    if min < 60 { return format!("há {min} min") }
    if min < 1440 { return format!("há {} h", (min as f64 / 60.0).round() as i64) }
    let (dia, mes, ano, h, m) = (d.get_date(), d.get_month() + 1, d.get_full_year() % 100, d.get_hours(), d.get_minutes());
    match f {
        Formato::Curto => format!("{dia:02}/{mes:02}"),
        Formato::Hora => format!("{dia:02}/{mes:02} {h:02}:{m:02}"),
        Formato::Longo => format!("{dia:02}/{mes:02}/{ano:02} {h:02}:{m:02}"),
    }
}

pub fn quando_curto(iso: &str) -> String {
    quando(iso, Formato::Curto)
}

/// "23/12/2026 09:30:00".
pub fn data_hora(iso: &str) -> String {
    match data(iso) {
        Some(d) => format!("{:02}/{:02}/{} {:02}:{:02}:{:02}", d.get_date(), d.get_month() + 1, d.get_full_year(), d.get_hours(), d.get_minutes(), d.get_seconds()),
        None => String::new(),
    }
}

/// Copia para a área de transferência; `depois` só roda se o navegador deixou.
pub fn copiar(texto: String, depois: impl FnOnce() + 'static) {
    if let Some(w) = web_sys::window() {
        let p = w.navigator().clipboard().write_text(&texto);
        spawn_local(async move {
            if wasm_bindgen_futures::JsFuture::from(p).await.is_ok() {
                depois();
            }
        });
    }
}

/// Chama a API com o token da sessão e entrega `(status, corpo)` a `depois`; sem conexão, status 0 e a mensagem no corpo.
pub fn chamar(token: StoredValue<String>, metodo: &'static str, caminho: String, corpo: Value, depois: impl FnOnce(u16, Value) + 'static) {
    spawn_local(async move {
        let t = token.get_value();
        let r = match metodo {
            "GET" => api::get(&caminho, Some(&t)).await,
            "POST" => api::post(&caminho, &corpo, Some(&t)).await,
            m => api::enviar(m, &caminho, &corpo, Some(&t)).await,
        };
        match r {
            Ok((s, v)) => depois(s, v),
            Err(x) => depois(0, json!({ "message": format!("Sem conexão com o servidor ({x}).") })),
        }
    });
}

pub fn ok(status: u16) -> bool {
    (200..300).contains(&status)
}

/// `@usuario` do bot a partir do link `t.me/usuario`; o link inteiro se não for do Telegram.
pub fn nome_do_bot(url: &str) -> String {
    match url.split("t.me/").nth(1) {
        Some(r) => {
            let n: String = r.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            if n.is_empty() { url.to_string() } else { format!("@{n}") }
        }
        None => url.to_string(),
    }
}

/// Escape igual ao do React para texto e atributos (o modelo dos e-mails não pode mudar).
pub fn esc(v: &str) -> String {
    v.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#x27;")
}
