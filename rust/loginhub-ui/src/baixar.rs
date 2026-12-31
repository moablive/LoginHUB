//! Botão "Baixar o app" e a folha com a lista por plataforma (31/12/2026, pedido do dono: "faltou o
//! botão de baixar a versão do Windows e Mac e suas plataformas").
//!
//! De onde vem a lista: `/baixar/manifesto.json`, escrito por `~/sh/awl-baixar-app.sh` e servido pelo
//! nginx do próprio front (ver `nginx.conf.template`). A tela não sabe nada sobre versões: quem decide
//! o que existe, em que versão e com que tamanho é o manifesto. Build novo = rodar o script, sem deploy.
//!
//! POR QUE NÃO PELO GITHUB RELEASE: publicar release exige `git push` + `gh release create`, e o dono
//! não autorizou push. O arquivo sai do mesmo domínio do app.
//!
//! DUAS REGRAS DE HONESTIDADE DA TELA, que valem mais que o visual:
//!   1. plataforma sem artefato aparece como "em breve" — nunca some da lista, senão a pessoa conclui
//!      que o app não existe para o aparelho dela e vai procurar em outro lugar;
//!   2. artefato de versão anterior à atual aparece com o selo "versão antiga" e o número — linkar
//!      calado para versão velha é pior que não linkar (o caso real é o .apk 0.1.0 com a tela em 0.3.0).
//!
//! O PWA entra como duas linhas montadas aqui (não vêm do manifesto, porque não são arquivo): a
//! instrução do iPhone/iPad, onde o WebKit não deixa a página abrir o diálogo de instalação, e a
//! instalação em um clique quando o navegador ofereceu `beforeinstallprompt` (Chrome e Edge). O
//! evento é guardado pelo `index.html` em `window.__pwaPrompt`: ele dispara logo depois do load, e
//! um ouvinte montado junto com o componente chegaria tarde.

use crate::icones::icone;
use crate::kit::Folha;
use gloo_net::http::Request;
use leptos::{prelude::*, task::spawn_local};
use serde_json::Value;
use wasm_bindgen::{JsCast, JsValue};

/// Uma linha da lista: o que o manifesto trouxe, ou uma das duas linhas de PWA montadas aqui.
#[derive(Clone, PartialEq)]
struct Linha {
    id: String,
    nome: String,
    detalhe: String,
    /// "atual", "antiga", "em-breve" ou "pwa".
    estado: String,
    versao: String,
    arquivo: String,
    url: String,
    tamanho_humano: String,
    sha256: String,
    aviso: String,
    /// Passo a passo, quando a instalação é ação de menu do navegador (iPhone/iPad).
    passos: Vec<&'static str>,
}

impl Linha {
    fn do_json(v: &Value) -> Self {
        let t = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        Self {
            id: t("id"),
            nome: t("nome"),
            detalhe: t("detalhe"),
            estado: t("estado"),
            versao: t("versao"),
            arquivo: t("arquivo"),
            url: t("url"),
            tamanho_humano: t("tamanho_humano"),
            sha256: t("sha256"),
            aviso: t("aviso"),
            passos: vec![],
        }
    }
}

/// Qual é o aparelho de quem está olhando, para a linha dele vir em primeiro lugar e com destaque.
/// iPadOS 13+ se anuncia como Mac: o desempate é o toque, senão o iPad receberia a linha do macOS e
/// ficaria esperando um `.dmg` que não roda nele.
fn plataforma_do_visitante() -> &'static str {
    let Some(nav) = web_sys::window().map(|w| w.navigator()) else { return "" };
    let ua = nav.user_agent().unwrap_or_default().to_lowercase();
    let toques = nav.max_touch_points();
    if ua.contains("iphone") || ua.contains("ipad") || ua.contains("ipod") {
        return "ios";
    }
    if ua.contains("android") {
        return "android";
    }
    if ua.contains("mac") {
        return if toques > 1 { "ios" } else { "macos" };
    }
    if ua.contains("windows") {
        return "windows";
    }
    if ua.contains("linux") {
        return "linux";
    }
    ""
}

