//! Tela de entrada: e-mail e senha (ou a chave master) e, quando a conta pede, o código do segundo fator.

use crate::{api, casca::SeloServidor, icones::icone, sessao, webauthn};
use leptos::{ev::SubmitEvent, prelude::*, task::spawn_local};
use leptos_router::{hooks::use_navigate, NavigateOptions};
use serde_json::{json, Value};

/// Para onde ir depois de entrar: o `volta` da entrada pelo cofre (só caminho interno `/cofre/entrada?…`) ou o painel.
fn destino() -> String {
    let q = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    q.trim_start_matches('?').split('&').find_map(|p| p.strip_prefix("volta=")).and_then(|v| js_sys::decode_uri_component(v).ok()).and_then(|s| s.as_string()).filter(|v| v.starts_with("/cofre/entrada?") || v.starts_with("/cofre?aprovar=")).unwrap_or_else(|| "/dashboard".into())
}

/// Resposta do login ou do segundo fator: sessão pronta, desafio ou erro.
fn tratar(status: u16, corpo: Value, navegar: &impl Fn(&str, NavigateOptions), desafio: RwSignal<Option<String>>, erro: RwSignal<Option<String>>) {
    if status == 200 {
        if let Some(t) = corpo.get("token").and_then(|t| t.as_str()) {
            sessao::gravar(t);
            navegar(&destino(), Default::default());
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
    // Entrada do master pela Master Key: o mesmo /auth/login com o e-mail reservado do master
    // (o servidor compara com a MASTER_API_KEY). Fica sempre disponível, com ou sem digital cadastrada.
    let modo_chave = RwSignal::new(false);
    let navegar = use_navigate();
    // Entrada do master pela digital (passkey do aparelho): o botão só aparece se o hub tem digital cadastrada e o navegador sabe usá-la.
    let digital_ok = RwSignal::new(false);
    if webauthn::suportado() {
        spawn_local(async move {
            if let Ok((200, v)) = api::get("/auth/master-passkey/disponivel", None).await {
                digital_ok.set(v.get("disponivel") == Some(&Value::Bool(true)));
            }
        });
    }
    // Biometria (passkey) da conta e entrada do master: o mesmo fluxo, mudam só as rotas.
    let por_passkey = {
        let navegar = navegar.clone();
        move |base: &'static str| {
            let navegar = navegar.clone();
            move |_| {
                ocupado.set(true);
                erro.set(None);
                let navegar = navegar.clone();
                spawn_local(async move {
                    let r: Result<Value, String> = async {
                        let (s, o) = api::post(&format!("{base}/login/opcoes"), &json!({}), None).await.map_err(|x| format!("Sem conexão com o servidor ({x})."))?;
                        if s != 200 { return Err(api::mensagem(&o, "Não foi possível confirmar a biometria. Tente de novo.")) }
                        let resposta = webauthn::assinar(o.get("opcoes").unwrap_or(&Value::Null)).await.map_err(|e| webauthn::mensagem_da_entrada(&e))?;
                        let (s, v) = api::post(&format!("{base}/login/verificar"), &json!({ "challengeToken": o.get("challengeToken"), "resposta": resposta }), None).await.map_err(|x| format!("Sem conexão com o servidor ({x})."))?;
                        if s == 200 { Ok(v) } else { Err(api::mensagem(&v, "Não foi possível confirmar a biometria. Tente de novo.")) }
                    }
                    .await;
                    match r {
                        Ok(v) => match v.get("token").and_then(|t| t.as_str()) {
                            Some(t) => { sessao::gravar(t); navegar(&destino(), Default::default()); }
                            None => erro.set(Some("O servidor não devolveu a sessão.".into())),
                        },
                        Err(m) => erro.set(Some(m)),
                    }
                    ocupado.set(false);
                });
            }
        }
    };
    let entrar_biometria = por_passkey("/auth/passkey");
    let entrar_digital = {
        let navegar = navegar.clone();
        move |_| {
            ocupado.set(true);
            erro.set(None);
            let navegar = navegar.clone();
            spawn_local(async move {
                match crate::digital::entrar_como_master().await {
                    Ok(t) => { sessao::gravar(&t); navegar(&destino(), Default::default()); }
                    Err(m) => erro.set(Some(m)),
                }
                ocupado.set(false);
            });
        }
    };
    let bio_ok = webauthn::suportado();

    let enviar = move |ev: SubmitEvent| {
        ev.prevent_default();
        ocupado.set(true);
        erro.set(None);
        let (e, s, c, d) = (email.get_untracked(), senha.get_untracked(), codigo.get_untracked(), desafio.get_untracked());
        let navegar = navegar.clone();
        spawn_local(async move {
            let r = match d {
                Some(d) => api::post("/auth/2fa/verify", &json!({ "challengeToken": d, "codigo": c.trim() }), None).await,
                None if modo_chave.get_untracked() => api::post("/auth/login", &json!({ "email": "master@infra.local", "password": s }), None).await,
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
                <Show when=move || desafio.get().is_none()>
                    <div class="abas" role="tablist">
                        <button type="button" role="tab" id="aba-org" class="chip ativo" aria-selected="true">{icone("apps")}"Organização"</button>
                        <button type="button" role="tab" id="ir-meu-cofre" class="chip" aria-selected="false" on:click={ let n = use_navigate(); move |_| n("/meu-cofre", NavigateOptions::default()) }>{icone("cofre")}"Cofre"</button>
                    </div>
                </Show>
                <Show
                    when=move || desafio.get().is_none()
                    fallback=move || view! {
                        <label for="codigo">"Código de 6 dígitos"</label>
                        <input id="codigo" inputmode="numeric" autocomplete="one-time-code" prop:value=move || codigo.get() on:input=move |ev| codigo.set(event_target_value(&ev)) />
                        <button type="button" class="sec" on:click=move |_| { desafio.set(None); codigo.set(String::new()); }>"Voltar"</button>
                    }
                >
                    <Show when=move || !modo_chave.get()>
                        <label for="email">"E-mail ou CPF"</label>
                        <input id="email" autocomplete="username" prop:value=move || email.get() on:input=move |ev| email.set(event_target_value(&ev)) />
                    </Show>
                    <label for="senha">{move || if modo_chave.get() { "Master Key" } else { "Senha" }}</label>
                    <input id="senha" type="password" autocomplete="current-password" prop:value=move || senha.get() on:input=move |ev| senha.set(event_target_value(&ev)) />
                </Show>
                <button type="submit" disabled=move || ocupado.get()>{move || if ocupado.get() { "Entrando…" } else { "Entrar" }}</button>
                <Show when=move || desafio.get().is_none()>
                    <div class="ou"><span>"ou"</span></div>
                    <button type="button" class="sec" id="entrar-biometria" disabled=move || ocupado.get() || !bio_ok on:click=entrar_biometria.clone()>{icone("digital")}"Entrar com biometria"</button>
                </Show>
                <Show when=move || digital_ok.get() && desafio.get().is_none()>
                    <button type="button" class="master" id="entrar-digital" disabled=move || ocupado.get() on:click=entrar_digital.clone()>
                        <span class="master-ic">{icone("seguranca")}</span>
                        <span class="master-txt"><b>"Acesso master"</b><small>"Confirme com a digital do aparelho"</small></span>
                        <span class="master-seta">{icone("seta")}</span>
                    </button>
                </Show>
                <Show when=move || desafio.get().is_none()>
                    <button type="button" class="sec" id="entrar-chave-master" disabled=move || ocupado.get()
                        on:click=move |_| { modo_chave.update(|m| *m = !*m); senha.set(String::new()); erro.set(None); }>
                        {icone("seguranca")}{move || if modo_chave.get() { "Voltar para e-mail e senha" } else { "Acesso master com a Master Key" }}
                    </button>
                </Show>
                <Show when=move || desafio.get().is_none()>
                    // Baixar o app (31/12/2026): antes do login, porque é aqui que quem ainda não tem o app chega.
                    <crate::baixar::BotaoBaixar />
                </Show>
                <Show when=move || erro.get().is_some()>
                    <p class="erro">{move || erro.get().unwrap_or_default()}</p>
                </Show>
                <SeloServidor compacto=true />
            </form>
        </div>
    }
}
