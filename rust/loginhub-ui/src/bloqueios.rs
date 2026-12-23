//! Lista negra do login de um app: quem o hub barrou por tentativas demais (3 erros do mesmo IP bloqueiam o IP; 10 erros na mesma conta em 1 h
//! bloqueiam a conta). Nada expira: só o Liberar solta. Atualiza sozinha a cada 30 s.

use crate::{kit::Confirmar, uteis::*};
use leptos::prelude::*;
use serde_json::{json, Value};
use std::time::Duration;

#[component]
pub fn Bloqueios(token: StoredValue<String>, app_id: String) -> impl IntoView {
    let itens = RwSignal::new(Vec::<Value>::new());
    let carregando = RwSignal::new(true);
    let erro = RwSignal::new(String::new());
    let ocupado = RwSignal::new(false);
    let a_liberar = RwSignal::new(None::<Value>);
    let a_excluir = RwSignal::new(None::<Value>);
    let app = StoredValue::new(app_id);

    let carregar = Callback::new(move |_: ()| {
        chamar(token, "GET", format!("/admin/apps/{}/bloqueios", app.get_value()), json!({}), move |s, v| {
            if s == 200 {
                let _ = itens.try_set(v.as_array().cloned().unwrap_or_default());
                let _ = erro.try_set(String::new());
            } else {
                let _ = erro.try_set("Não foi possível carregar a lista negra.".into());
            }
            let _ = carregando.try_set(false);
        });
    });
    carregar.run(());
    let h = set_interval_with_handle(move || carregar.run(()), Duration::from_secs(30)).ok();
    on_cleanup(move || { if let Some(h) = h { h.clear() } });

    let bloqueados = move || itens.get().into_iter().filter(|b| opt(b, "bloqueadoEm").is_some() && opt(b, "liberadoEm").is_none()).collect::<Vec<_>>();
    let em_contagem = move || itens.get().into_iter().filter(|b| opt(b, "bloqueadoEm").is_none() && opt(b, "liberadoEm").is_none()).collect::<Vec<_>>();
    let liberados = move || itens.get().into_iter().filter(|b| opt(b, "liberadoEm").is_some()).collect::<Vec<_>>();
    let quem = |b: &Value| if txt(b, "tipo") == "ip" { format!("o IP {}", txt(b, "alvo")) } else { format!("a conta {}", txt(b, "alvo")) };

    let liberar = Callback::new(move |_: ()| {
        let Some(b) = a_liberar.get_untracked() else { return };
        ocupado.set(true);
        chamar(token, "POST", format!("/admin/bloqueios/{}/liberar", num(&b, "id")), json!({ "por": "painel do hub", "app_id": app.get_value().parse::<i64>().ok() }), move |s, _| {
            if ok(s) { carregar.run(()) } else { erro.set("Não foi possível liberar.".into()) }
            ocupado.set(false);
            a_liberar.set(None);
        });
    });
    let excluir = Callback::new(move |_: ()| {
        let Some(b) = a_excluir.get_untracked() else { return };
        ocupado.set(true);
        chamar(token, "DELETE", format!("/admin/bloqueios/{}?app_id={}&por=painel%20do%20hub", num(&b, "id"), app.get_value()), json!({}), move |s, _| {
            if ok(s) { carregar.run(()) } else { erro.set("Não foi possível excluir da lista.".into()) }
            ocupado.set(false);
            a_excluir.set(None);
        });
    });

    view! {
        <section class="secao" id="painel-bloqueios">
            <div class="secao-topo"><h3>"Lista negra do login"</h3>
                <button type="button" class="mini sec" id="atualizar-bloqueios" on:click=move |_| carregar.run(())>{move || if carregando.get() { "Atualizando…" } else { "Atualizar" }}</button></div>
            <div class="secao-corpo">
                <p><b>"Bloqueios"</b>" "<span class=move || if bloqueados().is_empty() { "selo" } else { "selo erro" } id="n-bloqueados">{move || format!("{} bloqueado(s)", bloqueados().len())}</span></p>
                <p class="peq">"3 senhas ou códigos errados do mesmo IP bloqueiam o IP; 10 erros na mesma conta em 1 h bloqueiam a conta. Sai da lista por Liberar (bloqueado) ou Remover (ainda errando)."</p>
            </div>
            <Show when=move || !erro.get().is_empty()><p class="erro esq">{move || erro.get()}</p></Show>
            <Show when=move || !carregando.get() && bloqueados().is_empty() && em_contagem().is_empty() && liberados().is_empty()><p class="secao-corpo sub esq">"Ninguém bloqueado, ninguém errando."</p></Show>
            {move || bloqueados().into_iter().map(|b| {
                let b2 = b.clone();
                let detalhe = opt(&b, "detalhe").map(|d| format!(" · {}: {d}", if txt(&b, "tipo") == "ip" { "última conta" } else { "último IP" })).unwrap_or_default();
                view! {
                    <div class="linha-item" data-alvo=txt(&b, "alvo")>
                        <div class="meio"><p class="mono">{txt(&b, "alvo")}</p>
                            <p class="peq">{format!("{} tentativas ({}) · bloqueado {}{detalhe}", num(&b, "tentativas"), if txt(&b, "origem") == "2fa" { "código 2FA" } else { "senha" }, quando(&txt(&b, "bloqueadoEm"), Formato::Hora))}</p></div>
                        <button type="button" class="mini liberar-bloqueio" on:click=move |_| a_liberar.set(Some(b2.clone()))>"Liberar"</button>
                    </div>
                }
            }).collect_view()}
            <Show when=move || !em_contagem().is_empty()><p class="faixa">"Errando, ainda sem bloqueio"</p></Show>
            {move || em_contagem().into_iter().map(|b| {
                let b2 = b.clone();
                let limite = if txt(&b, "tipo") == "ip" { 3 } else { 10 };
                view! {
                    <div class="linha-item" data-alvo=txt(&b, "alvo")>
                        <p class="meio mono">{txt(&b, "alvo")}</p>
                        <p class="peq">{format!("{} de {limite} · {}", num(&b, "tentativas"), quando(&txt(&b, "ultimaTentativa"), Formato::Hora))}</p>
                        <button type="button" class="mini sec remover-bloqueio" on:click=move |_| a_liberar.set(Some(b2.clone()))>"Remover"</button>
                    </div>
                }
            }).collect_view()}
            <Show when=move || !liberados().is_empty()><p class="faixa">"Liberados (30 dias)"</p></Show>
            {move || liberados().into_iter().map(|b| {
                let b2 = b.clone();
                let por = opt(&b, "liberadoPor").map(|p| format!(" por {p}")).unwrap_or_default();
                view! {
                    <div class="linha-item" data-alvo=txt(&b, "alvo")>
                        <p class="meio mono riscado">{txt(&b, "alvo")}</p>
                        <p class="peq">{format!("liberado {}{por}", quando(&txt(&b, "liberadoEm"), Formato::Hora))}</p>
                        <button type="button" class="mini perigo excluir-bloqueio" on:click=move |_| a_excluir.set(Some(b2.clone()))>"Excluir"</button>
                    </div>
                }
            }).collect_view()}
        </section>
        {move || a_liberar.get().map(|b| {
            let bloqueado = opt(&b, "bloqueadoEm").is_some();
            view! { <Confirmar titulo=format!("{} {}?", if bloqueado { "Liberar" } else { "Remover da lista" }, quem(&b)) mensagem=(if bloqueado { "A pessoa volta a poder tentar entrar." } else { "A contagem de erros zera." }).to_string()
                confirmar=if bloqueado { "Liberar" } else { "Remover" } perigo=false ocupado=ocupado ao_confirmar=liberar ao_fechar=Callback::new(move |_| a_liberar.set(None)) /> }
        })}
        {move || a_excluir.get().map(|b| view! { <Confirmar titulo=format!("Excluir {} da lista?", quem(&b)) mensagem="Some da lista de liberados. Não muda nada no acesso: ele já está liberado.".to_string()
            confirmar="Excluir" ocupado=ocupado ao_confirmar=excluir ao_fechar=Callback::new(move |_| a_excluir.set(None)) /> })}
    }
}