/// Ícone de cada plataforma (SVG em linha, herda a cor do texto). `pwa` é o navegador; `ios`, iPhone e iPad.
fn svg_plataforma(id: &str) -> &'static str {
    match id {
        "macos" => r#"<svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor" aria-hidden="true"><path d="M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701"/></svg>"#,
        "windows" => r#"<svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor" aria-hidden="true"><path d="M0 3.449L9.75 2.1v9.451H0m10.949-9.602L24 0v11.4H10.949M0 12.6h9.75v9.451L0 20.699M10.949 12.6H24V24l-12.9-1.801"/></svg>"#,
        "android" => r#"<svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor" aria-hidden="true"><path d="M17.523 15.3414c-.5511 0-.9993-.4486-.9993-.9997s.4483-.9993.9993-.9993c.5511 0 .9993.4483.9993.9993.0001.5511-.4482.9997-.9993.9997m-11.046 0c-.5511 0-.9993-.4486-.9993-.9997s.4482-.9993.9993-.9993c.5511 0 .9993.4483.9993.9993 0 .5511-.4483.9997-.9993.9997m11.4045-6.02l1.9973-3.4592a.416.416 0 00-.1521-.5676.416.416 0 00-.5676.1521l-2.0223 3.503C15.5902 8.2439 13.8533 7.8508 12 7.8508s-3.5902.3931-5.1367 1.0989L4.841 5.4467a.4161.4161 0 00-.5677-.1521.4157.4157 0 00-.1521.5676l1.9973 3.4592C2.6889 11.1867.3432 14.6589 0 18.761h24c-.3435-4.1021-2.6892-7.5743-6.1185-9.4396"/></svg>"#,
        "ios" => r#"<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18.5h2"/></svg>"#,
        "pwa" => r#"<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3z"/></svg>"#,
        _ => r#"<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3z"/></svg>"#,
    }
}

const SVG_BAIXAR: &str = r#"<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 4v11M7 11l5 5 5-5M5 20h14"/></svg>"#;

/// O navegador do iPhone muda o nome do menu: no Chrome é "⋯", no Safari é "Compartilhar".
fn passos_ios() -> Vec<&'static str> {
    let ua = web_sys::window().and_then(|w| w.navigator().user_agent().ok()).unwrap_or_default().to_lowercase();
    if ua.contains("crios") {
        vec!["Toque no menu ⋯ do Chrome", "Escolha \"Adicionar à Tela de Início\""]
    } else {
        vec!["Toque em Compartilhar ⬆︎", "Escolha \"Adicionar à Tela de Início\""]
    }
}

/// O app já está aberto como aplicativo instalado? Então não faz sentido oferecer instalar de novo.
fn ja_instalado() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(display-mode: standalone)").ok().flatten())
        .is_some_and(|m| m.matches())
}

/// O evento `beforeinstallprompt` que o index.html guardou, se o navegador ofereceu.
fn promessa_de_instalar() -> Option<js_sys::Object> {
    let w = web_sys::window()?;
    let v = js_sys::Reflect::get(&w, &JsValue::from_str("__pwaPrompt")).ok()?;
    v.dyn_into::<js_sys::Object>().ok()
}

/// Botão "Baixar o app". `menu=true` desenha como item da barra lateral do painel; senão, como botão
/// secundário da tela de entrada.
#[component]
pub fn BotaoBaixar(#[prop(default = false)] menu: bool) -> impl IntoView {
    let aberto = RwSignal::new(false);
    let classe = if menu { "nav-item" } else { "sec" };
    view! {
        <button type="button" class=classe id="abrir-baixar" title="Baixar o aplicativo para o seu aparelho"
            on:click=move |_| aberto.set(true)>
            <span class="baixar-ic" inner_html=SVG_BAIXAR></span><span>"Baixar o app"</span>
        </button>
        <Show when=move || aberto.get()>
            <FolhaBaixar ao_fechar=Callback::new(move |_| aberto.set(false)) />
        </Show>
    }
}

