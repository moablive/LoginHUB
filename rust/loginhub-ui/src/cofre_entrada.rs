//! `/cofre/entrada?passe=…` (porte de `CofreEntradaPage.vue`): o app manda o usuário com um passe; a página cuida da sessão do hub e do
//! cofre. Pedido de CADASTRO: guarda no cofre a chave de entrada da conta. Pedido de ENTRAR: assina o desafio com a chave do item e devolve
//! o usuário ao app (ou, se só há um login guardado, entra uma vez com ele e guarda a chave).

use crate::cofre::entrada_item::{itens_de_login_do_app, passe_de_cadastro_pelo_item};
use crate::cofre::estado::{req, Cofre};
use crate::cofre::pagina::rodar;
use crate::cofre::util::*;
use crate::cofre::{prf, estado::Falha};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::{hooks::use_navigate, NavigateOptions};
use loginhub_core::{cofre::ItemAberto, totp};
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq)]
enum Etapa {
    Carregando,
    SemSessao,
    Erro,
    Cofre,
    Saindo,
}

fn msg(e: &Falha, padrao: &str) -> String {
    match e.codigo.as_str() {
        "DIGITAL_CANCELADA" => "A digital não abriu o cofre: o leitor foi fechado ou este navegador não achou a digital. Tente de novo ou use a palavra-passe.".into(),
        "DIGITAL_NAO_ABRE" => "Esta digital não abre o cofre neste aparelho. Use a palavra-passe; depois, em loginhub › Cofre › ícone da digital, tire a digital deste aparelho e ative de novo.".into(),
        _ => mensagem_de(e, padrao),
    }
}

fn query(k: &str) -> String {
    let q = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    q.trim_start_matches('?').split('&').find_map(|p| p.strip_prefix(&format!("{k}="))).and_then(|v| js_sys::decode_uri_component(v).ok()).and_then(|s| s.as_string()).unwrap_or_default()
}

