//! API do LoginHUB em Rust (axum + sqlx).
//!
//! Roda ao lado da API Node (`server_loginhub_backend`), no mesmo banco (`login_hub`), até a troca. Por ora só
//! responde `GET /api` (saúde, no mesmo caminho da API Node); os endpoints do cofre entram um a um e cada um é
//! comparado com o da API Node antes de qualquer tráfego real passar por aqui.

use axum::{extract::State, routing::get, Json, Router};
use serde_json::{json, Value};
use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    PgPool,
};
use std::{env, net::SocketAddr};

#[derive(Clone)]
struct Estado {
    pg: PgPool,
    versao: String,
    build: String,
}

fn var(nome: &str, padrao: &str) -> String {
    env::var(nome).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| padrao.to_string())
}

/// Saúde: o banco responde? a migração 035 (versão por item) está aplicada?
async fn saude(State(e): State<Estado>) -> Json<Value> {
    let agora: Option<String> = sqlx::query_scalar("SELECT to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')")
        .fetch_one(&e.pg)
        .await
        .ok();
    let db_ok = agora.is_some();
    let versao_por_item: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_name = 'cofre_itens' AND column_name = 'versao')",
    )
    .fetch_one(&e.pg)
    .await
    .unwrap_or(false);
    Json(json!({
        "status": if db_ok { "online" } else { "banco fora do ar" },
        "service": "AWLSRV LoginHub (Rust)",
        "motor": "rust",
        "nucleo": format!("loginhub-core {}", env!("CARGO_PKG_VERSION")),
        "version": e.versao,
        "buildDate": e.build,
        "banco": { "ok": db_ok, "alvo": var("DB_HOST", "?"), "versao_por_item": versao_por_item },
        "timestamp": agora,
    }))
}

async fn desligar() {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("sinal SIGTERM");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {},
        _ = term.recv() => {},
    }
}

#[tokio::main]
async fn main() {
    let opcoes = PgConnectOptions::new()
        .host(&var("DB_HOST", "server_db_postgres"))
        .port(var("DB_PORT", "5432").parse().unwrap_or(5432))
        .database(&var("DB_NAME", "login_hub"))
        .username(&var("DB_USER", "admin_root"))
        .password(&var("DB_PASSWORD", ""));
    // Conexão preguiçosa: o serviço sobe mesmo com o banco fora e a saúde diz "banco fora do ar".
    let pg = PgPoolOptions::new().max_connections(5).connect_lazy_with(opcoes);
    let estado = Estado { pg, versao: var("APP_VERSION", "0.0.0"), build: var("APP_BUILD_DATE", "") };

    let app = Router::new().route("/api", get(saude)).with_state(estado);
    let porta: u16 = var("PORT", "3000").parse().unwrap_or(3000);
    let ouvinte = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], porta))).await.expect("porta ocupada");
    println!("loginhub-api (rust) ouvindo em :{porta}");
    axum::serve(ouvinte, app).with_graceful_shutdown(desligar()).await.expect("servidor caiu");
}
