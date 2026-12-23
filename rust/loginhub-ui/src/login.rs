//! Tela de entrada: e-mail e senha (ou a chave master) e, quando a conta pede, o código do segundo fator.

use crate::{api, sessao};
use leptos::{ev::SubmitEvent, prelude::*, task::spawn_local};
use leptos_router::{hooks::use_navigate, NavigateOptions};
use serde_json::{json, Value};

/// Resposta do login ou do segundo fator: sessão pronta, desafio ou erro.
fn tratar(status: u16, corpo: Value, navegar: &impl Fn(&str, NavigateOptions), desafio: RwSignal<Option<String>>, erro: RwSignal<Option<String>>) {
    if status == 200 {
        if let Some(t) = corpo.get("token").and_then(|t| t.as_str()) {
            sessao::gravar(t);
            navegar("/", Default::default());
            return;
        }
        if corpo.get("requires2FA") == Some(&Value::Bool(true)) {
            desafio.set(corpo.get("challengeToken").and_then(|c| c.as_str()).map(str::to_string));
            return;
        }
        if corpo.get("require2FASetup") == Some(&Value::Bool(true)) {
            erro.set(Some("Esta conta precisa cadastrar o autenticador. Conclua pelo painel atual e volte.".into()));
            return;
        }
    }
    erro.set(Some(api::mensagem(&corpo, "Não foi possível entrar. Confira os dados.")));
}

#[component]
pub fn Login() -> impl IntoView {
    let email = RwSignal::new(String::new());
    let senha = RwSignal::new(String::new());
    let codigo = RwSignal::new(String::new());
    let desafio = RwSignal::new(None::<String>);
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let navegar = use_navigate();

    let enviar = move |ev: SubmitEvent| {
        ev.prevent_default();
        ocupado.set(true);
        erro.set(None);
        let (e, s, c, d) = (email.get_untracked(), senha.get_untracked(), codigo.get_untracked(), desafio.get_untracked());
        let navegar = navegar.clone();
        spawn_local(async move {
            let r = match d {
                Some(d) => api::post("/auth/2fa/verify", &json!({ "challengeToken": d, "codigo": c.trim() }), None).await,
                None => api::post("/auth/login", &json!({ "email": e.trim(), "password": s }), None).await,
            };
            match r {
                Ok((status, corpo)) => tratar(status, corpo, &navegar, desafio, erro),
                Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x}).")))
            }
            ocupado.set(false);
        });
    };

    view! {
        <div class="centro">
            <form class="cartao" on:submit=enviar>
                <img class="logo" src="favicon.svg" alt="LoginHUB" />
                <h1>"LoginHUB"</h1>
                <p class="sub">{move || if desafio.get().is_some() { "Digite o código do autenticador" } else { "Entre com a sua conta" }}</p>
                <Show
                    when=move || desafio.get().is_none()
                    fallback=move || view! {
                        <label for="codigo">"Código de 6 dígitos"</label>
                        <input id="codigo" inputmode="numeric" autocomplete="one-time-code" prop:value=move || codigo.get() on:input=move |ev| codigo.set(event_target_value(&ev)) />
                        <button type="button" class="sec" on:click=move |_| { desafio.set(None); codigo.set(String::new()); }>"Voltar"</button>
                    }
                >
                    <label for="email">"E-mail ou CPF"</label>
                    <input id="email" autocomplete="username" prop:value=move || email.get() on:input=move |ev| email.set(event_target_value(&ev)) />
                    <label for="senha">"Senha"</label>
                    <input id="senha" type="password" autocomplete="current-password" prop:value=move || senha.get() on:input=move |ev| senha.set(event_target_value(&ev)) />
                </Show>
                <button type="submit" disabled=move || ocupado.get()>{move || if ocupado.get() { "Entrando…" } else { "Entrar" }}</button>
                <Show when=move || erro.get().is_some()>
                    <p class="erro">{move || erro.get().unwrap_or_default()}</p>
                </Show>
            </form>
        </div>
    }
}
