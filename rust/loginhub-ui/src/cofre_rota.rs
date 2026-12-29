//! `/cofre`: a página do cofre para o master (e admin de organização) com a sessão do painel; sem sessão volta para a entrada.

use crate::cofre::pagina::{CofrePagina, Modo};
use crate::sessao;
use leptos::prelude::*;
use leptos_router::{hooks::use_navigate, NavigateOptions};

#[component]
pub fn CofreMaster() -> impl IntoView {
    let navegar = use_navigate();
    if sessao::ler().is_none() {
        // Guarda o endereço (com o ?aprovar= da extensão) para voltar a ele depois de entrar.
        let atual = web_sys::window().map(|w| { let l = w.location(); format!("{}{}", l.pathname().unwrap_or_default(), l.search().unwrap_or_default()) }).unwrap_or_default();
        let volta = js_sys::encode_uri_component(&atual).as_string().unwrap_or_default();
        navegar(&format!("/login?volta={volta}"), NavigateOptions::default());
        return ().into_any();
    }
    crate::cofre::local::lembrar_rota("/cofre");
    view! { <CofrePagina modo=Modo::Painel /> }.into_any()
}
