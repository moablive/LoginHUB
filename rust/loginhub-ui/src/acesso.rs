//! Ficha de acesso de um membro (tocar no nome na lista): onde a pessoa está autenticada, o Liberar de cada vaga, o celular vinculado
//! (biometria) com o link de ativação, os aparelhos liberados por admin, o código de artista e o histórico dos logins.
//! Conta de CPF tem DUAS vagas (celular e computador); conta de e-mail não fica presa: aparece o último login.

use crate::{kit::{Confirmar, Folha}, liberacoes::Liberacoes, uteis::*};
use leptos::prelude::*;
use serde_json::{json, Value};

fn liberado(p: &Value) -> bool {
    p.get("liberadoId").is_some_and(|x| !x.is_null())
}

fn rotulo_tipo(t: &str) -> &'static str {
    match t {
        "celular" => "Celular",
        "celular2" => "Segundo celular",
        "computador" => "Computador",
        "telegram" => "Telegram",
        "cofre" => "Cofre do LoginHUB",
        _ => "Aparelho",
    }
}

fn icone_tipo(t: &str) -> &'static str {
    match t {
        "computador" => "💻",
        "telegram" => "💬",
        "cofre" => "🔐",
        _ => "📱",
    }
}

fn selo_evento(e: &str) -> (&'static str, &'static str) {
    match e {
        "entrou" => ("Entrou", "selo ok"),
        "recusado" => ("Recusado", "selo erro"),
        "saiu" => ("Saiu", "selo"),
        "liberado" => ("Liberado", "selo alerta"),
        _ => ("Evento", "selo"),
    }
}

