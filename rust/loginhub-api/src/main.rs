//! API do LoginHUB em Rust (axum + sqlx).
//!
//! Roda ao lado da API Node (`server_loginhub_backend`), no mesmo banco (`login_hub`), até a troca. Por ora só
//! responde `GET /api` (saúde, no mesmo caminho da API Node); os endpoints do cofre entram um a um e cada um é
//! comparado com o da API Node antes de qualquer tráfego real passar por aqui.

mod anexo;
mod admin;
mod admin_acesso;
mod admin_org;
mod admin_usuarios;
mod aparelho;
mod auth;
mod bloqueio;
mod borda;
mod codigoartista;
mod codigoemail;
mod cofre;
mod conta;
mod doisfatores;
mod email;
mod item;
mod jwt;
mod liberacao;
mod passe;
mod passkey;
mod limite;
mod login;
mod envio;
mod erro;
mod principal;
mod sessao;
mod validar;
mod venda;
mod vinculo;
mod webauthn;
mod webhook;

use axum::{extract::State, routing::{delete, get, patch, post, put}, Json, Router};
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
    pub cfg: std::sync::Arc<Config>,
}

/// Configuração do login e do 2FA vinda do ambiente (os mesmos nomes da API Node).
#[derive(Default)]
pub struct Config {
    /// `TWOFA_ENC_KEY`: 32 bytes em hex ou base64, que cifra o segredo TOTP.
    pub twofa_key: Option<String>,
    /// `HUB_DELEGATION_KEY` (liga a sessão delegada ao bot), `HUB_DELEGATION_ALLOWED_APPS`, `HUB_DELEGATION_TTL` e `HUB_DELEGATION_REQUIRE_2FA`.
    pub delegacao_key: Option<String>,
    pub delegacao_apps: Vec<i32>,
    pub delegacao_ttl: Option<i64>,
    pub delegacao_exige_2fa: bool,
    /// `TRUST_EDGE_DELEGATION`: desliga a recusa da borda pública da Cloudflare na delegação.
    pub trust_edge: bool,
    /// `HUB_TELEGRAM_KEY`: a vaga do Telegram no login de CPF.
    pub telegram_key: Option<String>,
    /// `UI_PUBLIC_URL`: o endereço da tela do hub (confere o Origin do "Meu cofre").
    pub ui_url: String,
}

