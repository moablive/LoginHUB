//! Folha "Editar aplicativo": dados, logo, categoria, links do convite e a liberação do cofre de senhas. Só o master.

use crate::kit::{ler_logo, mascara_cpf_cnpj, mascara_telefone, Campo, Folha};
use crate::api;
use leptos::{ev::SubmitEvent, prelude::*, task::spawn_local};
use serde_json::{json, Value};
use wasm_bindgen::JsCast;

#[component]
pub fn EditarApp(token: String, app: Value, categorias: Vec<(i64, String)>, ao_fechar: Callback<()>, ao_salvar: Callback<()>) -> impl IntoView {
    let t = |k: &str| app.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let id = app.get("id").and_then(|i| i.as_i64()).unwrap_or_default();
    let nome = RwSignal::new(t("nome"));
    let email = RwSignal::new(t("email"));
    let documento = RwSignal::new(mascara_cpf_cnpj(&t("documento")));
    let telefone = RwSignal::new(mascara_telefone(&t("telefone")));
    let url_plat = RwSignal::new(t("platform_url"));
    let url_bot = RwSignal::new(t("bot_url"));
    let categoria = RwSignal::new(app.get("categoria_id").and_then(|i| i.as_i64()).map(|i| i.to_string()).unwrap_or_default());
    let cofre = RwSignal::new(app.get("cofreLiberado") == Some(&Value::Bool(true)));
    let logo = RwSignal::new(app.get("logo").and_then(|l| l.as_str()).map(str::to_string));
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let titulo_nome = nome.get_untracked();

    let salvar = Callback::new(move |ev: SubmitEvent| {
        ev.prevent_default();
        ocupado.set(true);
        erro.set(None);
        let digitos = |s: String| s.chars().filter(char::is_ascii_digit).collect::<String>();
        let nulo_se_vazio = |s: String| { let s = s.trim().to_string(); if s.is_empty() { Value::Null } else { json!(s) } };
        let tel = digitos(telefone.get_untracked());
        let corpo = json!({ "nome": nome.get_untracked(), "email": email.get_untracked(), "documento": digitos(documento.get_untracked()),
            "telefone": if tel.is_empty() { Value::Null } else { json!(tel) }, "logo": logo.get_untracked(),
            "platform_url": nulo_se_vazio(url_plat.get_untracked()), "bot_url": nulo_se_vazio(url_bot.get_untracked()),
            "categoria_id": categoria.get_untracked().parse::<i64>().ok(), "cofre_liberado": cofre.get_untracked() });
        let token = token.clone();
        spawn_local(async move {
            match api::enviar("PUT", &format!("/admin/apps/{id}"), &corpo, Some(&token)).await {
                Ok((200..=299, _)) => ao_salvar.run(()),
                Ok(_) => erro.set(Some("Não foi possível atualizar o aplicativo. Verifique se o CNPJ ou e-mail já estão em uso.".into())),
                Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
            }
            ocupado.set(false);
        });
    });
    let escolher_logo = move |ev: leptos::ev::Event| {
        let Some(input) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
        ler_logo(input, 256, move |r| match r { Ok(u) => logo.set(Some(u)), Err(m) => erro.set(Some(m)) });
    };
    let cats = categorias.clone();

    view! {
        <Folha titulo="Editar aplicativo".to_string() subtitulo=titulo_nome ao_fechar=ao_fechar>
            <form id="form-editar-app" on:submit=move |ev| salvar.run(ev)>
                <Show when=move || erro.get().is_some()><p class="erro">{move || erro.get().unwrap_or_default()}</p></Show>
                <Campo rotulo="Nome do aplicativo" id="ed-nome" valor=nome />
                <label for="ed-logo">"Logo do aplicativo"</label>
                <input id="ed-logo" type="file" accept="image/png,image/jpeg,image/webp,image/svg+xml" on:change=escolher_logo />
                {move || logo.get().map(|l| view! { <img class="previa" src=l alt="Logo" /> })}
                {(!cats.is_empty()).then(|| view! {
                    <label for="ed-categoria">"Categoria"</label>
                    <select id="ed-categoria" on:change=move |ev| categoria.set(event_target_value(&ev))>
                        <option value="">"Sem categoria"</option>
                        {categorias.iter().map(|(i, n)| { let v = i.to_string(); let v2 = v.clone(); view! { <option value=v selected=move || categoria.get() == v2>{n.clone()}</option> } }).collect_view()}
                    </select>
                    <p class="peq">"Ao trocar, o aplicativo entra no fim do novo grupo."</p>
                })}
                <Campo rotulo="Documento (CNPJ)" id="ed-documento" valor=documento mascara=mascara_cpf_cnpj />
                <Campo rotulo="E-mail corporativo" id="ed-email" tipo="email" valor=email />
                <Campo rotulo="Telefone" id="ed-telefone" tipo="tel" valor=telefone mascara=mascara_telefone />
                <Campo rotulo="URL da plataforma (opcional)" id="ed-url-plat" tipo="url" valor=url_plat dica="Link “Acessar sistema” do e-mail de convite." />
                <Campo rotulo="URL do bot (opcional)" id="ed-url-bot" tipo="url" valor=url_bot dica="Enviada no e-mail de convite para o usuário acessar o bot." />
                <label class="marca"><input id="ed-cofre" type="checkbox" prop:checked=move || cofre.get() on:change=move |ev| cofre.set(event_target_checked(&ev)) />
                    <span><b>"Cofre de senhas"</b><br /><span class="peq">"Cada usuário deste app pode criar o próprio cofre (senhas e 2FA) em /meu-cofre e usar o CLI hub-pass. Só ele lê o dele."</span></span></label>
                <button type="submit" id="salvar-app" disabled=move || ocupado.get()>{move || if ocupado.get() { "Salvando…" } else { "Salvar alterações" }}</button>
                <button type="button" class="sec" on:click=move |_| ao_fechar.run(())>"Cancelar"</button>
            </form>
        </Folha>
    }
}