#[component]
pub fn CofreEntrada() -> impl IntoView {
    let c = Cofre::novo();
    let navegar = use_navigate();
    let passe = query("passe");
    let etapa = RwSignal::new(Etapa::Carregando);
    let pedido = RwSignal::new(None::<Value>);
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let palavra = RwSignal::new(String::new());
    let usar_senha = RwSignal::new(false);
    let ps = passe.clone();
    spawn_local(async move {
        if ps.is_empty() { erro.set(Some("Link sem o pedido do aplicativo. Volte ao aplicativo e tente de novo.".into())); return etapa.set(Etapa::Erro); }
        if let Err(e) = c.carregar().await {
            if e.status == 401 || e.status == 403 { return etapa.set(Etapa::SemSessao); }
            erro.set(Some(msg(&e, "Não foi possível abrir o cofre.")));
            return etapa.set(Etapa::Erro);
        }
        if !c.existe() { erro.set(Some("Este login do LoginHUB ainda não tem cofre. Crie o cofre no painel e volte.".into())); return etapa.set(Etapa::Erro); }
        match req("POST", "/cofre/entradas/pedido", &json!({ "passe": ps })).await {
            Ok(p) => { pedido.set(Some(p)); etapa.set(Etapa::Cofre); }
            Err(e) => { erro.set(Some(msg(&e, "O pedido do aplicativo não vale mais."))); etapa.set(Etapa::Erro); }
        }
    });
    on_cleanup(move || c.trancar());

    let acao = move || pedido.get().map(|p| t(&p, "acao")).unwrap_or_default();
    let app_id = move || pedido.get().and_then(|p| p["app"]["id"].as_i64()).unwrap_or(0);
    let app_nome = move || pedido.get().map(|p| t(&p["app"], "nome")).unwrap_or_default();
    let entradas = move || -> Vec<ItemAberto> {
        let (Some(_), true) = (pedido.get(), c.esta_aberto()) else { return vec![] };
        let mut por: Vec<ItemAberto> = vec![];
        for i in c.entradas_do_app(app_id()) {
            let uid = i.dados["entrada"]["usuario_id"].as_i64();
            match por.iter().position(|x| x.dados["entrada"]["usuario_id"].as_i64() == uid) {
                Some(p) => { if i.atualizado_em > por[p].atualizado_em { por[p] = i; } }
                None => por.push(i),
            }
        }
        por
    };
    let itens_login = move || -> Vec<ItemAberto> {
        let Some(p) = pedido.get() else { return vec![] };
        if t(&p, "acao") != "entrar" || !c.esta_aberto() || !entradas().is_empty() { return vec![]; }
        let mut v = c.aberto.with(|a| itens_de_login_do_app(&a.itens, &t(&p["app"], "origem")));
        v.sort_by_key(|i| std::cmp::Reverse(totp::ler_totp(&i.texto("totp")).is_some()));
        v
    };
    let rotulo = move |i: &ItemAberto| {
        if itens_login().len() < 2 { return i.texto("usuario"); }
        let cofre = c.aberto.with(|a| a.cofres.iter().find(|x| x.id == i.cofre_id).map(|x| x.nome.clone()));
        format!("{} · {}{}{}", i.texto("usuario"), i.texto("titulo"), cofre.map(|n| format!(" ({n})")).unwrap_or_default(), if totp::ler_totp(&i.texto("totp")).is_some() { "" } else { " · sem 2FA" })
    };
    let ja_guardada = move || pedido.get().and_then(|p| p["conta"]["id"].as_i64()).is_some_and(|uid| entradas().iter().any(|i| i.dados["entrada"]["usuario_id"].as_i64() == Some(uid)));

    let voltar = move |caminho: &'static str, hash: Option<String>| {
        let Some(p) = pedido.get_untracked() else { return };
        c.trancar();
        etapa.set(Etapa::Saindo);
        let mut u = format!("{}{}", t(&p["app"], "origem").trim_end_matches('/'), caminho);
        if let Some(h) = hash { u.push('#'); u.push_str(&h); }
        if let Some(w) = web_sys::window() { let _ = w.location().replace(&u); }
    };
    let abrir_digital = move |_| rodar(ocupado, erro, "A digital não abriu o cofre.", async move { c.abrir_com_digital().await });
    let abrir_senha = move |_| rodar(ocupado, erro, "Palavra-passe errada.", async move { c.abrir_com_senha(&palavra.get_untracked()).await?; palavra.set(String::new()); Ok(()) });
    let (p1, p2, p3) = (passe.clone(), passe.clone(), passe.clone());
    let guardar = move |_| {
        let Some(pd) = pedido.get_untracked() else { return };
        let p = p1.clone();
        rodar(ocupado, erro, "Não deu para guardar a entrada no cofre.", async move {
            c.guardar_entrada(&p, &pd, &format!("Cofre do LoginHUB · {}", nome_do_aparelho())).await?;
            voltar("/", Some("cofre-entrada=guardada".into()));
            Ok(())
        });
    };
    let entrar = move |item: ItemAberto| {
        let p = p2.clone();
        rodar(ocupado, erro, "Não deu para assinar a entrada.", async move {
            let (eid, ass) = c.assinar_para_entrar(&item, &p)?;
            let e = |s: &str| js_sys::encode_uri_component(s).as_string().unwrap_or_default();
            voltar("/entrar", Some(format!("cofre-passe={}&cofre-entrada={}&cofre-assinatura={}", e(&p), e(&eid), e(&ass))));
            Ok(())
        });
    };
    let entrar_item = move |item: ItemAberto| {
        let (p0, pd) = (p3.clone(), pedido.get_untracked());
        let Some(pd) = pd else { return };
        rodar(ocupado, erro, "Não deu para entrar com o login guardado no cofre.", async move {
            let aid = pd["app"]["id"].as_i64().unwrap_or(0);
            let pc = passe_de_cadastro_pelo_item(&item, aid).await?;
            let cad = req("POST", "/cofre/entradas/pedido", &json!({ "passe": pc })).await?;
            if t(&cad, "acao") != "cadastro" || cad["app"]["id"].as_i64() != Some(aid) { return Err(Falha::cod("PASSE_INVALIDO")); }
            c.guardar_entrada(&pc, &cad, &format!("Cofre do LoginHUB · {}", nome_do_aparelho())).await?;
            let uid = cad["conta"]["id"].as_i64();
            let nova = c.entradas_do_app(aid).into_iter().find(|i| i.dados["entrada"]["usuario_id"].as_i64() == uid).ok_or_else(|| Falha::cod("SEM_ENTRADA"))?;
            let (eid, ass) = c.assinar_para_entrar(&nova, &p0)?;
            let e = |s: &str| js_sys::encode_uri_component(s).as_string().unwrap_or_default();
            voltar("/entrar", Some(format!("cofre-passe={}&cofre-entrada={}&cofre-assinatura={}", e(&p0), e(&eid), e(&ass))));
            Ok(())
        });
    };
    let (guardar, entrar, entrar_item) = (Callback::new(move |_: ()| guardar(())), Callback::new(move |i: ItemAberto| entrar(i)), Callback::new(move |i: ItemAberto| entrar_item(i)));
    let entrar_no_hub = move |_| {
        let volta = web_sys::window().map(|w| format!("{}{}", w.location().pathname().unwrap_or_default(), w.location().search().unwrap_or_default())).unwrap_or_default();
        navegar(&format!("/meu-cofre?volta={}", js_sys::encode_uri_component(&volta).as_string().unwrap_or_default()), NavigateOptions::default());
    };
    let titulo = move || match pedido.get() { None => "Cofre do LoginHUB".to_string(), Some(p) => if t(&p, "acao") == "cadastro" { format!("Guardar a entrada do {}", t(&p["app"], "nome")) } else { format!("Entrar no {}", t(&p["app"], "nome")) } };
    let texto = move || match (etapa.get(), pedido.get()) {
        (Etapa::SemSessao, _) => "Entre no LoginHUB neste navegador para abrir o cofre.".to_string(),
        (_, None) => String::new(),
        (_, Some(_)) if !c.esta_aberto() => "Abra o cofre com a sua digital para continuar.".into(),
        (_, Some(p)) => if t(&p, "acao") == "cadastro" { format!("A chave fica cifrada neste cofre. Depois, o botão \"Entrar pelo cofre\" do {} entra com ela.", t(&p["app"], "nome")) } else { format!("Escolha a conta. O cofre assina a entrada e devolve você ao {}.", t(&p["app"], "nome")) },
    };

    view! {
        <div class="centro"><div class="cartao" id="cofre-entrada">
            <img class="logo" src="favicon.svg" alt="LoginHUB" />
            <h1>{titulo}</h1><p class="sub" id="entrada-texto">{texto}</p>
            {move || match etapa.get() {
                Etapa::Carregando | Etapa::Saindo => view! { <p class="sub">"Aguarde…"</p> }.into_any(),
                Etapa::SemSessao => view! { <button type="button" id="entrada-hub" on:click=entrar_no_hub.clone()>"Entrar no LoginHUB"</button> }.into_any(),
                Etapa::Erro => view! { <p class="erro" role="alert" id="entrada-erro">{move || erro.get().unwrap_or_default()}</p> }.into_any(),
                Etapa::Cofre => view! {
                    <Show when=move || !c.esta_aberto() fallback=move || {
                        view! { <div>
                            <Show when=move || acao() == "cadastro" fallback=move || {
                                view! {
                                    {move || { let l = itens_login(); (entradas().is_empty() && !l.is_empty()).then(|| {
                                        view! { <p class="aviso">"Este cofre tem o login do "{app_nome()}". O cofre entra com ele uma vez, guarda a chave de entrada e, das próximas vezes, só assina."</p>
                                            {l.into_iter().map(|i| { let i2 = i.clone(); view! { <button type="button" class="entrar-item" disabled=move || ocupado.get() on:click=move |_| entrar_item.run(i2.clone())>"Entrar como "{rotulo(&i)}</button> } }).collect_view()}
                                        }
                                    }) }}
                                    <Show when=move || entradas().is_empty() && itens_login().is_empty()><p class="aviso">"Nenhuma entrada do "{app_nome()}" neste cofre. Guarde no cofre um item com o endereço, o e-mail, a senha e o 2FA do "{app_nome()}", ou entre no aplicativo com e-mail e senha e use \"Guardar a entrada no cofre do LoginHUB\"."</p></Show>
                                    {move || entradas().into_iter().map(|i| { let i2 = i.clone(); view! { <button type="button" class="entrar-como" disabled=move || ocupado.get() on:click=move |_| entrar.run(i2.clone())>"Entrar como "{t(&i.dados["entrada"], "conta")}</button> } }).collect_view()}
                                }
                            }>
                                {move || pedido.get().map(|p| view! { <div class="aviso"><b>{{ let n = t(&p["conta"], "nome"); if n.is_empty() { t(&p["conta"], "email") } else { n } }}</b><br/><span class="peq">{t(&p["conta"], "email")}" · "{t(&p["app"], "nome")}</span></div> })}
                                <Show when=ja_guardada><p class="peq">"Esta conta já tem uma entrada neste cofre. Guardar de novo cria outra."</p></Show>
                                <button type="button" id="entrada-guardar" disabled=move || ocupado.get() on:click=move |_| guardar.run(())>"Guardar no cofre"</button>
                            </Show>
                        </div> }
                    }>
                        <div>
                            <Show when=move || c.tem_digital() && prf::suportada() && !usar_senha.get() fallback=move || view! {
                                <label for="ent-pp">"Palavra-passe do cofre"</label>
                                <input id="ent-pp" type="password" autocomplete="current-password" prop:value=move || palavra.get() on:input=move |ev| palavra.set(event_target_value(&ev)) on:keydown=move |ev| if ev.key() == "Enter" { abrir_senha(()) } />
                                <button type="button" id="entrada-abrir-senha" disabled=move || ocupado.get() || palavra.get().is_empty() on:click=move |_| abrir_senha(())>{move || if ocupado.get() { "Abrindo o cofre…" } else { "Abrir o cofre" }}</button>
                            }>
                                <button type="button" id="entrada-digital" disabled=move || ocupado.get() on:click=abrir_digital>"Abrir com a digital"</button>
                            </Show>
                            <Show when=move || c.tem_digital() && prf::suportada()><button type="button" class="sec" on:click=move |_| usar_senha.update(|u| *u = !*u)>{move || if usar_senha.get() { "Usar a digital" } else { "Usar a palavra-passe" }}</button></Show>
                            <Show when=move || !c.tem_digital()><p class="peq">"Para abrir com o Touch ID, ative a digital no cofre (ícone da digital na barra do cofre aberto)."</p></Show>
                        </div>
                    </Show>
                    <Show when=move || erro.get().is_some()><p class="erro" role="alert" id="entrada-erro">{move || erro.get().unwrap_or_default()}</p></Show>
                    <button type="button" class="sec" id="entrada-cancelar" on:click=move |_| voltar(if acao() == "cadastro" { "/" } else { "/entrar" }, None)>"Cancelar e voltar ao "{app_nome}</button>
                }.into_any(),
            }}
        </div></div>
    }
}
