//! A página do cofre (porte de `CofrePage.vue`): criar, abrir (palavra-passe, kit, digital), lista de cofres e itens, busca, detalhe com
//! copiar/revelar/2FA ao vivo, e as folhas de item, cofre, compartilhar, enviar por link, aparelhos e digitais. Serve o `/cofre` (master)
//! e o `/meu-cofre` (usuário de app); o que muda entre os dois é o `Modo`.

use super::estado::{Cofre, Falha, R};
use super::folhas::{Aparelhos, Digitais, EditorDeCofre, Enviar, Compartilhar, NovaSenha};
use super::item_form::FormularioItem;
use super::local;
use super::util::*;
use crate::{icones::icone, kit::Folha, sessao, uteis};
use gloo_storage::{LocalStorage, Storage};
use leptos::{prelude::*, task::spawn_local};
use loginhub_core::cofre::{self as nucleo_cofre, ItemAberto};
use serde_json::Value;
use std::future::Future;

#[derive(Clone, Copy, PartialEq)]
pub enum Modo {
    Painel,
    Usuario,
}

/// Roda uma operação com "ocupado" e a mensagem de erro padrão.
pub fn rodar<F: Future<Output = R<()>> + 'static>(ocupado: RwSignal<bool>, erro: RwSignal<Option<String>>, padrao: &'static str, f: F) {
    ocupado.set(true);
    erro.set(None);
    spawn_local(async move {
        if let Err(e) = f.await {
            erro.set(Some(mensagem_de(&e, padrao)).filter(|m| !m.is_empty()));
        }
        ocupado.set(false);
    });
}

#[derive(Clone, PartialEq)]
pub struct EdicaoDeItem {
    pub id: Option<String>,
    pub cofre_id: String,
    pub tipo: String,
    pub dados: Value,
}

/// Cores dos ícones de item (texto branco, contraste AA para texto grande e negrito).
const PALETA: [&str; 8] = ["#0572ec", "#7c3aed", "#c2410c", "#0f766e", "#be185d", "#4d7c0f", "#1d4ed8", "#a21caf"];
const CHAVE_FAVORITOS: &str = "loginhub.rs.favoritos";
const CHAVE_RECOLHIDOS: &str = "loginhub.rs.cofres-recolhidos";
/// Larguras das colunas (barra de cofres, lista de itens), em px; a pessoa arrasta as alças e a medida fica lembrada neste navegador.
const CHAVE_LARGURAS: &str = "loginhub.rs.cofre-larguras";
const LARG_PADRAO: (f64, f64) = (252.0, 380.0);

fn cor_do_item(titulo: &str) -> &'static str {
    let h = titulo.to_lowercase().bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    PALETA[(h as usize) % PALETA.len()]
}

/// O ícone arredondado do item: a imagem que a pessoa escolheu, a marca do e-mail (Gmail/Outlook, reconhecida sozinha pelo domínio do usuário),
/// ou a inicial do título (login), cartão ou documento, numa cor que vem do título.
fn ico_item(i: &ItemAberto, grande: bool) -> impl IntoView {
    let tipo = tipo_normal(i);
    let titulo = i.texto("titulo");
    let classe = if grande { "ico-item grande" } else { "ico-item" };
    let propria = i.texto("icone");
    if tipo == "login" && propria.starts_with("data:image/") {
        return view! { <span class=format!("{classe} com-imagem") aria-hidden="true"><img class="ico-img" src=propria alt="" /></span> }.into_any();
    }
    if tipo == "login" {
        match nucleo_cofre::marca_do_item(&titulo, &i.texto("usuario"), &i.texto("url")) {
            Some(nucleo_cofre::IconeDeMarca::Gmail) => return view! { <span class=format!("{classe} marca-email marca-gmail") data-marca="gmail" aria-hidden="true">{marca_gmail()}</span> }.into_any(),
            Some(nucleo_cofre::IconeDeMarca::Outlook) => return view! { <span class=format!("{classe} marca-email marca-outlook") data-marca="outlook" aria-hidden="true">{marca_outlook()}</span> }.into_any(),
            Some(nucleo_cofre::IconeDeMarca::Catalogo(m)) => return marca_do_catalogo(m, classe).into_any(),
            None => {}
        }
    }
    let cor = cor_do_item(&titulo);
    let miolo = match tipo.as_str() {
        "cartao" => icone("cartao").into_any(),
        "documento" => icone("documento").into_any(),
        _ => titulo.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into()).into_any(),
    };
    view! { <span class=classe style=format!("background:{cor}") aria-hidden="true">{miolo}</span> }.into_any()
}

/// Marca do catálogo: o logo oficial em branco sobre a cor da marca (marca clara = logo colorido sobre branco); sem desenho, a inicial do nome.
fn marca_do_catalogo(m: &'static nucleo_cofre::Marca, classe: &'static str) -> impl IntoView {
    let canal = |i: usize| u8::from_str_radix(m.hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0) as f64 / 255.0;
    let luz = 0.2126 * canal(0) + 0.7152 * canal(2) + 0.0722 * canal(4);
    let clara = luz > 0.62;
    let (fundo, traco) = if clara { ("#ffffff".to_string(), format!("#{}", m.hex)) } else { (format!("#{}", m.hex), "#ffffff".to_string()) };
    let miolo = if m.caminho.is_empty() {
        m.nome.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default().into_any()
    } else {
        view! { <svg viewBox="0 0 24 24" class="marca-svg" focusable="false"><path fill=traco d=m.caminho /></svg> }.into_any()
    };
    let estilo = if clara { format!("background:{fundo};color:{};box-shadow:inset 0 0 0 1px rgba(15,23,42,.16)", format!("#{}", m.hex)) } else { format!("background:{fundo}") };
    view! { <span class=format!("{classe} marca-app") data-marca=m.id title=m.nome style=estilo aria-hidden="true">{miolo}</span> }
}

/// O envelope colorido do Gmail (desenhado aqui: nada é buscado na internet para mostrar o ícone).
fn marca_gmail() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" class="marca-svg" focusable="false">
            <path fill="#4285f4" d="M3 19h3.5v-8.9L2 6.7V18a1 1 0 0 0 1 1z" />
            <path fill="#34a853" d="M17.5 19H21a1 1 0 0 0 1-1V6.7l-4.5 3.4z" />
            <path fill="#fbbc04" d="M17.5 5.1v5l4.5-3.4v-.8c0-1.6-1.8-2.5-3.1-1.6z" />
            <path fill="#ea4335" d="M6.5 10.1V5.1L12 9.2l5.5-4.1v5L12 14.2z" />
            <path fill="#c5221f" d="M2 5.9v.8l4.5 3.4v-5L5.100 4.300C3.800 3.400 2 4.300 2 5.900z" />
        </svg>
    }
}

/// O envelope com o "O" do Outlook, em branco sobre o azul da marca.
fn marca_outlook() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" class="marca-svg" focusable="false" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="8" cy="12" r="3.6" />
            <path d="M13.200 7.500h6.800a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-6.800M13.800 9.200l3.200 2.600 3.800-2.800" />
        </svg>
    }
}

fn tipo_normal(i: &ItemAberto) -> String {
    let t = i.texto("tipo");
    if t.is_empty() { "login".into() } else { t }
}

fn rotulo_do_tipo(t: &str) -> &'static str {
    match t { "cartao" => "Cartão", "documento" => "Documento", _ => "Login" }
}

/// Anel do código 2FA: o arco encolhe a cada segundo dos 30 da janela.
fn anel(resta: u64) -> impl IntoView {
    let r = resta.min(30) as f64 * 100.0 / 30.0;
    view! {
        <svg class=if resta <= 5 { "anel acaba" } else { "anel" } viewBox="0 0 36 36" width="28" height="28" aria-hidden="true">
            <circle class="anel-fundo" cx="18" cy="18" r="15.9155" pathLength="100" />
            <circle class="anel-arco" cx="18" cy="18" r="15.9155" pathLength="100" stroke-dasharray=format!("{r:.1} 100") transform="rotate(-90 18 18)" />
        </svg>
    }
}

fn focar(id: &str) {
    use wasm_bindgen::JsCast;
    if let Some(e) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(id)).and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) { let _ = e.focus(); }
}

