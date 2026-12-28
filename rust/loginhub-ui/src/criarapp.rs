//! `/apps/new`: provisionar um novo aplicativo (tenant). Só o master.

use crate::kit::{ler_logo, mascara_cpf_cnpj, mascara_telefone, Cabecalho, Campo};
use crate::{api, sessao};
use crate::casca::Casca;
use leptos::{ev::SubmitEvent, prelude::*, task::spawn_local};
use leptos_router::{hooks::use_navigate, NavigateOptions};
use serde_json::{json, Value};
use wasm_bindgen::JsCast;

fn url_ok(u: &str) -> bool {
    let m = u.to_ascii_lowercase();
    (m.starts_with("http://") && m.len() > 7) || (m.starts_with("https://") && m.len() > 8)
}

#[component]
pub fn CriarApp() -> impl IntoView {
    let navegar = use_navigate();
    let Some(token) = sessao::ler() else {
        navegar("/login", NavigateOptions { replace: true, ..Default::default() });
        return ().into_any();
    };
    let nome = RwSignal::new(String::new());
    let documento = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let telefone = RwSignal::new(String::new());
    let url_plataforma = RwSignal::new(String::new());
    let url_bot = RwSignal::new(String::new());
    let categoria = RwSignal::new(String::new());
    let logo = RwSignal::new(None::<String>);
    let categorias = RwSignal::new(Vec::<(i64, String)>::new());
    let e_nome = RwSignal::new(None::<String>);
    let e_doc = RwSignal::new(None::<String>);
    let e_plat = RwSignal::new(None::<String>);
    let e_bot = RwSignal::new(None::<String>);
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let sucesso = RwSignal::new(false);
    let app_criado = RwSignal::new(None::<i64>);
    let copiado = RwSignal::new(false);

    {
        let token = token.clone();
        spawn_local(async move {
            if let Ok((200, Value::Array(l))) = api::get("/admin/categorias", Some(&token)).await {
                categorias.set(l.iter().filter_map(|c| Some((c.get("id")?.as_i64()?, c.get("nome")?.as_str()?.to_string()))).collect());
            }
        });
    }

    let enviar = Callback::new(move |ev: SubmitEvent| {
        ev.prevent_default();
        e_nome.set(nome.get_untracked().trim().is_empty().then(|| "Nome é obrigatório".to_string()));
        e_doc.set(documento.get_untracked().trim().is_empty().then(|| "Documento é obrigatório".to_string()));
        let msg = "URL deve começar com http:// ou https://".to_string();
        e_plat.set((!url_plataforma.get_untracked().is_empty() && !url_ok(&url_plataforma.get_untracked())).then(|| msg.clone()));
        e_bot.set((!url_bot.get_untracked().is_empty() && !url_ok(&url_bot.get_untracked())).then_some(msg));
        if [e_nome, e_doc, e_plat, e_bot].iter().any(|e| e.get_untracked().is_some()) {
            return;
        }
        ocupado.set(true);
        erro.set(None);
        let mut corpo = json!({ "nome": nome.get_untracked(), "documento": documento.get_untracked(), "email": email.get_untracked(), "telefone": telefone.get_untracked(),
            "categoria_id": categoria.get_untracked().parse::<i64>().ok() });
        let extras = [("platform_url", url_plataforma.get_untracked()), ("bot_url", url_bot.get_untracked())];
        for (k, v) in extras {
            if !v.is_empty() {
                corpo[k] = json!(v);
            }
        }
        if let Some(l) = logo.get_untracked() {
            corpo["logo"] = json!(l);
        }
        let token = token.clone();
        spawn_local(async move {
            match api::post("/admin/apps", &corpo, Some(&token)).await {
                Ok((200 | 201, v)) => { app_criado.set(v.get("appId").and_then(|i| i.as_i64())); sucesso.set(true) }
                Ok((_, d)) => erro.set(Some(api::mensagem(&d, "Falha ao criar aplicativo"))),
                Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
            }
            ocupado.set(false);
        });
    });

    let escolher_logo = move |ev: leptos::ev::Event| {
        let Some(input) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
        erro.set(None);
        ler_logo(input, 256, move |r| match r {
            Ok(u) => logo.set(Some(u)),
            Err(m) => erro.set(Some(m)),
        });
    };
    let nav2 = use_navigate();
    view! {
        <Casca ativo="apps">
        <div class="painel estreito">
            <Cabecalho titulo="Novo aplicativo" subtitulo="Provisionamento de novo tenant" voltar="/dashboard" voltar_texto="Aplicativos" />
            <Show when=move || !sucesso.get() fallback={
                let nav2 = nav2.clone();
                move || view! {
                    <div class="cartao-lista"><h2>"Aplicativo criado!"</h2><p class="sub">"Convide o primeiro usuário para ele receber o link de acesso por e-mail. Você também pode copiar o link na hora, na tela de convite."</p>
                    {move || { let u = url_plataforma.get_untracked(); (!u.is_empty()).then(|| { let c = u.clone(); view! {
                        <label for="link-app">"Link do aplicativo"</label>
                        <input id="link-app" readonly prop:value=u on:focus=move |ev| { let i: web_sys::HtmlInputElement = event_target(&ev); i.select(); } />
                        <button type="button" class="sec" id="copiar-link-app" on:click=move |_| crate::uteis::copiar(c.clone(), move || { copiado.set(true); set_timeout(move || copiado.set(false), std::time::Duration::from_millis(2500)) })>{move || if copiado.get() { "Link copiado" } else { "Copiar link do aplicativo" }}</button> } }) }}
                    {let nav3 = nav2.clone(); move || { let nav3 = nav3.clone(); app_criado.get().map(move |id| { let n = nav3.clone(); view! { <button type="button" id="convidar-primeiro" on:click=move |_| n(&format!("/apps/{id}/users"), NavigateOptions::default())>"Convidar o primeiro usuário"</button> } }) }}
                    <button type="button" class="sec" id="voltar-lista" on:click={let nav2 = nav2.clone(); move |_| nav2("/dashboard", NavigateOptions::default())}>"Voltar para a lista"</button></div>
                }
            }>
                <form on:submit=move |ev| enviar.run(ev)>
                    <h2>"Identidade"</h2>
                    <Campo rotulo="Nome do aplicativo" id="nome" valor=nome placeholder="Ex.: Tech Solutions Ltda" erro=e_nome />
                    <label for="logo">"Logo do aplicativo"</label>
                    <input id="logo" type="file" accept="image/png,image/jpeg,image/webp,image/svg+xml" on:change=escolher_logo />
                    <p class="peq">"PNG, JPG, WEBP ou SVG. Será redimensionado para 256px no maior lado."</p>
                    {move || logo.get().map(|l| view! { <img class="previa" src=l alt="Prévia do logo" /> })}
                    <Show when=move || !categorias.get().is_empty()>
                        <label for="categoria">"Categoria (opcional)"</label>
                        <select id="categoria" on:change=move |ev| categoria.set(event_target_value(&ev))>
                            <option value="">"Sem categoria"</option>
                            {move || categorias.get().into_iter().map(|(i, n)| view! { <option value=i.to_string()>{n}</option> }).collect_view()}
                        </select>
                    </Show>
                    <h2>"Dados corporativos"</h2>
                    <Campo rotulo="Documento (CPF/CNPJ)" id="documento" valor=documento placeholder="000.000.000-00 ou 00.000.000/0001-00" mascara=mascara_cpf_cnpj erro=e_doc />
                    <Campo rotulo="E-mail corporativo" id="email-app" tipo="email" valor=email placeholder="contato@aplicativo.com" />
                    <Campo rotulo="Telefone" id="telefone" tipo="tel" valor=telefone placeholder="(00) 0000-0000" mascara=mascara_telefone />
                    <h2>"Links do convite"</h2>
                    <p class="peq">"Os dois são opcionais e aparecem no e-mail de convite."</p>
                    <Campo rotulo="URL da plataforma" id="url-plataforma" tipo="url" valor=url_plataforma dica="É o link “Acessar sistema” do e-mail de convite." erro=e_plat />
                    <Campo rotulo="URL do bot" id="url-bot" tipo="url" valor=url_bot dica="Link do bot (Telegram, WhatsApp etc.) enviado no convite." erro=e_bot />
                    <button type="submit" disabled=move || ocupado.get()>{move || if ocupado.get() { "Provisionando…" } else { "Provisionar tenant" }}</button>
                    <Show when=move || erro.get().is_some()><p class="erro">{move || erro.get().unwrap_or_default()}</p></Show>
                </form>
            </Show>
        </div>
        </Casca>
    }
    .into_any()
}
