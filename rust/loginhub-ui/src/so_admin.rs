//! Guarda das telas de administração. Assinante e usuário de app têm só o cofre: quem abre uma tela de admin com essa sessão (inclusive pelo
//! "Entrar" da página de venda) vai para `/meu-cofre`, sem ver o menu do painel. Quem barra os dados é a API (403 em `/admin/*`); aqui é a tela.

use crate::{api, sessao};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::{hooks::use_navigate, NavigateOptions};

/// `esperar`: segura a tela até a resposta (padrão). O cofre do painel não espera, para abrir sem internet.
#[component]
pub fn SoAdmin(#[prop(default = true)] esperar: bool, children: ChildrenFn) -> impl IntoView {
    let navegar = use_navigate();
    let token = sessao::ler();
    let liberado = RwSignal::new(!esperar || token.is_none());
    if let Some(token) = token {
        spawn_local(async move {
            // Só o 403 diz "não é admin"; sessão vencida (401) e falta de rede seguem com a própria tela.
            if !matches!(api::get("/admin/eu", Some(&token)).await, Ok((403, _))) { let _ = liberado.try_set(true); return; }
            // O 403 da conta comum (cofre aberto ou ainda não liberado para o app dela) e o da credencial que não vale mais nada.
            let destino = match api::get("/cofre", Some(&token)).await {
                Ok((200 | 403, _)) => "/meu-cofre",
                _ => { sessao::limpar(); "/login" }
            };
            navegar(destino, NavigateOptions { replace: true, ..Default::default() });
        });
    }
    view! { <Show when=move || liberado.get() fallback=|| view! { <div class="centro"><p class="sub">"Carregando…"</p></div> }>{children()}</Show> }
}
