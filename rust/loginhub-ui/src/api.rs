//! Chamadas à API do hub (mesma origem: `/api`), sempre em JSON.

use gloo_net::http::Request;
use serde_json::Value;

const BASE: &str = "/api";

async fn resposta(r: gloo_net::http::Response) -> Result<(u16, Value), String> {
    let status = r.status();
    let texto = r.text().await.map_err(|e| e.to_string())?;
    Ok((status, serde_json::from_str(&texto).unwrap_or(Value::Null)))
}

/// POST com corpo JSON; devolve o status HTTP e o corpo lido como JSON (`null` quando não é JSON).
pub async fn post(caminho: &str, corpo: &Value, token: Option<&str>) -> Result<(u16, Value), String> {
    let mut r = Request::post(&format!("{BASE}{caminho}")).header("content-type", "application/json");
    if let Some(t) = token {
        r = r.header("authorization", &format!("Bearer {t}"));
    }
    resposta(r.body(corpo.to_string()).map_err(|e| e.to_string())?.send().await.map_err(|e| e.to_string())?).await
}

pub async fn get(caminho: &str, token: Option<&str>) -> Result<(u16, Value), String> {
    let mut r = Request::get(&format!("{BASE}{caminho}"));
    if let Some(t) = token {
        r = r.header("authorization", &format!("Bearer {t}"));
    }
    resposta(r.send().await.map_err(|e| e.to_string())?).await
}

/// A mensagem de erro que a API devolve (`message`), ou um texto padrão.
pub fn mensagem(corpo: &Value, padrao: &str) -> String {
    corpo.get("message").and_then(|m| m.as_str()).unwrap_or(padrao).to_string()
}

/// PUT, PATCH ou DELETE com corpo JSON (o DELETE leva o corpo vazio).
pub async fn enviar(metodo: &str, caminho: &str, corpo: &Value, token: Option<&str>) -> Result<(u16, Value), String> {
    let url = format!("{BASE}{caminho}");
    let mut r = match metodo {
        "PUT" => Request::put(&url),
        "PATCH" => Request::patch(&url),
        "DELETE" => Request::delete(&url),
        _ => Request::post(&url),
    }
    .header("content-type", "application/json");
    if let Some(t) = token {
        r = r.header("authorization", &format!("Bearer {t}"));
    }
    let r = if metodo == "DELETE" { r.build() } else { r.body(corpo.to_string()) }.map_err(|e| e.to_string())?;
    resposta(r.send().await.map_err(|e| e.to_string())?).await
}
