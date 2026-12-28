//! Folha "Admins da organização" (botão Admins de cada grupo/app do painel): quem cuida de cada organização. O convidado recebe o e-mail do hub,
//! cria a senha, ativa o autenticador e entra pela aba Administrador vendo só os apps da organização dele.

use crate::{
    api,
    kit::{Confirmar, Folha},
    uteis::*,
};
use leptos::{ev::SubmitEvent, prelude::*};
use serde_json::{json, Value};

fn desde(iso: &str) -> String {
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_str(iso));
    if d.get_time().is_nan() { return "—".into() }
    format!("{:02}/{:02}/{}", d.get_date(), d.get_month() + 1, d.get_full_year())
}

fn link_de(token: &str) -> String {
    let origem = web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default();
    format!("{origem}/setup-password?token={token}")
}

#[component]
pub fn AdminsOrganizacao(token: String, organizacoes: Vec<(i64, String)>, inicial: Option<i64>, meu_email: String, ao_fechar: Callback<()>) -> impl IntoView {
    let token = StoredValue::new(token);
    let orgs = StoredValue::new(organizacoes);
    let fixa = inicial.is_some();
    let org = RwSignal::new(inicial.or_else(|| orgs.get_value().first().map(|o| o.0)));
    let admins = RwSignal::new(Vec::<Value>::new());
    let carregando = RwSignal::new(false);
    let nome = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let ocupado = RwSignal::new(false);
    let erro = RwSignal::new(None::<String>);
    let aviso = RwSignal::new(None::<String>);
    let link = RwSignal::new(None::<String>);
    let copiado = RwSignal::new(false);
    let a_remover = RwSignal::new(None::<Value>);
    let a_resetar = RwSignal::new(None::<Value>);

    let nome_da_org = move || org.get().and_then(|id| orgs.get_value().into_iter().find(|o| o.0 == id)).map(|o| o.1);

    let carregar = Callback::new(move |_: ()| {
        let Some(id) = org.get_untracked() else { return admins.set(vec![]) };
        carregando.set(true);
        chamar(token, "GET", format!("/admin/organizacoes/{id}/admins"), json!({}), move |s, v| {
            match v {
                Value::Array(l) if s == 200 => admins.set(l),
                v => erro.set(Some(api::mensagem(&v, "Não foi possível carregar os admins."))),
            }
            carregando.set(false);
        });
    });
    carregar.run(());

    let trocar_org = move |ev: leptos::ev::Event| {
        org.set(event_target_value(&ev).parse().ok());
        aviso.set(None);
        link.set(None);
        carregar.run(());
    };

    let convidar = move |ev: SubmitEvent| {
        ev.prevent_default();
        let Some(id) = org.get_untracked() else { return };
        ocupado.set(true);
        erro.set(None);
        aviso.set(None);
        link.set(None);
        let org_nome = nome_da_org().unwrap_or_default();
        chamar(token, "POST", format!("/admin/organizacoes/{id}/admins"), json!({ "nome": nome.get_untracked().trim(), "email": email.get_untracked().trim() }), move |s, v| {
            if ok(s) {
                let a = v.get("admin").cloned().unwrap_or(Value::Null);
                if !flag(&v, "contaNova") {
                    aviso.set(Some(format!("{} já tinha conta no painel e agora também cuida de {org_nome}.", txt(&a, "nome"))));
                } else if flag(&v, "emailSent") {
                    aviso.set(Some(format!("Convite enviado para {}. Se preferir, copie o link:", txt(&a, "email"))));
                    if let Some(t) = opt(&v, "magicLinkToken") { link.set(Some(link_de(&t))) }
                } else {
                    aviso.set(Some("A conta foi criada, mas o e-mail não saiu. Entregue este link à pessoa:".into()));
                    if let Some(t) = opt(&v, "magicLinkToken") { link.set(Some(link_de(&t))) }
                }
                nome.set(String::new());
                email.set(String::new());
                carregar.run(());
            } else {
                erro.set(Some(api::mensagem(&v, "Não foi possível convidar.")));
            }
            ocupado.set(false);
        });
    };

    let remover = Callback::new(move |_: ()| {
        let (Some(a), Some(id)) = (a_remover.get_untracked(), org.get_untracked()) else { return };
        ocupado.set(true);
        chamar(token, "DELETE", format!("/admin/organizacoes/{id}/admins/{}", num(&a, "usuario_id")), json!({}), move |s, v| {
            if ok(s) { carregar.run(()) } else { erro.set(Some(api::mensagem(&v, "Não foi possível remover."))) }
            ocupado.set(false);
            a_remover.set(None);
        });
    });

    let resetar = Callback::new(move |_: ()| {
        let (Some(a), Some(id)) = (a_resetar.get_untracked(), org.get_untracked()) else { return };
        ocupado.set(true);
        erro.set(None);
        aviso.set(None);
        link.set(None);
        chamar(token, "POST", format!("/admin/organizacoes/{id}/admins/{}/reset-senha", num(&a, "usuario_id")), json!({}), move |s, v| {
            if ok(s) {
                if flag(&v, "emailSent") {
                    aviso.set(Some(format!("Link para a senha nova enviado para {}. Se preferir, copie o link:", txt(&a, "email"))));
                    if let Some(t) = opt(&v, "magicLinkToken") { link.set(Some(link_de(&t))) }
                } else {
                    aviso.set(Some("A senha foi zerada, mas o e-mail não saiu. Entregue este link à pessoa:".into()));
                    if let Some(t) = opt(&v, "magicLinkToken") { link.set(Some(link_de(&t))) }
                }
            } else {
                erro.set(Some(api::mensagem(&v, "Não foi possível resetar a senha.")));
            }
            ocupado.set(false);
            a_resetar.set(None);
        });
    });

    let titulo = Signal::derive(move || match (fixa, nome_da_org()) {
        (true, Some(n)) => format!("Admins de {n}"),
        _ => "Admins da organização".to_string(),
    });
    let org_inicial = org.get_untracked().and_then(|id| orgs.get_value().into_iter().find(|o| o.0 == id));
    let subtitulo = match (fixa, org_inicial) {
        (true, Some(o)) => format!("Quem cuida dos apps, dos usuários e dos convites de {}.", o.1),
        _ => "Escolha a organização: cada admin cuida só da organização em que foi convidado.".to_string(),
    };
    let opcoes = orgs.get_value();
    let seletor = (!fixa && opcoes.len() > 1).then(|| view! {
        <label for="admins-org">"Organização"</label>
        <select id="admins-org" on:change=trocar_org>
            {opcoes.into_iter().map(|(id, n)| view! { <option value=id.to_string() selected=move || org.get() == Some(id)>{n}</option> }).collect_view()}
        </select>
    });

    view! {
        <Folha titulo=titulo subtitulo=subtitulo ao_fechar=ao_fechar>
            {seletor}
            {move || match nome_da_org() {
                None => view! { <p class="sub esq">"Nenhuma organização cadastrada. Crie uma categoria primeiro."</p> }.into_any(),
                Some(n) => view! {
                    <p class="peq">"Organização: "<b>{n.clone()}</b></p>
                    <form class="cartao-lista" id="form-convidar-admin" on:submit=convidar>
                        <b>"Convidar admin"</b>
                        <label for="admin-nome">"Nome"</label>
                        <input id="admin-nome" placeholder="Nome da pessoa" autocomplete="off" required prop:value=move || nome.get() on:input=move |ev| nome.set(event_target_value(&ev)) />
                        <label for="admin-email">"E-mail"</label>
                        <input id="admin-email" type="email" inputmode="email" placeholder="pessoa@empresa.com" autocomplete="off" required prop:value=move || email.get() on:input=move |ev| email.set(event_target_value(&ev)) />
                        <p class="peq">{format!("A pessoa recebe o convite por e-mail, cria a senha e ativa o autenticador. Depois entra aqui pela aba Administrador e vê só os apps de {n} — nenhuma outra organização.")}</p>
                        <button type="submit" id="enviar-convite-admin" disabled=move || ocupado.get() || nome.get().trim().is_empty() || email.get().trim().is_empty()>{move || if ocupado.get() { "Enviando…" } else { "Enviar convite" }}</button>
                    </form>
                }.into_any(),
            }}
            <Show when=move || erro.get().is_some()><p class="erro esq" id="admins-erro">{move || erro.get().unwrap_or_default()}</p></Show>
            <Show when=move || aviso.get().is_some()>
                <div class="aviso" id="admins-aviso">{move || aviso.get().unwrap_or_default()}
                    {move || link.get().map(|l| { let c = l.clone(); view! { <p class="mono peq" id="admins-link">{l}</p>
                        <button type="button" class="mini" id="admins-copiar" on:click=move |_| copiar(c.clone(), move || { copiado.set(true); set_timeout(move || copiado.set(false), std::time::Duration::from_millis(2500)) })>{move || if copiado.get() { "Link copiado" } else { "Copiar link" }}</button> } })}
                </div>
            </Show>
            {move || nome_da_org().map(|n| view! {
                <p class="faixa">{format!("Admins de {n}")}</p>
                <Show when=move || carregando.get()><p class="sub esq">"Carregando…"</p></Show>
                <Show when=move || !carregando.get() && admins.get().is_empty()><p class="sub esq" id="admins-vazio">"Ninguém ainda. Só o master cuida desta organização."</p></Show>
                <div class="lista">
                    {let meu = meu_email.clone(); move || admins.get().into_iter().map(|a| {
                        let (a1, a2) = (a.clone(), a.clone());
                        let uid = num(&a, "usuario_id");
                        let proprio = txt(&a, "email") == meu;
                        let ativo = flag(&a, "dois_fatores_ativo");
                        let status = txt(&a, "status");
                        view! {
                            <div class="linha" data-admin=uid.to_string()>
                                <div class="meio">
                                    <p><b>{txt(&a, "nome")}</b>" "
                                        {if ativo { view! { <span class="selo ok" title="Senha e autenticador configurados">"ativo"</span> } } else { view! { <span class="selo alerta" title="Ainda não abriu o convite (senha + autenticador)">"convite pendente"</span> } }}
                                        {(!status.is_empty() && status != "ativo").then(|| view! { " " <span class="selo erro">{status.clone()}</span> })}
                                    </p>
                                    <p class="peq">{txt(&a, "email")}</p>
                                    <p class="peq">{format!("desde {} · convidado por {}", desde(&txt(&a, "criado_em")), txt(&a, "convidado_por"))}</p>
                                </div>
                                <button type="button" class="mini sec resetar-admin" title="Resetar senha: manda por e-mail o link para criar uma senha nova" on:click=move |_| a_resetar.set(Some(a1.clone()))>"Resetar senha"</button>
                                {(!proprio).then(|| view! { <button type="button" class="mini perigo remover-admin" title="Tirar da organização" on:click=move |_| a_remover.set(Some(a2.clone()))>"Tirar"</button> })}
                            </div>
                        }
                    }).collect_view()}
                </div>
            })}
            {move || a_resetar.get().map(|a| view! { <Confirmar titulo="Resetar a senha?".to_string()
                mensagem=format!("A senha atual deixa de valer na hora. A pessoa recebe em {} um link para criar uma senha nova; o autenticador continua o mesmo.", txt(&a, "email"))
                destaque=txt(&a, "nome") confirmar="Resetar e enviar" perigo=false ocupado=ocupado ao_confirmar=resetar ao_fechar=Callback::new(move |_| a_resetar.set(None)) /> })}
            {move || a_remover.get().map(|a| view! { <Confirmar titulo="Tirar da organização?".to_string()
                mensagem=format!("A pessoa perde na hora o acesso aos apps de {} no painel. A conta dela continua existindo e pode ser convidada de novo.", nome_da_org().unwrap_or_default())
                destaque=txt(&a, "nome") confirmar="Tirar" ocupado=ocupado ao_confirmar=remover ao_fechar=Callback::new(move |_| a_remover.set(None)) /> })}
        </Folha>
    }
}
