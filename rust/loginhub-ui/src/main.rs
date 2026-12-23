//! Tela do LoginHUB em Rust (Leptos, WebAssembly). Começou em 23/12/2026 como esqueleto: entrada (com o segundo fator) e a lista de apps do admin.
//! O resto da tela do Vue (cofre cifrado no navegador, usuários, vendas, aparelhos…) é portado página a página; ver rust/MIGRACAO.md.

mod acesso;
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
mod painel;
mod senha;
mod seguranca;
mod sessao;

use leptos::prelude::*;
use leptos_router::{components::{Route, Router, Routes}, path};

#[component]
fn App() -> impl IntoView {
    view! {
        <Router>
            <Routes fallback=|| view! { <login::Login /> }>
                <Route path=path!("/") view=painel::Painel />
                <Route path=path!("/login") view=login::Login />
                <Route path=path!("/enrolar-2fa") view=enrolar::Enrolar />
                <Route path=path!("/e/:id") view=envio::Envio />
                <Route path=path!("/apps/new") view=criarapp::CriarApp />
                <Route path=path!("/apps/:id/users") view=usuarios::Usuarios />
                <Route path=path!("/apps/:id/vendas") view=vendas::Vendas />
                <Route path=path!("/seguranca") view=seguranca::Seguranca />
                <Route path=path!("/setup-password") view=senha::DefinirSenha />
            </Routes>
        </Router>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}
