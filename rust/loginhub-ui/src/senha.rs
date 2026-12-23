//! `/setup-password?token=…`: o primeiro acesso de quem recebeu o convite define a senha. Se a conta exige 2FA, a tela emenda no
//! enrolamento (conta nova) ou no código (conta que já tem); o QR é desenhado aqui, nunca no e-mail.

use crate::{api, autenticador::Autenticador, sessao};
use leptos::{ev::SubmitEvent, prelude::*, task::spawn_local};
use leptos_router::{hooks::{use_navigate, use_query_map}, NavigateOptions};
use serde_json::{json, Value};

#[derive(Clone, PartialEq)]
enum Etapa {
    Senha,
    /// Conta que já tem 2FA: o hub devolve um desafio em vez da sessão.
    Desafio(String),
    /// Conta nova num convite que exige 2FA: o passe de enrolamento vem no lugar da sessão.
    Enrolar(String),
    /// Enrolou, mas a conta não é do painel (convite de outro app): a pessoa volta ao app dela.
    ProntoNoApp,
    Sucesso,
}

#[component]
pub fn DefinirSenha() -> impl IntoView {
    let token = use_query_map().read_untracked().get("token");
    let etapa = RwSignal::new(Etapa::Senha);
    let senha = RwSignal::new(String::new());
    let confirmacao = RwSignal::new(String::new());
    let codigo = RwSignal::new(String::new());
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let navegar = use_navigate();

    let salvar = {
        let token = token.clone();
        move |ev: SubmitEvent| {
            ev.prevent_default();
            let Some(t) = token.clone() else { return };
            let (s, c) = (senha.get_untracked(), confirmacao.get_untracked());
            if s.chars().count() < 6 {
                return erro.set(Some("A senha deve ter pelo menos 6 caracteres.".into()));
            }
            if s != c {
                return erro.set(Some("As senhas não coincidem.".into()));
            }
            ocupado.set(true);
            erro.set(None);
            spawn_local(async move {
                match api::post("/auth/setup-password", &json!({ "token": t, "novaSenha": s }), None).await {
                    Ok((200, d)) if d.get("requires2FA") == Some(&Value::Bool(true)) && d.get("challengeToken").is_some() => {
                        etapa.set(Etapa::Desafio(d["challengeToken"].as_str().unwrap_or_default().to_string()));
                    }
                    Ok((200, d)) if d.get("require2FASetup") == Some(&Value::Bool(true)) => {
                        etapa.set(Etapa::Enrolar(d.get("token").and_then(|v| v.as_str()).unwrap_or_default().to_string()));
                    }
                    Ok((200, _)) => etapa.set(Etapa::Sucesso),
                    Ok((_, d)) => erro.set(Some(api::mensagem(&d, "Erro ao definir a senha. O link pode ter expirado."))),
                    Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
                }
                ocupado.set(false);
            });
        }
    };

    let verificar = {
        let navegar = navegar.clone();
        move |ev: SubmitEvent| {
            ev.prevent_default();
            let Etapa::Desafio(d) = etapa.get_untracked() else { return };
            let c = codigo.get_untracked();
            ocupado.set(true);
            erro.set(None);
            let navegar = navegar.clone();
            spawn_local(async move {
                match api::post("/auth/2fa/verify", &json!({ "challengeToken": d, "codigo": c.trim() }), None).await {
                    Ok((200, _)) => {
                        etapa.set(Etapa::Sucesso);
                        let _ = navegar;
                    }
                    Ok((_, d)) => erro.set(Some(api::mensagem(&d, "Código inválido."))),
                    Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
                }
                ocupado.set(false);
            });
        }
    };

    // Depois dos códigos de recuperação: se o passe abre o painel (`/admin/eu`) é um admin de organização e entra direto.
    let apos_enrolar = {
        let navegar = navegar.clone();
        move |passe: String| {
            let navegar = navegar.clone();
            spawn_local(async move {
                match api::get("/admin/eu", Some(&passe)).await {
                    Ok((200, _)) => {
                        sessao::gravar(&passe);
                        navegar("/dashboard", NavigateOptions::default());
                    }
                    _ => etapa.set(Etapa::ProntoNoApp),
                }
            });
        }
    };

    // Sucesso leva ao login depois de 3 segundos.
    Effect::new({
        let navegar = navegar.clone();
        move |_| {
            if etapa.get() == Etapa::Sucesso {
                let navegar = navegar.clone();
                set_timeout(move || navegar("/login", NavigateOptions::default()), std::time::Duration::from_secs(3));
            }
        }
    });

    view! {
        <div class="centro"><div class="cartao">
            {move || match (token.clone(), etapa.get()) {
                (None, _) => view! {
                    <h1>"Link inválido"</h1>
                    <p class="sub">"Não foi possível encontrar o token de acesso. O link pode estar quebrado ou já foi utilizado."</p>
                    <a class="botao" href="/login">"Ir para o login"</a>
                }.into_any(),
                (_, Etapa::Desafio(_)) => view! {
                    <h1>"Senha definida. Confirme quem é você."</h1>
                    <p class="sub">"Esta conta tem verificação em duas etapas. Informe o código de verificação (do e-mail ou do seu autenticador)."</p>
                    <form on:submit=verificar.clone()>
                        <label for="codigo">"Código de 6 dígitos"</label>
                        <input id="codigo" class="codigo" inputmode="numeric" autocomplete="one-time-code" prop:value=move || codigo.get() on:input=move |ev| codigo.set(event_target_value(&ev)) />
                        <button type="submit" disabled=move || ocupado.get()>{move || if ocupado.get() { "Verificando…" } else { "Verificar" }}</button>
                    </form>
                }.into_any(),
                (_, Etapa::Enrolar(passe)) => {
                    let ao_concluir = apos_enrolar.clone();
                    let p = passe.clone();
                    view! {
                        <h1>"Senha definida. Falta um passo."</h1>
                        <p class="sub">"Este convite exige verificação em duas etapas. Tenha o celular à mão com o Google Authenticator instalado."</p>
                        <Autenticador token=passe continuar=("Já guardei os códigos — entrar", Callback::new(move |_| ao_concluir(p.clone()))) />
                    }.into_any()
                }
                (_, Etapa::ProntoNoApp) => view! {
                    <h1>"Tudo pronto!"</h1>
                    <p class="sub">"Senha definida. Volte ao aplicativo e entre com o seu e-mail e a senha nova; enviaremos um código de verificação para o seu e-mail."</p>
                }.into_any(),
                (_, Etapa::Sucesso) => view! {
                    <h1>"Senha definida!"</h1>
                    <p class="sub">"Sua senha foi configurada com sucesso. Você já pode acessar a plataforma."</p>
                    <p class="sub">"Redirecionando para o login…"</p>
                }.into_any(),
                (_, Etapa::Senha) => view! {
                    <h1>"Defina sua senha"</h1>
                    <p class="sub">"Crie uma senha segura para o seu primeiro acesso."</p>
                    <form on:submit=salvar.clone()>
                        <label for="nova">"Nova senha"</label>
                        <input id="nova" type="password" autocomplete="new-password" placeholder="Mínimo de 6 caracteres" prop:value=move || senha.get() on:input=move |ev| senha.set(event_target_value(&ev)) />
                        <label for="conf">"Confirme a senha"</label>
                        <input id="conf" type="password" autocomplete="new-password" placeholder="Repita a senha" prop:value=move || confirmacao.get() on:input=move |ev| confirmacao.set(event_target_value(&ev)) />
                        <button type="submit" disabled=move || ocupado.get()>{move || if ocupado.get() { "Salvando…" } else { "Salvar senha e acessar" }}</button>
                    </form>
                }.into_any(),
            }}
            <Show when=move || erro.get().is_some()><p class="erro">{move || erro.get().unwrap_or_default()}</p></Show>
        </div></div>
    }
}