#[component]
pub fn AcessoUsuario(token: StoredValue<String>, app_id: String, usuario: Value, app2fa: bool, usa_codigo: bool, ao_fechar: Callback<()>, ao_recarregar: Callback<()>) -> impl IntoView {
    let uid = num(&usuario, "id");
    let login = txt(&usuario, "email");
    let ehcpf = eh_cpf(&login);
    let app = StoredValue::new(app_id);
    let dois_fatores = usuario.get("dois_fatores").map(|d| flag(d, "ativo")).unwrap_or(false);

    let dados = RwSignal::new(json!({ "presos": [], "registro": [] }));
    let carregando = RwSignal::new(true);
    let erro = RwSignal::new(String::new());
    let codigo = RwSignal::new(None::<Value>);
    let codigo_ocupado = RwSignal::new(false);
    let codigo_msg = RwSignal::new(String::new());
    let vinculo = RwSignal::new(None::<Value>);
    let convite_novo = RwSignal::new(None::<Value>);
    let gerando = RwSignal::new(false);
    let copiado = RwSignal::new(false);
    let a_desvincular = RwSignal::new(None::<Value>);
    let a_liberar = RwSignal::new(None::<Value>);
    let ocupado = RwSignal::new(false);

    let carregar = Callback::new(move |_: ()| {
        chamar(token, "GET", format!("/admin/apps/{}/aparelhos?usuario={uid}", app.get_value()), json!({}), move |s, v| {
            if s == 200 { dados.set(v) } else {
                dados.set(json!({ "presos": [], "registro": [] }));
                erro.set("Não foi possível carregar os acessos desta pessoa.".into());
            }
            carregando.set(false);
        });
    });
    let carregar_codigo = Callback::new(move |_: ()| {
        if !usa_codigo { return }
        chamar(token, "GET", format!("/admin/users/{uid}/codigo"), json!({}), move |s, v| {
            if s == 200 { codigo.set(v.get("codigo").filter(|c| !c.is_null()).cloned()) } else { codigo_msg.set("Não foi possível ler o código.".into()) }
        });
    });
    let carregar_vinculo = Callback::new(move |_: ()| {
        if !ehcpf { return }
        // App sem biometria (sem rpId) ou fora do escopo: a seção some.
        chamar(token, "GET", format!("/admin/users/{uid}/vinculo"), json!({}), move |s, v| vinculo.set(if s == 200 { Some(v) } else { None }));
    });
    carregar.run(());
    carregar_codigo.run(());
    carregar_vinculo.run(());

    // ---- código de artista
    let acao_codigo = Callback::new(move |(metodo, caminho, corpo, msg): (&'static str, String, Value, fn(&Value) -> String)| {
        codigo_ocupado.set(true);
        codigo_msg.set(String::new());
        chamar(token, metodo, caminho, corpo, move |s, v| {
            if ok(s) {
                codigo_msg.set(msg(&v));
                carregar_codigo.run(());
                ao_recarregar.run(());
            } else {
                codigo_msg.set("Não foi possível concluir.".into());
            }
            codigo_ocupado.set(false);
        });
    });
    let gerar = move |enviar: bool| {
        acao_codigo.run(("POST", format!("/admin/users/{uid}/codigo"), json!({ "enviar": enviar }), if enviar {
            |v| if flag(v, "enviado") { "Código novo gerado e enviado por e-mail.".into() } else { "Código novo gerado, mas o e-mail não saiu.".into() }
        } else { |_| "Código novo gerado.".into() }));
    };

    // ---- vínculo (biometria)
    let gerar_link = move |vaga: &'static str| {
        gerando.set(true);
        erro.set(String::new());
        copiado.set(false);
        chamar(token, "POST", format!("/admin/users/{uid}/vinculo"), json!({ "vaga": vaga }), move |s, v| {
            if ok(s) { convite_novo.set(Some(v)); carregar_vinculo.run(()) } else { erro.set("Não foi possível gerar o link de ativação.".into()) }
            gerando.set(false);
        });
    };
    let cancelar_link = move |_| {
        chamar(token, "DELETE", format!("/admin/users/{uid}/vinculo/convite"), json!({}), move |s, _| {
            if ok(s) { convite_novo.set(None); carregar_vinculo.run(()) } else { erro.set("Não foi possível cancelar o link.".into()) }
        });
    };
    let desvincular = Callback::new(move |_: ()| {
        let Some(a) = a_desvincular.get_untracked() else { return };
        ocupado.set(true);
        chamar(token, "DELETE", format!("/admin/users/{uid}/vinculo?vaga={}", txt(&a, "vaga")), json!({}), move |s, _| {
            if ok(s) { ao_recarregar.run(()); carregar.run(()); carregar_vinculo.run(()) } else { erro.set("Não foi possível tirar o aparelho.".into()) }
            ocupado.set(false);
            a_desvincular.set(None);
        });
    });

    // ---- liberar vaga / remover aparelho liberado
    let liberar = Callback::new(move |_: ()| {
        let Some(p) = a_liberar.get_untracked() else { return };
        ocupado.set(true);
        erro.set(String::new());
        let mut corpo = json!({ "por": "painel do hub", "app_id": app.get_value().parse::<i64>().ok(), "tipo": txt(&p, "tipo") });
        if liberado(&p) { corpo["liberado_id"] = json!(num(&p, "liberadoId")); }
        chamar(token, "POST", format!("/admin/aparelhos/{}/liberar", num(&p, "usuarioId")), corpo, move |s, _| {
            if ok(s) { ao_recarregar.run(()); carregar.run(()) } else { erro.set("Não foi possível liberar o aparelho.".into()) }
            ocupado.set(false);
            a_liberar.set(None);
        });
    });

    let presos = move || lista(&dados.get(), "presos");
    let vaga = move |tipo: &str| presos().into_iter().find(|p| txt(p, "tipo") == tipo && !liberado(p));
    let liberados = move || presos().into_iter().filter(liberado).collect::<Vec<_>>();
    let historico = move || lista(&dados.get(), "registro");
    let ultimo_login = move || historico().into_iter().find(|r| txt(r, "evento") == "entrou");

    let nome_usuario = txt(&usuario, "nome");
    let nome_u2 = nome_usuario.clone();
    let nome_u3 = nome_usuario.clone();

    view! {
        <Folha titulo=nome_usuario.clone() subtitulo=login.clone() ao_fechar=ao_fechar>
            <div id="ficha-acesso">
                <Show when=move || !erro.get().is_empty()><p class="erro esq" role="alert">{move || erro.get()}</p></Show>

                {(usa_codigo && !ehcpf).then(|| view! {
                    <section class="secao" id="secao-codigo"><div class="secao-topo"><h3>"Código de artista"</h3></div><div class="secao-corpo">
                        {move || match codigo.get() {
                            Some(c) => view! {
                                <p class="mono grande" id="codigo-artista">{txt(&c, "codigo")}</p>
                                <p class="peq">{format!("{} · {}",
                                    opt(&c, "enviadoEm").map(|e| format!("Enviado por e-mail {}", data_hora(&e))).unwrap_or_else(|| "Ainda não enviado por e-mail".into()),
                                    opt(&c, "primeiroUsoEm").map(|e| format!("usado pela 1ª vez {}", data_hora(&e))).unwrap_or_else(|| format!("vale para o 1º uso até {}", data_hora(&txt(&c, "expiraEm")))))}</p>
                                <div class="acoes esq-acoes">
                                    <button type="button" class="mini" id="codigo-copiar" on:click={ let cod = txt(&c, "codigo"); move |_| copiar(cod.clone(), move || codigo_msg.set("Código copiado.".into())) }>"Copiar"</button>
                                    <button type="button" class="mini sec" id="codigo-enviar" disabled=move || codigo_ocupado.get() on:click=move |_| acao_codigo.run(("POST", format!("/admin/users/{uid}/codigo/enviar"), json!({}), |v| if flag(v, "enviado") { "Código enviado por e-mail.".into() } else { "O e-mail não saiu.".into() }))>"Enviar por e-mail"</button>
                                    <button type="button" class="mini sec" id="codigo-gerar-enviar" disabled=move || codigo_ocupado.get() on:click=move |_| gerar(true)>"Gerar novo e enviar"</button>
                                    <button type="button" class="mini sec" id="codigo-revogar" disabled=move || codigo_ocupado.get() on:click=move |_| acao_codigo.run(("DELETE", format!("/admin/users/{uid}/codigo"), json!({}), |v| if flag(v, "revogado") { "Código revogado.".into() } else { "Não havia código ativo.".into() }))>"Revogar"</button>
                                </div>
                            }.into_any(),
                            None => view! {
                                <p class="sub esq">"Esta conta ainda não tem código de artista."</p>
                                <div class="acoes esq-acoes">
                                    <button type="button" class="mini" id="codigo-gerar" disabled=move || codigo_ocupado.get() on:click=move |_| gerar(false)>"Gerar código"</button>
                                    <button type="button" class="mini sec" id="codigo-gerar-e-enviar" disabled=move || codigo_ocupado.get() on:click=move |_| gerar(true)>"Gerar e enviar por e-mail"</button>
                                </div>
                            }.into_any(),
                        }}
                        <Show when=move || !codigo_msg.get().is_empty()><p class="peq" role="status" id="codigo-msg">{move || codigo_msg.get()}</p></Show>
                    </div></section>
                })}

                {(usa_codigo && !ehcpf).then({ let a = app.get_value(); move || view! { <Liberacoes token=token app_id=a usuario_id=uid /> } })}

                {move || (ehcpf && vinculo.get().is_some()).then(|| {
                    let v = vinculo.get().unwrap_or_default();
                    let aparelhos = lista(&v, "aparelhos");
                    let vazio = aparelhos.is_empty();
                    let obrig = flag(&v, "biometria_obrigatoria");
                    let dois = flag(&v, "dois_celulares");
                    let convite = v.get("convite").filter(|c| !c.is_null()).cloned();
                    view! {
                        <section class="secao" id="secao-vinculo"><div class="secao-topo"><h3>"Celular vinculado (biometria)"</h3></div>
                            {aparelhos.into_iter().map(|a| {
                                let a2 = a.clone();
                                let vaga_txt = if txt(&a, "vaga") == "celular2" { "Segundo celular" } else { "Celular" };
                                view! { <div class="linha-item"><div class="meio"><p><b>{txt(&a, "nome")}</b>" "<span class="selo ok">{vaga_txt}</span></p>
                                    <p class="peq">{format!("Vinculado {}{}", data_hora(&txt(&a, "criado_em")), opt(&a, "ultimo_uso").map(|u| format!(" · última biometria {}", quando(&u, Formato::Longo))).unwrap_or_default())}</p></div>
                                    <button type="button" class="mini sec tirar-vinculo" on:click=move |_| a_desvincular.set(Some(a2.clone()))>"Tirar"</button></div> }
                            }).collect_view()}
                            {vazio.then(|| view! { <p class="secao-corpo sub esq">{format!("Nenhum celular vinculado. {}", if obrig { "Esta conta só entra depois de vincular." } else { "Enquanto isso, entra com o autenticador." })}</p> })}
                            {move || match convite_novo.get() {
                                Some(c) => view! {
                                    <div class="secao-corpo"><p><b>{format!("Link de ativação ({})", if txt(&c, "vaga") == "celular2" { "Segundo celular" } else { "Celular" })}</b></p>
                                        <p class="mono" id="link-ativacao">{txt(&c, "url")}</p>
                                        <p class="peq">{format!("Vale uma vez, até {}. Ele só aparece agora: copie ou envie antes de fechar.", data_hora(&txt(&c, "expira_em")))}</p>
                                        <div class="acoes esq-acoes">
                                            <button type="button" class="mini" id="copiar-link" on:click={ let url = txt(&c, "url"); move |_| copiar(url.clone(), move || copiado.set(true)) }>{move || if copiado.get() { "Copiado" } else { "Copiar link" }}</button>
                                            <button type="button" class="mini sec" id="cancelar-link" on:click=cancelar_link>"Cancelar link"</button>
                                        </div></div>
                                }.into_any(),
                                None => match convite.clone() {
                                    Some(c) => view! { <div class="secao-corpo"><p class="peq">{format!("Link aberto ({}) gerado {}{}, vale até {}. Gerar outro cancela este.", if txt(&c, "vaga") == "celular2" { "Segundo celular" } else { "Celular" }, quando(&txt(&c, "criado_em"), Formato::Longo), opt(&c, "criado_por").map(|p| format!(" por {p}")).unwrap_or_default(), data_hora(&txt(&c, "expira_em")))}</p>
                                        <button type="button" class="mini sec" id="cancelar-link-aberto" on:click=cancelar_link>"Cancelar"</button></div> }.into_any(),
                                    None => ().into_any(),
                                },
                            }}
                            <div class="secao-corpo acoes esq-acoes">
                                <button type="button" class="mini" id="vincular-dispositivo" disabled=move || gerando.get() on:click=move |_| gerar_link("celular")>"Vincular dispositivo"</button>
                                {dois.then(|| view! { <button type="button" class="mini sec" id="vincular-celular2" disabled=move || gerando.get() on:click=move |_| gerar_link("celular2")>"Vincular segundo celular"</button> })}
                            </div>
                            <p class="secao-corpo peq">"A pessoa abre o link no celular, digita o CPF e ativa a biometria. Esse celular passa a ser a chave da conta: entra pela digital ou rosto e aprova o computador pelo QR. Um link novo troca o celular vinculado."</p>
                        </section>
                    }
                })}

                <Show when=move || (ehcpf || usa_codigo) && !liberados().is_empty()>
                    <section class="secao" id="secao-liberados"><div class="secao-topo"><h3>{move || format!("Aparelhos liberados ({})", liberados().len())}</h3></div>
                        {move || liberados().into_iter().map(|p| {
                            let p2 = p.clone();
                            let ip = opt(&p, "ip").map(|i| format!(" · IP {i}")).unwrap_or_default();
                            let por = opt(&p, "liberadoPor").map(|i| format!(" por {i}")).unwrap_or_default();
                            view! { <div class="linha-item" data-liberado=num(&p, "liberadoId").to_string()><div class="meio"><p><b>{opt(&p, "aparelhoNome").unwrap_or_else(|| "aparelho sem nome".into())}</b>" "<span class="selo ok">"Liberado"</span></p>
                                <p class="peq">{format!("{}{ip} · liberado {}{por} · último acesso {}", rotulo_tipo(&txt(&p, "tipo")), data_hora(&txt(&p, "desde")), quando(&txt(&p, "ultimoAcesso"), Formato::Longo))}</p></div>
                                <button type="button" class="mini perigo remover-liberado" on:click=move |_| a_liberar.set(Some(p2.clone()))>"Remover"</button></div> }
                        }).collect_view()}
                        <p class="secao-corpo peq">"O celular liberado entra pela biometria; o computador, pelo aplicativo instalado; o Telegram, com CPF + senha. Nenhum pede código. Sair do app não tira o aparelho daqui; Remover tira e a sessão dele cai em até 1 minuto."</p>
                    </section>
                </Show>

                <section class="secao" id="secao-onde"><div class="secao-topo"><h3>"Onde está autenticado"</h3></div>
                    {if ehcpf {
                        view! {
                            {["celular", "celular2", "computador", "telegram", "cofre"].into_iter().map(|tipo| view! {
                                {move || {
                                    let p = vaga(tipo);
                                    if p.is_none() && matches!(tipo, "celular2" | "telegram" | "cofre") { return ().into_any() }
                                    let rotulo = rotulo_tipo(tipo);
                                    match p {
                                        Some(p) => {
                                            let p2 = p.clone();
                                            let parado = flag(&p, "expirado");
                                            let ip = opt(&p, "ip").map(|i| format!(" · IP {i}")).unwrap_or_default();
                                            view! { <div class="linha-item" data-vaga=tipo><div class="meio"><p><b>{opt(&p, "aparelhoNome").unwrap_or_else(|| "aparelho sem nome".into())}</b>" "
                                                {if parado { view! { <span class="selo alerta">"Parado há mais de 12 h"</span> } } else { view! { <span class="selo ok">"Conectado"</span> } }}</p>
                                                <p class="peq">{format!("{rotulo}{ip} · desde {} · último acesso {}", data_hora(&txt(&p, "desde")), quando(&txt(&p, "ultimoAcesso"), Formato::Longo))}</p>
                                                {parado.then(|| view! { <p class="peq">"O próximo login de outro computador assume a vaga sozinho."</p> })}</div>
                                                <button type="button" class="mini liberar-vaga" on:click=move |_| a_liberar.set(Some(p2.clone()))>"Liberar"</button></div> }.into_any()
                                        }
                                        None => view! { <div class="linha-item" data-vaga=tipo><div class="meio"><p class="sub esq">{format!("{rotulo}: vaga livre")}</p>
                                            <p class="peq">{if carregando.get() { "Carregando…".to_string() } else { format!("O próximo login completo num {} ocupa esta vaga.", rotulo.to_lowercase()) }}</p></div></div> }.into_any(),
                                    }
                                }}
                            }).collect_view()}
                            <p class="secao-corpo peq">"Um celular e um computador por CPF. O computador pode ser compartilhado: quando outra pessoa entra nele, a vaga de quem estava antes é solta. Computador parado há mais de 12 h também libera a vaga."</p>
                        }.into_any()
                    } else {
                        view! { <div class="secao-corpo" id="ultimo-login">
                            {move || match ultimo_login() {
                                Some(u) => view! { <p><b>{opt(&u, "aparelhoNome").unwrap_or_else(|| "aparelho sem nome".into())}</b></p>
                                    <p class="peq">{format!("Último login {}{}", quando(&txt(&u, "criadoEm"), Formato::Longo), opt(&u, "ip").map(|i| format!(" · IP {i}")).unwrap_or_default())}</p> }.into_any(),
                                None if carregando.get() => view! { <p class="sub esq">"Carregando…"</p> }.into_any(),
                                None => view! { <p class="sub esq">"Sem login no registro (o registro começou em 04/11/2026 e guarda 6 meses)."</p> }.into_any(),
                            }}
                            <p class="peq">"Conta de e-mail: entra em mais de um aparelho, por isso não fica presa — aqui aparece o último login."</p></div> }.into_any()
                    }}
                    <p class="secao-corpo peq" id="estado-2fa">{if !app2fa { "2FA não se aplica a este aplicativo." } else if dois_fatores { "2FA ativo." } else { "2FA pendente: configura no próximo login." }}</p>
                </section>

                <section class="secao" id="secao-historico"><div class="secao-topo"><h3>{move || format!("Histórico de logins ({})", historico().len())}</h3></div>
                    <Show when=move || historico().is_empty()><p class="secao-corpo sub esq">{move || if carregando.get() { "Carregando…" } else { "Sem eventos no registro (começou em 04/11/2026 e guarda 6 meses)." }}</p></Show>
                    <Show when=move || { historico().len() >= 200 }><p class="secao-corpo peq">"Mostrando os 200 eventos mais recentes."</p></Show>
                    {move || historico().into_iter().map(|r| {
                        let (rot, cls) = selo_evento(&txt(&r, "evento"));
                        view! { <div class="linha-item evento"><span class=cls>{rot}</span>
                            <span class="meio">{format!("{} {}{}{}", icone_tipo(&txt(&r, "tipo")), opt(&r, "aparelhoNome").unwrap_or_else(|| "aparelho sem nome".into()), opt(&r, "ip").map(|i| format!(" · {i}")).unwrap_or_default(), opt(&r, "detalhe").map(|d| format!(" — {d}")).unwrap_or_default())}</span>
                            <span class="peq" title=data_hora(&txt(&r, "criadoEm"))>{quando(&txt(&r, "criadoEm"), Formato::Longo)}</span></div> }
                    }).collect_view()}
                </section>
            </div>
        </Folha>
        {move || a_liberar.get().map(|p| {
            let rem = liberado(&p);
            let aparelho = opt(&p, "aparelhoNome").unwrap_or_else(|| "aparelho sem nome".into());
            let tipo = txt(&p, "tipo");
            view! { <Confirmar
                titulo=if rem { format!("Remover “{aparelho}” de {nome_u2}?") } else { format!("Liberar o {tipo} de {nome_u2}?") }
                mensagem=if rem { "O aparelho sai da lista de liberados e a sessão dele cai em até 1 minuto. Para entrar de novo, ele pede liberação outra vez.".to_string() } else { format!("A vaga de {tipo} sai de “{aparelho}” e a sessão dele cai em até 1 minuto. A outra vaga não muda.") }
                confirmar=if rem { "Remover" } else { "Liberar" } perigo=false ocupado=ocupado ao_confirmar=liberar ao_fechar=Callback::new(move |_| a_liberar.set(None)) /> }
        })}
        {move || a_desvincular.get().map(|a| view! { <Confirmar titulo=format!("Tirar o celular vinculado de {nome_u3}?") mensagem=format!("“{}” perde a biometria e a vaga na hora. Para entrar de novo, a pessoa precisa de um link novo.", txt(&a, "nome"))
            confirmar="Tirar" perigo=false ocupado=ocupado ao_confirmar=desvincular ao_fechar=Callback::new(move |_| a_desvincular.set(None)) /> })}
    }
}
