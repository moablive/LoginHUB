//! Página de venda do LoginHUB em Rust (Leptos, WebAssembly): a home do hub (`/` e `/assine/`) e a volta do Mercado Pago
//! (`/assine/obrigado?pedido=<ref>`). Porta fiel da lp/ em Vue; a venda usa o /api/venda do próprio hub (mesma origem).

mod checkout;
mod i18n;
mod icones;
mod links;
mod mascaras;
mod navbar;
mod pagamento;
mod secoes;

use checkout::Checkout;
use i18n::Idioma;
use leptos::prelude::*;

const CHAVE_TEMA: &str = "aw-security-theme";

fn armazenado() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

/// Escuro por padrão: o público é técnico e a página é lida à noite. O claro é a mesma paleta invertida.
fn instalar_tema(escuro: RwSignal<bool>) {
    Effect::new(move |_| {
        let e = escuro.get();
        if let Some(raiz) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()) {
            let _ = raiz.class_list().toggle_with_force("dark", e);
            if let Some(h) = wasm_bindgen::JsCast::dyn_ref::<web_sys::HtmlElement>(&raiz) {
                let _ = h.style().set_property("color-scheme", if e { "dark" } else { "light" });
            }
        }
        if let Some(s) = armazenado() {
            let _ = s.set_item(CHAVE_TEMA, if e { "dark" } else { "light" });
        }
    });
}

/// A página é a home do LoginHUB: quem abre o app JÁ INSTALADO na tela inicial quer o painel/cofre, não a página de venda.
fn pular_se_instalado() {
    let Some(w) = web_sys::window() else { return };
    let standalone = w.match_media("(display-mode: standalone)").ok().flatten().is_some_and(|m| m.matches())
        || js_sys::Reflect::get(&w.navigator(), &"standalone".into()).ok().and_then(|v| v.as_bool()) == Some(true);
    if standalone && w.location().pathname().ok().as_deref() == Some("/") {
        let _ = w.location().replace("/dashboard");
    }
}

#[component]
fn App() -> impl IntoView {
    let idioma = RwSignal::new(i18n::detectar());
    let escuro = RwSignal::new(armazenado().and_then(|s| s.get_item(CHAVE_TEMA).ok().flatten()).as_deref() != Some("light"));
    provide_context(idioma);
    provide_context(Checkout::novo());
    instalar_tema(escuro);
    i18n::instalar_seo();
    let _: Idioma = idioma.get_untracked();

    view! {
        <navbar::NavBar escuro=escuro />
        <pagamento::PaymentBanner />
        <main>
            <secoes::Hero />
            <secoes::Trust />
            <secoes::Problem />
            <secoes::HighlightRows />
            <secoes::Features />
            <secoes::Showcase />
            <secoes::HowItWorks />
            <secoes::Security />
            <secoes::Pricing />
            <secoes::Faq />
            <secoes::FinalCta />
        </main>
        <secoes::Footer />
    }
}

fn main() {
    console_error_panic_hook::set_once();
    pular_se_instalado();
    leptos::mount::mount_to_body(App);
}
