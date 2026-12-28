//! Usuários de um aplicativo (`/apps/:id/users`): lista com busca e ordem, status, foto, aparelhos e último login, código de artista, ações
//! (editar, resetar senha, reiniciar o 2FA, bloquear, remover), convite, ficha de acesso, lista negra e pedidos de liberação.

use crate::{
    acesso::AcessoUsuario,
    api,
    bloqueios::Bloqueios,
    criar_usuario::{CriarUsuario, EditarUsuario, Resultado},
    emails,
    kit::{quadrado, Confirmar, Folha},
    liberacoes::Liberacoes,
    sessao,
    uteis::*,
};
use crate::casca::Casca;
use leptos::{prelude::*, task::spawn_local};
use leptos_router::{hooks::{use_navigate, use_params_map}, NavigateOptions};
use serde_json::{json, Value};
use std::collections::HashMap;
use wasm_bindgen::JsCast;

/// Rótulo do papel `user` em app que convida por cadastro próprio (Sul: Vendedor; Astral Wave: DJ / Artista).
fn papel_padrao(app_id: &str) -> &'static str {
    match app_id {
        "2" => "Vendedor",
        "8" => "DJ / Artista",
        _ => "Usuário",
    }
}

fn dobrar(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c { 'á' | 'à' | 'ã' | 'â' | 'ä' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'í' | 'ì' | 'î' | 'ï' => 'i', 'ó' | 'ò' | 'õ' | 'ô' | 'ö' => 'o', 'ú' | 'ù' | 'û' | 'ü' => 'u', 'ç' => 'c', c => c }).collect()
}

const COLUNAS: [(&str, &str); 5] = [("nome", "Nome"), ("acesso", "Acesso"), ("contato", "Contato"), ("status", "Status"), ("2fa", "2FA")];

fn chave(u: &Value, coluna: &str) -> (i64, String) {
    match coluna {
        "acesso" => (match txt(u, "role").as_str() { "master" => 0, "admin" => 1, "suporte" => 2, "operador" => 3, "motorista" => 4, "user" => 5, _ => 9 }, String::new()),
        "contato" => (0, { let t: String = txt(u, "telefone").chars().filter(char::is_ascii_digit).collect(); if t.is_empty() { "\u{ffff}".into() } else { t } }),
        "status" => (if txt(u, "status") == "ativo" { 0 } else { 1 }, String::new()),
        "2fa" => (if u.get("dois_fatores").is_some_and(|d| flag(d, "ativo")) { 0 } else { 1 }, String::new()),
        _ => (0, dobrar(&txt(u, "nome"))),
    }
}

/// Onde a pessoa está: as vagas presas (aparelho) ou, sem elas, o último login. `(texto, ip, conectado)`.
fn onde_esta(ap: &Value, uid: i64) -> Option<(String, Option<String>, bool)> {
    let vagas: Vec<Value> = lista(ap, "presos").into_iter().filter(|p| num(p, "usuarioId") == uid).collect();
    if !vagas.is_empty() {
        let icone = |t: &str| match t { "computador" => "💻", "telegram" => "💬", "cofre" => "🔐", _ => "📱" };
        let texto = vagas.iter().map(|p| format!("{} {}", icone(&txt(p, "tipo")), opt(p, "aparelhoNome").unwrap_or_else(|| "aparelho sem nome".into()))).collect::<Vec<_>>().join("  ·  ");
        return Some((texto, if vagas.len() == 1 { opt(&vagas[0], "ip") } else { None }, true));
    }
    let r = ultimo_login(ap, uid)?;
    Some((format!("último login {} · {}", quando_curto(&txt(&r, "criadoEm")), opt(&r, "aparelhoNome").unwrap_or_else(|| "aparelho sem nome".into())), opt(&r, "ip"), false))
}

fn ultimo_login(ap: &Value, uid: i64) -> Option<Value> {
    lista(ap, "registro").into_iter().find(|r| txt(r, "evento") == "entrou" && r.get("usuarioId").is_some_and(|x| !x.is_null()) && num(r, "usuarioId") == uid)
}

fn selo_papel(u: &Value, padrao: &'static str) -> (String, &'static str) {
    match txt(u, "role").as_str() {
        "admin" => ("Admin".into(), "selo azul"),
        "operador" => ("Operador".into(), "selo alerta"),
        "motorista" => ("Motorista".into(), "selo azul"),
        _ => (padrao.into(), "selo"),
    }
}

/// O link de acesso (convite ou redefinição) para copiar, mostrado também quando o e-mail saiu.
#[derive(Clone, PartialEq)]
struct LinkManual {
    titulo: String,
    nota: String,
    url: String,
}

#[derive(Clone, PartialEq)]
struct Alerta {
    titulo: String,
    mensagem: String,
}

