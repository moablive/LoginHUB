//! Aparelhos esperando liberação (db/031): quem entra com CPF + senha num celular, no app do computador ou no bot do Telegram fica esperando
//! aqui. Liberar dá a sessão e torna o aparelho confiável; Recusar derruba o pedido; Remover tira o acesso de um aparelho já liberado.
//! O painel só aparece quando há pedido aberto ou decidido. Com `usuario_id`, só os pedidos dessa conta. Atualiza a cada 15 s.

use crate::{kit::Confirmar, uteis::*};
use leptos::prelude::*;
use serde_json::{json, Value};
use std::time::Duration;

fn oque(tipo: &str) -> &'static str {
    match tipo {
        "celular" | "celular2" => "celular",
        "computador" => "computador",
        "telegram" => "Telegram",
        _ => "aparelho",
    }
}

#[component]
pub fn Liberacoes(token: StoredValue<String>, app_id: String, #[prop(optional)] usuario_id: Option<i64>) -> impl IntoView {
    let itens = RwSignal::new(Vec::<Value>::new());
    let erro = RwSignal::new(String::new());
    let ocupado = RwSignal::new(false);
    let a_decidir = RwSignal::new(None::<(Value, &'static str)>);
    let app = StoredValue::new(app_id);

    let carregar = Callback::new(move |_: ()| {
        let q = usuario_id.map(|u| format!("?usuario={u}")).unwrap_or_default();
        chamar(token, "GET", format!("/admin/apps/{}/liberacoes{q}", app.get_value()), json!({}), move |s, v| {
            if s == 200 {
                let _ = itens.try_set(v.as_array().cloned().unwrap_or_default());
                let _ = erro.try_set(String::new());
            } else {
                let _ = erro.try_set("Não foi possível carregar os pedidos de liberação.".into());
            }
        });
    });
    carregar.run(());
    let h = set_interval_with_handle(move || carregar.run(()), Duration::from_secs(15)).ok();
    on_cleanup(move || { if let Some(h) = h { h.clear() } });

    let pendentes = move || itens.get().into_iter().filter(|i| txt(i, "estado") == "pendente").collect::<Vec<_>>();
    // Decididos dos últimos 7 dias; aparelho removido sai da lista.
    let decididos = move || {
        itens.get().into_iter().filter(|i| {
            let e = txt(i, "estado");
            let recente = js_sys::Date::new(&wasm_bindgen::JsValue::from_str(&txt(i, "decidido_em"))).get_time();
            txt(i, "situacao") != "removido" && (e == "liberado" || e == "recusado") && !recente.is_nan() && js_sys::Date::now() - recente < 7.0 * 86_400_000.0
        }).take(10).collect::<Vec<_>>()
    };
    let cpf = |l: &str| if eh_cpf(l) { format!("{}.{}.{}-{}", &l[0..3], &l[3..6], &l[6..9], &l[9..11]) } else { l.to_string() };

    let decidir = Callback::new(move |_: ()| {
        let Some((i, acao)) = a_decidir.get_untracked() else { return };
        ocupado.set(true);
        chamar(token, "POST", format!("/admin/liberacoes/{}/{acao}", txt(&i, "id")), json!({ "app_id": app.get_value().parse::<i64>().ok() }), move |s, _| {
            carregar.run(());
            if !ok(s) {
                erro.set(match acao { "liberar" => "Não foi possível liberar o aparelho.", "recusar" => "Não foi possível recusar o pedido.", _ => "Não foi possível remover o aparelho." }.into());
            }
            ocupado.set(false);
            a_decidir.set(None);
        });
    });

    view! {
        <Show when=move || !pendentes().is_empty() || !decididos().is_empty() || !erro.get().is_empty()>
            <section class="secao" id="painel-liberacoes">
                <div class="secao-topo"><h3>"Aparelhos esperando liberação"</h3>
                    <button type="button" class="mini sec" on:click=move |_| carregar.run(())>"Atualizar"</button></div>
                <div class="secao-corpo">
                    <p><b>"Liberação de aparelho"</b>" "<span class=move || if pendentes().is_empty() { "selo" } else { "selo alerta" } id="n-esperando">{move || format!("{} esperando", pendentes().len())}</span></p>
                    <p class="peq">"Quem entra com CPF + senha num celular, no aplicativo do computador ou no bot do Telegram fica esperando aqui. O celular liberado cadastra a biometria e passa a entrar por ela; recusado, não entra."</p>
                </div>
                <Show when=move || !erro.get().is_empty()><p class="erro esq">{move || erro.get()}</p></Show>
                {move || pendentes().into_iter().map(|i| {
                    let (i1, i2) = (i.clone(), i.clone());
                    let ip = opt(&i, "ip").map(|ip| format!(" · IP {ip}")).unwrap_or_default();
                    let aparelho = opt(&i, "aparelho_nome").unwrap_or_else(|| format!("{} sem nome", oque(&txt(&i, "tipo"))));
                    view! {
                        <div class="linha-item" data-pedido=txt(&i, "id")>
                            <div class="meio"><p><b>{txt(&i, "nome")}</b>" "<span class="mono peq">{format!("· {}", cpf(&txt(&i, "login")))}</span></p>
                                <p class="peq">{format!("{aparelho} · pediu {}{ip}", quando(&txt(&i, "criado_em"), Formato::Hora))}</p></div>
                            <button type="button" class="mini sec recusar-pedido" on:click=move |_| a_decidir.set(Some((i1.clone(), "recusar")))>"Recusar"</button>
                            <button type="button" class="mini liberar-pedido" on:click=move |_| a_decidir.set(Some((i2.clone(), "liberar")))>"Liberar"</button>
                        </div>
                    }
                }).collect_view()}
                <Show when=move || !decididos().is_empty()><p class="faixa">"Decididos (7 dias)"</p></Show>
                {move || decididos().into_iter().map(|i| {
                    let i2 = i.clone();
                    let aparelho = opt(&i, "aparelho_nome").unwrap_or_else(|| oque(&txt(&i, "tipo")).to_string());
                    let desfecho = if txt(&i, "estado") == "recusado" { "recusado" } else if txt(&i, "situacao") == "sem_uso" { "ainda não entrou · liberado" } else { "liberado" };
                    let por = opt(&i, "decidido_por").map(|p| format!(" por {p}")).unwrap_or_default();
                    let pode_remover = matches!(txt(&i, "situacao").as_str(), "ativo" | "sem_uso");
                    view! {
                        <div class="linha-item" data-pedido=txt(&i, "id")>
                            <p class="meio">{format!("{} · {aparelho}", txt(&i, "nome"))}</p>
                            <p class="peq">{format!("{desfecho} {}{por}", quando(&txt(&i, "decidido_em"), Formato::Hora))}</p>
                            {pode_remover.then(|| view! { <button type="button" class="mini perigo remover-pedido" on:click=move |_| a_decidir.set(Some((i2.clone(), "remover")))>"Remover"</button> })}
                        </div>
                    }
                }).collect_view()}
            </section>
        </Show>
        {move || a_decidir.get().map(|(i, acao)| {
            let nome = opt(&i, "aparelho_nome").unwrap_or_else(|| "Este aparelho".into());
            let tipo = txt(&i, "tipo");
            let (titulo, msg, conf) = match acao {
                "liberar" => ("Liberar", format!("{nome} passa a entrar no sistema sem pedir de novo. Libere só se a pessoa confirmou que é ela."), "Liberar"),
                "recusar" => ("Recusar", "O aparelho não entra. Se for mesmo a pessoa, ela tenta de novo e um pedido novo aparece aqui.".to_string(), "Recusar"),
                _ => ("Remover", format!("{nome} deixa de entrar: a sessão cai em até 1 minuto{}. Para voltar, a pessoa pede liberação de novo.", if oque(&tipo) == "celular" { " e a biometria dele não vale mais" } else { "" }), "Remover"),
            };
            view! { <Confirmar titulo=format!("{titulo} o {} de {}?", oque(&tipo), txt(&i, "nome")) mensagem=msg confirmar=conf perigo=acao != "liberar" ocupado=ocupado ao_confirmar=decidir ao_fechar=Callback::new(move |_| a_decidir.set(None)) /> }
        })}
    }
}