#[component]
pub fn CofrePagina(modo: Modo, #[prop(optional)] ao_sair: Option<Callback<()>>) -> impl IntoView {
    let c = Cofre::novo();
    provide_context(c);
    c.painel.set_value(modo == Modo::Painel);
    let agora = relogio();
    let carregando = RwSignal::new(true);
    let apps_do_hub = RwSignal::new(Vec::<(i64, String)>::new());
    let logando_app = RwSignal::new(false);
    if modo == Modo::Painel {
        spawn_local(async move {
            if let Ok(v) = super::estado::req("GET", "/admin/apps", &Value::Null).await {
                let lista = v.as_array().cloned().or_else(|| v.get("apps").and_then(|a| a.as_array()).cloned()).unwrap_or_default();
                apps_do_hub.set(lista.iter().filter_map(|a| { let u = t(a, "platform_url"); let h = u.split_once("://")?.1.split(['/', ':']).next()?.to_lowercase(); Some((uteis::num(a, "id"), h)) }).collect());
            }
        });
    }
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let palavra = RwSignal::new(String::new());
    let confirmacao = RwSignal::new(String::new());
    let usar_kit = RwSignal::new(false);
    let kit_digitado = RwSignal::new(String::new());
    let kit_mostrado = RwSignal::new(None::<String>);
    let kit_guardado = RwSignal::new(false);
    let pedir_nova_senha = RwSignal::new(false);
    let busca = RwSignal::new(String::new());
    let cofre_atual = RwSignal::new(None::<String>);
    let selecionado = RwSignal::new(None::<String>);
    let revelados = RwSignal::new(Vec::<String>::new());
    let copiado = RwSignal::new(None::<String>);
    let form = RwSignal::new(None::<EdicaoDeItem>);
    let editor_cofre = RwSignal::new(None::<Option<String>>);
    // Cofre pai já escolhido ao abrir o editor por "+ Sub-cofre"; e os cofres principais com os sub-cofres recolhidos na barra (lembrado no navegador).
    let pai_novo = RwSignal::new(None::<String>);
    let ordenando = RwSignal::new(false);
    let (ocupado_ordem, erro_ordem) = (RwSignal::new(false), RwSignal::new(None::<String>));
    let recolhidos = RwSignal::new(LocalStorage::get::<Vec<String>>(CHAVE_RECOLHIDOS).unwrap_or_default());
    Effect::new(move |_| { let r = recolhidos.get(); let _ = LocalStorage::set(CHAVE_RECOLHIDOS, r); });
    let mostrar_digitais = RwSignal::new(false);
    let mostrar_aparelhos = RwSignal::new(false);
    let mostrar_senha_nova = RwSignal::new(false);
    let compartilhar_cofre = RwSignal::new(None::<String>);
    let enviar_item = RwSignal::new(None::<String>);
    let mover_item = RwSignal::new(None::<String>);
    let apagar_item = RwSignal::new(None::<String>);
    let app_do_item = move |i: &ItemAberto| -> Option<i64> {
        if let Some(e) = i.dados.get("entrada").filter(|e| e.is_object()) { return e["app_id"].as_i64(); }
        let u = i.texto("url"); let u = u.trim();
        let host = if u.is_empty() { return None } else { u.split_once("://").map(|x| x.1).unwrap_or(u).split(['/', ':', '?']).next()?.to_lowercase() };
        apps_do_hub.with(|l| l.iter().find(|a| a.1 == host).map(|a| a.0))
    };
    let mostrar_mais = RwSignal::new(false);
    let filtro = RwSignal::new("todos");
    let menu = RwSignal::new(false);
    // Colunas redimensionáveis: alça arrastável (mouse/toque), setas do teclado e duplo clique para voltar ao padrão.
    let larg = RwSignal::new(LocalStorage::get::<(f64, f64)>(CHAVE_LARGURAS).ok().map(|(a, b)| (a.clamp(200.0, 420.0), b.clamp(280.0, 680.0))).unwrap_or(LARG_PADRAO));
    Effect::new(move |_| { let l = larg.get(); let _ = LocalStorage::set(CHAVE_LARGURAS, l); });
    let arrasto = StoredValue::new(None::<(u8, f64, f64)>);
    let arrastando = RwSignal::new(false);
    let ajustar = move |q: u8, v: f64| larg.update(|l| if q == 0 { l.0 = v.clamp(200.0, 420.0) } else { l.1 = v.clamp(280.0, 680.0) });
    let largura_de = move |q: u8| larg.with_untracked(|l| if q == 0 { l.0 } else { l.1 });
    let _ = window_event_listener(leptos::ev::pointermove, move |ev| {
        if let Some((q, x0, w0)) = arrasto.get_value() { ajustar(q, w0 + ev.client_x() as f64 - x0); ev.prevent_default(); }
    });
    let _ = window_event_listener(leptos::ev::pointerup, move |_| { arrasto.set_value(None); arrastando.set(false); });
    let _ = window_event_listener(leptos::ev::pointercancel, move |_| { arrasto.set_value(None); arrastando.set(false); });
    let comecar_arrasto = move |q: u8, ev: leptos::ev::PointerEvent| { ev.prevent_default(); arrasto.set_value(Some((q, ev.client_x() as f64, largura_de(q)))); arrastando.set(true); };
    let tecla_alca = move |q: u8, ev: leptos::ev::KeyboardEvent| {
        let passo = if ev.shift_key() { 48.0 } else { 16.0 };
        match ev.key().as_str() {
            "ArrowLeft" => { ev.prevent_default(); ajustar(q, largura_de(q) - passo) }
            "ArrowRight" => { ev.prevent_default(); ajustar(q, largura_de(q) + passo) }
            "Home" | "Enter" => { ev.prevent_default(); ajustar(q, if q == 0 { LARG_PADRAO.0 } else { LARG_PADRAO.1 }) }
            _ => {}
        }
    };
    let favoritos = RwSignal::new(LocalStorage::get::<Vec<String>>(CHAVE_FAVORITOS).unwrap_or_default());
    Effect::new(move |_| { let f = favoritos.get(); let _ = LocalStorage::set(CHAVE_FAVORITOS, f); });
    let alternar_favorito = move |id: String| favoritos.update(|f| { if let Some(p) = f.iter().position(|x| *x == id) { f.remove(p); } else { f.push(id); } });
    let novo_menu = RwSignal::new(false);
    // Menus soltos (Configurações e + Novo item): fecham sozinhos ao clicar fora, ao escolher uma opção e com Esc. O botão que abriu o menu
    // fica marcado (aria-expanded) até o menu fechar; clicar nele de novo também fecha.
    window_event_listener(leptos::ev::click, move |ev| {
        use wasm_bindgen::JsCast;
        let dentro = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).is_some_and(|e| e.closest("[aria-haspopup], .mais-menu, .menu-flutuante").ok().flatten().is_some());
        if !dentro {
            mostrar_mais.set(false);
            novo_menu.set(false);
        }
    });
    window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" {
            mostrar_mais.set(false);
            novo_menu.set(false);
        }
    });
    let presenca_ate = RwSignal::new(0.0_f64);
    let presenca_pedida = RwSignal::new(None::<Callback<()>>);
    let aprovar_codigo = web_sys::window().and_then(|w| w.location().search().ok()).and_then(|s| s.trim_start_matches('?').split('&').find_map(|p| p.strip_prefix("aprovar=").map(String::from))).unwrap_or_default();

    // Tranca sozinho depois de um tempo sem uso; o relógio mora aqui, não na página.
    let _ = window_event_listener(leptos::ev::keydown, move |ev| {
        let alvo_digitando = web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element()).map(|e| matches!(e.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT")).unwrap_or(false);
        let atalho = (ev.key() == "/" && !alvo_digitando) || ((ev.ctrl_key() || ev.meta_key()) && ev.key().eq_ignore_ascii_case("k"));
        if atalho && c.esta_aberto() { ev.prevent_default(); focar("cofre-busca"); }
    });
    let _ = window_event_listener(leptos::ev::pointerdown, move |_| c.marcar_uso());
    let _ = window_event_listener(leptos::ev::keydown, move |_| c.marcar_uso());
    Effect::new(move |_| {
        agora.track();
        if c.esta_aberto() && js_sys::Date::now() - c.ultimo_uso.get_value() > c.tranca_min.get_untracked() as f64 * 60_000.0 {
            c.trancar();
            revelados.set(vec![]);
            selecionado.set(None);
        }
    });
    let _ = set_interval_with_handle(move || { if c.esta_aberto() { spawn_local(local::tocar_sessao()); } }, std::time::Duration::from_secs(15));
    let _ = window_event_listener(leptos::ev::online, move |_| { if c.esta_aberto() { spawn_local(async move { let _ = c.sincronizar().await; }); } });
    on_cleanup(move || { if modo == Modo::Usuario { c.trancar(); } });

    spawn_local(async move {
        if let Err(e) = async { c.carregar().await?; if !c.esta_aberto() { if let Some((id, seg)) = crate::digital::tomar_ponte() { let _ = c.abrir_com_segredo(&id, &seg).await; } } if !c.esta_aberto() { c.restaurar_sessao().await?; } Ok::<(), Falha>(()) }.await {
            if e.status == 401 && modo == Modo::Painel { sessao::limpar(); }
            erro.set(Some(mensagem_de(&e, "Não foi possível carregar o cofre.")));
        }
        carregando.set(false);
    });
    let aprovar_cod2 = aprovar_codigo.clone();
    Effect::new(move |_| {
        if c.esta_aberto() && !aprovar_cod2.is_empty() && !pedir_nova_senha.get_untracked() { mostrar_aparelhos.set(true); }
    });

    // ----- ações das telas de abertura
    let criar = move |_| {
        if palavra.get_untracked().chars().count() < 12 { return erro.set(Some("Use pelo menos 12 caracteres (melhor: 4 a 6 palavras soltas).".into())); }
        if palavra.get_untracked() != confirmacao.get_untracked() { return erro.set(Some("As duas palavras-passe não são iguais.".into())); }
        rodar(ocupado, erro, "Não foi possível criar o cofre.", async move {
            kit_mostrado.set(Some(c.criar(&palavra.get_untracked()).await?));
            palavra.set(String::new());
            confirmacao.set(String::new());
            Ok(())
        });
    };
    let abrir = move |_| {
        rodar(ocupado, erro, "Não foi possível abrir o cofre.", async move {
            if usar_kit.get_untracked() {
                c.abrir_com_kit(&kit_digitado.get_untracked()).await.map_err(|e| if e.codigo == "CHAVE_ERRADA" { Falha::cod("KIT_ERRADO") } else { e })?;
                kit_digitado.set(String::new());
                usar_kit.set(false);
                pedir_nova_senha.set(true);
            } else {
                c.abrir_com_senha(&palavra.get_untracked()).await?;
            }
            palavra.set(String::new());
            Ok(())
        });
    };
    let abrir_digital = move |_| {
        rodar(ocupado, erro, "A digital não abriu o cofre: o leitor foi fechado ou este aparelho não achou a digital. Tente de novo ou use a palavra-passe.", async move { c.abrir_com_digital().await });
    };
    let definir_nova_senha = move |_| {
        if palavra.get_untracked().chars().count() < 12 { return erro.set(Some("Use pelo menos 12 caracteres.".into())); }
        if palavra.get_untracked() != confirmacao.get_untracked() { return erro.set(Some("As duas palavras-passe não são iguais.".into())); }
        rodar(ocupado, erro, "Não foi possível trocar a palavra-passe.", async move {
            c.trocar_senha(&palavra.get_untracked()).await?;
            palavra.set(String::new());
            confirmacao.set(String::new());
            pedir_nova_senha.set(false);
            Ok(())
        });
    };
    let trancar = move |_| { c.trancar(); usar_kit.set(false); revelados.set(vec![]); selecionado.set(None); mostrar_mais.set(false); };

    // ----- lista
    let todos_cofres = move || c.aberto.with(|a| a.cofres.iter().map(|x| (x.id.clone(), x.nome.clone(), x.icone.clone(), x.cor.clone(), "dono".to_string(), x.imagem.clone())).chain(a.compartilhados.iter().map(|x| (x.base.id.clone(), x.base.nome.clone(), x.base.icone.clone(), x.base.cor.clone(), x.papel.clone(), x.base.imagem.clone()))).collect::<Vec<_>>());
    // A barra: cada cofre principal e, logo abaixo (se não estiver recolhido), os sub-cofres dele; depois os cofres que outras contas compartilharam comigo.
    // (id, nome, ícone, cor, papel, imagem, nível, quantidade de sub-cofres)
    let linhas_cofres = move || {
        let rec = recolhidos.get();
        c.aberto.with(|a| {
            let mut v: Vec<(String, String, Option<String>, Option<String>, String, Option<String>, u8, usize)> = vec![];
            for r in a.cofres.iter().filter(|x| nucleo_cofre::pai_efetivo(&a.cofres, x).is_none()) {
                let filhos: Vec<_> = a.cofres.iter().filter(|x| nucleo_cofre::pai_efetivo(&a.cofres, x) == Some(r.id.as_str())).collect();
                v.push((r.id.clone(), r.nome.clone(), r.icone.clone(), r.cor.clone(), "dono".into(), r.imagem.clone(), 0, filhos.len()));
                if !rec.contains(&r.id) {
                    for f in filhos { v.push((f.id.clone(), f.nome.clone(), f.icone.clone(), f.cor.clone(), "dono".into(), f.imagem.clone(), 1, 0)); }
                }
            }
            for x in &a.compartilhados { v.push((x.base.id.clone(), x.base.nome.clone(), x.base.icone.clone(), x.base.cor.clone(), x.papel.clone(), x.base.imagem.clone(), 0, 0)); }
            v
        })
    };
    let visiveis = move || {
        let termo = busca.get().trim().to_lowercase();
        let atual = cofre_atual.get();
        let tipo = filtro.get();
        let favs = favoritos.get();
        c.aberto.with(|a| a.itens.iter().filter(|i| {
            let tn = tipo_normal(i);
            let passa_tipo = match tipo { "fav" => favs.contains(&i.id), "login" | "cartao" | "documento" => tn == tipo, "compart" => a.compartilhados.iter().any(|x| x.base.id == i.cofre_id), _ => true };
            // Com um cofre aberto, a busca fica nele e nos sub-cofres dele; para buscar em tudo, "Todos os itens".
            let no_cofre = atual.as_deref().is_none_or(|id| i.cofre_id == id || (!termo.is_empty() && a.cofres.iter().any(|x| x.id == i.cofre_id && nucleo_cofre::pai_efetivo(&a.cofres, x) == Some(id))));
            passa_tipo && no_cofre
                && (termo.is_empty() || [i.texto("titulo"), i.texto("usuario"), i.texto("url"), resumo_do_item(&i.dados)].iter().any(|s| s.to_lowercase().contains(&termo)))
        }).cloned().collect::<Vec<_>>())
    };
    let contar = move |tipo: &'static str| {
        let favs = favoritos.get();
        c.aberto.with(|a| a.itens.iter().filter(|i| match tipo { "fav" => favs.contains(&i.id), "login" | "cartao" | "documento" => tipo_normal(i) == tipo, "compart" => a.compartilhados.iter().any(|x| x.base.id == i.cofre_id), _ => true }).count())
    };
    let papel_de = move |id: &str| c.aberto.with(|a| a.compartilhados.iter().find(|x| x.base.id == id).map(|x| x.papel.clone()).unwrap_or_else(|| "dono".into()));
    let pode_escrever = move |id: &str| papel_de(id) != "leitura";
    let nome_do_cofre = move |id: &str| todos_cofres().into_iter().find(|x| x.0 == id).map(|x| x.1).unwrap_or_default();

    let rotulo_busca = move || cofre_atual.get().map(|id| format!("Buscar em {}", nome_do_cofre(&id))).unwrap_or_else(|| "Buscar itens".into());

    let novo_item = move |tipo: &'static str| {
        novo_menu.set(false);
        let alvo = cofre_atual.get_untracked().filter(|id| pode_escrever(id)).or_else(|| todos_cofres().into_iter().find(|x| x.4 != "leitura").map(|x| x.0));
        let Some(cofre_id) = alvo else { return erro.set(Some("Nenhum cofre onde você possa guardar.".into())) };
        let dados = match tipo {
            "cartao" => serde_json::json!({ "titulo": "", "usuario": "", "senha": "", "url": "", "totp": "", "notas": "", "tipo": "cartao", "cartao": { "titular": "", "numero": "", "bandeira": "", "validade": "", "banco": "" } }),
            "documento" => serde_json::json!({ "titulo": "", "usuario": "", "senha": "", "url": "", "totp": "", "notas": "", "tipo": "documento", "documento": { "tipo": "cnh", "nome": "", "numero": "", "anexos": [] } }),
            _ => serde_json::json!({ "titulo": "", "usuario": "", "senha": "", "url": "", "totp": "", "notas": "" }),
        };
        form.set(Some(EdicaoDeItem { id: None, cofre_id, tipo: tipo.into(), dados }));
    };

    let copiar = move |valor: String, chave: String| {
        copiar_e_limpar(valor, move || {
            copiado.set(Some(chave.clone()));
            let k = chave.clone();
            set_timeout(move || { if copiado.get_untracked().as_deref() == Some(&k) { copiado.set(None) } }, std::time::Duration::from_millis(2500));
        });
    };
    let alternar = move |chave: String| revelados.update(|r| { if let Some(p) = r.iter().position(|x| *x == chave) { r.remove(p); } else { r.push(chave); } });

    // ----- presença: revelar e copiar cartão/documento pede a palavra-passe ou a digital de novo (vale 60 s)
    let exigir_presenca = move |depois: Callback<()>| {
        if js_sys::Date::now() < presenca_ate.get_untracked() { depois.run(()); } else { presenca_pedida.set(Some(depois)); }
    };
    let presenca_ok = move || {
        presenca_ate.set(js_sys::Date::now() + 60_000.0);
        if let Some(cb) = presenca_pedida.get_untracked() { presenca_pedida.set(None); cb.run(()); }
    };
    let senha_presenca = RwSignal::new(String::new());
    let erro_presenca = RwSignal::new(None::<String>);
    let confirmar_presenca_senha = move |_| {
        let s = senha_presenca.get_untracked();
        ocupado.set(true);
        spawn_local(async move {
            match c.conferir_senha(&s).await {
                Ok(()) => { senha_presenca.set(String::new()); erro_presenca.set(None); presenca_ok(); }
                Err(e) => erro_presenca.set(Some(mensagem_de(&e, "Não deu para conferir."))),
            }
            ocupado.set(false);
        });
    };
    let confirmar_presenca_digital = move |_| {
        ocupado.set(true);
        spawn_local(async move {
            match c.provar_presenca_com_digital().await {
                Ok(()) => { erro_presenca.set(None); presenca_ok(); }
                Err(e) => { let m = mensagem_de(&e, "Não deu para confirmar pela digital. Tente de novo ou use a palavra-passe."); erro_presenca.set(Some(m)); }
            }
            ocupado.set(false);
        });
    };

    // ----- apagar item (pede a palavra-passe ou a digital; 3 erros tranca)
    let senha_apagar = RwSignal::new(String::new());
    let erro_apagar = RwSignal::new(None::<String>);
    let erros_senha = RwSignal::new(0u32);
    let efetivar_apagar = move || {
        let Some(id) = apagar_item.get_untracked() else { return };
        spawn_local(async move {
            match c.apagar_item(&id).await {
                Ok(()) => { apagar_item.set(None); selecionado.set(None); }
                Err(e) => erro_apagar.set(Some(mensagem_de(&e, "Não foi possível apagar."))),
            }
            ocupado.set(false);
        });
    };
    let apagar_com_senha = move |_| {
        ocupado.set(true);
        erro_apagar.set(None);
        let s = senha_apagar.get_untracked();
        spawn_local(async move {
            match c.conferir_senha(&s).await {
                Ok(()) => { senha_apagar.set(String::new()); efetivar_apagar(); }
                Err(e) if e.codigo == "CHAVE_ERRADA" => {
                    erros_senha.update(|n| *n += 1);
                    senha_apagar.set(String::new());
                    if erros_senha.get_untracked() >= 3 { erros_senha.set(0); apagar_item.set(None); c.trancar(); erro.set(Some("Palavra-passe errada 3 vezes: o cofre foi trancado.".into())); }
                    else { erro_apagar.set(Some("Palavra-passe errada.".into())); }
                    ocupado.set(false);
                }
                Err(e) => { erro_apagar.set(Some(mensagem_de(&e, "Não deu para conferir."))); ocupado.set(false); }
            }
        });
    };
    let apagar_com_digital = move |_| {
        ocupado.set(true);
        erro_apagar.set(None);
        spawn_local(async move {
            match c.provar_presenca_com_digital().await {
                Ok(()) => efetivar_apagar(),
                Err(e) => { erro_apagar.set(Some(mensagem_de(&e, "Não deu para confirmar pela digital. Tente de novo ou use a palavra-passe.")).filter(|m| !m.is_empty())); ocupado.set(false); }
            }
        });
    };

    let quando_sincronizou = move || {
        agora.track();
        c.copia_em.get().map(|e| uteis::quando(&e, uteis::Formato::Hora)).unwrap_or_default()
    };

    // ----- detalhe do item
    let detalhe = move |i: ItemAberto| {
        let id = i.id.clone();
        let tipo = i.texto("tipo");
        let escreve = pode_escrever(&i.cofre_id);
        let linha = move |rotulo: &'static str, valor: String, chave: String, secreto: bool, mono: bool| {
            let (k, v, k2, v2) = (chave.clone(), valor.clone(), chave.clone(), valor.clone());
            let mostrar = move || !secreto || revelados.get().contains(&k);
            let (kc, vc) = (chave.clone(), valor.clone());
            view! {
                <div class="linha copiavel" title="Clique para copiar" on:click=move |e| if clique_no_campo(&e) { copiar(vc.clone(), kc.clone()) }>
                    <div class="meio">
                        <p class="peq">{rotulo}</p>
                        <p class=if mono { "mono" } else { "" }>{move || if mostrar() { v.clone() } else { "••••••••••••".to_string() }}</p>
                    </div>
                    {secreto.then(|| { let k3 = k2.clone(); view! { <button type="button" class="mini" on:click=move |_| alternar(k3.clone())>{let k4 = k2.clone(); move || if revelados.get().contains(&k4) { "Esconder" } else { "Mostrar" }}</button> } })}
                    <Show when={let k5 = chave.clone(); move || copiado.get().as_deref() == Some(&k5)}><span class="ok peq">"copiado"</span></Show>
                    <button type="button" class="mini" on:click={let k6 = chave.clone(); move |_| copiar(v2.clone(), k6.clone())}>"Copiar"</button>
                </div>
            }
        };
        let corpo = if tipo == "cartao" || tipo == "documento" {
            let sens_key = format!("{id}:sens");
            let sk = sens_key.clone();
            let sk2 = sens_key.clone();
            let d = i.dados.clone();
            let id_a = id.clone();
            view! {
                <div class="lista">
                    <div class="linha"><div class="meio"><p class="peq">"Resumo"</p><p>{resumo_do_item(&d)}</p></div>
                        <button type="button" class="mini" on:click=move |_| {
                            let sk3 = sk.clone();
                            if revelados.get_untracked().contains(&sk3) { alternar(sk3); } else {
                                exigir_presenca(Callback::new(move |_| {
                                    let sk4 = sk3.clone();
                                    revelados.update(|r| r.push(sk4.clone()));
                                    set_timeout(move || revelados.update(|r| r.retain(|x| *x != sk4)), std::time::Duration::from_secs(20));
                                }));
                            }
                        }>{move || if revelados.get().contains(&sk2) { "Esconder" } else { "Revelar" }}</button></div>
                    {let d2 = d.clone(); let sk5 = sens_key.clone(); move || {
                        revelados.get().contains(&sk5).then(|| sensivel(&d2, &id_a, copiar, copiado))
                    }}
                </div>
            }.into_any()
        } else {
            let totp_txt = i.texto("totp");
            let url = i.texto("url");
            let notas = i.texto("notas");
            let senha = i.texto("senha");
            let campos: Vec<Value> = i.dados.get("campos").and_then(|c| c.as_array()).cloned().unwrap_or_default();
            let entrada = i.dados.get("entrada").filter(|e| e.is_object()).cloned();
            view! {
                <div class="lista">
                    {(!i.texto("usuario").is_empty()).then(|| linha("Usuário / e-mail", i.texto("usuario"), format!("{id}:u"), false, false))}
                    {(!senha.is_empty()).then(|| { let (rot, cor) = forca_da_senha(&senha); let (vs, ks) = (senha.clone(), format!("{id}:s")); view! { {linha("Senha", senha.clone(), format!("{id}:s"), true, true)} <p class="peq linha-extra" title="Clique para copiar" on:click=move |e| if clique_no_campo(&e) { copiar(vs.clone(), ks.clone()) } style=format!("padding:0 12px 8px;color:{cor}")>"Força: "{rot}</p> } })}
                    {(!totp_txt.is_empty()).then(|| { let tt = totp_txt.clone(); let idt = id.clone(); view! {
                        {move || match codigo_de(&tt, agora.get()) {
                            Some((cod, resta)) => { let cod2 = cod.clone(); let idk = format!("{idt}:t"); let idk2 = idk.clone(); let (cc, kc) = (cod.clone(), idk.clone()); view! {
                                <div class="linha copiavel" title="Clique para copiar" on:click=move |e| if clique_no_campo(&e) { copiar(cc.clone(), kc.clone()) }><div class="meio"><p class="peq">"Código 2FA"</p><p class="mono grande">{cod}<span class="peq">" "{resta}"s"</span></p></div>{anel(resta)}
                                <Show when=move || copiado.get().as_deref() == Some(&idk2)><span class="ok peq">"copiado"</span></Show>
                                <button type="button" class="mini" on:click=move |_| copiar(cod2.clone(), idk.clone())>"Copiar"</button></div> }.into_any() }
                            None => view! { <div class="linha"><p class="peq erro esq">"A chave do 2FA deste item está inválida."</p></div> }.into_any(),
                        }}
                    } })}
                    {url_http(&url).then(|| { let (v, k, k2) = (url.clone(), format!("{id}:l"), format!("{id}:l")); view! { <div class="linha copiavel" title="Clique para copiar" on:click=move |e| if clique_no_campo(&e) { copiar(v.clone(), k.clone()) }><div class="meio"><p class="peq">"Site"</p><a href=url.clone() target="_blank" rel="noopener noreferrer">{url.clone()}</a></div>
                        <Show when=move || copiado.get().as_deref() == Some(&k2)><span class="ok peq">"copiado"</span></Show></div> } })}
                    {(!notas.is_empty()).then(|| { let (v, k, k2) = (notas.clone(), format!("{id}:n"), format!("{id}:n")); view! { <div class="linha copiavel" title="Clique para copiar" on:click=move |e| if clique_no_campo(&e) { copiar(v.clone(), k.clone()) }><div class="meio"><p class="peq">"Notas"</p><p class="texto-quebra">{notas.clone()}</p></div>
                        <Show when=move || copiado.get().as_deref() == Some(&k2)><span class="ok peq">"copiado"</span></Show></div> } })}
                    {campos.into_iter().enumerate().map(|(n, f)| { let secreto = f.get("secreto") == Some(&Value::Bool(true)); linha(Box::leak(t(&f, "rotulo").into_boxed_str()), t(&f, "valor"), format!("{id}:c{n}"), secreto, false) }).collect_view()}
                    {entrada.map(|e| view! { <div class="linha"><div class="meio"><p class="peq">"Entrada pelo cofre"</p><p>{t(&e, "app_nome")}" · "{t(&e, "conta")}</p></div></div> })}
                </div>
            }.into_any()
        };
        let (id1, id2, id3, id4) = (id.clone(), id.clone(), id.clone(), id.clone());
        let cofre_do_item = i.cofre_id.clone();
        let (d_edit, tipo_edit) = (i.dados.clone(), if tipo.is_empty() { "login".to_string() } else { tipo.clone() });
        let titulo_item = i.texto("titulo");
        let cofre_txt = nome_do_cofre(&i.cofre_id);
        let id_fav = id.clone();
        let id_fav2 = id.clone();
        let tipo_ico = tipo_normal(&i);
        let tipo_rot = rotulo_do_tipo(&tipo_ico);
        view! {
            <div class="detalhe">
                <div class="detalhe-topo">
                    <button type="button" class="voltar-lista icone-btn" aria-label="Voltar para a lista" on:click=move |_| selecionado.set(None)>{icone("voltar")}</button>
                    {ico_item(&i, true)}
                    <div class="meio"><h2 class="detalhe-titulo">{titulo_item.clone()}</h2><p class="peq">{cofre_txt}" · "{tipo_rot}</p></div>
                    <button type="button" class=move || if favoritos.get().contains(&id_fav) { "icone-btn fav ligado" } else { "icone-btn fav" } aria-label="Favorito" aria-pressed=move || favoritos.get().contains(&id_fav2).to_string() title="Favorito" on:click={let k = id.clone(); move |_| alternar_favorito(k.clone())}>{icone("estrela")}</button>
                </div>
                <div class="acoes esq-acoes">
                    {escreve.then(|| { let cid = cofre_do_item.clone(); view! { <button type="button" class="mini" on:click=move |_| form.set(Some(EdicaoDeItem { id: Some(id1.clone()), cofre_id: cid.clone(), tipo: tipo_edit.clone(), dados: d_edit.clone() }))>{icone("editar")}"Editar"</button> } })}
                    {(escreve && !c.offline.get_untracked()).then(|| view! { <button type="button" class="mini" on:click=move |_| mover_item.set(Some(id2.clone()))>{icone("mover")}"Mover"</button> })}
                    {(tipo.is_empty() || tipo == "login").then(|| view! { <button type="button" class="mini" on:click=move |_| enviar_item.set(Some(id3.clone()))>{icone("enviar")}"Enviar por link"</button> })}
                    {(modo == Modo::Painel && super::entrada_item::pode_logar_no_app(&i)).then(|| app_do_item(&i)).flatten().map(|aid| { let it = i.clone(); view! { <button type="button" class="mini" id="logar-no-app" disabled=move || logando_app.get() on:click=move |_| { let it = it.clone(); logando_app.set(true); erro.set(None); spawn_local(async move { match super::entrada_item::logar_no_app(c, &it, aid).await { Ok(u) => { if let Some(w) = web_sys::window() { let _ = w.location().assign(&u); } } Err(e) => erro.set(Some(mensagem_de(&e, "Não deu para logar no app com este item."))) } logando_app.set(false); }); }>"Entrar no app"</button> } })}
                    {escreve.then(|| view! { <button type="button" class="mini perigo-txt" on:click=move |_| { senha_apagar.set(String::new()); erro_apagar.set(None); apagar_item.set(Some(id4.clone())); }>{icone("lixeira")}"Apagar"</button> })}
                </div>
                {corpo}
            </div>
        }
    };

    view! {
        <div class="cofre">
        {move || if carregando.get() { view! { <div class="centro"><p class="sub">"Carregando o cofre…"</p></div> }.into_any() }
        else if let Some(kit) = kit_mostrado.get() {
            // kit de recuperação: mostrado UMA vez
            let kit2 = kit.clone();
            view! {
                <div class="centro"><div class="cartao cartao-lista">
                    <div class="selo-icone">{icone("cofre")}</div><h1>"Kit de recuperação"</h1>
                    <p class="sub">"Se esquecer a palavra-passe, só este kit abre o cofre. Guarde fora do computador (papel, outro cofre). Ele não aparece de novo."</p>
                    <p class="mono grande" id="kit-texto">{kit}</p>
                    <button type="button" class="sec" on:click=move |_| copiar(kit2.clone(), "kit".into())>"Copiar o kit"</button>
                    <label class="marca"><input type="checkbox" id="kit-guardei" prop:checked=move || kit_guardado.get() on:change=move |ev| kit_guardado.set(event_target_checked(&ev)) /><span>"Guardei o kit em lugar seguro."</span></label>
                    <button type="button" id="kit-continuar" disabled=move || !kit_guardado.get() on:click=move |_| { kit_mostrado.set(None); kit_guardado.set(false); }>"Continuar"</button>
                </div></div>
            }.into_any()
        }
        else if !c.existe() {
            view! {
                <div class="centro"><div class="cartao cartao-lista" id="cofre-criar">
                    <div class="selo-icone">{icone("cofre")}</div><h1>"Criar o seu cofre"</h1>
                    <p class="sub">"As senhas são cifradas aqui, no seu navegador, com a palavra-passe abaixo. O servidor só guarda texto cifrado: nem o hub consegue ler."</p>
                    <label for="pp">"Palavra-passe do cofre (mínimo 12 caracteres)"</label>
                    <input id="pp" type="password" autocomplete="new-password" prop:value=move || palavra.get() on:input=move |ev| palavra.set(event_target_value(&ev)) />
                    <Show when=move || { let n = palavra.get().chars().count(); n > 0 && n < 12 }><p class="peq">"Curta demais: use 12 ou mais."</p></Show>
                    <label for="pp2">"Repita a palavra-passe"</label>
                    <input id="pp2" type="password" autocomplete="new-password" prop:value=move || confirmacao.get() on:input=move |ev| confirmacao.set(event_target_value(&ev)) />
                    <button type="button" id="cofre-criar-ok" disabled=move || ocupado.get() on:click=criar>{move || if ocupado.get() { "Criando o cofre…" } else { "Criar o cofre" }}</button>
                    <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                </div></div>
            }.into_any()
        }
        else if !c.esta_aberto() {
            view! {
                <div class="centro"><div class="cartao cartao-lista" id="cofre-trancado">
                    <div class="selo-icone">{icone("cofre")}</div><h1>"Cofre trancado"</h1>
                    <Show when=move || ocupado.get()><p class="sub">"Abrindo o cofre…"</p></Show>
                    <Show when=move || c.tem_digital() && super::prf::suportada() && !usar_kit.get()>
                        <button type="button" id="cofre-digital" disabled=move || ocupado.get() on:click=abrir_digital>"Abrir com a digital"</button>
                    </Show>
                    <Show when=move || !usar_kit.get() fallback=move || view! {
                        <label for="kit">"Kit de recuperação"</label>
                        <input id="kit" autocomplete="off" prop:value=move || kit_digitado.get() on:input=move |ev| kit_digitado.set(event_target_value(&ev)) />
                    }>
                        <label for="pp">"Palavra-passe do cofre"</label>
                        <input id="pp" type="password" autocomplete="current-password" prop:value=move || palavra.get() on:input=move |ev| palavra.set(event_target_value(&ev))
                            on:keydown=move |ev| if ev.key() == "Enter" { abrir(()) } />
                    </Show>
                    <button type="button" id="cofre-abrir" disabled=move || ocupado.get() on:click=move |_| abrir(())>{move || if ocupado.get() { "Abrindo o cofre…" } else { "Abrir o cofre" }}</button>
                    <button type="button" class="sec" on:click=move |_| { usar_kit.update(|u| *u = !*u); erro.set(None); }>{move || if usar_kit.get() { "Usar a palavra-passe" } else { "Esqueci a palavra-passe (usar o kit)" }}</button>
                    <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || { let e = erro.get().unwrap_or_default(); if usar_kit.get() && e == "Palavra-passe errada." { "Kit de recuperação errado.".to_string() } else { e } }}</p></Show>
                    {(modo == Modo::Usuario).then(|| view! { <button type="button" class="sec" on:click=move |_| if let Some(s) = ao_sair { s.run(()) }>"Sair"</button> })}
                </div></div>
            }.into_any()
        }
        else if pedir_nova_senha.get() {
            view! {
                <div class="centro"><div class="cartao cartao-lista" id="cofre-nova-senha">
                    <div class="selo-icone">{icone("cofre")}</div><h1>"Defina uma palavra-passe nova"</h1>
                    <p class="sub">"Você abriu pelo kit. Escolha uma palavra-passe nova para o cofre (mínimo 12 caracteres)."</p>
                    <label for="pp">"Palavra-passe nova"</label>
                    <input id="pp" type="password" autocomplete="new-password" prop:value=move || palavra.get() on:input=move |ev| palavra.set(event_target_value(&ev)) />
                    <label for="pp2">"Repita"</label>
                    <input id="pp2" type="password" autocomplete="new-password" prop:value=move || confirmacao.get() on:input=move |ev| confirmacao.set(event_target_value(&ev)) />
                    <button type="button" disabled=move || ocupado.get() on:click=definir_nova_senha>"Trocar a palavra-passe"</button>
                    <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                </div></div>
            }.into_any()
        }
        else {
            let cat = move |chave: &'static str, rot: &'static str, ic: &'static str| view! {
                <button type="button" class=move || if filtro.get() == chave && (chave != "todos" || cofre_atual.get().is_none()) { "nav-item ativo" } else { "nav-item" }
                    on:click=move |_| { filtro.set(chave); if chave == "todos" { cofre_atual.set(None); } menu.set(false); }>
                    {icone(ic)}<span>{rot}</span><span class="contagem">{move || contar(chave)}</span>
                </button>
            };
            let titulo_lista = move || match (cofre_atual.get(), filtro.get()) {
                (Some(id), _) => nome_do_cofre(&id),
                (None, "fav") => "Favoritos".to_string(),
                (None, "login") => "Logins".to_string(),
                (None, "cartao") => "Cartões".to_string(),
                (None, "documento") => "Documentos".to_string(),
                (None, "compart") => "Compartilhados".to_string(),
                _ => "Todos os itens".to_string(),
            };
            let tem_sel = Memo::new(move |_| selecionado.get().is_some_and(|id| c.aberto.with(|a| a.itens.iter().any(|i| i.id == id))));
            view! {
                <div class=move || { let mut c = String::from("cofre-app"); if menu.get() { c.push_str(" menu-aberto"); } if arrastando.get() { c.push_str(" arrastando"); } c } style=move || larg.with(|l| format!("--w-lateral:{}px;--w-lista:{}px", l.0, l.1))>
                <div class="cofre-alca alca-lateral" id="alca-lateral" role="separator" aria-orientation="vertical" tabindex="0" aria-label="Largura da barra de cofres (setas do teclado; duplo clique restaura)" title="Arraste para mudar a largura · duplo clique restaura"
                    aria-valuemin="200" aria-valuemax="420" aria-valuenow=move || larg.with(|l| l.0.round().to_string())
                    on:pointerdown=move |ev| comecar_arrasto(0, ev) on:dblclick=move |_| ajustar(0, LARG_PADRAO.0) on:keydown=move |ev| tecla_alca(0, ev)></div>
                <div class="cofre-alca alca-lista" id="alca-lista" role="separator" aria-orientation="vertical" tabindex="0" aria-label="Largura da lista de itens (setas do teclado; duplo clique restaura)" title="Arraste para mudar a largura · duplo clique restaura"
                    aria-valuemin="280" aria-valuemax="680" aria-valuenow=move || larg.with(|l| l.1.round().to_string())
                    on:pointerdown=move |ev| comecar_arrasto(1, ev) on:dblclick=move |_| ajustar(1, LARG_PADRAO.1) on:keydown=move |ev| tecla_alca(1, ev)></div>
                <aside class="cofre-lateral" aria-label="Menu do cofre">
                    <div class="marca-lateral"><img class="marca-img" src="/favicon.svg" alt="" /><div><span>"Cofre"</span>
                        <small class="peq">{move || if c.offline.get() { format!("Sem internet · cópia de {}", quando_sincronizou()) } else if !quando_sincronizou().is_empty() { format!("Sincronizado {}", quando_sincronizou()) } else { String::new() }}</small></div></div>
                    <nav class=move || if ordenando.get() { "nav ordenando" } else { "nav" } aria-label="Cofres e categorias">
                        <div class="nav-titulo-linha"><p class="nav-titulo">"Cofres"</p>
                            <button type="button" class="nav-ordenar" id="cofres-ordenar" aria-pressed=move || ordenando.get().to_string() aria-label=move || if ordenando.get() { "Concluir a ordem dos cofres" } else { "Ordenar os cofres" } title=move || if ordenando.get() { "Concluir" } else { "Ordenar os cofres" } disabled=move || c.offline.get() on:click=move |_| ordenando.update(|o| *o = !*o)>{move || if ordenando.get() { view! { <span>"Concluir"</span> }.into_any() } else { view! { {icone("ordenar")}<span>"Ordenar"</span> }.into_any() }}</button></div>
                        <Show when=move || erro_ordem.get().is_some()><p class="erro" role="alert">{move || erro_ordem.get().unwrap_or_default()}</p></Show>
                        {move || {
                            let algum_pai = linhas_cofres().iter().any(|l| l.7 > 0);
                            linhas_cofres().into_iter().map(|(id, nome, icone_c, cor, papel, imagem_c, nivel, filhos)| {
                            let id2 = id.clone();
                            let id3 = id.clone();
                            let id5 = id.clone();
                            let id6 = id.clone();
                            let id_ord = id.clone();
                            let n = c.aberto.with(|a| a.itens.iter().filter(|i| i.cofre_id == id).count());
                            let compart = papel != "dono";
                            let icone_vista = match imagem_c { Some(i) => view! { <img class="ico-img" src=i alt="" /> }.into_any(), None => view! { {emoji_do_cofre(icone_c.as_deref())} }.into_any() };
                            let cor = cor_do_cofre(cor.as_deref());
                            let seta = if filhos > 0 {
                                view! { <button type="button" class="chip-seta" aria-label=move || if recolhidos.with(|r| r.contains(&id5)) { "Mostrar os sub-cofres" } else { "Esconder os sub-cofres" } aria-expanded=move || (!recolhidos.with(|r| r.contains(&id6))).to_string() on:click={ let id = id.clone(); move |_| recolhidos.update(|r| { if let Some(p) = r.iter().position(|x| *x == id) { r.remove(p); } else { r.push(id.clone()); } })}>{icone("seta")}</button> }.into_any()
                            } else if algum_pai && nivel == 0 { view! { <span class="chip-seta vazio" aria-hidden="true"></span> }.into_any() } else { ().into_any() };
                            view! { <div class=if nivel == 1 { "chip-linha subcofre" } else { "chip-linha" } style=format!("--c:{cor}")>
                                {seta}
                                <button type="button" class=move || if cofre_atual.get().as_deref() == Some(&id2) { "chip ativo" } else { "chip" } style=format!("--c:{cor}") on:click=move |_| { cofre_atual.set(Some(id3.clone())); menu.set(false); }>
                                <span class="ico-cofre" aria-hidden="true">{icone_vista}</span><span class="chip-nome">{nome}</span>{compart.then(|| view! { <span class="selo azul">{papel.clone()}</span> })}<span class="contagem">{n}</span></button>
                                {(!compart && ordenando.get()).then(|| { let (u, d) = (id_ord.clone(), id_ord.clone()); view! { <span class="ordem-botoes">
                                    <button type="button" class="chip-editar chip-ordem" aria-label="Subir" title="Subir" on:click=move |_| { let u = u.clone(); rodar(ocupado_ordem, erro_ordem, "Não foi possível reordenar.", async move { c.mover_cofre(&u, -1).await }) }>"▲"</button>
                                    <button type="button" class="chip-editar chip-ordem" aria-label="Descer" title="Descer" on:click=move |_| { let d = d.clone(); rodar(ocupado_ordem, erro_ordem, "Não foi possível reordenar.", async move { c.mover_cofre(&d, 1).await }) }>"▼"</button></span> } })}
                                </div> }
                        }).collect_view() }}
                        <button type="button" class="chip novo" id="novo-cofre" disabled=move || c.offline.get() on:click=move |_| { pai_novo.set(None); editor_cofre.set(Some(None)); }><span class="ico-cofre" aria-hidden="true">{icone("mais")}</span><span class="chip-nome">"+ Novo cofre"</span></button>
                        <p class="nav-titulo">"Categorias"</p>
                        {cat("todos", "Todos os itens", "todos")}
                        {cat("fav", "Favoritos", "estrela")}
                        {cat("login", "Logins", "login")}
                        {cat("cartao", "Cartões", "cartao")}
                        {cat("documento", "Documentos", "documento")}
                        {cat("compart", "Compartilhados", "compart")}
                    </nav>
                    <div class="nav nav-rodape">
                        <button type="button" class="nav-item" id="cofre-mais" aria-haspopup="menu" aria-expanded=move || mostrar_mais.get().to_string() on:click=move |_| { novo_menu.set(false); mostrar_mais.update(|m| *m = !*m) }>{icone("config")}<span>"Configurações"</span></button>
                        <button type="button" class="nav-item" disabled=move || c.sincronizando.get() on:click=move |_| { spawn_local(async move { if let Err(e) = c.sincronizar().await { erro.set(Some(mensagem_de(&e, "Não foi possível sincronizar agora."))); } }); }>{icone("sinc")}<span>{move || if c.sincronizando.get() { "Sincronizando…" } else { "Sincronizar" }}</span></button>
                        {(modo == Modo::Painel).then(|| view! { <a class="nav-item" href="/dashboard">{icone("voltar")}<span>"Painel"</span></a> })}
                        <button type="button" class="nav-item nav-trancar" id="cofre-trancar" on:click=trancar>{icone("cofre")}<span>"Trancar"</span></button>
                    </div>
                </aside>
                <div class="cofre-veu" on:click=move |_| menu.set(false)></div>
                <Show when=move || mostrar_mais.get()>
                    <div class="mais-menu" role="menu">
                        <button type="button" class="item-botao" id="mais-digitais" on:click=move |_| { mostrar_mais.set(false); mostrar_digitais.set(true); }>"Digitais deste cofre"</button>
                        <button type="button" class="item-botao" id="mais-aparelhos" on:click=move |_| { mostrar_mais.set(false); mostrar_aparelhos.set(true); }>"Máquinas e extensões (hub-pass)"</button>
                        <button type="button" class="item-botao" id="mais-senha" on:click=move |_| { mostrar_mais.set(false); mostrar_senha_nova.set(true); }>"Trocar a palavra-passe"</button>
                        <label>"Trancar sozinho depois de"</label>
                        <select id="tranca-min" on:change=move |ev| { let n = event_target_value(&ev).parse().unwrap_or(5); c.tranca_min.set(n); local::gravar_tempo_tranca(n); }>
                            {local::TEMPOS_TRANCA_MIN.iter().map(|m| { let m = *m; view! { <option value=m.to_string() selected=move || c.tranca_min.get() == m>{if m >= 60 { format!("{} h", m / 60) } else { format!("{m} min") }}</option> } }).collect_view()}
                        </select>
                        {(modo == Modo::Usuario).then(|| view! { <button type="button" class="item-botao perigo-txt" on:click=move |_| { c.trancar(); if let Some(s) = ao_sair { s.run(()) } }>"Sair da conta"</button> })}
                    </div>
                </Show>

                <section class="cofre-lista-col" aria-label="Itens">
                    <div class="lista-topo">
                        <button type="button" class="icone-btn menu-btn" aria-label="Abrir o menu" on:click=move |_| menu.update(|m| *m = !*m)>{icone("menu")}</button>
                        <div class="campo-busca">{icone("busca")}
                            <input class="busca" id="cofre-busca" type="search" placeholder=rotulo_busca aria-label=rotulo_busca aria-keyshortcuts="/" prop:value=move || busca.get() on:input=move |ev| busca.set(event_target_value(&ev)) />
                            <kbd class="atalho" aria-hidden="true">"/"</kbd></div>
                        <div class="menu-novo">
                            <button type="button" id="novo-item" aria-haspopup="menu" aria-expanded=move || novo_menu.get().to_string() disabled=move || c.offline.get() on:click=move |_| { mostrar_mais.set(false); novo_menu.update(|m| *m = !*m) }>"+ Novo item"</button>
                            <Show when=move || novo_menu.get()><div class="menu-flutuante" role="menu">
                                <button type="button" class="item-botao" id="novo-login" on:click=move |_| novo_item("login")>{icone("login")}"Login"</button>
                                <button type="button" class="item-botao" id="novo-cartao" on:click=move |_| novo_item("cartao")>{icone("cartao")}"Cartão"</button>
                                <button type="button" class="item-botao" id="novo-documento" on:click=move |_| novo_item("documento")>{icone("documento")}"Documento"</button>
                            </div></Show>
                        </div>
                    </div>
                    <div class="lista-cab">
                        <div class="lista-nome">
                            {move || cofre_atual.get().and_then(|id| todos_cofres().into_iter().find(|x| x.0 == id)).map(|(_, _, ic, co, _, im)| {
                                let cor = cor_do_cofre(co.as_deref());
                                let vista = match im { Some(i) => view! { <img class="ico-img" src=i alt="" /> }.into_any(), None => view! { {emoji_do_cofre(ic.as_deref())} }.into_any() };
                                view! { <span class="ico-cofre" aria-hidden="true" style=format!("--c:{cor}")>{vista}</span> }
                            })}
                            <div><h2>{titulo_lista}</h2><p class="peq">{move || { let n = visiveis().len(); format!("{n} {}", if n == 1 { "item" } else { "itens" }) }}</p></div>
                        </div>
                        {move || cofre_atual.get().map(|id| {
                            let proprio = c.aberto.with(|a| a.cofres.iter().any(|x| x.id == id));
                            let (i1, i2, i3) = (id.clone(), id.clone(), id.clone());
                            let raiz = proprio && c.aberto.with(|a| a.cofres.iter().find(|x| x.id == id).is_some_and(|x| nucleo_cofre::pai_efetivo(&a.cofres, x).is_none()));
                            view! { <div class="acoes">
                                {proprio.then(|| view! { <button type="button" class="mini" on:click=move |_| editor_cofre.set(Some(Some(i1.clone())))>{icone("editar")}"Editar o cofre"</button> })}
                                {raiz.then(|| view! { <button type="button" class="mini" id="cofre-novo-sub" on:click=move |_| { pai_novo.set(Some(i3.clone())); editor_cofre.set(Some(None)); }>{icone("mais")}"Sub-cofre"</button> })}
                                <button type="button" class="mini" id="cofre-compartilhar" on:click=move |_| compartilhar_cofre.set(Some(i2.clone()))>{icone("compart")}{if proprio { "Compartilhar" } else { "Sobre este cofre" }}</button>
                            </div> }
                        })}
                    </div>
                    {move || cofre_atual.get().map(|id| {
                        let subs: Vec<(String, String, Option<String>, Option<String>, Option<String>, usize)> = c.aberto.with(|a| a.cofres.iter().filter(|x| nucleo_cofre::pai_efetivo(&a.cofres, x) == Some(id.as_str())).map(|x| (x.id.clone(), x.nome.clone(), x.icone.clone(), x.cor.clone(), x.imagem.clone(), a.itens.iter().filter(|i| i.cofre_id == x.id).count())).collect());
                        (!subs.is_empty()).then(|| view! { <div class="sub-atalhos" aria-label="Sub-cofres deste cofre" role="group">
                            {subs.into_iter().map(|(sid, nome, ic, co, im, n)| {
                                let cor = cor_do_cofre(co.as_deref());
                                let vista = match im { Some(i) => view! { <img class="ico-img" src=i alt="" /> }.into_any(), None => view! { {emoji_do_cofre(ic.as_deref())} }.into_any() };
                                view! { <button type="button" class="sub-atalho" style=format!("--c:{cor}") on:click=move |_| cofre_atual.set(Some(sid.clone()))><span class="ico-cofre" aria-hidden="true">{vista}</span><span>{nome}</span><span class="contagem">{n}</span></button> }
                            }).collect_view()}
                        </div> })
                    })}
                <Show when=move || erro.get().is_some()><p class="erro esq" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                <Show when=move || c.aberto.with(|a| a.ilegiveis > 0)><p class="aviso">{move || format!("{} registro(s) não abriram (corrompidos ou mexidos no servidor).", c.aberto.with(|a| a.ilegiveis))}</p></Show>
                {move || c.aberto.with(|a| a.nao_verificados.clone()).into_iter().map(|n| {
                    let dono = n.dono.clone();
                    view! {
                        <div class="aviso" id="cofre-nao-verificado">
                            <b>{format!("Um cofre de {} não foi aberto.", n.dono_nome.clone().unwrap_or_else(|| "outra conta".into()))}</b>
                            {if n.motivo == "codigo" { view! {
                                <p>"O código de verificação do dono mudou desde que você o fixou. Confira com a pessoa por outro canal: novo "<span class="mono">{n.codigo_novo.clone().unwrap_or_default()}</span>", fixado "<span class="mono">{n.codigo_fixado.clone().unwrap_or_default()}</span>"."</p>
                                <button type="button" class="mini" on:click=move |_| { let d = dono.clone(); spawn_local(async move { let _ = c.confiar_no_codigo_novo(&d).await; }); }>"Confio no código novo"</button>
                            }.into_any() } else { view! { <p>"O selo não autentica o remetente: o cofre fica fechado."</p> }.into_any() }}
                        </div>
                    }
                }).collect_view()}

                    <div class="lista lista-itens" id="cofre-itens">
                        <Show when=move || visiveis().is_empty()><div class="vazio">{icone("cofre")}<p><b>{move || if busca.get().is_empty() { "Nenhum item aqui ainda." } else { "Nada encontrado." }}</b></p><p class="sub">{move || if busca.get().is_empty() { "Use + Novo item para guardar um login, um cartão ou um documento." } else if cofre_atual.get().is_some() { "A busca olha só o cofre aberto. Para procurar em todos, escolha Todos os itens." } else { "Tente outra palavra ou limpe a busca." }}</p></div></Show>
                        <For each=visiveis key=|i| format!("{}{}", i.id, i.atualizado_em) children=move |i| {
                            let id = i.id.clone();
                            let (id2, id3, id4) = (id.clone(), id.clone(), id.clone());
                            let titulo = i.texto("titulo");
                            let tipo = tipo_normal(&i);
                            let cofre_nome = nome_do_cofre(&i.cofre_id);
                            let resumo = resumo_do_item(&i.dados);
                            let ico = ico_item(&i, false);
                            view! {
                                <div class=move || if selecionado.get().as_deref() == Some(&id3) { "item-linha selecionado" } else { "item-linha" }>
                                    <button type="button" class="item-botao" id=format!("item-{id}") on:click=move |_| selecionado.set(Some(id2.clone()))>
                                        {ico}<span class="meio"><b>{titulo}</b><span class="peq">{resumo}</span></span>
                                        <Show when=move || favoritos.get().contains(&id4)><span class="estrela-mini" aria-label="Favorito">{icone("estrela")}</span></Show>
                                        <span class="selo">{cofre_nome}</span>
                                    </button>
                                </div>
                            }
                        } />
                    </div>
                </section>

                <section class=move || if tem_sel.get() { "cofre-detalhe-col aberto" } else { "cofre-detalhe-col" } aria-label="Detalhe do item">
                    {move || match selecionado.get().and_then(|id| c.aberto.with(|a| a.itens.iter().find(|i| i.id == id).cloned())) {
                        Some(i) => detalhe(i).into_any(),
                        None => view! { <div class="vazio grande">{icone("cofre")}<p><b>"Selecione um item"</b></p><p class="sub">"Os detalhes, o código 2FA e as ações aparecem aqui."</p></div> }.into_any(),
                    }}
                </section>
                </div>
            }.into_any()
        }}

        // ----- folhas
        {move || form.get().map(|e| view! { <FormularioItem edicao=e ao_fechar=Callback::new(move |_| form.set(None)) /> })}
        {move || editor_cofre.get().map(|id| view! { <EditorDeCofre id=id pai_inicial=pai_novo.get_untracked() ao_fechar=Callback::new(move |_| { if let Some(p) = pai_novo.get_untracked() { recolhidos.update(|r| r.retain(|x| *x != p)); } pai_novo.set(None); editor_cofre.set(None); }) ao_apagado=Callback::new(move |_| cofre_atual.set(None)) /> })}
        {move || mostrar_digitais.get().then(|| view! { <Digitais ao_fechar=Callback::new(move |_| mostrar_digitais.set(false)) /> })}
        {move || mostrar_aparelhos.get().then(|| view! { <Aparelhos codigo=aprovar_codigo.clone() ao_fechar=Callback::new(move |_| mostrar_aparelhos.set(false)) /> })}
        {move || mostrar_senha_nova.get().then(|| view! { <NovaSenha ao_fechar=Callback::new(move |_| mostrar_senha_nova.set(false)) /> })}
        {move || compartilhar_cofre.get().map(|id| view! { <Compartilhar cofre_id=id ao_fechar=Callback::new(move |_| compartilhar_cofre.set(None)) /> })}
        {move || enviar_item.get().and_then(|id| c.aberto.with(|a| a.itens.iter().find(|i| i.id == id).cloned())).map(|i| view! { <Enviar item=i ao_fechar=Callback::new(move |_| enviar_item.set(None)) /> })}
        {move || mover_item.get().map(|id| {
            let destinos: Vec<(String, String)> = todos_cofres().into_iter().filter(|x| x.4 != "leitura").map(|x| (x.0, x.1)).collect();
            let origem = c.aberto.with(|a| a.itens.iter().find(|i| i.id == id).map(|i| i.cofre_id.clone())).unwrap_or_default();
            let dados = c.aberto.with(|a| a.itens.iter().find(|i| i.id == id).map(|i| i.dados.clone())).unwrap_or(Value::Null);
            view! { <Folha titulo=Signal::derive(|| "Mover para outro cofre".to_string()) ao_fechar=Callback::new(move |_| mover_item.set(None))>
                <div class="lista">{destinos.into_iter().filter(|d| d.0 != origem).map(|(did, dn)| { let (id, dados) = (id.clone(), dados.clone()); view! {
                    <button type="button" class="item-botao" on:click=move |_| { let (id, did, dados) = (id.clone(), did.clone(), dados.clone());
                        spawn_local(async move { match c.salvar_item(&did, &dados, Some(&id), None).await { Ok(_) => mover_item.set(None), Err(e) => erro.set(Some(mensagem_de(&e, "Não foi possível mover."))) } }); }>{dn}</button> } }).collect_view()}</div>
            </Folha> }
        })}
        {move || apagar_item.get().map(|_| view! {
            <Folha titulo=Signal::derive(|| "Apagar este item?".to_string()) ao_fechar=Callback::new(move |_| apagar_item.set(None))>
                <p class="sub texto-quebra">"Não dá para desfazer. Confirme que é você."</p>
                <Show when=move || c.tem_digital() && super::prf::suportada()><button type="button" class="sec" id="apagar-digital" disabled=move || ocupado.get() on:click=apagar_com_digital>"Confirmar com a digital"</button></Show>
                <label for="pp-apagar">"Palavra-passe do cofre"</label>
                <input id="pp-apagar" type="password" autocomplete="current-password" prop:value=move || senha_apagar.get() on:input=move |ev| senha_apagar.set(event_target_value(&ev)) />
                <Show when=move || erro_apagar.get().is_some()><p class="erro" role="alert">{move || erro_apagar.get().unwrap_or_default()}</p></Show>
                <button type="button" class="perigo" id="apagar-confirmar" disabled=move || ocupado.get() || senha_apagar.get().is_empty() on:click=apagar_com_senha>"Apagar o item"</button>
            </Folha>
        })}
        {move || presenca_pedida.get().map(|_| view! {
            <Folha titulo=Signal::derive(|| "Confirme que é você".to_string()) ao_fechar=Callback::new(move |_| { presenca_pedida.set(None); erro_presenca.set(None); })>
                <p class="sub texto-quebra">"Para mostrar ou copiar cartão e documento, confirme de novo (vale por 1 minuto)."</p>
                <Show when=move || c.tem_digital() && super::prf::suportada()><button type="button" class="sec" id="presenca-digital" disabled=move || ocupado.get() on:click=confirmar_presenca_digital>"Confirmar com a digital"</button></Show>
                <label for="pp-pres">"Palavra-passe do cofre"</label>
                <input id="pp-pres" type="password" autocomplete="current-password" prop:value=move || senha_presenca.get() on:input=move |ev| senha_presenca.set(event_target_value(&ev)) />
                <Show when=move || erro_presenca.get().is_some()><p class="erro" role="alert">{move || erro_presenca.get().unwrap_or_default()}</p></Show>
                <button type="button" id="presenca-ok" disabled=move || ocupado.get() || senha_presenca.get().is_empty() on:click=confirmar_presenca_senha>"Confirmar"</button>
            </Folha>
        })}
        </div>
    }
}

