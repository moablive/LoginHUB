//! `/cofre`: a página do cofre para o master (e admin de organização) com a sessão do painel; sem sessão volta para a entrada.

use crate::cofre::pagina::{CofrePagina, Modo};
use crate::sessao;
use leptos::prelude::*;
use leptos_router::{hooks::use_navigate, NavigateOptions};

#[component]
pub fn CofreMaster() -> impl IntoView {
    let navegar = use_navigate();
    if sessao::ler().is_none() {
        navegar("/login", NavigateOptions::default());
        return ().into_any();
    }
    view! { <CofrePagina modo=Modo::Painel /> }.into_any()
}
