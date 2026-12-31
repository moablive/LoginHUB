//! A casca do painel de admin: barra lateral fixa à esquerda (Aplicativos, Cofre, Segurança, Categorias, Digital do master, Sair) e a área
//! de conteúdo ao lado. No celular a barra vira a barra de navegação de baixo. Usada pelo painel, usuários, vendas e novo aplicativo.

use crate::{api, icones::icone, sessao};
use gloo_storage::{LocalStorage, Storage};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::{hooks::use_navigate, NavigateOptions};

const CHAVE_MASTER: &str = "loginhub.rs.master";

/// O painel anota se a conta é do master para as outras telas (que não chamam `/admin/eu`) montarem a mesma barra.
pub fn lembrar_master(master: bool) {
    let _ = LocalStorage::set(CHAVE_MASTER, master);
}

pub fn master_lembrado() -> Option<bool> {
    LocalStorage::get::<bool>(CHAVE_MASTER).ok()
}

/// Selo "Rodando no <servidor>": o hub diz em que máquina ele está (campo `servidor` da API) e se o banco responde.
#[component]
pub fn SeloServidor(#[prop(optional)] compacto: bool) -> impl IntoView {
    let dados = RwSignal::new(None::<(String, String, bool)>);
    spawn_local(async move {
        if let Ok((200, v)) = api::get("", None).await {
            let texto = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
            dados.set(Some((texto("servidor"), texto("version"), texto("status") == "online")));
        }
    });
    view! {
        {move || dados.get().filter(|(s, _, _)| !s.is_empty()).map(|(servidor, versao, no_ar)| {
            let dica = format!("O LoginHUB roda no servidor {servidor} (versão {versao})");
            let titulo = format!("Rodando no {servidor}");
            let estado = format!("{} · v{versao}", if no_ar { "online" } else { "banco fora do ar" });
            view! {
                <div class=if compacto { "selo-servidor compacto" } else { "selo-servidor" } title=dica>
                    <span class="selo-ic">{icone("servidor")}</span>
                    <span class="selo-txt"><b>{titulo}</b><small>{estado}</small></span>
                    <span class=if no_ar { "selo-ponto" } else { "selo-ponto fora" }></span>
                </div> } })}
    }
}

#[component]
pub fn Casca(
    /// Item da barra que está aberto: "apps", "cofre" ou "seguranca".
    ativo: &'static str,
    #[prop(optional, into)] master: Option<Signal<bool>>,
    #[prop(optional)] ao_categorias: Option<Callback<()>>,
    #[prop(optional)] ao_digital: Option<Callback<()>>,
    children: Children,
) -> impl IntoView {
    let navegar = use_navigate();
    let eh_master = move || match master {
        Some(m) => m.get(),
        None => master_lembrado().unwrap_or(true),
    };
    let sair = move |_| {
        sessao::limpar();
        navegar("/login", NavigateOptions::default());
    };
    let classe = move |nome: &'static str| if nome == ativo { "nav-item ativo" } else { "nav-item" };
    let atual = move |nome: &'static str| (nome == ativo).then_some("page");
    view! {
        <div class="casca">
            <aside class="lateral">
                <a class="marca-lateral" href="/dashboard"><img class="marca-img" src="/favicon.svg" alt="" /><span>"LoginHUB"</span></a>
                <nav class="nav" aria-label="Principal">
                    <a class=classe("apps") href="/dashboard" aria-current=atual("apps")>{icone("apps")}<span>"Aplicativos"</span></a>
                    <Show when=eh_master><a class=classe("cofre") href="/cofre" aria-current=atual("cofre")>{icone("cofre")}<span>"Cofre"</span></a></Show>
                    <Show when=move || !eh_master()><a class=classe("seguranca") href="/seguranca" aria-current=atual("seguranca")>{icone("seguranca")}<span>"Segurança"</span></a></Show>
                    {ao_categorias.map(|cb| view! { <Show when=eh_master><button type="button" class="nav-item" id="abrir-categorias" on:click=move |_| cb.run(())>{icone("categorias")}<span>"Categorias"</span></button></Show> })}
                    {ao_digital.map(|cb| view! { <Show when=eh_master><button type="button" class="nav-item" id="abrir-digital" title="Entrar no painel com a digital (Touch ID, Face ID)" on:click=move |_| cb.run(())>{icone("digital")}<span>"Digital do master"</span></button></Show> })}
                    // Baixar o app: o par do botão da tela de entrada, para quem já está dentro e quer instalar em outro aparelho.
                    <crate::baixar::BotaoBaixar menu=true />
                    <button type="button" class="nav-item nav-sair" on:click=sair>{icone("sair")}<span>"Sair"</span></button>
                </nav>
                <SeloServidor />
            </aside>
            <main class="conteudo">{children()}</main>
        </div>
    }
}