/// Os dados de um cartão ou documento já revelados (depois da presença confirmada).
fn sensivel(d: &Value, item_id: &str, copiar: impl Fn(String, String) + Copy + 'static, copiado: RwSignal<Option<String>>) -> impl IntoView {
    let linha = move |rotulo: &'static str, valor: String, chave: String| {
        let (v, k) = (valor.clone(), chave.clone());
        let (vc, kc) = (valor.clone(), chave.clone());
        view! {
            <div class="linha copiavel" title="Clique para copiar" on:click=move |e| if clique_no_campo(&e) { copiar(vc.clone(), kc.clone()) }><div class="meio"><p class="peq">{rotulo}</p><p class="mono">{valor}</p></div>
                <Show when={let k2 = chave.clone(); move || copiado.get().as_deref() == Some(&k2)}><span class="ok peq">"copiado"</span></Show>
                <button type="button" class="mini" on:click=move |_| copiar(v.clone(), k.clone())>"Copiar"</button></div>
        }
    };
    let k = |s: &str| format!("{item_id}:x{s}");
    if t(d, "tipo") == "cartao" {
        let c = &d["cartao"];
        view! {
            {linha("Titular", t(c, "titular"), k("titular"))}
            {linha("Número", agrupar_numero(&t(c, "numero")), k("numero"))}
            {linha("Validade", t(c, "validade"), k("validade"))}
            {(!t(c, "banco").is_empty()).then(|| linha("Banco", t(c, "banco"), k("banco")))}
            {(!t(c, "cvv").is_empty()).then(|| linha("CVV", t(c, "cvv"), k("cvv")))}
            {(!t(c, "pin").is_empty()).then(|| linha("PIN", t(c, "pin"), k("pin")))}
        }.into_any()
    } else {
        let c = &d["documento"];
        let anexos: Vec<Value> = c.get("anexos").and_then(|a| a.as_array()).cloned().unwrap_or_default();
        let tipo = t(c, "tipo");
        let item = item_id.to_string();
        view! {
            {linha("Nome", t(c, "nome"), k("nome"))}
            {linha("Número", if tipo == "cpf" { formatar_cpf(&t(c, "numero")) } else { t(c, "numero") }, k("numero"))}
            {[("Categoria", "categoria"), ("Órgão", "orgao")].into_iter().filter(|(_, f)| !t(c, f).is_empty()).map(|(r, f)| linha(r, t(c, f), k(f))).collect_view()}
            {[("Emissão", "emissao"), ("Validade", "validade"), ("Nascimento", "nascimento")].into_iter().filter(|(_, f)| !t(c, f).is_empty()).map(|(r, f)| linha(r, br_data(&t(c, f)), k(f))).collect_view()}
            {anexos.into_iter().map(|a| { let item = item.clone(); view! { <div class="linha"><div class="meio"><p class="peq">"Arquivo"</p><p>{t(&a, "nome")}</p></div>
                <button type="button" class="mini" on:click=move |_| { let (a, item) = (a.clone(), item.clone()); spawn_local(async move { let _ = super::anexos::abrir(&a, &item).await.map_err(|m| { if let Some(w) = web_sys::window() { let _ = w.alert_with_message(&m); } }); }); }>"Abrir"</button></div> } }).collect_view()}
        }.into_any()
    }
}
