//! Folha das categorias (organizações) do painel: criar, renomear, apagar e ordenar. Só o master.

use crate::{api, kit::Folha};
use leptos::{prelude::*, task::spawn_local};
use serde_json::{json, Value};

#[derive(Clone, PartialEq)]
struct Cat {
    id: i64,
    nome: String,
    apps: i64,
}

#[component]
pub fn Categorias(token: String, ao_fechar: Callback<()>) -> impl IntoView {
    let lista = RwSignal::new(Vec::<Cat>::new());
    let novo = RwSignal::new(String::new());
    let editando = RwSignal::new(None::<(i64, String)>);
    let apagando = RwSignal::new(None::<Cat>);
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);

    let carregar = {
        let token = token.clone();
        Callback::new(move |_: ()| {
            let token = token.clone();
            spawn_local(async move {
                if let Ok((200, Value::Array(l))) = api::get("/admin/categorias", Some(&token)).await {
                    lista.set(l.iter().map(|c| Cat { id: c.get("id").and_then(|i| i.as_i64()).unwrap_or_default(), nome: c.get("nome").and_then(|n| n.as_str()).unwrap_or_default().to_string(), apps: c.get("total_apps").and_then(|i| i.as_i64()).unwrap_or(0) }).collect());
                }
            });
        })
    };
    carregar.run(());

    let chamar = {
        let token = token.clone();
        move |metodo: &'static str, caminho: String, corpo: Value, depois: Callback<()>| {
            if ocupado.get_untracked() { return }
            ocupado.set(true);
            erro.set(None);
            let token = token.clone();
            spawn_local(async move {
                match api::enviar(metodo, &caminho, &corpo, Some(&token)).await {
                    Ok((200..=299, _)) => depois.run(()),
                    Ok((_, d)) => erro.set(Some(api::mensagem(&d, "Não foi possível concluir."))),
                    Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
                }
                ocupado.set(false);
            });
        }
    };
    let criar = {
        let chamar = chamar.clone();
        Callback::new(move |ev: leptos::ev::SubmitEvent| {
            ev.prevent_default();
            let n = novo.get_untracked().trim().to_string();
            if n.is_empty() { return }
            chamar("POST", "/admin/categorias".into(), json!({ "nome": n }), Callback::new(move |_| { novo.set(String::new()); carregar.run(()); }));
        })
    };
    let renomear = {
        let chamar = chamar.clone();
        Callback::new(move |_: ()| {
            let Some((id, n)) = editando.get_untracked() else { return };
            if n.trim().is_empty() { return }
            chamar("PUT", format!("/admin/categorias/{id}"), json!({ "nome": n.trim() }), Callback::new(move |_| { editando.set(None); carregar.run(()); }));
        })
    };
    let mover = {
        let chamar = chamar.clone();
        Callback::new(move |(id, d): (i64, &'static str)| chamar("PATCH", format!("/admin/categorias/{id}/mover"), json!({ "direcao": d }), carregar))
    };
    let apagar = {
        let chamar = chamar.clone();
        Callback::new(move |_: ()| {
            let Some(c) = apagando.get_untracked() else { return };
            chamar("DELETE", format!("/admin/categorias/{}", c.id), json!({}), Callback::new(move |_| { apagando.set(None); carregar.run(()); }));
        })
    };

    view! {
        <Folha titulo="Categorias".to_string() subtitulo="Os grupos em que os aplicativos aparecem no painel.".to_string() ao_fechar=ao_fechar>
            <form class="linha-form" on:submit=move |ev| criar.run(ev)>
                <input id="nova-categoria" placeholder="Nome da nova categoria" prop:value=move || novo.get() on:input=move |ev| novo.set(event_target_value(&ev)) />
                <button type="submit" class="mini" disabled=move || ocupado.get() || novo.get().trim().is_empty()>"Criar"</button>
            </form>
            <Show when=move || erro.get().is_some()><p class="erro">{move || erro.get().unwrap_or_default()}</p></Show>
            <Show when=move || lista.get().is_empty()><p class="sub">"Nenhuma categoria ainda. Sem categorias, os aplicativos aparecem numa lista só."</p></Show>
            <ul class="cats">
                {move || { let total = lista.get().len(); lista.get().into_iter().enumerate().map(|(i, c)| {
                    let (c1, c2) = (c.clone(), c.clone());
                    let id = c.id;
                    view! {
                        <li class="cat" data-cat=id.to_string()>
                            {move || match editando.get() {
                                Some((eid, t)) if eid == id => view! {
                                    <input class="edita-nome" prop:value=t on:input=move |ev| editando.set(Some((id, event_target_value(&ev)))) />
                                    <button type="button" class="mini" on:click=move |_| renomear.run(())>"Salvar"</button>
                                    <button type="button" class="mini sec" on:click=move |_| editando.set(None)>"Cancelar"</button>
                                }.into_any(),
                                _ => { let (c1, c2) = (c1.clone(), c2.clone()); view! {
                                    <span class="meio"><b>{c1.nome.clone()}</b><span class="selo">{format!("{} apps", c1.apps)}</span></span>
                                    <button type="button" class="mini sec" disabled=move || i == 0 on:click=move |_| mover.run((id, "cima"))>"↑"</button>
                                    <button type="button" class="mini sec" disabled=move || i + 1 == total on:click=move |_| mover.run((id, "baixo"))>"↓"</button>
                                    <button type="button" class="mini sec" on:click=move |_| editando.set(Some((id, c1.nome.clone())))>"Renomear"</button>
                                    <button type="button" class="mini perigo" on:click=move |_| apagando.set(Some(c2.clone()))>"Apagar"</button>
                                }.into_any() },
                            }}
                        </li>
                    }
                }).collect_view() }}
            </ul>
            <Show when=move || apagando.get().is_some()>
                <div class="aviso"><p>{move || { let c = apagando.get().unwrap(); format!("Apagar “{}”? Os {} aplicativo(s) dela voltam para “Sem categoria”; nenhum é apagado.", c.nome, c.apps) }}</p>
                    <button type="button" class="perigo mini" id="confirmar-apagar-categoria" on:click=move |_| apagar.run(())>"Apagar categoria"</button>
                    <button type="button" class="mini sec" on:click=move |_| apagando.set(None)>"Cancelar"</button></div>
            </Show>
        </Folha>
    }
}
