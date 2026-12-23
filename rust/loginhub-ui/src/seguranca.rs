//! `/seguranca`: a pessoa logada ativa, troca os códigos ou desativa o aplicativo autenticador. Ativar e desativar sem o celular passam
//! antes por um código enviado ao e-mail (prova de que é a dona da conta). A Master Key não tem 2FA: a tela só explica.

use crate::{api, sessao};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::{hooks::use_navigate, NavigateOptions};
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq)]
enum Etapa {
    Carregando,
    Inicio,
    Email,
    Qr,
    Codigos,
    NovosCodigos,
    Desativar,
}

fn so_digitos(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn traduzir(d: &Value) -> String {
    match d.get("error").and_then(|e| e.as_str()) {
        Some("CODIGO_INVALIDO") => "Código inválido ou expirado. Confira e tente de novo.".into(),
        Some("CODIGO_EMAIL_AUSENTE") => "Confirme o código enviado ao seu e-mail.".into(),
        Some("OBRIGATORIO") => "A verificação em duas etapas é exigida nesta conta e não pode ser desativada por você.".into(),
        Some("JA_ATIVO") => "O aplicativo autenticador já está ativo.".into(),
        _ => api::mensagem(d, "Não foi possível concluir. Tente de novo."),
    }
}

#[component]
pub fn Seguranca() -> impl IntoView {
    let navegar = use_navigate();
    let Some(token) = sessao::ler() else {
        navegar("/login", NavigateOptions { replace: true, ..Default::default() });
        return view! { <div></div> }.into_any();
    };
    let etapa = RwSignal::new(Etapa::Carregando);
    let master = RwSignal::new(false);
    let ativo = RwSignal::new(false);
    let restantes = RwSignal::new(0i64);
    let pode_desativar = RwSignal::new(false);
    let conta_cpf = RwSignal::new(false);
    let erro = RwSignal::new(None::<String>);
    let aviso = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let desafio = RwSignal::new(String::new());
    let cod_email = RwSignal::new(String::new());
    let cod_app = RwSignal::new(String::new());
    let segredo = RwSignal::new(String::new());
    let uri = RwSignal::new(String::new());
    let codigos = RwSignal::new(Vec::<String>::new());
    let perdi = RwSignal::new(false);

    let carregar = {
        let token = token.clone();
        Callback::new(move |_: ()| {
            let token = token.clone();
            spawn_local(async move {
                if let Ok((200, eu)) = api::get("/admin/eu", Some(&token)).await {
                    if eu.get("master") == Some(&Value::Bool(true)) {
                        master.set(true);
                    }
                }
                match api::get("/auth/2fa/status", Some(&token)).await {
                    Ok((200, s)) => {
                        ativo.set(s.get("ativo") == Some(&Value::Bool(true)));
                        restantes.set(s.get("backupCodesRestantes").and_then(|v| v.as_i64()).unwrap_or(0));
                        pode_desativar.set(s.get("podeDesativar") == Some(&Value::Bool(true)));
                        conta_cpf.set(s.get("contaDeCpf") == Some(&Value::Bool(true)));
                    }
                    Ok((_, d)) => erro.set(Some(traduzir(&d))),
                    Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
                }
                etapa.set(Etapa::Inicio);
            });
        })
    };
    carregar.run(());

    // Uma chamada com o estado de "ocupado" e o erro traduzido; `ok` recebe o corpo quando o hub responde 200.
    let chamar = {
        let token = token.clone();
        move |caminho: &'static str, corpo: Value, ok: Callback<Value>| {
            if ocupado.get_untracked() {
                return;
            }
            ocupado.set(true);
            erro.set(None);
            let token = token.clone();
            spawn_local(async move {
                match api::post(caminho, &corpo, Some(&token)).await {
                    Ok((200, d)) => ok.run(d),
                    Ok((_, d)) => erro.set(Some(traduzir(&d))),
                    Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
                }
                ocupado.set(false);
            });
        }
    };

    let pedir_email = {
        let chamar = chamar.clone();
        Callback::new(move |_: ()| {
            aviso.set(None);
            chamar("/auth/2fa/email-code", json!({}), Callback::new(move |d: Value| {
                desafio.set(d.get("challengeId").and_then(|v| v.as_str()).unwrap_or_default().to_string());
                cod_email.set(String::new());
                aviso.set(Some("Código enviado para o seu e-mail.".into()));
            }));
        })
    };
    let comecar = move |_| {
        etapa.set(Etapa::Email);
        pedir_email.run(());
    };
    let confirmar_email = {
        let chamar = chamar.clone();
        Callback::new(move |ev: leptos::ev::SubmitEvent| {
            ev.prevent_default();
            let corpo = json!({ "challengeId": desafio.get_untracked(), "codigoEmail": so_digitos(&cod_email.get_untracked()) });
            chamar("/auth/2fa/setup", corpo, Callback::new(move |d: Value| {
                segredo.set(d.get("secret").and_then(|v| v.as_str()).unwrap_or_default().to_string());
                uri.set(d.get("otpauthUri").and_then(|v| v.as_str()).unwrap_or_default().to_string());
                cod_app.set(String::new());
                aviso.set(None);
                etapa.set(Etapa::Qr);
            }));
        })
    };
    let guardar_codigos = move |d: Value| {
        codigos.set(d.get("backupCodes").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default());
        etapa.set(Etapa::Codigos);
    };
    let confirmar_app = {
        let chamar = chamar.clone();
        Callback::new(move |ev: leptos::ev::SubmitEvent| {
            ev.prevent_default();
            chamar("/auth/2fa/verify-setup", json!({ "codigo": so_digitos(&cod_app.get_untracked()) }), Callback::new(guardar_codigos));
        })
    };
    let gerar_novos = {
        let chamar = chamar.clone();
        Callback::new(move |ev: leptos::ev::SubmitEvent| {
            ev.prevent_default();
            chamar("/auth/2fa/backup-codes", json!({ "codigo": so_digitos(&cod_app.get_untracked()) }), Callback::new(guardar_codigos));
        })
    };
    let desativar = {
        let chamar = chamar.clone();
        Callback::new(move |ev: leptos::ev::SubmitEvent| {
            ev.prevent_default();
            let corpo = if perdi.get_untracked() {
                json!({ "challengeId": desafio.get_untracked(), "codigoEmail": so_digitos(&cod_email.get_untracked()) })
            } else {
                let c = so_digitos(&cod_app.get_untracked());
                if c.len() > 6 { json!({ "backupCode": c }) } else { json!({ "codigo": c }) }
            };
            chamar("/auth/2fa/disable", corpo, Callback::new(move |_| { etapa.set(Etapa::Carregando); carregar.run(()); }));
        })
    };
    let abrir_desativar = move |_| {
        perdi.set(false);
        cod_app.set(String::new());
        cod_email.set(String::new());
        aviso.set(None);
        erro.set(None);
        etapa.set(Etapa::Desativar);
    };
    let escolher_perdi = move |_| {
        perdi.set(true);
        pedir_email.run(());
    };
    let voltar = move |_| { erro.set(None); aviso.set(None); etapa.set(Etapa::Inicio); };
    let concluir = move |_| { codigos.set(vec![]); etapa.set(Etapa::Carregando); carregar.run(()); };
    let reenviar = move |_| pedir_email.run(());
    let campo = |sinal: RwSignal<String>, id: &'static str| view! {
        <input id=id class="codigo" inputmode="numeric" autocomplete="one-time-code" maxlength="16" placeholder="000000"
            prop:value=move || sinal.get() on:input=move |ev| sinal.set(event_target_value(&ev)) />
    };
    let ir_painel = {
        let navegar = use_navigate();
        move |_| navegar("/dashboard", NavigateOptions::default())
    };

    view! {
        <div class="centro"><div class="cartao">
            <h1>"Segurança da conta"</h1>
            <p class="sub">"Reforce o seu acesso com um aplicativo autenticador, quando quiser."</p>
            <Show when=move || master.get()>
                <p class="sub">"A Master Key não tem verificação em duas etapas por aplicativo: o acesso dela é pela chave ou pela digital cadastrada no painel."</p>
            </Show>
            <Show when=move || !master.get()>
                {move || match etapa.get() {
                    Etapa::Carregando => view! { <p class="sub">"Carregando…"</p> }.into_any(),
                    Etapa::Inicio if conta_cpf.get() => view! { <p class="sub">"O aplicativo autenticador é exigido na sua conta e já está ativo."</p> }.into_any(),
                    Etapa::Inicio if !ativo.get() => view! {
                        <p class="sub">"Hoje, a cada acesso, enviamos um código de 6 dígitos para o seu e-mail. Para mais segurança, use um aplicativo autenticador: o código passa a vir do seu celular."</p>
                        <button type="button" id="ativar" on:click=comecar>"Ativar com app autenticador"</button>
                    }.into_any(),
                    Etapa::Inicio => view! {
                        <p class="sub">"Seus acessos pedem o código do aplicativo autenticador. Códigos de recuperação disponíveis: "<strong>{move || restantes.get()}</strong>"."</p>
                        <button type="button" class="sec" id="novos" on:click=move |_| { cod_app.set(String::new()); erro.set(None); etapa.set(Etapa::NovosCodigos); }>"Gerar novos códigos de recuperação"</button>
                        <Show when=move || pode_desativar.get() fallback=|| view! { <p class="sub">"Esta verificação é exigida pela sua conta e não pode ser desativada por aqui."</p> }>
                            <button type="button" class="perigo" id="desativar" on:click=abrir_desativar>"Desativar"</button>
                        </Show>
                    }.into_any(),
                    Etapa::Email => view! {
                        <form on:submit=move |ev| confirmar_email.run(ev)>
                            <p class="sub">"Para ativar, confirme que é você: enviamos um código de 6 dígitos para o seu e-mail."</p>
                            {campo(cod_email, "codigo-email")}
                            <button type="submit" disabled=move || ocupado.get() || so_digitos(&cod_email.get()).len() != 6>"Continuar"</button>
                            <button type="button" class="sec" on:click=reenviar>"Reenviar código"</button>
                            <button type="button" class="sec" on:click=voltar>"Cancelar"</button>
                        </form>
                    }.into_any(),
                    Etapa::Qr => view! {
                        <form on:submit=move |ev| confirmar_app.run(ev)>
                            <p class="sub">"Abra o aplicativo autenticador, escaneie o QR (ou digite a chave) e informe o código de 6 dígitos."</p>
                            <div class="qr" inner_html=crate::autenticador::qr_svg(&uri.get())></div>
                            <p class="peq">"Chave manual"</p>
                            <code class="chave">{move || segredo.get()}</code>
                            {campo(cod_app, "codigo-app")}
                            <button type="submit" disabled=move || ocupado.get() || so_digitos(&cod_app.get()).len() != 6>"Ativar"</button>
                            <button type="button" class="sec" on:click=voltar>"Cancelar"</button>
                        </form>
                    }.into_any(),
                    Etapa::Codigos => view! {
                        <p class="aviso"><strong>"Guarde estes códigos agora."</strong>" Cada um vale uma vez e serve se você perder o celular. Eles não aparecem de novo."</p>
                        <ul class="codigos">{move || codigos.get().into_iter().map(|c| view! { <li>{c}</li> }).collect_view()}</ul>
                        <button type="button" id="concluir" on:click=concluir>"Já guardei, concluir"</button>
                    }.into_any(),
                    Etapa::NovosCodigos => view! {
                        <form on:submit=move |ev| gerar_novos.run(ev)>
                            <p class="sub">"Digite o código atual do aplicativo autenticador. Os códigos de recuperação anteriores deixam de valer."</p>
                            {campo(cod_app, "codigo-app")}
                            <button type="submit" disabled=move || ocupado.get() || so_digitos(&cod_app.get()).len() != 6>"Gerar novos códigos"</button>
                            <button type="button" class="sec" on:click=voltar>"Cancelar"</button>
                        </form>
                    }.into_any(),
                    Etapa::Desativar => view! {
                        <form on:submit=move |ev| desativar.run(ev)>
                            <Show when=move || !perdi.get() fallback=move || view! {
                                <p class="sub">"Enviamos um código de 6 dígitos para o seu e-mail. Digite-o para desativar o aplicativo autenticador."</p>
                                {campo(cod_email, "codigo-email")}
                                <button type="button" class="sec" on:click=reenviar>"Reenviar código"</button>
                            }>
                                <p class="sub">"Para desativar, digite o código atual do aplicativo (ou um código de recuperação). Depois disso, os acessos voltam a pedir o código enviado ao seu e-mail."</p>
                                {campo(cod_app, "codigo-app")}
                                <button type="button" class="sec" on:click=escolher_perdi>"Perdi o celular — usar um código enviado ao e-mail"</button>
                            </Show>
                            <button type="submit" class="perigo" disabled=move || ocupado.get()>"Desativar"</button>
                            <button type="button" class="sec" on:click=voltar>"Cancelar"</button>
                        </form>
                    }.into_any(),
                }}
            </Show>
            <Show when=move || aviso.get().is_some() && erro.get().is_none()><p class="ok">{move || aviso.get().unwrap_or_default()}</p></Show>
            <Show when=move || erro.get().is_some()><p class="erro">{move || erro.get().unwrap_or_default()}</p></Show>
            <button type="button" class="sec" on:click=ir_painel>"Voltar ao painel"</button>
        </div></div>
    }
    .into_any()
}
