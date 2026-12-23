//! `/e/:id#<chave>`: quem recebe o link de uma senha compartilhada. Pública: a credencial é o link inteiro. O id vai ao servidor; a chave
//! (depois do `#`) nunca sai deste navegador — é com ela que o conteúdo é aberto aqui. Abrir é um CLIQUE (POST), não o carregamento da
//! página: a pré-visualização de WhatsApp/Telegram e os antivírus só buscam a página e não gastam um link de visualização única.

use crate::api;
use leptos::{prelude::*, task::spawn_local};
use leptos_router::hooks::use_params_map;
use loginhub_core::{envio, totp};
use serde_json::json;

#[derive(Clone, Copy, PartialEq)]
enum Etapa {
    Pronto,
    Abrindo,
    Aberto,
    Invalido,
    Incompleto,
}

fn agora_ms() -> u64 {
    js_sys::Date::now() as u64
}

fn copiar(texto: String, qual: &'static str, copiado: RwSignal<Option<&'static str>>) {
    if let Some(w) = web_sys::window() {
        let p = w.navigator().clipboard().write_text(&texto);
        spawn_local(async move {
            if wasm_bindgen_futures::JsFuture::from(p).await.is_ok() {
                copiado.set(Some(qual));
                set_timeout(move || { if copiado.get_untracked() == Some(qual) { copiado.set(None) } }, std::time::Duration::from_millis(2500));
            }
        });
    }
}

