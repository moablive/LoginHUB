//! `/meu-cofre` (porte de `MeuCofrePage.vue`): o cofre de senhas de quem é usuário de um app com o cofre liberado. Entra com a MESMA conta
//! do app (CPF ou e-mail + senha + código; ou só o código enviado ao e-mail); depois o cofre pede a palavra-passe dele, que só ele sabe.
//! A aba "Cofre" também leva a entrada do master (digital do aparelho ou Master Key).

use crate::cofre::pagina::{CofrePagina, Modo};
use crate::cofre::estado::req;
use crate::cofre::util::{codigo_de, relogio, t};
use crate::{api, sessao, webauthn};
use leptos::{ev::SubmitEvent, prelude::*, task::spawn_local};
use leptos_router::{hooks::use_navigate, NavigateOptions};
use serde_json::{json, Value};

const MASTER_EMAIL: &str = "master@infra.local";

fn ls_get(k: &str) -> Option<String> {
    web_sys::window()?.local_storage().ok().flatten()?.get_item(k).ok().flatten().filter(|s| !s.is_empty())
}

fn ls_set(k: &str, v: &str) {
    if let Some(s) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) { let _ = s.set_item(k, v); }
}

/// O aparelho deste navegador (`hub_aparelho_id`): a conta de CPF ocupa a vaga `cofre` por ele (db/019).
pub fn aparelho_atual() -> (String, String) {
    let id = ls_get("hub_aparelho_id").filter(|i| (16..=64).contains(&i.len()) && i.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or_else(|| {
        let n = loginhub_core::cripto::novo_id();
        ls_set("hub_aparelho_id", &n);
        n
    });
    (id, format!("{} · cofre do LoginHUB", crate::cofre::util::nome_do_aparelho()))
}

/// CPF (com ou sem pontos e traço) vira só dígitos; e-mail vai em minúsculas.
fn identificador(bruto: &str) -> String {
    let l = bruto.trim();
    if !l.is_empty() && l.chars().all(|c| c.is_ascii_digit() || ".- \t".contains(c)) { l.chars().filter(char::is_ascii_digit).collect() } else { l.to_lowercase() }
}

/// Quem entra com o CPF tem o próprio CPF como senha: com pontos e traço, vira só dígitos.
fn senha_normalizada(bruta: &str) -> String {
    let l = bruta.trim();
    if !l.is_empty() && l.chars().all(|c| c.is_ascii_digit() || ".- \t".contains(c)) {
        let d: String = l.chars().filter(char::is_ascii_digit).collect();
        if d.len() == 11 { return d; }
    }
    bruta.to_string()
}

fn guardar_confianca(v: &Value) {
    if let Some(c) = v.get("aparelho_confianca").and_then(|c| c.as_str()) { ls_set("hub_aparelho_confianca", c); }
}

#[derive(Clone, Copy, PartialEq)]
enum Etapa {
    Carregando,
    Login,
    Desafio,
    Cofre,
}

fn volta_do_master() -> Option<String> {
    let q = web_sys::window()?.location().search().ok()?;
    let v = q.trim_start_matches('?').split('&').find_map(|p| p.strip_prefix("volta=").map(String::from))?;
    let dec = js_sys::decode_uri_component(&v).ok()?.as_string()?;
    dec.starts_with("/cofre/entrada?").then_some(dec)
}

#[component]
fn MasterEntrada(volta: Option<String>) -> impl IntoView {
    let navegar = use_navigate();
    let chave = RwSignal::new(String::new());
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let digital_ok = RwSignal::new(false);
    if webauthn::suportado() {
        spawn_local(async move { if let Ok((200, v)) = api::get("/auth/master-passkey/disponivel", None).await { digital_ok.set(v.get("disponivel") == Some(&Value::Bool(true))); } });
    }
    let destino = volta.unwrap_or_else(|| "/dashboard".into());
    let (d1, d2, n1, n2) = (destino.clone(), destino, navegar.clone(), navegar);
    let entrar_chave = move |ev: SubmitEvent| {
        ev.prevent_default();
        ocupado.set(true);
        erro.set(None);
        let (k, d, n) = (chave.get_untracked(), d1.clone(), n1.clone());
        spawn_local(async move {
            match api::post("/auth/login", &json!({ "email": MASTER_EMAIL, "password": k }), None).await {
                Ok((200, v)) if v.get("token").is_some() => { sessao::gravar(v["token"].as_str().unwrap_or_default()); n(&d, NavigateOptions::default()); }
                Ok((423, v)) => erro.set(Some(api::mensagem(&v, "Acesso bloqueado após muitas tentativas. Peça ao master para liberar."))),
                Ok((401 | 403, v)) => erro.set(Some(api::mensagem(&v, "Master Key inválida ou acesso negado."))),
                Ok((_, v)) => erro.set(Some(api::mensagem(&v, "Master Key inválida ou acesso negado."))),
                Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
            }
            ocupado.set(false);
        });
    };
    let entrar_digital = move |_| {
        ocupado.set(true);
        erro.set(None);
        let (d, n) = (d2.clone(), n2.clone());
        spawn_local(async move {
            let r: Result<Value, String> = async {
                let (s, o) = api::post("/auth/master-passkey/login/opcoes", &json!({}), None).await.map_err(|x| format!("Sem conexão com o servidor ({x})."))?;
                if s != 200 { return Err(api::mensagem(&o, "Não foi possível confirmar a digital. Entre com a Master Key.")) }
                let resp = webauthn::assinar(o.get("opcoes").unwrap_or(&Value::Null)).await.map_err(|e| webauthn::mensagem_da_entrada(&e))?;
                let (s, v) = api::post("/auth/master-passkey/login/verificar", &json!({ "challengeToken": o.get("challengeToken"), "resposta": resp }), None).await.map_err(|x| format!("Sem conexão com o servidor ({x})."))?;
                if s == 200 { Ok(v) } else { Err(api::mensagem(&v, "Não foi possível confirmar a digital. Entre com a Master Key.")) }
            }.await;
            match r {
                Ok(v) => match v.get("token").and_then(|t| t.as_str()) { Some(tk) => { sessao::gravar(tk); n(&d, NavigateOptions::default()); } None => erro.set(Some("O servidor não devolveu a sessão.".into())) },
                Err(m) => erro.set(Some(m)),
            }
            ocupado.set(false);
        });
    };
    view! {
        <form id="master-form" on:submit=entrar_chave>
            <Show when=move || digital_ok.get()>
                <button type="button" class="sec" id="entrar-digital" disabled=move || ocupado.get() on:click=entrar_digital.clone()>"Entrar com a digital"</button>
                <p class="peq" style="text-align:center">"ou com a Master Key"</p>
            </Show>
            <input id="master-chave" type="password" placeholder="Master Key" autocomplete="current-password" prop:value=move || chave.get() on:input=move |ev| chave.set(event_target_value(&ev)) />
            <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
            <button type="submit" id="master-entrar" disabled=move || ocupado.get() || chave.get().is_empty()>{move || if ocupado.get() { "Verificando…" } else { "Acessar painel" }}</button>
        </form>
    }
}

/// A conta do app da própria pessoa (db/021): logo, usuário e o código 2FA ao vivo, sem palavra-passe.
#[component]
fn ContaDoApp() -> impl IntoView {
    let conta = RwSignal::new(None::<Value>);
    let agora = relogio();
    let copiado = RwSignal::new(None::<&'static str>);
    spawn_local(async move { if let Ok(v) = req("GET", "/cofre/conta-do-app", &Value::Null).await { conta.set(v.get("conta").filter(|c| c.is_object()).cloned()); } });
    view! {
        {move || conta.get().and_then(|c| codigo_de(&t(&c, "totp"), agora.get()).map(|(cod, resta)| {
            let logo = Some(t(&c, "logo")).filter(|l| l.starts_with("data:image/"));
            let titulo = t(&c, "titulo");
            let (u, cod2, u2) = (t(&c, "usuario"), cod.clone(), t(&c, "usuario"));
            view! {
                <section class="cartao-lista conta-app" id="conta-do-app" aria-label="Conta do aplicativo">
                    <div class="foto-edicao">
                        {match logo { Some(l) => view! { <img class="logo-app escuro" src=l alt="" /> }.into_any(), None => view! { <span class="logo-app inicial">{titulo.chars().take(2).collect::<String>().to_uppercase()}</span> }.into_any() }}
                        <div class="meio"><b>{titulo.clone()}</b>{Some(t(&c, "url")).filter(|x| !x.is_empty()).map(|x| view! { <br/><a href=x.clone() target="_blank" rel="noopener noreferrer">{x.clone()}</a> })}</div>
                    </div>
                    <div class="linha"><div class="meio"><p class="peq">"Usuário"</p><p class="mono">{u}</p></div>
                        <Show when=move || copiado.get() == Some("u")><span class="ok peq">"copiado"</span></Show>
                        <button type="button" class="mini" on:click=move |_| { let v = u2.clone(); crate::uteis::copiar(v, move || copiado.set(Some("u"))); }>"Copiar"</button></div>
                    <div class="linha"><div class="meio"><p class="peq">"2FA"</p><p class="mono grande" id="conta-2fa">{cod}<span class="peq">" "{resta}"s"</span></p></div>
                        <Show when=move || copiado.get() == Some("t")><span class="ok peq">"copiado"</span></Show>
                        <button type="button" class="mini" on:click=move |_| { let v = cod2.clone(); crate::uteis::copiar(v, move || copiado.set(Some("t"))); }>"Copiar"</button></div>
                </section>
            }
        }))}
    }
}

#[component]
pub fn MeuCofre() -> impl IntoView {
    let navegar = use_navigate();
    let etapa = RwSignal::new(Etapa::Carregando);
    let email = RwSignal::new(String::new());
    let senha = RwSignal::new(String::new());
    let codigo = RwSignal::new(String::new());
    let desafio = RwSignal::new(None::<String>);
    let backup = RwSignal::new(false);
    let apps = RwSignal::new(Vec::<Value>::new());
    let erro = RwSignal::new(None::<String>);
    let enviando = RwSignal::new(false);
    let usar_codigo = RwSignal::new(false);
    let codigo_challenge = RwSignal::new(None::<String>);
    let mostrar_master = RwSignal::new(false);
    let volta = volta_do_master();

    // A sessão que está no navegador abre o cofre? (app liberado)
    let conferir = move || async move {
        match req("GET", "/cofre", &Value::Null).await {
            Ok(_) => true,
            Err(e) => { if e.status == 403 { erro.set(Some(if e.mensagem.is_empty() { "O cofre não está liberado para o seu aplicativo.".into() } else { e.mensagem })); } false }
        }
    };
    spawn_local(async move { etapa.set(if sessao::ler().is_some() && conferir().await { Etapa::Cofre } else { Etapa::Login }); });
    let apos_login = move || spawn_local(async move {
        desafio.set(None);
        senha.set(String::new());
        if conferir().await { etapa.set(Etapa::Cofre); } else { sessao::limpar(); etapa.set(Etapa::Login); }
    });
    // Resposta do login ou da verificação do código: sessão, desafio do 2º fator, escolha de app ou erro.
    let tratar = move |status: u16, v: Value, padrao: &'static str| {
        guardar_confianca(&v);
        if status == 200 {
            if v.get("require2FASetup") == Some(&Value::Bool(true)) { return erro.set(Some("Esta conta ainda não terminou a configuração do Google Authenticator (conta de CPF). Configure primeiro no seu aplicativo e volte aqui.".into())); }
            if v.get("requires2FA") == Some(&Value::Bool(true)) { desafio.set(v.get("challengeToken").and_then(|c| c.as_str()).map(String::from)); etapa.set(Etapa::Desafio); return; }
            if let Some(tk) = v.get("token").and_then(|x| x.as_str()) { sessao::gravar(tk); apps.set(vec![]); return apos_login(); }
        }
        if v.get("error").and_then(|e| e.as_str()) == Some("AMBIGUOUS_EMAIL") {
            apps.set(v.get("availableApps").and_then(|a| a.as_array()).cloned().unwrap_or_default());
            return erro.set(Some("Esta conta existe em mais de um aplicativo. Escolha qual:".into()));
        }
        erro.set(Some(if v.get("error").and_then(|e| e.as_str()) == Some("COFRE_NAO_LIBERADO") { api::mensagem(&v, "O cofre não está liberado para o seu aplicativo.") } else if status == 401 && padrao.starts_with("E-mail") { "E-mail ou senha incorretos.".into() } else { api::mensagem(&v, padrao) }));
    };
    let entrar = move |app_id: Option<String>| {
        erro.set(None);
        enviando.set(true);
        let (id, nome) = aparelho_atual();
        let mut corpo = json!({ "email": identificador(&email.get_untracked()), "password": senha_normalizada(&senha.get_untracked()), "aparelho_id": id, "aparelho_nome": nome, "cofre": true });
        if let Some(a) = app_id { corpo["app_id"] = json!(a); }
        if let Some(c) = ls_get("hub_aparelho_confianca") { corpo["aparelho_confianca"] = json!(c); }
        sessao::limpar();
        spawn_local(async move {
            match api::post("/auth/login", &corpo, None).await { Ok((s, v)) => tratar(s, v, "E-mail ou senha incorretos."), Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))) }
            enviando.set(false);
        });
    };
    let pedir_codigo = move |_| {
        erro.set(None);
        enviando.set(true);
        spawn_local(async move {
            match api::post("/auth/email/start", &json!({ "email": email.get_untracked().trim().to_lowercase() }), None).await {
                Ok((200, v)) => { codigo_challenge.set(v.get("challengeId").and_then(|c| c.as_str()).map(String::from)); codigo.set(String::new()); }
                Ok((_, v)) => erro.set(Some(api::mensagem(&v, "Não foi possível enviar o código."))),
                Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
            }
            enviando.set(false);
        });
    };
    let confirmar_codigo = move |app_id: Option<String>| {
        let Some(ch) = codigo_challenge.get_untracked() else { return };
        erro.set(None);
        enviando.set(true);
        let mut corpo = json!({ "challengeId": ch, "code": codigo.get_untracked().split_whitespace().collect::<String>() });
        if let Some(a) = app_id { corpo["app_id"] = json!(a); }
        sessao::limpar();
        spawn_local(async move {
            match api::post("/auth/email/verify", &corpo, None).await { Ok((s, v)) => tratar(s, v, "Código inválido ou expirado. Peça um novo."), Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))) }
            enviando.set(false);
        });
    };
    let verificar_2fa = move |ev: SubmitEvent| {
        ev.prevent_default();
        let Some(d) = desafio.get_untracked() else { return };
        erro.set(None);
        enviando.set(true);
        let (rota, corpo) = if backup.get_untracked() { ("/auth/2fa/verify-backup", json!({ "challengeToken": d, "backupCode": codigo.get_untracked().trim() })) } else { ("/auth/2fa/verify", json!({ "challengeToken": d, "codigo": codigo.get_untracked().trim() })) };
        spawn_local(async move {
            match api::post(rota, &corpo, None).await {
                Ok((200, v)) if v.get("token").is_some() => { guardar_confianca(&v); sessao::gravar(v["token"].as_str().unwrap_or_default()); codigo.set(String::new()); apos_login(); }
                Ok((_, v)) => erro.set(Some(api::mensagem(&v, "Código inválido."))),
                Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
            }
            enviando.set(false);
        });
    };
    let alternar_codigo = move |_| { usar_codigo.update(|u| *u = !*u); codigo_challenge.set(None); codigo.set(String::new()); erro.set(None); apps.set(vec![]); };
    let n_login = navegar.clone();
    let sair = Callback::new(move |_| { sessao::limpar(); etapa.set(Etapa::Login); });

    view! {
        {move || match etapa.get() {
            Etapa::Carregando => view! { <div class="centro"><p class="sub">"Carregando…"</p></div> }.into_any(),
            Etapa::Cofre => view! { <div class="meu-cofre"><ContaDoApp /><CofrePagina modo=Modo::Usuario ao_sair=sair /></div> }.into_any(),
            Etapa::Desafio => view! {
                <div class="centro"><form class="cartao" on:submit=verificar_2fa>
                    <h1>"Verificação em duas etapas"</h1><p class="sub">{move || if backup.get() { "Digite um dos códigos de recuperação que você guardou." } else { "Digite o código de 6 dígitos do seu aplicativo autenticador (ou o que enviamos ao seu e-mail)." }}</p>
                    <label for="codigo">{move || if backup.get() { "Código de recuperação" } else { "Código de 6 dígitos" }}</label>
                    <input id="codigo" inputmode="numeric" autocomplete="one-time-code" prop:value=move || codigo.get() on:input=move |ev| codigo.set(event_target_value(&ev)) />
                    <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                    <button type="submit" disabled=move || enviando.get()>"Verificar"</button>
                    <button type="button" class="sec" on:click=move |_| backup.update(|b| *b = !*b)>{move || if backup.get() { "Usar o app autenticador" } else { "Usar código de recuperação" }}</button>
                    <button type="button" class="sec" on:click=move |_| { desafio.set(None); etapa.set(Etapa::Login); }>"Voltar"</button>
                </form></div>
            }.into_any(),
            Etapa::Login => { let n = n_login.clone(); let v2 = volta.clone(); view! {
                <div class="centro"><div class="cartao" id="meu-cofre-login">
                    <img class="logo" src="favicon.svg" alt="LoginHUB" />
                    <h1>"LoginHub"</h1>
                    <p class="sub">"Entre com o e-mail e a senha, ou só com o código que enviamos ao seu e-mail."</p>
                    <div class="abas"><button type="button" id="aba-org" role="tab" aria-selected="false" class="chip" on:click=move |_| n("/login", NavigateOptions::default())>{crate::icones::icone("apps")}"Organização"</button><button type="button" id="aba-cofre" role="tab" aria-selected="true" class="chip ativo">{crate::icones::icone("cofre")}"Cofre"</button></div>
                    <Show when=move || usar_codigo.get() fallback=move || view! {
                        <form on:submit=move |ev: SubmitEvent| { ev.prevent_default(); entrar(None); }>
                            <label for="mc-email">"E-mail ou CPF"</label><input id="mc-email" autocomplete="username" autocapitalize="none" spellcheck="false" prop:value=move || email.get() on:input=move |ev| email.set(event_target_value(&ev)) />
                            <label for="mc-senha">"Senha"</label><input id="mc-senha" type="password" autocomplete="current-password" prop:value=move || senha.get() on:input=move |ev| senha.set(event_target_value(&ev)) />
                            <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                            {move || apps.get().into_iter().map(|a| { let id = t(&a, "id"); view! { <button type="button" class="sec" on:click=move |_| entrar(Some(id.clone()))>{t(&a, "nome")}</button> } }).collect_view()}
                            <Show when=move || apps.get().is_empty()><button type="submit" id="mc-entrar" disabled=move || enviando.get() || email.get().is_empty() || senha.get().is_empty()>{move || if enviando.get() { "Entrando…" } else { "Entrar" }}</button></Show>
                            <button type="button" class="sec" id="mc-alternar" on:click=alternar_codigo>"Entrar com código por e-mail"</button>
                        </form> }>
                        <form on:submit=move |ev: SubmitEvent| { ev.prevent_default(); if codigo_challenge.get_untracked().is_some() { confirmar_codigo(None) } else { pedir_codigo(()) } }>
                            <label for="mc-email">"E-mail"</label><input id="mc-email" type="email" autocomplete="username" disabled=move || codigo_challenge.get().is_some() prop:value=move || email.get() on:input=move |ev| email.set(event_target_value(&ev)) />
                            <Show when=move || codigo_challenge.get().is_some()><label for="mc-codigo">"Código recebido por e-mail"</label><input id="mc-codigo" inputmode="numeric" autocomplete="one-time-code" maxlength="7" prop:value=move || codigo.get() on:input=move |ev| codigo.set(event_target_value(&ev)) /><p class="peq">"Enviamos um código de 6 dígitos para o seu e-mail. Vale por 5 minutos."</p></Show>
                            <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                            {move || apps.get().into_iter().map(|a| { let id = t(&a, "id"); view! { <button type="button" class="sec" on:click=move |_| confirmar_codigo(Some(id.clone()))>{t(&a, "nome")}</button> } }).collect_view()}
                            <button type="submit" id="mc-codigo-ok" disabled=move || enviando.get() || email.get().is_empty()>{move || if codigo_challenge.get().is_some() { "Entrar" } else { "Enviar código" }}</button>
                            <button type="button" class="sec" id="mc-alternar" on:click=alternar_codigo>"Entrar com senha"</button>
                        </form>
                    </Show>
                    <div class="rodape"><button type="button" class="sec" id="mc-master" on:click=move |_| mostrar_master.update(|m| *m = !*m)>{move || if mostrar_master.get() { "Esconder a entrada do master" } else { "Entrar como master" }}</button>
                        <Show when=move || mostrar_master.get()><MasterEntrada volta=v2.clone() /></Show></div>
                </div></div>
            } }.into_any(),
        }}
    }
}
