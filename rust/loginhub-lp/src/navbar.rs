//! Cabeçalho fixo: logo, âncoras, seletor de produtos da Astrał wave, idioma, tema, Entrar e Assinar (menu em gaveta no celular).

use crate::checkout::ir_para_formulario;
use crate::i18n::{definir, idioma, t, tt, Idioma};
use crate::icones::Icone;
use crate::links::{LOGIN_URL, PRODUTOS};
use leptos::html;
use leptos::prelude::*;
use leptos::ev;
use wasm_bindgen::JsCast;

const ANCORAS: [(&str, &str); 5] = [("#destaques", "features"), ("#app", "app"), ("#como-funciona", "how"), ("#seguranca", "security"), ("#preco", "pricing")];

#[component]
pub fn NavBar(escuro: RwSignal<bool>) -> impl IntoView {
    let aberto = RwSignal::new(false);
    let rolou = RwSignal::new(false);
    let produtos = RwSignal::new(false);
    let produtos_ref = NodeRef::<html::Div>::new();
    let lang = idioma();

    // Escuta fora do componente do DOM: rolagem, clique fora do menu de produtos e Escape.
    let _ = window_event_listener(ev::scroll, move |_| {
        rolou.set(web_sys::window().and_then(|w| w.scroll_y().ok()).unwrap_or(0.0) > 12.0);
    });
    let _ = window_event_listener(ev::click, move |e| {
        if !produtos.get_untracked() {
            return;
        }
        let dentro = produtos_ref.get().zip(e.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok())).is_some_and(|(el, alvo)| el.contains(Some(&alvo)));
        if !dentro {
            produtos.set(false);
        }
    });
    let _ = window_event_listener(ev::keydown, move |e| {
        if e.key() == "Escape" {
            produtos.set(false);
            aberto.set(false);
        }
    });

    let trocar_idioma = move |_| definir(lang, if lang.get_untracked() == Idioma::Pt { Idioma::En } else { Idioma::Pt });

    let item_produto = move |id: &'static str, url: &'static str, desktop: bool| {
        let aqui = id == "security";
        let classe = if desktop { "block border-t border-border-soft px-4 py-3 transition-colors hover:bg-surface" } else { "block rounded-lg px-3 py-2.5 transition-colors hover:bg-surface" };
        let fechar = move |_| if desktop { produtos.set(false) } else { aberto.set(false) };
        let nome = tt(format!("products.{id}.name"));
        let desc = tt(format!("products.{id}.desc"));
        let desc_classe = if desktop { "mt-0.5 block text-xs leading-relaxed text-muted" } else { "block text-xs leading-relaxed text-muted" };
        let papel = if desktop { "menuitem" } else { "" };
        if aqui {
            view! {
                <a href="#topo" role=papel aria-current="true" class=classe on:click=fechar>
                    <span class="text-sm font-semibold">{nome}<span class="ml-2 text-[0.7rem] font-medium text-accent">{tt("products.here")}</span></span>
                    <span class=desc_classe>{desc}</span>
                </a>
            }
            .into_any()
        } else {
            view! {
                <a href=url role=papel target="_blank" rel="noopener noreferrer" class=classe on:click=fechar>
                    <span class="text-sm font-semibold">{nome}<Icone nome="external-link" class="ml-1.5 inline h-3 w-3 opacity-60" /></span>
                    <span class=desc_classe>{desc}</span>
                </a>
            }
            .into_any()
        }
    };

    view! {
        <header class=move || format!("fixed inset-x-0 top-0 z-50 transition-colors duration-300 {}", if rolou.get() || aberto.get() { "bg-bg/85 backdrop-blur-xl border-b border-border-soft" } else { "border-b border-transparent" })>
            <nav class="aw-container flex h-16 items-center justify-between gap-4">
                <a href="#topo" class="flex items-center gap-2.5 font-bold tracking-tight">
                    <span class="aw-icon !h-9 !w-9 !rounded-lg"><Icone nome="shield" class="h-4.5 w-4.5" /></span>
                    <span class="text-[0.95rem] leading-tight">
                        "LoginHUB"
                        <span class="block text-[0.62rem] font-medium uppercase tracking-[0.16em] text-muted">"Technology Astrał wave"</span>
                    </span>
                </a>

                <ul class="hidden items-center gap-7 lg:flex">
                    {ANCORAS.map(|(href, chave)| view! {
                        <li><a href=href class="text-sm font-medium text-muted transition-colors hover:text-fg">{tt(format!("nav.{chave}"))}</a></li>
                    }).into_iter().collect_view()}
                </ul>

                <div class="flex items-center gap-2">
                    <div node_ref=produtos_ref class="relative hidden lg:block">
                        <button
                            type="button"
                            id="abrir-produtos"
                            class=move || format!("aw-btn aw-btn-ghost !px-3 !py-2 text-xs {}", if produtos.get() { "!border-accent/60" } else { "" })
                            aria-haspopup="menu"
                            aria-expanded=move || produtos.get().to_string()
                            aria-controls="menu-products"
                            on:click=move |_| produtos.update(|p| *p = !*p)
                        >
                            <Icone nome="layout-grid" class="h-4 w-4" />
                            <span class="font-semibold">{tt("nav.products")}</span>
                        </button>

                        <Show when=move || produtos.get()>
                            <div id="menu-products" role="menu" aria-label=move || t("products.title") class="absolute right-0 top-[calc(100%+0.6rem)] w-[22rem] overflow-hidden rounded-xl border border-border-soft bg-bg shadow-[0_18px_40px_-20px_rgba(0,0,0,0.5)]">
                                <p class="px-4 pb-2 pt-3 text-xs text-muted">{tt("products.title")}</p>
                                {PRODUTOS.map(|(id, url)| item_produto(id, url, true)).into_iter().collect_view()}
                            </div>
                        </Show>
                    </div>

                    <button id="trocar-idioma" class="aw-btn aw-btn-ghost !px-2.5 !py-2 text-xs" aria-label=move || t("nav.lang") title=move || t("nav.lang") on:click=trocar_idioma>
                        <Icone nome="languages" class="h-4 w-4" />
                        <span class="font-semibold">{move || if lang.get() == Idioma::Pt { "PT" } else { "EN" }}</span>
                    </button>

                    <button id="trocar-tema" class="aw-btn aw-btn-ghost !px-2.5 !py-2" aria-label=move || t("nav.theme") title=move || t("nav.theme") on:click=move |_| escuro.update(|e| *e = !*e)>
                        {move || if escuro.get() { view! { <Icone nome="sun" class="h-4 w-4" /> }.into_any() } else { view! { <Icone nome="moon" class="h-4 w-4" /> }.into_any() }}
                    </button>

                    <a href=LOGIN_URL id="entrar" class="aw-btn aw-btn-ghost hidden !py-2 text-sm font-semibold sm:inline-flex">{tt("nav.login")}</a>
                    <button class="aw-btn aw-btn-primary hidden sm:inline-flex" on:click=move |_| ir_para_formulario()>{tt("nav.cta")}</button>

                    <button class="aw-btn aw-btn-ghost !px-2.5 !py-2 lg:hidden" aria-label=move || t("nav.menu") aria-expanded=move || aberto.get().to_string() on:click=move |_| aberto.update(|a| *a = !*a)>
                        {move || if aberto.get() { view! { <Icone nome="x" class="h-4 w-4" /> }.into_any() } else { view! { <Icone nome="menu" class="h-4 w-4" /> }.into_any() }}
                    </button>
                </div>
            </nav>

            <Show when=move || aberto.get()>
                <div class="lg:hidden max-h-[calc(100dvh-4rem)] overflow-y-auto">
                    <ul class="aw-container flex flex-col gap-1 pb-5">
                        {ANCORAS.map(|(href, chave)| view! {
                            <li><a href=href class="block rounded-lg px-3 py-2.5 text-sm font-medium text-muted transition-colors hover:bg-surface hover:text-fg" on:click=move |_| aberto.set(false)>{tt(format!("nav.{chave}"))}</a></li>
                        }).into_iter().collect_view()}
                        <li class="grid grid-cols-2 gap-2 pt-2">
                            <a href=LOGIN_URL class="aw-btn aw-btn-ghost w-full">{tt("nav.login")}</a>
                            <button class="aw-btn aw-btn-primary w-full" on:click=move |_| { aberto.set(false); ir_para_formulario(); }>{tt("nav.cta")}</button>
                        </li>

                        <li class="mt-3 border-t border-border-soft pt-3">
                            <p class="px-3 pb-1 text-xs text-muted">{tt("products.title")}</p>
                            {PRODUTOS.map(|(id, url)| item_produto(id, url, false)).into_iter().collect_view()}
                        </li>
                    </ul>
                </div>
            </Show>
        </header>
    }
}