#[component]
pub fn Envio() -> impl IntoView {
    let id = use_params_map().read_untracked().get("id").unwrap_or_default();
    let fragmento = web_sys::window().and_then(|w| w.location().hash().ok()).unwrap_or_default();
    let chave = envio::chave_do_fragmento(&fragmento);
    let etapa = RwSignal::new(if chave.is_some() { Etapa::Pronto } else { Etapa::Incompleto });
    let conteudo = RwSignal::new(None::<envio::ConteudoEnvio>);
    let uso_unico = RwSignal::new(false);
    let mostrar = RwSignal::new(false);
    let copiado = RwSignal::new(None::<&'static str>);
    let agora = RwSignal::new(agora_ms());
    set_interval(move || agora.set(agora_ms()), std::time::Duration::from_secs(1));
    if let Some(d) = web_sys::window().and_then(|w| w.document()) {
        d.set_title("Senha compartilhada");
        if let (Ok(m), Some(h)) = (d.create_element("meta"), d.head()) {
            let _ = m.set_attribute("name", "robots");
            let _ = m.set_attribute("content", "noindex, nofollow");
            let _ = h.append_child(&m);
        }
    }

    let revelar = move |_| {
        let Some(chave) = chave.clone() else { return };
        if etapa.get_untracked() == Etapa::Abrindo {
            return;
        }
        etapa.set(Etapa::Abrindo);
        let id = id.clone();
        spawn_local(async move {
            // 404 (vencido, revogado, já usado), rede e chave que não abre caem na mesma tela: nada diz qual foi o motivo.
            let aberto = match api::post(&format!("/cofre/envios/{id}/abrir"), &json!({}), None).await {
                Ok((200, d)) => {
                    let cifra = d.get("cifra").and_then(|c| c.as_str()).unwrap_or_default();
                    envio::abrir_envio(&id, &chave, cifra).ok().map(|c| (c, d.get("uso_unico") == Some(&serde_json::Value::Bool(true))))
                }
                _ => None,
            };
            match aberto {
                Some((c, unico)) => {
                    uso_unico.set(unico);
                    conteudo.set(Some(c));
                    etapa.set(Etapa::Aberto);
                }
                None => etapa.set(Etapa::Invalido),
            }
        });
    };

    let codigo2fa = move || {
        let c = conteudo.get()?;
        let t = totp::ler_totp(c.totp.as_deref()?)?;
        let ms = agora.get();
        Some((totp::codigo_totp(&t, ms).ok()?, totp::segundos_restantes(&t, ms)))
    };
    let linha = move |rotulo: &'static str, valor: String, qual: &'static str| view! {
        <div class="linha">
            <div class="meio"><p class="peq">{rotulo}</p><p class="mono">{valor.clone()}</p></div>
            <Show when=move || copiado.get() == Some(qual)><span class="ok peq">"copiado"</span></Show>
            <button type="button" class="mini" aria-label=format!("Copiar {rotulo}") on:click=move |_| copiar(valor.clone(), qual, copiado)>"Copiar"</button>
        </div>
    };

    view! {
        <div class="centro"><div class="cartao">
            {move || match etapa.get() {
                Etapa::Pronto | Etapa::Abrindo => view! {
                    <h1>"Senha compartilhada"</h1>
                    <p class="sub">"Alguém compartilhou um acesso com você por um link seguro."</p>
                    <button type="button" id="revelar" disabled=move || etapa.get() == Etapa::Abrindo on:click=revelar.clone()>"Revelar senha"</button>
                    <p class="peq">"Se o link for de visualização única, ele deixa de funcionar depois de aberto."</p>
                }.into_any(),
                Etapa::Invalido => view! {
                    <h1>"Link indisponível"</h1>
                    <p class="sub">"Este link venceu, já foi usado ou foi revogado. Peça um novo a quem enviou."</p>
                }.into_any(),
                Etapa::Incompleto => view! {
                    <h1>"Link indisponível"</h1>
                    <p class="sub">"O link está incompleto (faltou a parte final, depois do #). Copie o endereço inteiro de novo e abra."</p>
                }.into_any(),
                Etapa::Aberto => {
                    let c = conteudo.get().unwrap_or_else(|| envio::ConteudoEnvio { v: 1, titulo: String::new(), usuario: String::new(), senha: String::new(), url: String::new(), totp: None, icone: None });
                    let site = (c.url.to_ascii_lowercase().starts_with("http://") || c.url.to_ascii_lowercase().starts_with("https://")).then(|| c.url.clone());
                    let senha = c.senha.clone();
                    let senha2 = c.senha.clone();
                    view! {
                        {c.icone.clone().filter(|i| envio::icone_valido(i)).map(|i| view! { <img class="logo" src=i alt="" /> })}
                        <h1>{if c.titulo.is_empty() { "Senha compartilhada".to_string() } else { c.titulo.clone() }}</h1>
                        <Show when=move || uso_unico.get()>
                            <p class="aviso">"Visualização única: este link já foi gasto. Copie os dados agora — se fechar ou recarregar esta página, não dá para abrir de novo."</p>
                        </Show>
                        <div class="lista">
                            {(!c.usuario.is_empty()).then(|| linha("Usuário / e-mail", c.usuario.clone(), "u"))}
                            {(!senha.is_empty()).then(|| view! {
                                <div class="linha">
                                    <div class="meio"><p class="peq">"Senha"</p><p class="mono" id="senha-revelada">{move || if mostrar.get() { senha.clone() } else { "••••••••••••".to_string() }}</p></div>
                                    <button type="button" class="mini" on:click=move |_| mostrar.update(|m| *m = !*m)>{move || if mostrar.get() { "Esconder" } else { "Mostrar" }}</button>
                                    <Show when=move || copiado.get() == Some("s")><span class="ok peq">"copiada"</span></Show>
                                    <button type="button" class="mini" on:click={let s = senha2.clone(); move |_| copiar(s.clone(), "s", copiado)}>"Copiar"</button>
                                </div>
                            })}
                            {move || codigo2fa().map(|(cod, resta)| view! {
                                <div class="linha">
                                    <div class="meio"><p class="peq">"Código 2FA"</p><p class="mono grande" id="codigo-2fa">{cod.clone()}<span class="peq">" "{resta}"s"</span></p></div>
                                    <button type="button" class="mini" on:click=move |_| copiar(cod.clone(), "t", copiado)>"Copiar"</button>
                                </div>
                            })}
                            {site.map(|u| view! { <div class="linha"><div class="meio"><p class="peq">"Site"</p><a href=u.clone() target="_blank" rel="noopener noreferrer nofollow">{u.clone()}</a></div></div> })}
                        </div>
                    }.into_any()
                }
            }}
        </div></div>
    }
}
