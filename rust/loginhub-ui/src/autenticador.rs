//! Ativação do app autenticador (2FA): QR, chave para digitar, confirmação com o código e os códigos de recuperação.
//! Usada por `/enrolar-2fa` (passe de 10 minutos vindo de um app), pelo fim do convite (`/setup-password`) e por `/seguranca`.

use crate::api;
use leptos::{prelude::*, task::spawn_local};
use serde_json::{json, Value};

/// O QR é desenhado aqui, no navegador, em SVG: a chave nunca viaja por e-mail nem por imagem de terceiros.
pub fn qr_svg(uri: &str) -> String {
    qrcode::QrCode::new(uri.as_bytes())
        .map(|c| c.render::<qrcode::render::svg::Color>().min_dimensions(220, 220).quiet_zone(true).build())
        .unwrap_or_default()
}

#[derive(Clone)]
struct Preparo {
    uri: String,
    segredo: String,
    emissor: String,
    /// Logo do aplicativo da conta (data URL), se ele tiver.
    logo: String,
    conta: String,
}

#[component]
pub fn Autenticador(
    /// Passe de sessão (ou de enrolamento) usado nas chamadas.
    token: String,
    /// Texto do botão final; sem ele a tela para nos códigos de recuperação.
    #[prop(optional)]
    continuar: Option<(&'static str, Callback<()>)>,
) -> impl IntoView {
    let preparo = RwSignal::new(None::<Preparo>);
    let codigos = RwSignal::new(None::<Vec<String>>);
    let ja_ativo = RwSignal::new(false);
    let codigo = RwSignal::new(String::new());
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let copiado = RwSignal::new(false);

    // Uma vez só ao montar: o `/2fa/setup` descarta o segredo anterior a cada chamada.
    let t0 = token.clone();
    spawn_local(async move {
        match api::get("/auth/2fa/status", Some(&t0)).await {
            Ok((200, s)) if s.get("ativo") == Some(&Value::Bool(true)) => {
                ja_ativo.set(true);
                return;
            }
            Err(x) => {
                erro.set(Some(format!("Sem conexão com o servidor ({x}).")));
                return;
            }
            _ => {}
        }
        match api::post("/auth/2fa/setup", &json!({}), Some(&t0)).await {
            Ok((200, d)) => {
                let t = |k: &str| d.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
                preparo.set(Some(Preparo { uri: t("otpauthUri"), segredo: t("secret"), emissor: t("issuer"), logo: t("appLogo"), conta: t("label") }));
            }
            Ok((_, d)) => erro.set(Some(api::mensagem(&d, "Não foi possível gerar o código."))),
            Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
        }
    });

    let confirmar = {
        let token = token.clone();
        Callback::new(move |_: ()| {
            ocupado.set(true);
            erro.set(None);
            let (token, c) = (token.clone(), codigo.get_untracked());
            spawn_local(async move {
                match api::post("/auth/2fa/verify-setup", &json!({ "codigo": c }), Some(&token)).await {
                    Ok((200, d)) => {
                        let lista = d.get("backupCodes").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
                        codigos.set(lista);
                    }
                    Ok((_, d)) => {
                        let msg = match d.get("error").and_then(|e| e.as_str()) {
                            Some("CODIGO_INVALIDO") => "Código inválido. Confira o relógio do celular e tente o próximo.".to_string(),
                            Some("JA_ATIVO") => "O 2FA já está ativo nesta conta.".to_string(),
                            _ => api::mensagem(&d, "Não foi possível concluir a operação."),
                        };
                        erro.set(Some(msg));
                    }
                    Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
                }
                ocupado.set(false);
            });
        })
    };

    let copiar = move |_| {
        let Some(lista) = codigos.get_untracked() else { return };
        if let Some(w) = web_sys::window() {
            let p = w.navigator().clipboard().write_text(&lista.join("\n"));
            spawn_local(async move {
                if wasm_bindgen_futures::JsFuture::from(p).await.is_ok() {
                    copiado.set(true);
                }
            });
        }
    };

    view! {
        <Show when=move || ja_ativo.get()>
            <div class="bloco"><h2>"2FA está ativo"</h2><p class="sub">"Esta conta já usa o aplicativo autenticador."</p></div>
        </Show>
        <Show when=move || codigos.get().is_some()>
            <div class="bloco">
                <h2>"2FA ativado"</h2>
                <p class="aviso"><strong>"Guarde estes códigos agora."</strong>" Eles não voltam a aparecer e são a sua única entrada se você perder o celular. Cada um serve uma vez só."</p>
                <ul class="codigos">
                    {move || codigos.get().unwrap_or_default().into_iter().map(|c| view! { <li>{c}</li> }).collect_view()}
                </ul>
                <button type="button" class="sec" on:click=copiar>{move || if copiado.get() { "Copiado" } else { "Copiar todos" }}</button>
                <p class="sub">"Suas outras sessões foram encerradas. Você precisará entrar de novo nos outros dispositivos."</p>
                {continuar.map(|(rotulo, ao_clicar)| view! { <button type="button" on:click=move |_| ao_clicar.run(())>{rotulo}</button> })}
            </div>
        </Show>
        <Show when=move || preparo.get().is_some() && codigos.get().is_none()>
            {move || preparo.get().map(|p| view! {
                <div class="bloco">
                    {(!p.logo.is_empty()).then(|| view! { <div class="app-2fa"><img class="logo-app" src=p.logo.clone() alt="" /><span>{p.emissor.clone()}</span></div> })}
                    <p class="sub">"Abra o Google Authenticator (ou outro app) e escaneie o QR."</p>
                    <div class="qr" inner_html=qr_svg(&p.uri)></div>
                    <p class="peq">"Conta: "<strong>{p.emissor.clone()}</strong>" · "{p.conta.clone()}</p>
                    <p class="peq">"Chave para digitar à mão"</p>
                    <code class="chave">{p.segredo.clone()}</code>
                    <label for="codigo2fa">"Código de 6 dígitos do autenticador"</label>
                    <input id="codigo2fa" class="codigo" inputmode="numeric" maxlength="6" autocomplete="one-time-code" placeholder="000000"
                        prop:value=move || codigo.get()
                        on:input=move |ev| codigo.set(event_target_value(&ev).chars().filter(char::is_ascii_digit).take(6).collect()) />
                    <button type="button" on:click=move |_| confirmar.run(()) disabled=move || ocupado.get() || codigo.get().len() != 6>
                        {move || if ocupado.get() { "Confirmando…" } else { "Ativar 2FA" }}
                    </button>
                </div>
            })}
        </Show>
        <Show when=move || preparo.get().is_none() && codigos.get().is_none() && !ja_ativo.get() && erro.get().is_none()>
            <p class="sub">"Gerando o seu código…"</p>
        </Show>
        <Show when=move || erro.get().is_some()>
            <p class="erro">{move || erro.get().unwrap_or_default()}</p>
        </Show>
    }
}