#[component]
pub fn Usuarios() -> impl IntoView {
    let navegar = use_navigate();
    let Some(tok) = sessao::ler() else {
        navegar("/login", NavigateOptions { replace: true, ..Default::default() });
        return view! { <div></div> }.into_any();
    };
    let token = StoredValue::new(tok);
    let app_id = StoredValue::new(use_params_map().read_untracked().get("id").unwrap_or_default());

    let usuarios = RwSignal::new(Vec::<Value>::new());
    let app = RwSignal::new(None::<Value>);
    let carregando = RwSignal::new(true);
    let busca = RwSignal::new(String::new());
    let ordem = RwSignal::new(("nome".to_string(), true));
    let aparelhos = RwSignal::new(json!({ "presos": [], "registro": [] }));
    let erro_aparelhos = RwSignal::new(false);
    let fotos_ok = RwSignal::new(false);
    let fotos = RwSignal::new(HashMap::<String, String>::new());
    let trocando_foto = RwSignal::new(false);
    let erro_foto = RwSignal::new(String::new());
    let usa_codigo = RwSignal::new(false);
    let codigos = RwSignal::new(HashMap::<String, Value>::new());
    let organizacoes = RwSignal::new(HashMap::<String, Vec<String>>::new());
    let novo = RwSignal::new(false);
    let acoes = RwSignal::new(None::<Value>);
    let a_excluir = RwSignal::new(None::<Value>);
    let a_editar = RwSignal::new(None::<Value>);
    let a_resetar = RwSignal::new(None::<Value>);
    let a_reset2fa = RwSignal::new(None::<Value>);
    let a_status = RwSignal::new(None::<Value>);
    let acesso = RwSignal::new(None::<Value>);
    let ocupado = RwSignal::new(false);
    let alerta = RwSignal::new(None::<Alerta>);
    let link_manual = RwSignal::new(None::<LinkManual>);
    let copiado = RwSignal::new(false);
    let criado_ok = RwSignal::new(false);

    let avisar = move |t: &str, m: &str| alerta.set(Some(Alerta { titulo: t.into(), mensagem: m.into() }));
    let sem_sessao = {
        let navegar = navegar.clone();
        move || {
            sessao::limpar();
            navegar("/login", NavigateOptions { replace: true, ..Default::default() });
        }
    };

    let carregar_aparelhos = Callback::new(move |_: ()| {
        chamar(token, "GET", format!("/admin/apps/{}/aparelhos", app_id.get_value()), json!({}), move |s, v| {
            if s == 200 { aparelhos.set(v); erro_aparelhos.set(false) } else { erro_aparelhos.set(true) }
        });
    });
    let carregar_codigos = Callback::new(move |_: ()| {
        chamar(token, "GET", format!("/admin/apps/{}/codigos", app_id.get_value()), json!({}), move |s, v| {
            if s == 200 {
                usa_codigo.set(flag(&v, "usaCodigo"));
                codigos.set(lista(&v, "codigos").into_iter().map(|c| (num(&c, "usuarioId").to_string(), c)).collect());
            }
        });
    });
    let carregar_fotos = Callback::new(move |_: ()| {
        chamar(token, "GET", format!("/admin/apps/{}/fotos", app_id.get_value()), json!({}), move |s, v| {
            if s == 200 {
                fotos_ok.set(flag(&v, "suportado"));
                fotos.set(v.get("fotos").and_then(|f| f.as_object()).map(|o| o.iter().filter_map(|(k, x)| x.as_str().map(|x| (k.clone(), x.to_string()))).collect()).unwrap_or_default());
            } else {
                fotos_ok.set(false);
            }
        });
    });
    // Selo da organização: só no app do painel, onde as contas são os admins de organização.
    let carregar_organizacoes = move || {
        spawn_local(async move {
            let t = token.get_value();
            let (Ok((200, Value::Array(cats))), Ok((200, Value::Array(apps)))) = (api::get("/admin/categorias", Some(&t)).await, api::get("/admin/apps", Some(&t)).await) else { return };
            let mut mapa: HashMap<String, Vec<String>> = HashMap::new();
            for c in cats {
                let cid = num(&c, "id");
                let Ok((200, Value::Array(admins))) = api::get(&format!("/admin/organizacoes/{cid}/admins"), Some(&t)).await else { continue };
                if admins.is_empty() { continue }
                let nomes: Vec<String> = apps.iter().filter(|a| num(a, "categoria_id") == cid).map(|a| txt(a, "nome")).collect();
                let texto = if nomes.is_empty() { txt(&c, "nome") } else { format!("{} · {}", txt(&c, "nome"), nomes.join(", ")) };
                for a in admins { mapa.entry(num(&a, "usuario_id").to_string()).or_default().push(texto.clone()); }
            }
            organizacoes.set(mapa);
        });
    };
    let carregar = {
        let sem_sessao = sem_sessao.clone();
        Callback::new(move |_: ()| {
            carregar_aparelhos.run(());
            carregar_codigos.run(());
            carregar_fotos.run(());
            let sem_sessao = sem_sessao.clone();
            spawn_local(async move {
                let t = token.get_value();
                let id = app_id.get_value();
                let (u, a) = (api::get(&format!("/admin/apps/{id}/users"), Some(&t)).await, api::get(&format!("/admin/apps/{id}"), Some(&t)).await);
                match (u, a) {
                    (Ok((200, Value::Array(l))), Ok((200, a))) => {
                        if flag(&a, "painelDoHub") { carregar_organizacoes() }
                        usuarios.set(l);
                        app.set(Some(a));
                    }
                    (Ok((401, _)), _) | (_, Ok((401, _))) => return sem_sessao(),
                    _ => avisar("Erro de conexão", "Não foi possível carregar os dados do aplicativo."),
                }
                carregando.set(false);
            });
        })
    };
    carregar.run(());

    let app_txt = move |k: &str| app.get().map(|a| txt(&a, k)).unwrap_or_default();
    let sem_login_hub = move || app.get().is_some_and(|a| a.get("usaLoginHub") == Some(&Value::Bool(false)));
    let bot = move || app.get().and_then(|a| opt(&a, "bot_url")).map(|u| nome_do_bot(&u)).unwrap_or_default();
    // O Telegram só acende para quem o bot aceita: na Astral Wave Label, admin; onde não há regra, todo usuário ativo.
    let tem_bot = move |u: &Value| {
        if bot().is_empty() || txt(u, "status") != "ativo" { return false }
        app_id.get_value() != "8" || matches!(txt(u, "role").as_str(), "admin" | "master")
    };
    let dica_bot = move |u: &Value| {
        if tem_bot(u) { format!("Tem acesso ao bot {}", bot()) }
        else if txt(u, "status") != "ativo" { format!("Sem acesso ao bot {}: conta bloqueada", bot()) }
        else { format!("Sem acesso ao bot {}: só admin", bot()) }
    };

    let filtrados = Memo::new(move |_| {
        let t = busca.get().trim().to_lowercase();
        let mut l: Vec<Value> = usuarios.get().into_iter().filter(|u| t.is_empty() || txt(u, "nome").to_lowercase().contains(&t) || txt(u, "email").to_lowercase().contains(&t) || txt(u, "telefone").contains(&t)).collect();
        let (col, cresc) = ordem.get();
        l.sort_by(|a, b| {
            let c = chave(a, &col).cmp(&chave(b, &col));
            let c = if cresc { c } else { c.reverse() };
            c.then_with(|| dobrar(&txt(a, "nome")).cmp(&dobrar(&txt(b, "nome"))))
        });
        l
    });

    // ---------------------------------------------------------------- ações
    let alternar_status = Callback::new(move |u: Value| {
        a_status.set(None);
        let novo_estado = if txt(&u, "status") == "ativo" { "bloqueado" } else { "ativo" };
        chamar(token, "PATCH", format!("/admin/users/{}/status", num(&u, "id")), json!({ "status": novo_estado }), move |s, _| {
            if ok(s) {
                usuarios.update(|l| l.iter_mut().filter(|x| num(x, "id") == num(&u, "id")).for_each(|x| x["status"] = json!(novo_estado)));
                avisar("Status atualizado", &format!("O usuário {} foi {} com sucesso.", txt(&u, "nome"), if novo_estado == "ativo" { "desbloqueado" } else { "bloqueado" }));
            } else {
                avisar("Erro", "Não foi possível alterar o status do usuário.");
            }
        });
    });
    let excluir = Callback::new(move |_: ()| {
        let Some(u) = a_excluir.get_untracked() else { return };
        ocupado.set(true);
        chamar(token, "DELETE", format!("/admin/users/{}", num(&u, "id")), json!({}), move |s, v| {
            ocupado.set(false);
            a_excluir.set(None);
            if ok(s) {
                usuarios.update(|l| l.retain(|x| num(x, "id") != num(&u, "id")));
                avisar("Sucesso", "Usuário removido com sucesso.");
            } else {
                avisar("Erro ao excluir", &api::mensagem(&v, "Não foi possível excluir o usuário."));
            }
        });
    });
    let reiniciar_2fa = Callback::new(move |_: ()| {
        let Some(u) = a_reset2fa.get_untracked() else { return };
        ocupado.set(true);
        chamar(token, "POST", format!("/admin/users/{}/reset-2fa", num(&u, "id")), json!({}), move |s, _| {
            ocupado.set(false);
            a_reset2fa.set(None);
            if ok(s) {
                carregar.run(());
                avisar("2FA reiniciado", &format!("{} vai configurar um autenticador novo no próximo login. As sessões abertas foram encerradas.", txt(&u, "email")));
            } else {
                avisar("Erro", "Não foi possível reiniciar o 2FA deste usuário.");
            }
        });
    });
    let origem = || web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default();
    fn mostrar_link_em(link: RwSignal<Option<LinkManual>>, copiado: RwSignal<bool>, base: String, titulo: &str, nota: &str, token: &str) {
        copiado.set(false);
        link.set(Some(LinkManual { titulo: titulo.into(), nota: nota.into(), url: format!("{}/setup-password?token={token}", base.trim_end_matches('/')) }));
    }
    let mostrar_link = move |titulo: &str, nota: &str, t: &str| {
        let base = app.get_untracked().and_then(|a| opt(&a, "platform_url")).unwrap_or_else(origem);
        mostrar_link_em(link_manual, copiado, base, titulo, nota, t);
    };
    let resetar_senha = Callback::new(move |_: ()| {
        let Some(u) = a_resetar.get_untracked() else { return };
        ocupado.set(true);
        let a = app.get_untracked().unwrap_or_default();
        let nome_app = opt(&a, "nome").unwrap_or_else(|| "nossa plataforma".into());
        let html = emails::redefinicao(&txt(&u, "email"), &nome_app, "__MAGIC_LINK__", opt(&a, "platform_url").as_deref(), &origem(), opt(&a, "logo").as_deref());
        chamar(token, "POST", format!("/admin/users/{}/reset-password", num(&u, "id")), json!({ "emailHtml": html }), move |s, v| {
            ocupado.set(false);
            a_resetar.set(None);
            if !ok(s) { return avisar("Erro", "Não foi possível resetar a senha deste usuário.") }
            if flag(&v, "emailSent") {
                match opt(&v, "magicLinkToken") {
                    Some(t) => mostrar_link("Acesso redefinido", &format!("Um link para definição de senha foi enviado por e-mail para {}. Se preferir, copie o link abaixo e entregue por outro meio.", txt(&u, "email")), &t),
                    None => avisar("Acesso redefinido", &format!("Um link para definição de senha foi enviado por e-mail para {}.", txt(&u, "email"))),
                }
            } else if let Some(t) = opt(&v, "magicLinkToken") {
                mostrar_link("Acesso redefinido (envio falhou)", "O e-mail não pôde ser enviado. Repasse o link manualmente:", &t);
            } else {
                avisar("Acesso redefinido", "Link de redefinição gerado com sucesso.");
            }
        });
    });
    let ao_convidar = Callback::new(move |r: Resultado| {
        carregar.run(());
        novo.set(false);
        if let Some(a) = r.aviso { avisar("Operador criado", &a) }
        else if r.enviado {
            match r.link {
                Some(t) => mostrar_link("Convite enviado", &format!("O convite foi enviado por e-mail para {}. Se preferir, copie o link abaixo e entregue por outro meio.", r.email), &t),
                None => avisar("Convite enviado", &format!("O convite foi enviado por e-mail para {}.", r.email)),
            }
        }
        else if let Some(t) = r.link { mostrar_link("Convite gerado (envio falhou)", "O e-mail não pôde ser enviado. Repasse o link manualmente:", &t) }
        else { criado_ok.set(true) }
    });
    let trocar_foto = move |u: Value, foto: Option<String>| {
        trocando_foto.set(true);
        erro_foto.set(String::new());
        chamar(token, "PUT", format!("/admin/apps/{}/usuarios/{}/foto", app_id.get_value(), num(&u, "id")), json!({ "foto": foto }), move |s, v| {
            if ok(s) { carregar_fotos.run(()) } else { erro_foto.set(api::mensagem(&v, "Não foi possível trocar a foto.")) }
            trocando_foto.set(false);
        });
    };

    // ---------------------------------------------------------------- peças da linha
    let avatar = move |u: &Value, tam: u32| {
        let foto = fotos.get().get(&num(u, "id").to_string()).cloned();
        let inicial = txt(u, "nome").trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
        let estilo = format!("width:{tam}px;height:{tam}px;font-size:{}px", (tam as f32 * 0.4).round());
        match foto { Some(f) => view! { <img class="avatar" style=estilo src=f alt=format!("Foto de {}", txt(u, "nome")) loading="lazy" /> }.into_any(), None => view! { <span class="avatar" style=estilo>{inicial}</span> }.into_any() }
    };
    let pode_ter_foto = move |u: &Value| fotos_ok.get() && eh_cpf(&txt(u, "email"));

    view! {
        <Casca ativo="apps">
        <div class="painel usuarios">
            <div class="topo">
                <div><a class="voltar" href="/dashboard">"‹ Aplicativos"</a>
                    <h1 class="esq" id="titulo-app">{move || { let n = app_txt("nome"); if n.is_empty() { "Usuários".to_string() } else { n } }}</h1>
                    <p class="peq" id="contagem">{move || format!("Gestão de usuários{}", if carregando.get() { String::new() } else { let n = usuarios.get().len(); format!(" · {n} {}", if n == 1 { "usuário" } else { "usuários" }) })}</p></div>
                <div class="acoes"><button type="button" class="botao pequeno" id="convidar" on:click=move |_| novo.set(true)>"Convidar usuário"</button></div>
            </div>

            <Show when=sem_login_hub>
                <div class="aviso" id="aviso-sem-hub">
                    <b>"O 2FA do LoginHUB não vale para este aplicativo"</b>
                    <p>{move || format!("Aqui o hub só emite o convite. Quem entra em {} não passa pelo login do LoginHUB, então nunca chega a configurar o segundo fator — por isso ele fica desligado por padrão nestas contas, em vez de mostrar um “pendente” que nunca resolve.", app_txt("nome"))}</p>
                    <p>{move || format!("A senha destas contas não abre nada aqui: o login do hub é recusado para elas. A proteção do app é a senha mestra que a pessoa define no próprio {} — o hub não a conhece e não consegue recuperá-la.", app_txt("nome"))}</p>
                </div>
            </Show>

            <Show when=move || app.get().is_some() && !sem_login_hub()>
                <Liberacoes token=token app_id=app_id.get_value() />
                <Bloqueios token=token app_id=app_id.get_value() />
            </Show>

            <Show when=move || erro_aparelhos.get()><p class="erro esq" role="alert">"Não foi possível carregar os aparelhos. A linha do aparelho de cada usuário pode estar faltando."</p></Show>

            <section class="secao" id="secao-usuarios">
                <div class="secao-topo"><h3>"Usuários"</h3>
                    <span class="peq">{move || if !busca.get().is_empty() && !carregando.get() { format!("{} de {}", filtrados.get().len(), usuarios.get().len()) } else { String::new() }}</span></div>
                <Show when=move || !usuarios.get().is_empty()>
                    <div class="busca-linha">
                        <input id="busca" class="busca" placeholder="Buscar por nome, e-mail ou telefone" prop:value=move || busca.get() on:input=move |ev| busca.set(event_target_value(&ev)) />
                        <select id="ordenar" aria-label="Ordenar por" on:change=move |ev| ordem.set((event_target_value(&ev), true))>
                            {COLUNAS.iter().map(|(v, r)| { let v = *v; view! { <option value=v selected=move || ordem.get().0 == v>{*r}</option> } }).collect_view()}
                        </select>
                        <button type="button" class="mini sec" id="inverter" aria-label="Inverter a ordem" on:click=move |_| ordem.update(|o| o.1 = !o.1)>{move || if ordem.get().1 { "↑" } else { "↓" }}</button>
                    </div>
                </Show>
                <Show when=move || carregando.get()><p class="secao-corpo sub">"Sincronizando dados…"</p></Show>
                <Show when=move || !carregando.get() && usuarios.get().is_empty()>
                    <div class="secao-corpo" id="vazio"><p><b>"Nenhum usuário"</b></p><p class="peq">"Ninguém vinculado a este aplicativo ainda."</p>
                        <button type="button" class="mini" on:click=move |_| novo.set(true)>"Convidar usuário"</button></div>
                </Show>
                <Show when=move || !carregando.get() && !usuarios.get().is_empty() && filtrados.get().is_empty()><p class="secao-corpo sub" id="nada-encontrado">{move || format!("Nada encontrado: nenhum usuário bate com “{}”.", busca.get())}</p></Show>
                {move || {
                    let ap = aparelhos.get();
                    let usa = usa_codigo.get();
                    filtrados.get().into_iter().map(|u| {
                        let uid = num(&u, "id");
                        let onde = onde_esta(&ap, uid);
                        let ativo = txt(&u, "status") == "ativo";
                        let (papel, classe) = selo_papel(&u, papel_padrao(&app_id.get_value()));
                        let orgs = organizacoes.get().get(&uid.to_string()).cloned().unwrap_or_default();
                        let doisf = u.get("dois_fatores").is_some_and(|d| flag(d, "ativo"));
                        let cod = codigos.get().get(&uid.to_string()).cloned();
                        let (u1, u2, u3, u4, u5, u6) = (u.clone(), u.clone(), u.clone(), u.clone(), u.clone(), u.clone());
                        let tem = !bot().is_empty();
                        let tg = tem.then(|| view! { <span class=if tem_bot(&u) { "selo azul" } else { "selo apagado" } title=dica_bot(&u) data-bot=if tem_bot(&u) { "sim" } else { "nao" }>"Telegram"</span> });
                        view! {
                            <div class="linha-user" data-uid=uid.to_string()>
                                {avatar(&u, 40)}
                                <button type="button" class="nome-btn" title=format!("Abrir todas as opções de {}", txt(&u, "nome")) on:click=move |_| acoes.set(Some(u1.clone()))>
                                    <b class="nome">{txt(&u, "nome")}</b>
                                    <span class="peq bloco-txt">{txt(&u, "email")}</span>
                                    {match onde { Some((t, ip, conectado)) => view! { <span class=if conectado { "peq bloco-txt ok-txt onde" } else { "peq bloco-txt onde" }>{t}{ip.map(|i| view! { <span class="mono">{format!(" · {i}")}</span> })}</span> }.into_any(),
                                        None => view! { <span class="peq bloco-txt onde">"sem login no registro"</span> }.into_any() }}
                                    {(usa && cod.is_some()).then(|| view! { <span class="peq bloco-txt mono codigo-linha">{cod.as_ref().map(|c| txt(c, "codigo")).unwrap_or_default()}</span> })}
                                </button>
                                <div class="selos">
                                    <span class=classe>{papel}</span>
                                    {orgs.into_iter().map(|o| view! { <span class="selo azul" title="Organização e apps que ele administra">{o}</span> }).collect_view()}
                                    {if sem_login_hub() { view! { <span class="selo">"2FA não se aplica"</span> }.into_any() } else if doisf { view! { <span class="selo ok" data-2fa="ativo">"2FA"</span> }.into_any() } else { view! { <span class="selo alerta" data-2fa="pendente">"2FA pendente"</span> }.into_any() }}
                                    {tg}
                                    <span class="peq">{opt(&u, "telefone").unwrap_or_default()}</span>
                                </div>
                                <div class="acoes">
                                    <button type="button" class=if ativo { "mini ok-bt alternar-status" } else { "mini alternar-status" } on:click=move |_| alternar_status.run(u2.clone())>{if ativo { "ativo" } else { "bloqueado" }}</button>
                                    {doisf.then(|| view! { <button type="button" class="mini sec reiniciar-2fa" title="Reiniciar 2FA (perdeu o celular)" on:click=move |_| a_reset2fa.set(Some(u3.clone()))>"2FA"</button> })}
                                    <button type="button" class="mini sec resetar-senha" title="Resetar senha" on:click=move |_| a_resetar.set(Some(u4.clone()))>"Senha"</button>
                                    <button type="button" class="mini sec editar-usuario" title="Editar usuário" on:click=move |_| a_editar.set(Some(u5.clone()))>"Editar"</button>
                                    <button type="button" class="mini perigo remover-usuario" title="Remover usuário" on:click=move |_| a_excluir.set(Some(u6.clone()))>"Remover"</button>
                                    {usa.then(|| { let c = cod.clone(); view! { <button type="button" class="mini sec copiar-codigo" disabled=c.is_none() on:click=move |_| if let Some(c) = &c { copiar(txt(c, "codigo"), || {}) }>"Copiar código"</button> } })}
                                </div>
                            </div>
                        }
                    }).collect_view()
                }}
            </section>

            // Folha de ações: todas as opções do usuário juntas.
            {move || acoes.get().map(|u| {
                let (u_a, u_b, u_c, u_d, u_e, u_f, u_g, u_h) = (u.clone(), u.clone(), u.clone(), u.clone(), u.clone(), u.clone(), u.clone(), u.clone());
                let uid = num(&u, "id");
                let ativo = txt(&u, "status") == "ativo";
                let doisf = u.get("dois_fatores").is_some_and(|d| flag(d, "ativo"));
                let abrir_acesso = { let u = u.clone(); move |_| { acoes.set(None); acesso.set(Some(u.clone())) } };
                let abrir_acesso2 = abrir_acesso.clone();
                view! {
                    <Folha titulo=txt(&u, "nome") subtitulo=txt(&u, "email") ao_fechar=Callback::new(move |_| acoes.set(None))>
                        <div id="folha-acoes">
                            {move || pode_ter_foto(&u_a).then(|| {
                                let (u1, u2) = (u_a.clone(), u_a.clone());
                                let tem_foto = fotos.get().contains_key(&uid.to_string());
                                view! { <section class="secao" id="secao-foto"><div class="secao-topo"><h3>"Foto"</h3></div><div class="secao-corpo foto-edicao">
                                    {avatar(&u_a, 72)}
                                    <div><input id="foto-arquivo" type="file" accept="image/*" disabled=move || trocando_foto.get()
                                        on:change=move |ev| { if let Some(i) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) { let u1 = u1.clone(); quadrado(i, move |r| match r { Ok(f) => trocar_foto(u1.clone(), Some(f)), Err(m) => erro_foto.set(m) }) } } />
                                        {tem_foto.then(|| view! { <button type="button" class="mini sec" id="foto-remover" disabled=move || trocando_foto.get() on:click=move |_| trocar_foto(u2.clone(), None)>"Remover foto"</button> })}
                                        <p class="peq">"A mesma foto do RH: trocar aqui troca lá também."</p></div></div>
                                    <Show when=move || !erro_foto.get().is_empty()><p class="erro esq" role="alert">{move || erro_foto.get()}</p></Show>
                                </section> }
                            })}
                            <section class="secao" id="secao-dispositivos">
                                {move || {
                                    let disp: Vec<Value> = lista(&aparelhos.get(), "presos").into_iter().filter(|p| num(p, "usuarioId") == uid).collect();
                                    let ao = abrir_acesso.clone();
                                    view! {
                                        <div class="secao-topo"><h3>{format!("Dispositivos ({})", disp.len())}</h3></div>
                                        {disp.iter().map(|p| {
                                            let rot = match txt(p, "tipo").as_str() { "celular" => "Celular", "celular2" => "Segundo celular", "computador" => "Computador", "telegram" => "Telegram", _ => "Cofre do LoginHUB" };
                                            let selo = if p.get("liberadoId").is_some_and(|x| !x.is_null()) { ("selo ok", "Liberado") } else if flag(p, "expirado") { ("selo alerta", "Parado") } else { ("selo ok", "Conectado") };
                                            let ao = ao.clone();
                                            view! { <button type="button" class="item-botao dispositivo" on:click=ao><b>{opt(p, "aparelhoNome").unwrap_or_else(|| "aparelho sem nome".into())}</b>" "<span class=selo.0>{selo.1}</span>
                                                <span class="peq bloco-txt">{format!("{rot}{} · último acesso {}", opt(p, "ip").map(|i| format!(" · {i}")).unwrap_or_default(), quando_curto(&txt(p, "ultimoAcesso")))}</span></button> }
                                        }).collect_view()}
                                        {disp.is_empty().then(|| { let ap = aparelhos.get(); let t = if ultimo_login(&ap, uid).is_some() { onde_esta(&ap, uid).map(|o| o.0).unwrap_or_default() } else { "sem login no registro".into() };
                                            view! { <button type="button" class="item-botao" on:click=ao><b>"Nenhum aparelho conectado"</b><span class="peq bloco-txt">{t}</span></button> } })}
                                    }
                                }}
                            </section>
                            <section class="secao">
                                <button type="button" class="item-botao" id="acao-acesso" on:click=abrir_acesso2><b>"Onde está autenticado"</b><span class="peq bloco-txt">"Liberar aparelho e histórico de logins"</span></button>
                                <button type="button" class="item-botao" id="acao-editar" on:click=move |_| { acoes.set(None); a_editar.set(Some(u_b.clone())) }><b>"Editar dados"</b></button>
                                <button type="button" class="item-botao" id="acao-senha" on:click=move |_| { acoes.set(None); a_resetar.set(Some(u_c.clone())) }><b>"Resetar senha"</b><span class="peq bloco-txt">"Envia um link novo por e-mail"</span></button>
                                {doisf.then(|| view! { <button type="button" class="item-botao" id="acao-2fa" on:click=move |_| { acoes.set(None); a_reset2fa.set(Some(u_d.clone())) }><b>"Reiniciar 2FA"</b><span class="peq bloco-txt">"Perdeu o celular e os códigos"</span></button> })}
                                <button type="button" class="item-botao" id="acao-status" on:click=move |_| { acoes.set(None); a_status.set(Some(u_e.clone())) }><b>{if ativo { "Bloquear usuário" } else { "Desbloquear usuário" }}</b></button>
                            </section>
                            {(!bot().is_empty()).then(|| view! { <section class="secao" id="secao-bot"><div class="secao-corpo"><b>{format!("Bot do Telegram {}", bot())}</b>
                                <p class="peq">{if tem_bot(&u_f) { "Tem acesso".to_string() } else { dica_bot(&u_f).split_once(": ").map(|(_, r)| format!("Sem acesso: {r}")).unwrap_or_default() }}</p>
                                {(!tem_bot(&u_g) && txt(&u_g, "status") == "ativo" && app_id.get_value() == "8").then(|| view! { <p class="peq">"Defina o acesso como Admin em \"Editar dados\"; a pessoa vincula pelo painel do app (Telegram → Vincular Telegram)."</p> })}</div></section> })}
                            <section class="secao"><button type="button" class="item-botao perigo-txt" id="acao-remover" on:click=move |_| { acoes.set(None); a_excluir.set(Some(u_h.clone())) }><b>"Remover usuário"</b></button></section>
                        </div>
                    </Folha>
                }
            })}

            // Formulários e ficha de acesso (as propriedades são lidas sem rastrear, para a folha não reiniciar quando a lista recarrega).
            {move || novo.get().then(|| view! { <CriarUsuario token=token app_id=app_id.get_value() app=app.get_untracked().unwrap_or_default() usa_codigo=usa_codigo.get_untracked()
                ao_fechar=Callback::new(move |_| novo.set(false)) ao_sucesso=ao_convidar /> })}
            {move || acesso.get().map(|u| view! { <AcessoUsuario token=token app_id=app_id.get_value() usuario=u app2fa=!sem_login_hub() usa_codigo=usa_codigo.get_untracked()
                ao_fechar=Callback::new(move |_| acesso.set(None)) ao_recarregar=Callback::new(move |_| { carregar_aparelhos.run(()); carregar_codigos.run(()); }) /> })}
            {move || a_editar.get().map(|u| view! { <EditarUsuario token=token usuario=u app_id=app_id.get_value() ao_fechar=Callback::new(move |_| a_editar.set(None))
                ao_salvo=Callback::new(move |_| { carregar.run(()); avisar("Sucesso", "Dados do usuário atualizados com sucesso."); }) /> })}

            // Confirmações e avisos.
            {move || criado_ok.get().then(|| view! { <Confirmar titulo="Usuário criado".to_string() mensagem="O usuário foi adicionado com sucesso e já pode acessar o sistema.".to_string() confirmar="Continuar" perigo=false cancelar=false
                ao_confirmar=Callback::new(move |_| criado_ok.set(false)) ao_fechar=Callback::new(move |_| criado_ok.set(false)) /> })}
            {move || a_excluir.get().map(|u| view! { <Confirmar titulo="Remover usuário?".to_string() mensagem="Esta ação é irreversível.".to_string() destaque=txt(&u, "nome") confirmar="Remover" ocupado=ocupado
                ao_confirmar=excluir ao_fechar=Callback::new(move |_| a_excluir.set(None)) /> })}
            {move || a_resetar.get().map(|u| view! { <Confirmar titulo="Resetar senha do usuário".to_string() mensagem="Um link de acesso será gerado e enviado por e-mail para o usuário. Através deste link, ele deverá definir uma nova senha definitiva.".to_string()
                destaque=format!("{} — {}", txt(&u, "nome"), txt(&u, "email")) confirmar="Gerar novo link" perigo=false ocupado=ocupado ao_confirmar=resetar_senha ao_fechar=Callback::new(move |_| a_resetar.set(None)) /> })}
            {move || a_reset2fa.get().map(|u| view! { <Confirmar titulo="Reiniciar o 2FA?".to_string() mensagem="O autenticador atual é descartado e as sessões abertas caem. No próximo login a pessoa configura um novo — o 2FA continua obrigatório.".to_string()
                destaque=txt(&u, "email") confirmar="Reiniciar" perigo=false ocupado=ocupado ao_confirmar=reiniciar_2fa ao_fechar=Callback::new(move |_| a_reset2fa.set(None)) /> })}
            {move || a_status.get().map(|u| {
                let ativo = txt(&u, "status") == "ativo";
                let u2 = u.clone();
                view! { <Confirmar titulo=(if ativo { "Bloquear acesso?" } else { "Reativar acesso?" }).to_string()
                    mensagem=(if ativo { "Perde o acesso à plataforma na hora, até ser reativado." } else { "Poderá fazer login de novo imediatamente." }).to_string()
                    destaque=txt(&u, "nome") confirmar=if ativo { "Bloquear" } else { "Reativar" } perigo=ativo ao_confirmar=Callback::new(move |_| alternar_status.run(u2.clone())) ao_fechar=Callback::new(move |_| a_status.set(None)) /> }
            })}
            {move || alerta.get().map(|a| view! { <Confirmar titulo=a.titulo mensagem=a.mensagem confirmar="Entendi" perigo=false cancelar=false
                ao_confirmar=Callback::new(move |_| alerta.set(None)) ao_fechar=Callback::new(move |_| alerta.set(None)) /> })}
            {move || link_manual.get().map(|a| {
                let url = a.url.clone();
                view! { <Folha titulo=a.titulo ao_fechar=Callback::new(move |_| link_manual.set(None))>
                    <p class="sub texto-quebra">{a.nota}</p>
                    <textarea id="link-manual" readonly rows="4" aria-label="Link de acesso" prop:value=a.url></textarea>
                    <p class="aviso">"Entregue este link só para a pessoa: ele dá acesso à conta e vale uma vez só."</p>
                    <button type="button" id="copiar-link-manual" on:click=move |_| copiar(url.clone(), move || { copiado.set(true); set_timeout(move || copiado.set(false), std::time::Duration::from_millis(2500)) })>{move || if copiado.get() { "Link copiado" } else { "Copiar link" }}</button>
                    <button type="button" class="sec" id="link-manual-ok" on:click=move |_| link_manual.set(None)>"Fechar"</button>
                </Folha> }
            })}
        </div>
        </Casca>
    }
    .into_any()
}
