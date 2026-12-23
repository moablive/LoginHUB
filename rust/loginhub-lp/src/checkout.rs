//! Assinatura do LoginHUB (R$ 24,99/mês, cartão recorrente no Mercado Pago). Quem vende é o próprio hub:
//! `POST /api/venda/apps/<id>/assinar` cria o pedido e devolve a página do Mercado Pago onde se cadastra o cartão.
//! O formulário fica VISÍVEL na seção de preço (é obrigatório para pagar); os CTAs do topo e do rodapé rolam até ele.

use crate::i18n::{t, tt};
use crate::icones::Icone;
use crate::mascaras::{apenas_digitos, email_valido, mascara_telefone, nome_valido, telefone_valido};
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsCast;

/// Id do app "LoginHUB" no próprio LoginHUB (aplicativos.id).
pub const APP_ID: &str = "28";
pub const ID_FORMULARIO: &str = "form-contratacao";
pub const ID_PRIMEIRO_CAMPO: &str = "f-nome";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Campo {
    Nome,
    Email,
    Telefone,
}

impl Campo {
    pub const TODOS: [Campo; 3] = [Campo::Nome, Campo::Email, Campo::Telefone];
    pub fn id(self) -> &'static str {
        match self {
            Campo::Nome => "nome",
            Campo::Email => "email",
            Campo::Telefone => "telefone",
        }
    }
    fn valido(self, v: &str) -> bool {
        match self {
            Campo::Nome => nome_valido(v),
            Campo::Email => email_valido(v),
            Campo::Telefone => telefone_valido(v),
        }
    }
}

/// Estado no contexto: o formulário é um só, e o botão do topo precisa alcançá-lo.
#[derive(Clone, Copy)]
pub struct Checkout {
    pub nome: RwSignal<String>,
    pub email: RwSignal<String>,
    pub telefone: RwSignal<String>,
    pub erro_nome: RwSignal<bool>,
    pub erro_email: RwSignal<bool>,
    pub erro_telefone: RwSignal<bool>,
    pub carregando: RwSignal<bool>,
    pub erro_geral: RwSignal<bool>,
    pub erro_duplicado: RwSignal<bool>,
}

impl Checkout {
    pub fn novo() -> Self {
        Self {
            nome: RwSignal::new(String::new()),
            email: RwSignal::new(String::new()),
            telefone: RwSignal::new(String::new()),
            erro_nome: RwSignal::new(false),
            erro_email: RwSignal::new(false),
            erro_telefone: RwSignal::new(false),
            carregando: RwSignal::new(false),
            erro_geral: RwSignal::new(false),
            erro_duplicado: RwSignal::new(false),
        }
    }

    fn valor(&self, c: Campo) -> RwSignal<String> {
        match c {
            Campo::Nome => self.nome,
            Campo::Email => self.email,
            Campo::Telefone => self.telefone,
        }
    }

    fn erro(&self, c: Campo) -> RwSignal<bool> {
        match c {
            Campo::Nome => self.erro_nome,
            Campo::Email => self.erro_email,
            Campo::Telefone => self.erro_telefone,
        }
    }

    /// Valida um campo só — usado no blur, para não acusar erro enquanto digita.
    pub fn validar_campo(&self, c: Campo) {
        let v = self.valor(c).get_untracked();
        self.erro(c).set(!v.is_empty() && !c.valido(&v));
    }

    fn validar_tudo(&self) -> bool {
        let mut ok = true;
        for c in Campo::TODOS {
            let valido = c.valido(&self.valor(c).get_untracked());
            self.erro(c).set(!valido);
            ok &= valido;
        }
        ok
    }

    pub fn enviar(self) {
        if self.carregando.get_untracked() {
            return;
        }
        self.erro_geral.set(false);
        self.erro_duplicado.set(false);
        if !self.validar_tudo() {
            // Leva o foco ao primeiro campo errado: sem isso, num formulário longo nada visível acontece.
            if let Some(c) = Campo::TODOS.into_iter().find(|c| self.erro(*c).get_untracked()) {
                focar(&format!("f-{}", c.id()));
            }
            return;
        }
        self.carregando.set(true);
        spawn_local(async move {
            let corpo = serde_json::json!({
                "nome": self.nome.get_untracked().trim(),
                "email": self.email.get_untracked().trim(),
                "telefone": apenas_digitos(&self.telefone.get_untracked()),
            });
            let resposta = async {
                let req = gloo_net::http::Request::post(&format!("/api/venda/apps/{APP_ID}/assinar")).json(&corpo).ok()?;
                req.send().await.ok()
            }
            .await;
            match resposta {
                None => self.erro_geral.set(true),
                Some(res) => {
                    let status = res.status();
                    let url = res.json::<serde_json::Value>().await.ok().and_then(|v| v.get("url").and_then(|u| u.as_str().map(String::from)));
                    if status == 409 {
                        // O e-mail já tem assinatura ou conta: o caminho é entrar, não pagar de novo.
                        self.erro_duplicado.set(true);
                    } else {
                        match url {
                            Some(u) if res.ok() => {
                                // Navegação de topo para o Mercado Pago (checkout em popup some atrás da janela, e a venda vai junto).
                                if let Some(w) = web_sys::window() {
                                    let _ = w.location().set_href(&u);
                                }
                            }
                            _ => self.erro_geral.set(true),
                        }
                    }
                }
            }
            self.carregando.set(false);
        });
    }
}

