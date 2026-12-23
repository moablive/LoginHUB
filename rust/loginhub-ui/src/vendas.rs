//! Vendas do app por assinatura mensal (`/apps/:id/vendas`): preço, link da página de venda, afiliados (criar, editar, apagar, pagar comissão),
//! assinantes (reenviar acesso, cancelar) e a conferência no Mercado Pago. O dinheiro entra pelo Mercado Pago, no cartão, todo mês; "Pagar"
//! só REGISTRA que o repasse ao afiliado foi feito (o Pix é por fora).

use crate::{
    api,
    kit::{mascara_cpf_cnpj, mascara_telefone, Confirmar, Folha},
    sessao,
    uteis::*,
};
use crate::casca::Casca;
use leptos::{ev::SubmitEvent, prelude::*, task::spawn_local};
use leptos_router::{hooks::{use_navigate, use_params_map}, NavigateOptions};
use serde_json::{json, Value};

fn fnum(v: &Value, k: &str) -> f64 {
    match v.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.replace(',', ".").parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// "1.234,56" (duas casas, ponto nos milhares).
fn numero_br(v: f64) -> String {
    let c = (v.abs() * 100.0).round() as u64;
    let inteiro = (c / 100).to_string();
    let mut g = String::new();
    for (i, ch) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i) % 3 == 0 { g.push('.') }
        g.push(ch);
    }
    format!("{}{g},{:02}", if v < 0.0 { "-" } else { "" }, c % 100)
}

fn dinheiro(v: f64) -> String {
    format!("R$ {}", numero_br(v))
}

/// "5%", "7,5%": até duas casas, sem zeros à direita.
fn pct(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{}%", s.replace('.', ","))
}

/// ISO → "dd/mm/aaaa" (ou "—").
fn dia(iso: &str) -> String {
    if iso.is_empty() { return "—".into() }
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_str(iso));
    if d.get_time().is_nan() { return "—".into() }
    format!("{:02}/{:02}/{}", d.get_date(), d.get_month() + 1, d.get_full_year())
}

fn status_assinatura(s: &str) -> (&'static str, &'static str) {
    match s {
        "ativa" => ("Ativa", "selo ok"),
        "pausada" => ("Pausada", "selo alerta"),
        "cancelada" => ("Cancelada", "selo erro"),
        _ => ("Iniciada", "selo"),
    }
}

type Depois = Box<dyn FnOnce(&Value) -> Result<Option<String>, String>>;