#[component]
fn FolhaBaixar(ao_fechar: Callback<()>) -> impl IntoView {
    let linhas = RwSignal::new(Vec::<Linha>::new());
    let app = RwSignal::new(String::from("LoginHUB"));
    let carregando = RwSignal::new(true);
    let erro = RwSignal::new(None::<String>);
    // Mostrar o sha256 de qual linha (o link "conferir" é um por linha).
    let conferindo = RwSignal::new(None::<String>);
    let instalado = ja_instalado();
    let tem_prompt = RwSignal::new(promessa_de_instalar().is_some());

    spawn_local(async move {
        let r: Result<Value, String> = async {
            let r = Request::get("/baixar/manifesto.json").send().await.map_err(|e| e.to_string())?;
            if r.status() != 200 {
                return Err(format!("o servidor respondeu {}", r.status()));
            }
            let t = r.text().await.map_err(|e| e.to_string())?;
            serde_json::from_str(&t).map_err(|e| e.to_string())
        }
        .await;
        match r {
            Ok(v) => {
                if let Some(n) = v.get("app").and_then(Value::as_str) {
                    app.set(n.to_string());
                }
                let mut l: Vec<Linha> = v.get("plataformas").and_then(Value::as_array).map(|a| a.iter().map(Linha::do_json).collect()).unwrap_or_default();
                // As duas linhas de PWA: não são arquivo, então não vêm do manifesto.
                l.push(Linha {
                    id: "ios".into(),
                    nome: "iPhone e iPad".into(),
                    detalhe: "Pela tela de início, sem App Store".into(),
                    estado: "pwa".into(),
                    aviso: "Instalado assim, o app abre em janela própria e funciona sem rede para o que já estava aberto.".into(),
                    passos: passos_ios(),
                    versao: String::new(),
                    arquivo: String::new(),
                    url: String::new(),
                    tamanho_humano: String::new(),
                    sha256: String::new(),
                });
                l.push(Linha {
                    id: "pwa".into(),
                    nome: "Instalar pelo navegador".into(),
                    detalhe: "Android e computador (Chrome, Edge)".into(),
                    estado: "pwa".into(),
                    aviso: "Mesma tela, em janela própria e com ícone na tela de início. Não precisa de instalador.".into(),
                    passos: vec!["Abra o menu do navegador", "Escolha \"Instalar aplicativo\""],
                    versao: String::new(),
                    arquivo: String::new(),
                    url: String::new(),
                    tamanho_humano: String::new(),
                    sha256: String::new(),
                });
                // A linha do aparelho de quem está olhando vem primeiro.
                let minha = plataforma_do_visitante();
                l.sort_by_key(|x| if x.id == minha { 0 } else { 1 });
                linhas.set(l);
            }
            Err(e) => erro.set(Some(format!("Não consegui ler a lista de downloads ({e})."))),
        }
        carregando.set(false);
    });

    let instalar = move |_| {
        let Some(ev) = promessa_de_instalar() else { return };
        if let Ok(f) = js_sys::Reflect::get(&ev, &JsValue::from_str("prompt")) {
            if let Ok(f) = f.dyn_into::<js_sys::Function>() {
                let _ = f.call0(&ev);
            }
        }
        // Evento de uso único: um segundo prompt() estoura com InvalidStateError.
        if let Some(w) = web_sys::window() {
            let _ = js_sys::Reflect::set(&w, &JsValue::from_str("__pwaPrompt"), &JsValue::NULL);
        }
        tem_prompt.set(false);
    };

    let minha = plataforma_do_visitante();
    view! {
        <Folha titulo=Signal::derive(move || format!("Baixar o {}", app.get()))
               subtitulo="O instalador vem deste mesmo endereço, não de loja de aplicativos.".to_string()
               ao_fechar=ao_fechar>
            <Show when=move || carregando.get()><p class="sub">"Carregando a lista…"</p></Show>
            <Show when=move || erro.get().is_some()><p class="erro">{move || erro.get().unwrap_or_default()}</p></Show>
            <ul class="baixar-lista">
                <For each=move || linhas.get() key=|l| l.id.clone() let:l>
                    {
                        let destaque = l.id == minha;
                        let pwa = l.estado == "pwa";
                        let em_breve = l.estado == "em-breve";
                        let antiga = l.estado == "antiga";
                        let id = l.id.clone();
                        let sha = StoredValue::new(l.sha256.clone());
                        // Pré-montado fora da `view!`: dentro de um filho de <Show> o `format!` moveria o nome do
                        // arquivo para dentro do fecho, e o Leptos exige `Fn` (o filho é redesenhado a cada mudança).
                        let dica_sha = StoredValue::new(format!("shasum -a 256 {}", l.arquivo));
                        let id_conf = id.clone();
                        // Mesma razão: comparar `id` dentro do `move ||` do <Show> o moveria.
                        let eh_pwa_navegador = id == "pwa";
                        view! {
                            // `baixar-aqui` e não `destaque`: a classe global `.destaque` (janela de confirmação, estilo.css) já vale
                            // `font-weight:700; text-align:center; word-break:break-all` — ela centralizava e quebrava no meio
                            // das palavras a linha do aparelho de quem olhava. Nome colidido não dá erro, só estraga a tela.
                            <li class=if destaque { "baixar-item baixar-aqui" } else { "baixar-item" }>
                                <div class="baixar-topo">
                                    <span class="baixar-icone" inner_html=svg_plataforma(&id)></span>
                                    <div class="baixar-nome">
                                        <b>{l.nome.clone()}</b>
                                        <small>{l.detalhe.clone()}</small>
                                    </div>
                                    <div class="selos">
                                        {destaque.then(|| view! { <span class="selo azul">"Seu aparelho"</span> })}
                                        {antiga.then(|| view! { <span class="selo alerta">"Versão antiga"</span> })}
                                        {em_breve.then(|| view! { <span class="selo">"Em breve"</span> })}
                                    </div>
                                </div>
                                <Show when=move || !pwa && !em_breve>
                                    <p class="peq">
                                        {format!("Versão {} · {}", l.versao, l.tamanho_humano)}
                                        " · "
                                        <button type="button" class="baixar-conferir"
                                            on:click={ let i = id_conf.clone(); move |_| conferindo.update(|c| *c = if c.as_deref() == Some(i.as_str()) { None } else { Some(i.clone()) }) }>
                                            "conferir"
                                        </button>
                                    </p>
                                    <Show when={ let i = id.clone(); move || conferindo.get().as_deref() == Some(i.as_str()) }>
                                        <p class="baixar-sha">
                                            <small>"sha256 do arquivo — compare depois de baixar com "<code>{move || dica_sha.get_value()}</code></small>
                                            <code class="baixar-hash">{move || sha.get_value()}</code>
                                        </p>
                                    </Show>
                                    <a class="baixar-botao" href=l.url.clone() download=l.arquivo.clone()>
                                        <span inner_html=SVG_BAIXAR></span>{format!("Baixar para {}", l.nome)}
                                    </a>
                                </Show>
                                <Show when=move || em_breve>
                                    <p class="peq">"Ainda não há instalador pronto para esta plataforma. Enquanto isso, dá para instalar pelo navegador (abaixo)."</p>
                                </Show>
                                <Show when=move || pwa>
                                    <Show when=move || eh_pwa_navegador && tem_prompt.get() && !instalado
                                        fallback={ let p = l.passos.clone(); move || view! {
                                            <ol class="baixar-passos">{p.clone().into_iter().map(|x| view! { <li>{x}</li> }).collect_view()}</ol>
                                        } }>
                                        <button type="button" class="baixar-botao" on:click=instalar>{icone("mais")}"Instalar aplicativo"</button>
                                    </Show>
                                </Show>
                                <Show when={ let a = l.aviso.clone(); move || !a.is_empty() }>
                                    <p class="baixar-aviso">{l.aviso.clone()}</p>
                                </Show>
                            </li>
                        }
                    }
                </For>
            </ul>
            <Show when=move || instalado><p class="peq">"Você já está usando o app instalado neste aparelho."</p></Show>
        </Folha>
    }
}
