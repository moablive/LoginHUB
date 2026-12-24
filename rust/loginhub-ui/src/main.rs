//! Tela do LoginHUB em Rust (Leptos, WebAssembly). Começou em 23/12/2026 como esqueleto: entrada (com o segundo fator) e a lista de apps do admin.
//! O resto da tela do Vue (cofre cifrado no navegador, usuários, vendas, aparelhos…) é portado página a página; ver rust/MIGRACAO.md.

mod acesso;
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
use leptos_router::{components::{Redirect, Route, Router, Routes}, path};

#[component]
fn App() -> impl IntoView {
    view! {
        <Router>
            <Routes fallback=|| view! { <login::Login /> }>
                <Route path=path!("/dashboard") view=|| view! { <SoAdmin><painel::Painel /></SoAdmin> } />
                // O `/` do domínio é a página de venda (nginx); quem chega aqui por dentro do app vai ao painel.
                <Route path=path!("/") view=|| view! { <Redirect path="/dashboard" /> } />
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

fn main() {
    console_error_panic_hook::set_once();
    toque::ligar();
    leptos::mount::mount_to_body(App);
}