#[component]
pub fn Vendas() -> impl IntoView {
    let navegar = use_navigate();
    let Some(tok) = sessao::ler() else {
        navegar("/login", NavigateOptions { replace: true, ..Default::default() });
        return view! { <div></div> }.into_any();
    };
    let token = StoredValue::new(tok);
    let app_id = StoredValue::new(use_params_map().read_untracked().get("id").unwrap_or_default());

    let app = RwSignal::new(None::<Value>);
    let painel = RwSignal::new(None::<Value>);
    let carregando = RwSignal::new(true);
    let ocupado = RwSignal::new(false);
    let erro = RwSignal::new(None::<String>);
    let aviso = RwSignal::new(None::<String>);
    let copiado = RwSignal::new(None::<String>);
    let preco = RwSignal::new(String::new());
    let comissao_padrao = RwSignal::new(String::new());
    let a_venda = RwSignal::new(true);
    let filtro = RwSignal::new("ativas".to_string());
    // Afiliado em edição (id 0 = novo).
    let af_aberto = RwSignal::new(false);
    let (af_id, af_nome, af_email, af_pix, af_codigo, af_comissao, af_ativo) = (RwSignal::new(0i64), RwSignal::new(String::new()), RwSignal::new(String::new()), RwSignal::new(String::new()), RwSignal::new(String::new()), RwSignal::new(String::new()), RwSignal::new(true));
    let a_apagar = RwSignal::new(None::<Value>);
    let a_pagar = RwSignal::new(None::<Value>);
    let a_cancelar = RwSignal::new(None::<Value>);

    let carregar = {
        let navegar = navegar.clone();
        Callback::new(move |_: ()| {
            let navegar = navegar.clone();
            spawn_local(async move {
                let (t, id) = (token.get_value(), app_id.get_value());
                let (a, p) = (api::get(&format!("/admin/apps/{id}"), Some(&t)).await, api::get(&format!("/admin/apps/{id}/vendas"), Some(&t)).await);
                match (a, p) {
                    (Ok((200, a)), Ok((200, p))) => {
                        let plano = p.get("plano").cloned().filter(|x| !x.is_null());
                        preco.set(plano.as_ref().map(|pl| numero_br(fnum(pl, "valor"))).unwrap_or_default());
                        comissao_padrao.set(plano.as_ref().map(|pl| fnum(pl, "comissao_padrao_pct").to_string().replace('.', ",")).unwrap_or_else(|| "5".into()));
                        a_venda.set(plano.as_ref().map(|pl| pl.get("ativo") != Some(&Value::Bool(false))).unwrap_or(true));
                        app.set(Some(a));
                        painel.set(Some(p));
                    }
                    (Ok((401 | 403, _)), _) | (_, Ok((401 | 403, _))) => {
                        sessao::limpar();
                        return navegar("/login", NavigateOptions { replace: true, ..Default::default() });
                    }
                    (Err(x), _) | (_, Err(x)) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
                    (a, p) => {
                        let falha = [a, p].into_iter().filter_map(Result::ok).find(|(s, _)| *s != 200).map(|(_, v)| v).unwrap_or(Value::Null);
                        erro.set(Some(api::mensagem(&falha, "Não foi possível carregar as vendas.")));
                    }
                }
                carregando.set(false);
            });
        })
    };
    carregar.run(());

    // Chama a API, recarrega a página e mostra o aviso (ou o erro) do desfecho.
    let rodar = move |metodo: &'static str, caminho: String, corpo: Value, depois: Depois, padrao: &'static str, ao_dar_certo: Option<Callback<()>>| {
        ocupado.set(true);
        erro.set(None);
        aviso.set(None);
        chamar(token, metodo, caminho, corpo, move |s, v| {
            ocupado.set(false);
            if !ok(s) {
                return erro.set(Some(api::mensagem(&v, padrao)));
            }
            match depois(&v) {
                Ok(m) => {
                    if let Some(c) = ao_dar_certo { c.run(()) }
                    carregar.run(());
                    if let Some(m) = m { aviso.set(Some(m)) }
                }
                Err(m) => erro.set(Some(m)),
            }
        });
    };

    let base = move || app.get().map(|a| txt(&a, "platform_url").trim_end_matches('/').to_string()).unwrap_or_default();
    let link_da_pagina = move || { let b = base(); if b.is_empty() { String::new() } else { format!("{b}/assine") } };

    let copiar_link = Callback::new(move |t: String| {
        let t2 = t.clone();
        copiar(t, move || { copiado.set(Some(t2.clone())); set_timeout(move || copiado.set(None), std::time::Duration::from_millis(2000)) });
    });

    let salvar_plano = move |ev: SubmitEvent| {
        ev.prevent_default();
        rodar("PUT", format!("/admin/apps/{}/plano", app_id.get_value()),
            json!({ "valor": preco.get_untracked(), "comissao_padrao_pct": comissao_padrao.get_untracked(), "ativo": a_venda.get_untracked() }),
            Box::new(|_| Ok(Some("Preço salvo. Vale para as próximas assinaturas; quem já assina continua com o valor atual.".into()))), "Não foi possível salvar o preço.", None);
    };

    let abrir_afiliado = Callback::new(move |a: Option<Value>| {
        match a {
            Some(a) => {
                af_id.set(num(&a, "id"));
                af_nome.set(txt(&a, "nome"));
                af_email.set(txt(&a, "email"));
                af_pix.set(txt(&a, "chave_pix"));
                af_codigo.set(txt(&a, "codigo"));
                af_comissao.set(if a.get("comissao_pct").is_none_or(|c| c.is_null()) { String::new() } else { fnum(&a, "comissao_pct").to_string().replace('.', ",") });
                af_ativo.set(flag(&a, "ativo"));
            }
            None => {
                af_id.set(0);
                for s in [af_nome, af_email, af_pix, af_codigo, af_comissao] { s.set(String::new()) }
                af_ativo.set(true);
            }
        }
        af_aberto.set(true);
    });
    let salvar_afiliado = move |ev: SubmitEvent| {
        ev.prevent_default();
        if af_nome.get_untracked().trim().is_empty() { return }
        let com = af_comissao.get_untracked();
        let corpo = json!({ "nome": af_nome.get_untracked(), "email": af_email.get_untracked(), "chave_pix": af_pix.get_untracked(), "codigo": af_codigo.get_untracked(),
            "comissao_pct": if com.trim().is_empty() { Value::Null } else { json!(com.trim()) }, "ativo": af_ativo.get_untracked() });
        let id = af_id.get_untracked();
        let (metodo, caminho) = if id > 0 { ("PUT", format!("/admin/afiliados/{id}")) } else { ("POST", format!("/admin/apps/{}/afiliados", app_id.get_value())) };
        rodar(metodo, caminho, corpo, Box::new(|_| Ok(None)), "Não foi possível salvar o afiliado.", Some(Callback::new(move |_| af_aberto.set(false))));
    };
    let apagar_afiliado = Callback::new(move |_: ()| {
        let Some(a) = a_apagar.get_untracked() else { return };
        a_apagar.set(None);
        rodar("DELETE", format!("/admin/afiliados/{}", num(&a, "id")), json!({}), Box::new(|_| Ok(None)), "Não foi possível apagar o afiliado.", None);
    });
    let pagar_comissao = Callback::new(move |_: ()| {
        let Some(a) = a_pagar.get_untracked() else { return };
        a_pagar.set(None);
        let nome = txt(&a, "nome");
        rodar("POST", format!("/admin/afiliados/{}/pagar-comissoes", num(&a, "id")), json!({}),
            Box::new(move |v| Ok(Some(format!("{} de comissão de {nome} marcados como pagos.", dinheiro(fnum(v, "total")))))), "Não foi possível registrar o pagamento.", None);
    });
    let cancelar_assinatura = Callback::new(move |_: ()| {
        let Some(a) = a_cancelar.get_untracked() else { return };
        a_cancelar.set(None);
        let nome = txt(&a, "nome");
        rodar("POST", format!("/admin/assinaturas/{}/cancelar", num(&a, "id")), json!({}),
            Box::new(move |_| Ok(Some(format!("Assinatura de {nome} cancelada. O Mercado Pago não cobra mais e o acesso foi desligado.")))), "Não foi possível cancelar a assinatura.", None);
    });
    let reenviar = Callback::new(move |a: Value| {
        let email = txt(&a, "email");
        rodar("POST", format!("/admin/assinaturas/{}/reenviar-acesso", num(&a, "id")), json!({}),
            Box::new(move |v| if flag(v, "emailSent") { Ok(Some(format!("E-mail de acesso reenviado para {email}, com link de senha novo."))) } else { Err("O e-mail não saiu. Confira o SMTP do LoginHUB.".into()) }),
            "O e-mail não saiu. Confira o SMTP do LoginHUB.", None);
    });
    let conferir = move |_| {
        rodar("POST", "/admin/assinaturas/conferir".into(), json!({}), Box::new(|_| Ok(Some("Assinaturas conferidas no Mercado Pago.".into()))), "Não foi possível conferir no Mercado Pago.", None);
    };

    let lista = move |k: &'static str| painel.get().map(|p| crate::uteis::lista(&p, k)).unwrap_or_default();
    let resumo = move |k: &'static str| painel.get().and_then(|p| p.get("resumo").map(|r| fnum(r, k))).unwrap_or(0.0);
    let assinaturas_visiveis = move || lista("assinaturas").into_iter().filter(|a| filtro.get() == "todas" || txt(a, "status") == "ativa").collect::<Vec<_>>();

    view! {
        <Casca ativo="apps">
        <div class="painel vendas">
            <div class="topo">
                <div class="cabecalho">
                    <a class="voltar" href="/dashboard">"‹ Aplicativos"</a>
                    <h1 id="titulo-vendas">{move || app.get().map(|a| txt(&a, "nome")).filter(|n| !n.is_empty()).unwrap_or_else(|| "Vendas".into())}</h1>
                    <p class="sub esq">"Vendas · assinatura mensal, afiliados e comissões"</p>
                </div>
                <button type="button" class="mini sec" id="conferir" title="Conferir agora no Mercado Pago" disabled=move || ocupado.get() || carregando.get() on:click=conferir>"Conferir no Mercado Pago"</button>
            </div>
            <Show when=move || carregando.get()><p class="sub">"Carregando…"</p></Show>
            <Show when=move || !carregando.get()>
                <Show when=move || erro.get().is_some()><p class="erro" id="vendas-erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                <Show when=move || aviso.get().is_some()><p class="ok" id="vendas-aviso" role="status">{move || aviso.get().unwrap_or_default()}</p></Show>

                <div class="resumo">
                    <div class="tile"><p class="peq">"Assinantes ativos"</p><b id="res-assinantes">{move || (resumo("assinantes_ativos") as i64).to_string()}</b></div>
                    <div class="tile"><p class="peq">"Receita por mês"</p><b id="res-receita">{move || dinheiro(resumo("receita_mensal"))}</b></div>
                    <div class="tile"><p class="peq">"Total recebido"</p><b id="res-total">{move || dinheiro(resumo("total_recebido"))}</b></div>
                    <div class="tile"><p class="peq">"Comissão a pagar"</p><b id="res-comissao">{move || dinheiro(resumo("comissao_a_pagar"))}</b></div>
                </div>

                <section class="secao">
                    <div class="secao-topo"><h3>"Preço da assinatura"</h3></div>
                    <div class="secao-corpo">
                        <form on:submit=salvar_plano>
                            <label for="preco">"Mensalidade (R$)"</label>
                            <input id="preco" inputmode="decimal" placeholder="49,90" required prop:value=move || preco.get() on:input=move |ev| preco.set(event_target_value(&ev)) />
                            <label for="comissao-padrao">"Comissão padrão dos afiliados (%)"</label>
                            <input id="comissao-padrao" inputmode="decimal" placeholder="5" prop:value=move || comissao_padrao.get() on:input=move |ev| comissao_padrao.set(event_target_value(&ev)) />
                            <label class="marca"><input id="a-venda" type="checkbox" prop:checked=move || a_venda.get() on:change=move |ev| a_venda.set(event_target_checked(&ev)) />"À venda (a página de venda aceita novas assinaturas)"</label>
                            <Show when=move || painel.get().is_some_and(|p| p.get("plano").is_none_or(|x| x.is_null()))><p class="peq" id="sem-preco">"Sem preço salvo: este aplicativo ainda não está à venda."</p></Show>
                            <button type="submit" id="salvar-plano" disabled=move || ocupado.get() || preco.get().trim().is_empty()>"Salvar"</button>
                            <p class="peq">"O preço novo vale para quem assinar a partir de agora. Quem já assina continua pagando o valor com que entrou."</p>
                        </form>
                        {move || { let l = link_da_pagina(); (!l.is_empty()).then(|| { let l2 = l.clone(); view! {
                            <div class="linha-form"><a id="link-pagina" class="mono peq" href=l.clone() target="_blank" rel="noopener">{l.clone()}</a>
                                <button type="button" class="mini sec" id="copiar-link-pagina" on:click=move |_| copiar_link.run(l2.clone())>{move || if copiado.get().as_deref() == Some(l.as_str()) { "Copiado" } else { "Copiar" }}</button></div> } }) }}
                    </div>
                </section>

                <section class="secao">
                    <div class="secao-topo"><h3>"Afiliados"</h3><button type="button" class="mini" id="novo-afiliado" on:click=move |_| abrir_afiliado.run(None)>"+ Novo afiliado"</button></div>
                    <Show when=move || lista("afiliados").is_empty()><p class="sub" id="sem-afiliados">"Nenhum afiliado ainda. Crie um afiliado para gerar o link de divulgação dele."</p></Show>
                    {move || lista("afiliados").into_iter().map(|a| {
                        let (a1, a2, a3) = (a.clone(), a.clone(), a.clone());
                        let link = txt(&a, "link");
                        let link2 = link.clone();
                        let a_pagar_v = fnum(&a, "comissao_a_pagar");
                        let tel = txt(&a, "telefone");
                        let doc = txt(&a, "documento");
                        let efetiva = pct(fnum(&a, "comissao_efetiva_pct"));
                        let padrao = a.get("comissao_pct").is_none_or(|c| c.is_null());
                        view! {
                            <div class="linha-item afiliado" data-afiliado=num(&a, "id").to_string()>
                                <div class="meio">
                                    <p><b>{txt(&a, "nome")}</b>" "
                                        {if flag(&a, "ativo") { view! { <span class="selo ok">"Ativo"</span> } } else { view! { <span class="selo">"Desativado"</span> } }}" "
                                        {(txt(&a, "origem") == "pagina").then(|| view! { <span class="selo azul" title="A própria pessoa se cadastrou pela página de venda">"Cadastro pela página"</span> })}" "
                                        <span class="selo azul">{format!("{efetiva}{}", if padrao { " (padrão)" } else { "" })}</span></p>
                                    <p class="peq">{format!("{}{}", opt(&a, "email").unwrap_or_else(|| "sem e-mail".into()), opt(&a, "chave_pix").map(|p| format!(" · Pix: {p}")).unwrap_or_default())}</p>
                                    {(!tel.is_empty() || !doc.is_empty()).then(|| {
                                        let t = if tel.is_empty() { String::new() } else { format!("WhatsApp: {}", mascara_telefone(&tel)) };
                                        let d = if doc.is_empty() { String::new() } else { format!("{}: {}", if doc.len() == 14 { "CNPJ" } else { "CPF" }, mascara_cpf_cnpj(&doc)) };
                                        view! { <p class="peq">{[t, d].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ")}</p> }
                                    })}
                                    <p class="peq mono link-afiliado">{link.clone()}
                                        " " <button type="button" class="mini sec copiar-link" on:click=move |_| copiar_link.run(link2.clone())>{move || if copiado.get().as_deref() == Some(link.as_str()) { "Copiado" } else { "Copiar link" }}</button></p>
                                    <p class="peq">{format!("Assinantes ativos {} · Vendido {} · A pagar {} · Já pago {}", num(&a, "assinantes_ativos"), dinheiro(fnum(&a, "total_vendido")), dinheiro(a_pagar_v), dinheiro(fnum(&a, "comissao_paga")))}</p>
                                </div>
                                {(a_pagar_v > 0.0).then(|| view! { <button type="button" class="mini pagar-afiliado" disabled=move || ocupado.get() on:click=move |_| a_pagar.set(Some(a1.clone()))>{format!("Pagar {}", dinheiro(a_pagar_v))}</button> })}
                                <button type="button" class="mini sec editar-afiliado" disabled=move || ocupado.get() on:click=move |_| abrir_afiliado.run(Some(a2.clone()))>"Editar"</button>
                                <button type="button" class="mini perigo apagar-afiliado" disabled=move || ocupado.get() on:click=move |_| a_apagar.set(Some(a3.clone()))>"Apagar"</button>
                            </div>
                        }
                    }).collect_view()}
                </section>

                <section class="secao">
                    <div class="secao-topo"><h3>"Assinantes"</h3>
                        <select id="filtro-assinantes" aria-label="Filtro de assinantes" on:change=move |ev| filtro.set(event_target_value(&ev))>
                            <option value="ativas" selected=move || filtro.get() == "ativas">"Ativos"</option>
                            <option value="todas" selected=move || filtro.get() == "todas">"Todos"</option>
                        </select></div>
                    <Show when=move || assinaturas_visiveis().is_empty()><p class="sub" id="sem-assinantes">{move || if filtro.get() == "ativas" { "Nenhum assinante ativo. Quem assinar pela página de venda aparece aqui assim que o cartão for autorizado." } else { "Nenhuma assinatura ainda. Quem assinar pela página de venda aparece aqui assim que o cartão for autorizado." }}</p></Show>
                    {move || assinaturas_visiveis().into_iter().map(|a| {
                        let (a1, a2) = (a.clone(), a.clone());
                        let st = txt(&a, "status");
                        let (rot, cls) = status_assinatura(&st);
                        let pagas = num(&a, "mensalidades_pagas");
                        let cobranca = match st.as_str() {
                            "ativa" => format!("próxima cobrança {}", dia(&txt(&a, "proxima_cobranca"))),
                            "cancelada" => format!("cancelada em {}", dia(&txt(&a, "cancelada_em"))),
                            _ => "cobrança pausada no Mercado Pago".to_string(),
                        };
                        view! {
                            <div class="linha-item assinatura" data-assinatura=num(&a, "id").to_string()>
                                <div class="meio">
                                    <p><b>{txt(&a, "nome")}</b>" " <span class=cls>{rot}</span>
                                        {opt(&a, "afiliado_nome").map(|n| view! { " " <span class="selo azul">{format!("via {n}")}</span> })}</p>
                                    <p class="peq">{txt(&a, "email")}</p>
                                    <p class="peq">{format!("{}/mês · desde {} · {cobranca} · {pagas} {} ({})", dinheiro(fnum(&a, "valor")), dia(&txt(&a, "ativada_em")), if pagas == 1 { "mensalidade paga" } else { "mensalidades pagas" }, dinheiro(fnum(&a, "total_pago")))}</p>
                                </div>
                                {(st == "ativa").then(|| view! {
                                    <button type="button" class="mini sec reenviar" title="Reenviar o e-mail de acesso (link de senha novo)" disabled=move || ocupado.get() on:click=move |_| reenviar.run(a1.clone())>"Reenviar acesso"</button>
                                    <button type="button" class="mini perigo cancelar-assinatura" title="Cancelar assinatura" disabled=move || ocupado.get() on:click=move |_| a_cancelar.set(Some(a2.clone()))>"Cancelar assinatura"</button>
                                })}
                            </div>
                        }
                    }).collect_view()}
                </section>
            </Show>

            <Show when=move || af_aberto.get()>
                <Folha titulo=Signal::derive(move || if af_id.get() > 0 { "Editar afiliado".to_string() } else { "Novo afiliado".to_string() }) subtitulo="O código vira o link de divulgação dele".to_string() ao_fechar=Callback::new(move |_| af_aberto.set(false))>
                    <form id="form-afiliado" on:submit=salvar_afiliado>
                        <label for="af-nome">"Nome"</label>
                        <input id="af-nome" maxlength="255" required prop:value=move || af_nome.get() on:input=move |ev| af_nome.set(event_target_value(&ev)) />
                        <label for="af-email">"E-mail"</label>
                        <input id="af-email" type="email" maxlength="255" prop:value=move || af_email.get() on:input=move |ev| af_email.set(event_target_value(&ev)) />
                        <label for="af-pix">"Chave Pix (para o repasse)"</label>
                        <input id="af-pix" maxlength="255" prop:value=move || af_pix.get() on:input=move |ev| af_pix.set(event_target_value(&ev)) />
                        <label for="af-codigo">"Código do link"</label>
                        <input id="af-codigo" maxlength="40" placeholder="ex.: joao" prop:value=move || af_codigo.get() on:input=move |ev| af_codigo.set(event_target_value(&ev)) />
                        <p class="peq" id="af-dica">{move || format!("{}/assine?ref={} — em branco, usa o nome.", base(), { let c = af_codigo.get(); if c.is_empty() { "codigo".to_string() } else { c } })}</p>
                        <label for="af-comissao">"Comissão deste afiliado (%)"</label>
                        <input id="af-comissao" inputmode="decimal" placeholder=move || format!("padrão: {}", { let c = comissao_padrao.get(); if c.is_empty() { "5".to_string() } else { c } }) prop:value=move || af_comissao.get() on:input=move |ev| af_comissao.set(event_target_value(&ev)) />
                        <p class="peq">"Em branco, vale a comissão padrão do plano."</p>
                        <label class="marca"><input id="af-ativo" type="checkbox" prop:checked=move || af_ativo.get() on:change=move |ev| af_ativo.set(event_target_checked(&ev)) />"Ativo (o link conta indicações e gera comissão)"</label>
                        <button type="submit" id="salvar-afiliado" disabled=move || ocupado.get() || af_nome.get().trim().is_empty()>"Salvar"</button>
                        <button type="button" class="sec" on:click=move |_| af_aberto.set(false)>"Cancelar"</button>
                    </form>
                </Folha>
            </Show>
            {move || a_pagar.get().map(|a| view! { <Confirmar titulo="Registrar pagamento da comissão".to_string() mensagem="Marca toda a comissão em aberto deste afiliado como paga. Faça o Pix antes; aqui é só o registro.".to_string()
                destaque=format!("{} · {}", txt(&a, "nome"), dinheiro(fnum(&a, "comissao_a_pagar"))) confirmar="Marcar como pago" perigo=false ao_confirmar=pagar_comissao ao_fechar=Callback::new(move |_| a_pagar.set(None)) /> })}
            {move || a_apagar.get().map(|a| view! { <Confirmar titulo="Apagar afiliado".to_string() mensagem="Só é possível apagar afiliado sem nenhuma indicação. Com histórico, desative em vez de apagar.".to_string()
                destaque=txt(&a, "nome") confirmar="Apagar" ao_confirmar=apagar_afiliado ao_fechar=Callback::new(move |_| a_apagar.set(None)) /> })}
            {move || a_cancelar.get().map(|a| view! { <Confirmar titulo="Cancelar assinatura".to_string() mensagem="O Mercado Pago para de cobrar e a pessoa perde o acesso ao aplicativo. Para voltar, ela precisa assinar de novo.".to_string()
                destaque=txt(&a, "nome") confirmar="Cancelar assinatura" ao_confirmar=cancelar_assinatura ao_fechar=Callback::new(move |_| a_cancelar.set(None)) /> })}
        </div>
        </Casca>
    }
    .into_any()
}
