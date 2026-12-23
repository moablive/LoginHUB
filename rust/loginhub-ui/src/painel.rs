//! Painel do admin: a lista de apps do hub (a primeira tela portada; o resto vem página a página, ver rust/MIGRACAO.md).

use crate::{api, sessao};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::hooks::use_navigate;
use serde_json::Value;

#[component]
pub fn Painel() -> impl IntoView {
    let navegar = use_navigate();
    let apps = RwSignal::new(Vec::<Value>::new());
    let erro = RwSignal::new(None::<String>);
    let Some(token) = sessao::ler() else {
        navegar("/login", Default::default());
        return ().into_any();
    };
    {
        let navegar = navegar.clone();
        spawn_local(async move {
            match api::get("/admin/apps", Some(&token)).await {
                Ok((200, Value::Array(l))) => apps.set(l),
                Ok((401 | 403, _)) => {
                    sessao::limpar();
                    navegar("/login", Default::default());
                }
                Ok((_, corpo)) => erro.set(Some(api::mensagem(&corpo, "Não consegui ler os apps."))),
                Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
            }
        });
    }
    let sair = move |_| {
        sessao::limpar();
        navegar("/login", Default::default());
    };
    view! {
        <div class="painel">
            <div class="topo">
                <h1>"Apps do hub"</h1>
                <button on:click=sair>"Sair"</button>
            </div>
            <Show when=move || erro.get().is_some()>
                <p class="erro">{move || erro.get().unwrap_or_default()}</p>
            </Show>
            <div class="grade">
                <For each=move || apps.get() key=|a| a.get("id").and_then(|i| i.as_i64()).unwrap_or_default() children=|a| {
                    let nome = a.get("nome").and_then(|n| n.as_str()).unwrap_or("").to_string();
                    let status = a.get("status").and_then(|n| n.as_str()).unwrap_or("").to_string();
                    let usuarios = a.get("total_usuarios").and_then(|n| n.as_i64()).unwrap_or(0);
                    view! { <div class="app"><b>{nome}</b><small>{format!("{status} · {usuarios} usuários")}</small></div> }
                } />
            </div>
        </div>
    }
    .into_any()
}