fn config() -> Config {
    let liga = |n: &str| opcional(n).map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes" | "on")).unwrap_or(false);
    Config {
        twofa_key: opcional("TWOFA_ENC_KEY"),
        delegacao_key: opcional("HUB_DELEGATION_KEY"),
        delegacao_apps: opcional("HUB_DELEGATION_ALLOWED_APPS").map(|v| v.split(',').filter_map(|n| n.trim().parse::<i32>().ok()).filter(|n| *n > 0).collect()).unwrap_or_default(),
        delegacao_ttl: opcional("HUB_DELEGATION_TTL").and_then(|v| v.trim().parse::<f64>().ok()).filter(|t| *t > 0.0).map(|t| t as i64),
        delegacao_exige_2fa: liga("HUB_DELEGATION_REQUIRE_2FA"),
        trust_edge: liga("TRUST_EDGE_DELEGATION"),
        telegram_key: opcional("HUB_TELEGRAM_KEY"),
        ui_url: var("UI_PUBLIC_URL", "https://loginhub.astralwavelabel.com"),
    }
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
    // Os mesmos campos da API Node (o painel e os apps leem `version` e `buildDate`), mais os do motor Rust.
    let em_docker = var("DB_HOST", "") == "server_db_postgres";
    Json(json!({
        "status": if db_ok { "online" } else { "banco fora do ar" },
        "service": "AWLSRV LoginHub",
        // Em que servidor o hub roda (a tela mostra o selo "Rodando no awlsrv").
        "servidor": var("SERVER_NAME", ""),
        "version": e.versao,
        "buildDate": if e.build.is_empty() { Value::Null } else { json!(e.build) },
        "environment": if em_docker { "🐳 Docker (Rede Cloudflare)" } else { "🍎 Mac / Local" },
        "db_target": opcional("DB_HOST"),
        "monitoring": "active 🟢",
        "security": { "master_key": if e.master_key.is_some() { "ATIVADA" } else { "DESATIVADA" } },
        "timestamp": agora,
        "motor": "rust",
        "nucleo": format!("loginhub-core {}", env!("CARGO_PKG_VERSION")),
        "banco": { "ok": db_ok, "alvo": var("DB_HOST", "?"), "versao_por_item": versao_por_item },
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
    let estado = Estado { pg, versao: var("APP_VERSION", "0.0.0"), build: var("APP_BUILD_DATE", ""), tem_geracao, tem_versao, limites: Default::default(), jwt_secret: opcional("JWT_SECRET"), master_key: opcional("MASTER_API_KEY").or_else(|| opcional("MASTER_KEY")), cfg: std::sync::Arc::new(config()) };

    venda::iniciar_conferencia(estado.clone());
    let app = Router::new()
        .route("/api", get(saude))
        .route("/api/auth/login", post(login::login))
        .route("/api/auth/codigo-artista", post(login::codigo_artista))
        .route("/api/auth/email/start", post(login::email_start))
        .route("/api/auth/email/verify", post(login::email_verify))
        .route("/api/auth/logout", post(login::logout))
        .route("/api/auth/qr/estado", post(login::qr_estado))
        .route("/api/auth/qr/descrever", post(vinculo::rota_qr_descrever))
        .route("/api/auth/qr/opcoes", post(vinculo::rota_qr_opcoes))
        .route("/api/auth/qr/aprovar", post(vinculo::rota_qr_aprovar))
        .route("/api/auth/qr/recusar", post(vinculo::rota_qr_recusar))
        .route("/api/auth/vinculo/descrever", post(vinculo::rota_descrever))
        .route("/api/auth/vinculo/opcoes", post(vinculo::rota_opcoes))
        .route("/api/auth/vinculo/concluir", post(vinculo::rota_concluir))
        .route("/api/auth/refresh", post(login::refresh))
        .route("/api/auth/session-floor", get(login::piso_de_sessao))
        .route("/api/auth/setup-password", post(login::definir_senha))
        .route("/api/auth/service/delegate", post(login::delegar))
        .route("/api/auth/2fa/verify", post(doisfatores::verify))
        .route("/api/auth/2fa/verify-backup", post(doisfatores::verify_backup))
        .route("/api/auth/2fa/status", get(doisfatores::status))
        .route("/api/auth/2fa/setup", post(doisfatores::setup))
        .route("/api/auth/2fa/verify-setup", post(doisfatores::verify_setup))
        .route("/api/auth/2fa/email-code", post(doisfatores::email_code))
        .route("/api/auth/2fa/disable", post(doisfatores::disable))
        .route("/api/auth/2fa/backup-codes", get(doisfatores::backup_codes).post(doisfatores::backup_codes))
        .route("/api/auth/passkey/disponivel", get(passkey::disponivel))
        .route("/api/auth/passkey/login/opcoes", post(passkey::login_opcoes))
        .route("/api/auth/passkey/login/verificar", post(passkey::login_verificar))
        .route("/api/auth/passkey/registro/opcoes", post(passkey::registro_opcoes))
        .route("/api/auth/passkey/registro/verificar", post(passkey::registro_verificar))
        .route("/api/auth/passkey", get(passkey::lista))
        .route("/api/auth/passkey/{id}", delete(passkey::remover))
        .route("/api/auth/aparelho/biometria/opcoes", post(passkey::aparelho_opcoes))
        .route("/api/auth/aparelho/biometria/concluir", post(passkey::aparelho_concluir))
        .route("/api/auth/master-passkey/disponivel", get(passkey::master_disponivel))
        .route("/api/auth/master-passkey/login/opcoes", post(passkey::master_login_opcoes))
        .route("/api/auth/master-passkey/login/verificar", post(passkey::master_login_verificar))
        .route("/api/auth/cofre-entrada/login/opcoes", post(passkey::entrada_login_opcoes))
        .route("/api/auth/cofre-entrada/login/verificar", post(passkey::entrada_login_verificar))
        .route("/api/auth/cofre-entrada/registro/opcoes", post(passkey::entrada_registro_opcoes))
        .route("/api/auth/cofre-entrada", get(passkey::entrada_lista))
        .route("/api/auth/cofre-entrada/{id}", delete(passkey::entrada_remover))
        .route("/api/cofre/entradas/pedido", post(passkey::cofre_pedido))
        .route("/api/cofre/entradas", post(passkey::cofre_registrar))
        .route("/api/cofre/entradas/{id}", delete(passkey::cofre_revogar))
        .route("/api/admin/users/operador", post(admin_usuarios::criar_operador))
        .route("/api/admin/users/{id}/reset-password", post(admin_usuarios::reiniciar_senha))
        .route("/api/admin/users/{id}/codigo", get(admin_usuarios::ver_codigo).post(admin_usuarios::gerar_codigo).delete(admin_usuarios::revogar_codigo))
        .route("/api/admin/users/{id}/codigo/enviar", post(admin_usuarios::enviar_codigo))
        .route("/api/admin/apps/{id}/codigos", get(admin_usuarios::codigos_do_app))
        .route("/api/admin/apps/{id}/bloqueios", get(admin_acesso::listar_bloqueios))
        .route("/api/admin/bloqueios/{id}/liberar", post(admin_acesso::liberar_bloqueio))
        .route("/api/admin/bloqueios/{id}", delete(admin_acesso::excluir_bloqueio))
        .route("/api/admin/apps/{id}/aparelhos", get(admin_acesso::listar_aparelhos))
        .route("/api/admin/aparelhos/{usuario}/liberar", post(admin_acesso::liberar_aparelho))
        .route("/api/admin/apps/{id}/liberacoes", get(admin_acesso::listar_liberacoes))
        .route("/api/admin/liberacoes/{lid}/liberar", post(admin_acesso::liberar_pedido))
        .route("/api/admin/liberacoes/{lid}/recusar", post(admin_acesso::recusar_pedido))
        .route("/api/admin/liberacoes/{lid}/remover", post(admin_acesso::remover_pedido))
        .route("/api/admin/apps/{id}/fotos", get(admin_acesso::listar_fotos))
        .route("/api/admin/apps/{id}/usuarios/{usuario}/foto", put(admin_acesso::trocar_foto))
        .route("/api/admin/users/{id}/vinculo", get(admin_acesso::vinculo_da_conta).post(admin_acesso::criar_convite).delete(admin_acesso::desvincular))
        .route("/api/admin/users/{id}/vinculo/convite", delete(admin_acesso::cancelar_convite))
        .route("/api/admin/organizacoes/{cat}/admins", get(admin_org::listar_admins).post(admin_org::convidar_admin))
        .route("/api/admin/organizacoes/{cat}/admins/{usuario}/reset-senha", post(admin_org::resetar_senha_do_admin))
        .route("/api/admin/organizacoes/{cat}/admins/{usuario}", delete(admin_org::remover_admin))
        .route("/api/admin/master-passkeys/registro/opcoes", post(admin_org::master_registro_opcoes))
        .route("/api/admin/master-passkeys/registro/verificar", post(admin_org::master_registro_verificar))
        .route("/api/admin/master-passkeys", get(admin_org::master_listar))
        .route("/api/admin/master-passkeys/{id}", delete(admin_org::master_revogar))
        .route("/api/venda/apps/{app}/plano", get(venda::rota_plano))
        .route("/api/venda/apps/{app}/assinar", post(venda::rota_assinar))
        .route("/api/venda/apps/{app}/afiliados", post(venda::rota_cadastrar_afiliado))
        .route("/api/venda/assinaturas/{ref}", get(venda::rota_confirmar))
        .route("/api/venda/webhook-mp", axum::routing::any(venda::rota_webhook))
        .route("/api/venda/servico/apps/{app}/usuarios/{usuario}/plano", get(venda::rota_servico_plano))
        .route("/api/venda/servico/apps/{app}/usuarios/{usuario}/trocar", post(venda::rota_servico_trocar))
        .route("/api/venda/servico/apps/{app}/usuarios/{usuario}/cancelar", post(venda::rota_servico_cancelar))
        .route("/api/admin/apps/{id}/vendas", get(venda::rota_painel))
        .route("/api/admin/apps/{id}/plano", put(venda::rota_salvar_plano))
        .route("/api/admin/apps/{id}/afiliados", post(venda::rota_criar_afiliado))
        .route("/api/admin/afiliados/{id}", put(venda::rota_atualizar_afiliado).delete(venda::rota_apagar_afiliado))
        .route("/api/admin/afiliados/{id}/pagar-comissoes", post(venda::rota_pagar_comissoes))
        .route("/api/admin/assinaturas/conferir", post(venda::rota_conferir))
        .route("/api/admin/assinaturas/{id}/cancelar", post(venda::rota_cancelar))
        .route("/api/admin/assinaturas/{id}/reenviar-acesso", post(venda::rota_reenviar))
        .route("/api/admin/eu", get(admin::eu))
        .route("/api/admin/apps", get(admin::listar_apps).post(admin::criar_app))
        .route("/api/admin/apps/{id}", get(admin::app_por_id).put(admin::atualizar_app).delete(admin::apagar_app))
        .route("/api/admin/apps/{id}/status", patch(admin::status_do_app))
        .route("/api/admin/apps/{id}/mover", patch(admin::mover_app))
        .route("/api/admin/apps/{id}/users", get(admin::usuarios_do_app))
        .route("/api/admin/categorias", get(admin::listar_categorias).post(admin::criar_categoria))
        .route("/api/admin/categorias/{id}", put(admin::renomear_categoria).delete(admin::apagar_categoria))
        .route("/api/admin/categorias/{id}/mover", patch(admin::mover_categoria))
        .route("/api/admin/users", get(admin::todos_os_usuarios).post(admin_usuarios::convidar))
        .route("/api/admin/users/{id}", put(admin::atualizar_usuario).delete(admin::remover_usuario))
        .route("/api/admin/users/{id}/status", patch(admin::estado_do_usuario))
        .route("/api/admin/users/{id}/reset-2fa", post(admin::reiniciar_2fa))
        .route("/api/cofre/conta-do-app", get(doisfatores::conta_do_app_rota))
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
        .route("/metrics", get(borda::metricas))
        .fallback(borda::rota_inexistente)
        .layer(axum::extract::DefaultBodyLimit::max(5 * 1024 * 1024))
        .with_state(estado);
    // A borda envolve TUDO, inclusive o 405 do roteador e as rotas que não existem (um `.layer` direto só cobriria as rotas que casam).
    let app = Router::new().fallback_service(app).layer(axum::middleware::from_fn(borda::borda));
    borda::marcar_inicio();
    let porta: u16 = var("PORT", "3000").parse().unwrap_or(3000);
    let ouvinte = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], porta))).await.expect("porta ocupada");
    println!("loginhub-api (rust) ouvindo em :{porta}");
    axum::serve(ouvinte, app.into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(desligar()).await.expect("servidor caiu");
}
