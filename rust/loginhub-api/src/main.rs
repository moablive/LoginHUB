//! API do LoginHUB em Rust (axum + sqlx).
//!
//! Roda ao lado da API Node (`server_loginhub_backend`), no mesmo banco (`login_hub`), até a troca. Por ora só
//! responde `GET /api` (saúde, no mesmo caminho da API Node); os endpoints do cofre entram um a um e cada um é
//! comparado com o da API Node antes de qualquer tráfego real passar por aqui.

mod anexo;
mod auth;
mod cofre;
mod conta;
mod item;
mod limite;
mod envio;
mod erro;
mod principal;
mod validar;

use axum::{extract::State, routing::{delete, get, post, put}, Json, Router};
use serde_json::{json, Value};
use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    PgPool,
};
use std::{env, net::SocketAddr};

#[derive(Clone)]
pub struct Estado {
    pub pg: PgPool,
    pub versao: String,
    pub build: String,
    /// `cofre_cofres.geracao` (db/023) e `versao` por item/cofre (db/035): conferidos na subida.
    pub tem_geracao: bool,
    pub tem_versao: bool,
    pub limites: std::sync::Arc<limite::Limitador>,
    /// Segredo do JWT de sessão e chave master (ambos opcionais: sem eles só a máquina aprovada entra).
    pub jwt_secret: Option<String>,
    pub master_key: Option<String>,
}

fn var(nome: &str, padrao: &str) -> String {
    env::var(nome).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| padrao.to_string())
}

fn opcional(nome: &str) -> Option<String> {
    env::var(nome).ok().filter(|v| !v.is_empty())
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
    let coluna = |t: &'static str, c: &'static str| {
        let pg = pg.clone();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_name = $1 AND column_name = $2)")
                .bind(t)
                .bind(c)
                .fetch_one(&pg)
                .await
                .unwrap_or(false)
        }
    };
    let (tem_geracao, tem_versao) = (coluna("cofre_cofres", "geracao").await, coluna("cofre_itens", "versao").await);
    let estado = Estado { pg, versao: var("APP_VERSION", "0.0.0"), build: var("APP_BUILD_DATE", ""), tem_geracao, tem_versao, limites: Default::default(), jwt_secret: opcional("JWT_SECRET"), master_key: opcional("MASTER_API_KEY").or_else(|| opcional("MASTER_KEY")) };

    let app = Router::new()
        .route("/api", get(saude))
        .route("/api/cofre", get(cofre::estado))
        .route("/api/cofre/conta", post(conta::criar_conta).put(conta::trocar_senha))
        .route("/api/cofre/cofres/{id}", put(cofre::salvar_cofre).delete(conta::apagar_cofre))
        .route("/api/cofre/cofres/{id}/membros", post(conta::convidar))
        .route("/api/cofre/cofres/{id}/membros/eu", delete(conta::sair_do_cofre))
        .route("/api/cofre/cofres/{id}/membros/{membro}", put(conta::ajustar_membro).delete(conta::remover_membro))
        .route("/api/cofre/cofres/{id}/girar-chave", post(conta::girar_chave))
        .route("/api/cofre/pessoa", put(conta::salvar_pessoa))
        .route("/api/cofre/pessoas", get(conta::buscar_pessoa))
        .route("/api/cofre/itens/{id}", put(item::salvar_item).delete(item::apagar_item))
        .route("/api/cofre/aparelhos", get(conta::listar_aparelhos).post(conta::registrar_aparelho))
        .route("/api/cofre/aparelhos/pedidos", post(cofre::pedir_aparelho))
        .route("/api/cofre/aparelhos/pedidos/{codigo}", get(conta::pedido_de_aparelho))
        .route("/api/cofre/aparelhos/pedidos/{id}/aprovar", post(conta::aprovar_pedido))
        .route("/api/cofre/aparelhos/{id}/acesso", put(conta::alterar_acesso))
        .route("/api/cofre/aparelhos/{id}", delete(cofre::revogar_aparelho))
        .route("/api/cofre/anexos/{id}", put(anexo::enviar).get(anexo::baixar).delete(anexo::apagar))
        .route("/api/cofre/envios", post(envio::criar).get(envio::listar))
        .route("/api/cofre/envios/{id}", delete(envio::revogar))
        .route("/api/cofre/envios/{id}/abrir", post(envio::abrir))
        .route("/api/cofre/digitais", get(conta::listar_digitais).post(conta::registrar_digital))
        .route("/api/cofre/digitais/{id}", delete(conta::revogar_digital))
        .route("/api/cofre/digitais/{id}/uso", post(conta::usou_digital))
        .layer(axum::extract::DefaultBodyLimit::max(5 * 1024 * 1024))
        .with_state(estado);
    let porta: u16 = var("PORT", "3000").parse().unwrap_or(3000);
    let ouvinte = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], porta))).await.expect("porta ocupada");
    println!("loginhub-api (rust) ouvindo em :{porta}");
    axum::serve(ouvinte, app.into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(desligar()).await.expect("servidor caiu");
}