fn focar(id: &str) {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(id)) {
        if let Ok(h) = el.dyn_into::<web_sys::HtmlElement>() {
            let _ = h.focus();
        }
    }
}

/// CTA de qualquer lugar da página: rola até o formulário e põe o cursor nele.
pub fn ir_para_formulario() {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(ID_FORMULARIO)) {
        let opcoes = web_sys::ScrollIntoViewOptions::new();
        opcoes.set_block(web_sys::ScrollLogicalPosition::Center);
        el.scroll_into_view_with_scroll_into_view_options(&opcoes);
    }
    // O scroll é suave (CSS); focar antes da hora cancela a animação no Chrome.
    leptos::leptos_dom::helpers::set_timeout(|| focar(ID_PRIMEIRO_CAMPO), std::time::Duration::from_millis(500));
}

#[component]
pub fn CheckoutForm() -> impl IntoView {
    let f = expect_context::<Checkout>();
    let campos = Campo::TODOS.map(|c| {
        let (tipo, auto, modo) = match c {
            Campo::Nome => ("text", "name", "text"),
            Campo::Email => ("email", "email", "email"),
            Campo::Telefone => ("tel", "tel", "tel"),
        };
        let id = c.id();
        let valor = f.valor(c);
        let erro = f.erro(c);
        view! {
            <div>
                <label for=format!("f-{id}") class="mb-1.5 block text-sm font-medium">{tt(format!("form.fields.{id}.label"))}</label>
                <input
                    id=format!("f-{id}")
                    type=tipo
                    inputmode=modo
                    autocomplete=auto
                    placeholder=move || t(&format!("form.fields.{id}.placeholder"))
                    aria-invalid=move || if erro.get() { "true" } else { "false" }
                    aria-describedby=move || erro.get().then(|| format!("e-{id}"))
                    prop:value=move || valor.get()
                    class=move || format!("w-full rounded-lg border bg-bg px-3.5 py-2.5 text-sm outline-none transition-colors placeholder:text-muted/60 focus:border-accent {}", if erro.get() { "border-red-500/70" } else { "border-border-soft" })
                    on:input=move |ev| {
                        let el = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok());
                        if let Some(el) = el {
                            if c == Campo::Telefone {
                                // Máscara aplicada no input: o valor puro guardaria o texto sem formato.
                                let formatado = mascara_telefone(&el.value());
                                el.set_value(&formatado);
                                valor.set(formatado);
                            } else {
                                valor.set(el.value());
                            }
                        }
                    }
                    on:blur=move |_| f.validar_campo(c)
                />
                <Show when=move || erro.get()>
                    <p id=format!("e-{id}") class="mt-1.5 text-xs text-red-500">{tt(format!("form.fields.{id}.error"))}</p>
                </Show>
            </div>
        }
    });

    view! {
        <div id=ID_FORMULARIO class="aw-card border-accent/45 shadow-[0_24px_60px_-40px_hsl(var(--aw-accent))]">
            <h3 class="text-lg font-semibold tracking-tight">{tt("form.title")}</h3>
            <p class="mt-1.5 text-sm leading-relaxed text-muted">{tt("form.subtitle")}</p>

            <form class="mt-6 space-y-4" novalidate on:submit=move |ev| { ev.prevent_default(); f.enviar(); }>
                {campos}

                <p class="flex items-start gap-2 pt-1 text-xs leading-relaxed text-muted">
                    <Icone nome="lock" class="mt-0.5 h-3.5 w-3.5 shrink-0" />
                    {tt("form.privacy")}
                </p>

                <button type="submit" id="enviar-assinatura" class="aw-btn aw-btn-primary w-full disabled:cursor-wait disabled:opacity-70" disabled=move || f.carregando.get()>
                    <Show when=move || f.carregando.get()><Icone nome="loader-circle" class="h-4 w-4 animate-spin" /></Show>
                    {move || if f.carregando.get() { t("checkout.loading") } else { t("form.submit") }}
                </button>

                {move || {
                    if f.erro_duplicado.get() {
                        view! { <p id="erro-checkout" class="text-center text-xs leading-relaxed text-red-500" role="alert">{t("checkout.errorDuplicate")}</p> }.into_any()
                    } else if f.erro_geral.get() {
                        view! { <p id="erro-checkout" class="text-center text-xs leading-relaxed text-red-500" role="alert">{t("checkout.error")}</p> }.into_any()
                    } else {
                        view! { <p class="text-center text-xs text-muted">{t("checkout.secure")}</p> }.into_any()
                    }
                }}
            </form>
        </div>
    }
}
