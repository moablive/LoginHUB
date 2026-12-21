//! App do LoginHUB (Tauri 2): macOS e Android.
//!
//! A janela abre `loginhub.astralwavelabel.com/cofre` (a página local `fallback/index.html` só espera a conexão e
//! redireciona), então o app nunca fica atrás do site e a cifra de ponta a ponta continua sendo a da própria tela: o
//! app não guarda segredo nem expõe comando nenhum à página. O que ele faz de seu é dar ao cofre uma janela
//! própria e manter a navegação dentro do LoginHUB. Link para qualquer outro endereço abre no navegador.

use tauri::{webview::NewWindowResponse, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;

/// Onde a janela pode navegar: só o LoginHUB. Qualquer outro endereço abre no navegador do sistema.
const HOSTS: &[&str] = &["loginhub.astralwavelabel.com"];

fn navegacao_permitida(url: &url::Url) -> bool {
    match url.scheme() {
        "https" => url.host_str().is_some_and(|h| HOSTS.contains(&h)),
        // Página local do app: tauri://localhost (macOS/Linux) e http://tauri.localhost (Windows/Android).
        "tauri" => url.host_str() == Some("localhost"),
        "http" => url.host_str() == Some("tauri.localhost"),
        "about" | "blob" | "data" => true,
        _ => false,
    }
}

/// Endereço de verdade vai para o navegador; o que não é web (file:, javascript:…) é descartado.
fn abrir_fora(app: &tauri::AppHandle, url: &url::Url) {
    if matches!(url.scheme(), "https" | "http" | "mailto" | "tel") {
        let _ = app.opener().open_url(url.as_str(), None::<&str>);
    }
}

#[cfg(desktop)]
fn mostrar_janela(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let construtor = tauri::Builder::default();
    // Primeiro plugin: uma segunda abertura só mostra a janela que já existe.
    #[cfg(desktop)]
    let construtor = construtor.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| mostrar_janela(app)));
    construtor
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let navegador = app.handle().clone();
            let navegador_nova = app.handle().clone();
            let janela = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()));
            // Tamanho e título só existem no computador; no celular a janela é a tela inteira.
            #[cfg(desktop)]
            let janela = janela.title("LoginHUB").inner_size(1400.0, 900.0).min_inner_size(900.0, 600.0);
            janela
                .on_navigation(move |url| {
                    if navegacao_permitida(url) {
                        return true;
                    }
                    abrir_fora(&navegador, url);
                    false
                })
                .on_new_window(move |url, _recursos| {
                    // `target=_blank` e `window.open`: nada de janela solta com o app dentro.
                    abrir_fora(&navegador_nova, &url);
                    NewWindowResponse::Deny
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("falhou ao iniciar o app do LoginHUB");
}

#[cfg(test)]
mod testes {
    use super::navegacao_permitida;

    fn pode(u: &str) -> bool {
        navegacao_permitida(&url::Url::parse(u).unwrap())
    }

    #[test]
    fn so_o_loginhub_e_a_pagina_local_abrem_na_janela() {
        assert!(pode("https://loginhub.astralwavelabel.com/cofre"));
        assert!(pode("https://loginhub.astralwavelabel.com/cofre/entrar?x=1"));
        assert!(!pode("https://escritorios.astralwavelabel.com/"));
        assert!(pode("tauri://localhost/index.html"));
        assert!(pode("http://tauri.localhost/index.html"));
        assert!(!pode("http://loginhub.astralwavelabel.com/"));
        assert!(!pode("https://loginhub.astralwavelabel.com.golpe.com/"));
        assert!(!pode("https://accounts.google.com/o/oauth2"));
        assert!(!pode("file:///etc/passwd"));
        assert!(!pode("javascript:alert(1)"));
    }
}
