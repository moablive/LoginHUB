//! Aviso de volta do Mercado Pago. O MP devolve o assinante para `/assine/obrigado?pedido=<ref>`; a página não tem router:
//! lê o `pedido` da query, pergunta ao hub como o pedido está e mostra o estado. O cartão pode levar instantes para entrar,
//! então enquanto estiver "iniciada" consulta de novo (a cada 5 s, até 6 vezes) antes de dizer "pendente".

use crate::i18n::{d, t, txt};
use crate::icones::Icone;
use crate::links::LOGINHUB_URL;
use leptos::prelude::*;
use leptos::task::spawn_local;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Estado {
    Aprovado,
    Pendente,
    Erro,
}

async fn consultar(pedido: String, estado: RwSignal<Option<Estado>>) {
    let mut tentativa = 0;
    loop {
        let resposta = match gloo_net::http::Request::get(&format!("/api/venda/assinaturas/{}", js_sys::encode_uri_component(&pedido))).send().await {
            Ok(r) => r,
            Err(_) => return estado.set(Some(Estado::Erro)),
        };
        let ok = resposta.ok();
        let Ok(dados) = resposta.json::<serde_json::Value>().await else { return estado.set(Some(Estado::Erro)) };
        match dados.get("status").and_then(|s| s.as_str()) {
            Some("ativa") => return estado.set(Some(Estado::Aprovado)),
            Some("pausada") | Some("cancelada") => return estado.set(Some(Estado::Erro)),
            _ if !ok => return estado.set(Some(Estado::Erro)),
            _ if tentativa < 6 => {
                tentativa += 1;
                gloo_timers::future::TimeoutFuture::new(5000).await;
            }
            _ => return,
        }
    }
}

#[component]
pub fn PaymentBanner() -> impl IntoView {
    let loc = web_sys::window().map(|w| w.location());
    let em_obrigado = loc.as_ref().and_then(|l| l.pathname().ok()).is_some_and(|p| p.starts_with("/assine/obrigado"));
    let pedido = loc
        .as_ref()
        .and_then(|l| l.search().ok())
        .and_then(|s| web_sys::UrlSearchParams::new_with_str(&s).ok())
        .and_then(|p| p.get("pedido"))
        .unwrap_or_default();
    let estado = RwSignal::new(if em_obrigado && !pedido.is_empty() { Some(Estado::Pendente) } else { None });

    if em_obrigado && !pedido.is_empty() {
        spawn_local(consultar(pedido, estado));
    }

    let fechar = move |_| {
        estado.set(None);
        // Volta para a raiz da página para o aviso não reaparecer num F5 — e para o link copiado não carregar um "pagamento aprovado" que não é de quem abriu.
        if let Some(h) = web_sys::window().and_then(|w| w.history().ok()) {
            let _ = h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some("/assine/"));
        }
    };

    view! {
        <Show when=move || estado.get().is_some()>
            {move || {
                let e = estado.get().unwrap_or(Estado::Erro);
                let (chave, borda, icone, cor) = match e {
                    Estado::Aprovado => ("approved", "border-accent/40", "circle-check-big", "text-accent"),
                    Estado::Pendente => ("pending", "border-amber-500/40", "clock", "text-amber-500"),
                    Estado::Erro => ("error", "border-red-500/40", "circle-x", "text-red-500"),
                };
                let bloco = d(&format!("payment.{chave}"));
                view! {
                    <div id="aviso-pagamento" class="fixed inset-x-0 top-16 z-40 px-4" role="status" aria-live="polite">
                        <div class=format!("aw-container flex items-start gap-4 rounded-xl2 border p-4 shadow-2xl backdrop-blur-xl bg-surface/95 {borda}")>
                            <Icone nome=icone class=format!("mt-0.5 h-5 w-5 shrink-0 {cor}") />
                            <div class="flex-1">
                                <p class="text-sm font-semibold">{txt(bloco, "title")}</p>
                                <p class="mt-1 text-sm leading-relaxed text-muted">{txt(bloco, "body")}</p>
                                {(e == Estado::Aprovado).then(|| view! {
                                    <a href=LOGINHUB_URL class="aw-btn aw-btn-primary mt-3 !py-2 text-sm">{t("payment.enter")}</a>
                                })}
                            </div>
                            <button class="rounded-lg p-1.5 text-muted transition-colors hover:text-fg" aria-label=move || t("payment.dismiss") on:click=fechar><Icone nome="x" class="h-4 w-4" /></button>
                        </div>
                    </div>
                }
            }}
        </Show>
    }
}
