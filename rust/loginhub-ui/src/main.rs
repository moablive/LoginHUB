//! Tela do LoginHUB em Rust (Leptos, WebAssembly). Começou em 23/12/2026 como esqueleto: entrada (com o segundo fator) e a lista de apps do admin.
//! O resto da tela do Vue (cofre cifrado no navegador, usuários, vendas, aparelhos…) é portado página a página; ver rust/MIGRACAO.md.

mod acesso;
mod baixar;
mod casca;
mod icones;
mod cofre;
mod cofre_entrada;
mod cofre_rota;
mod admins;
mod digital;
mod vendas;
mod webauthn;
mod api;
mod bloqueios;
mod criar_usuario;
mod emails;
mod liberacoes;
mod uteis;
mod usuarios;
mod autenticador;
mod categorias;
mod editarapp;
mod criarapp;
mod enrolar;
mod envio;
mod kit;
mod login;
mod meucofre;
mod painel;
mod senha;
mod seguranca;
mod sessao;
mod so_admin;
mod toque;

use leptos::prelude::*;
use so_admin::SoAdmin;
use leptos::task::spawn_local;
use leptos_router::{components::{Route, Router, Routes}, hooks::use_navigate, path, NavigateOptions};

#[component]
fn App() -> impl IntoView {
    view! {
        <Router>
            <Routes fallback=|| view! { <login::Login /> }>
                <Route path=path!("/dashboard") view=|| view! { <SoAdmin><painel::Painel /></SoAdmin> } />
                // O `/` do domínio é a página de venda (nginx); quem chega aqui por dentro do app vai ao painel.
                <Route path=path!("/") view=Inicio />
                <Route path=path!("/login") view=login::Login />
                <Route path=path!("/enrolar-2fa") view=enrolar::Enrolar />
                <Route path=path!("/e/:id") view=envio::Envio />
                <Route path=path!("/meu-cofre") view=meucofre::MeuCofre />
                <Route path=path!("/cofre") view=|| view! { <SoAdmin esperar=false><cofre_rota::CofreMaster /></SoAdmin> } />
                <Route path=path!("/cofre/entrada") view=cofre_entrada::CofreEntrada />
                <Route path=path!("/apps/new") view=|| view! { <SoAdmin><criarapp::CriarApp /></SoAdmin> } />
                <Route path=path!("/apps/:id/users") view=|| view! { <SoAdmin><usuarios::Usuarios /></SoAdmin> } />
                <Route path=path!("/apps/:id/vendas") view=|| view! { <SoAdmin><vendas::Vendas /></SoAdmin> } />
                <Route path=path!("/seguranca") view=|| view! { <SoAdmin><seguranca::Seguranca /></SoAdmin> } />
                <Route path=path!("/setup-password") view=senha::DefinirSenha />
            </Routes>
        </Router>
    }
}

/// O `/` de dentro do app (o PWA instalado abre aqui, e sem servidor o service worker entrega o app neste endereço): com o servidor
/// no ar vai ao painel; fora do ar, ao cofre onde a pessoa estava, que abre pela cópia do aparelho.
#[component]
fn Inicio() -> impl IntoView {
    let navegar = use_navigate();
    spawn_local(async move {
        let fora = match sessao::ler() {
            Some(token) => match api::get("/admin/eu", Some(&token)).await { Ok((status, _)) => cofre::local::sem_servidor(status), Err(_) => true },
            None => false,
        };
        navegar(if fora { cofre::local::ultima_rota() } else { "/dashboard" }, NavigateOptions { replace: true, ..Default::default() });
    });
    view! { <div class="centro"><p class="sub">"Carregando…"</p></div> }
}

fn main() {
    console_error_panic_hook::set_once();
    toque::ligar();
    leptos::mount::mount_to_body(App);
}
