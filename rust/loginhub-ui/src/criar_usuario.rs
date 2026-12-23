//! Folhas de "Convidar usuário" (formulário → prévia do e-mail → envio; operador só com o CPF) e "Editar usuário".

use crate::{
    emails,
    kit::{mascara_cpf_cnpj, mascara_telefone, Campo, Folha},
    uteis::*,
};
use leptos::{ev::SubmitEvent, prelude::*};
use serde_json::{json, Value};

/// O que o convite devolve à página: o e-mail (ou CPF), se o e-mail saiu, o link manual quando não saiu e um aviso (operador).
#[derive(Clone)]
pub struct Resultado {
    pub email: String,
    pub enviado: bool,
    pub link: Option<String>,
    pub aviso: Option<String>,
}

/// Papéis do hub que o app oferece; `None` = todos. (Sul: só admin; Astral Wave: operador, admin e suporte.)
pub fn papeis_do_app(app_id: &str) -> Option<&'static [&'static str]> {
    match app_id {
        "2" => Some(&["admin"]),
        "8" => Some(&["operador", "admin", "suporte"]),
        _ => None,
    }
}

/// Só a Sul oferece "Operador (só o CPF)".
fn tem_operador_cpf(app_id: &str) -> bool {
    app_id == "2"
}

const PAPEIS: [(&str, &str, &str); 4] = [
    ("admin", "Administrador", "Pode gerenciar usuários e configurações do aplicativo."),
    ("operador", "Operador", "Opera o dia a dia (estoque, tabelas), sem financeiro nem administração."),
    ("user", "Usuário Padrão", "Acesso comum ao aplicativo."),
    ("suporte", "Suporte", "Acesso para atendimento e diagnóstico."),
];

const OPERADOR_CPF: &str = "__operador_cpf__";

#[derive(Clone, Copy, PartialEq)]
enum Passo {
    Formulario,
    Previa,
}

#[component]
pub fn CriarUsuario(token: StoredValue<String>, app_id: String, app: Value, usa_codigo: bool, ao_fechar: Callback<()>, ao_sucesso: Callback<Resultado>) -> impl IntoView {
    let app_nome = opt(&app, "nome").unwrap_or_default();
    let platform = opt(&app, "platform_url");
    let bot = opt(&app, "bot_url");
    let logo = opt(&app, "logo");
    let oferta = papeis_do_app(&app_id);
    let opcoes: Vec<(&'static str, &'static str, &'static str)> = PAPEIS.iter().copied().filter(|(v, _, _)| oferta.is_none_or(|o| o.contains(v))).collect();
    let com_cpf = tem_operador_cpf(&app_id);
    let padrao = if com_cpf { OPERADOR_CPF.to_string() } else if oferta.is_none() { "user".to_string() } else { opcoes.first().map(|o| o.0.to_string()).unwrap_or_else(|| "user".into()) };

    let papel = RwSignal::new(padrao);
    let nome = RwSignal::new(String::new());
    let email = RwSignal::new(String::new());
    let cpf = RwSignal::new(String::new());
    let passo = RwSignal::new(Passo::Formulario);
    let erro = RwSignal::new(None::<String>);
    let erro_cpf = RwSignal::new(None::<String>);
    let carregando = RwSignal::new(false);

    let modo_cpf = move || com_cpf && papel.get() == OPERADOR_CPF;
    let montar = {
        let (app_nome, platform, bot, logo) = (app_nome.clone(), platform.clone(), bot.clone(), logo.clone());
        move |tok: &str| emails::convite(&email.get_untracked().trim().to_string(), if app_nome.is_empty() { "nossa plataforma" } else { &app_nome }, tok, platform.as_deref(), bot.as_deref(), logo.as_deref())
    };
    let previa = {
        let montar = montar.clone();
        move || if email.get().trim().is_empty() { String::new() } else { montar("preview-token-xyz") }
    };

    let criar_operador = {
        let app_id = app_id.clone();
        move || {
            carregando.set(true);
            erro.set(None);
            let digitos: String = cpf.get_untracked().chars().filter(char::is_ascii_digit).collect();
            let formatado = mascara_cpf_cnpj(&cpf.get_untracked());
            chamar(token, "POST", "/admin/users/operador".into(), json!({ "app_id": app_id, "cpf": digitos }), move |s, v| {
                if ok(s) {
                    let arquivo = txt(&v, "arquivo");
                    ao_sucesso.run(Resultado { email: formatado.clone(), enviado: false, link: None, aviso: Some(format!("Operador {formatado} criado. Entra com CPF + CPF e o código do Google Authenticator. O segredo do Google foi salvo no servidor, em {arquivo} (fora do git): cadastre-o no celular do operador.")) });
                    ao_fechar.run(());
                } else {
                    erro.set(Some(if s == 409 { "Já existe uma conta com este CPF neste aplicativo.".into() } else { api_msg(&v, "Não foi possível criar o operador.") }));
                }
                carregando.set(false);
            });
        }
    };
    let avancar = Callback::new(move |ev: SubmitEvent| {
        ev.prevent_default();
        if modo_cpf() {
            if !cpf_valido(&cpf.get_untracked()) {
                erro_cpf.set(Some("CPF inválido".into()));
                erro.set(Some("Informe um CPF válido.".into()));
                return;
            }
            erro_cpf.set(None);
            erro.set(None);
            return criar_operador();
        }
        if nome.get_untracked().trim().is_empty() || email.get_untracked().trim().is_empty() {
            return erro.set(Some("Preencha nome e e-mail.".into()));
        }
        erro.set(None);
        passo.set(Passo::Previa);
    });
    let enviar = {
        let app_id = app_id.clone();
        Callback::new(move |_: ()| {
            carregando.set(true);
            erro.set(None);
            let corpo = json!({ "nome": nome.get_untracked(), "email": email.get_untracked(), "role": papel.get_untracked(), "app_id": app_id, "emailHtml": montar("__MAGIC_LINK__") });
            chamar(token, "POST", "/admin/users".into(), corpo, move |s, v| {
                if ok(s) {
                    ao_sucesso.run(Resultado { email: email.get_untracked(), enviado: flag(&v, "emailSent"), link: opt(&v, "magicLinkToken"), aviso: None });
                    ao_fechar.run(());
                } else if s == 409 {
                    erro.set(Some(format!("O e-mail \"{}\" já está cadastrado em outro aplicativo do sistema. Cada e-mail só pode ser usado uma vez. Use um e-mail diferente.", email.get_untracked())));
                    passo.set(Passo::Formulario);
                } else {
                    erro.set(Some(api_msg(&v, "Ocorreu um erro ao convidar o usuário.")));
                }
                carregando.set(false);
            });
        })
    };

    let descricao = {
        let opcoes = opcoes.clone();
        move || if modo_cpf() { "Opera o balcão: estoque, tabelas de preço, pesagem, emissão de NF-e, pedidos e cadastro de vendedores. Não vê o financeiro. Pede só o CPF: o login é CPF + CPF e o código do Google Authenticator é gerado pelo servidor.".to_string() } else { opcoes.iter().find(|o| o.0 == papel.get()).map(|o| o.2.to_string()).unwrap_or_default() }
    };
    let descricao = Signal::derive(descricao);
    let previa = Signal::derive(previa);
    let titulo_dyn = {
        let n = app_nome.clone();
        move || match passo.get() {
            Passo::Previa => "Pré-visualizar convite".to_string(),
            _ if modo_cpf() => format!("Cadastrar operador{}", if n.is_empty() { String::new() } else { format!(" — {n}") }),
            _ => "Convidar usuário".to_string(),
        }
    };

    view! {
        <Folha titulo=Signal::derive(titulo_dyn) ao_fechar=ao_fechar>
            {(!app_nome.is_empty()).then(|| view! { <p class="peq">{app_nome.clone()}</p> })}
            <Show when=move || erro.get().is_some()><p class="erro esq" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
            <Show when=move || passo.get() == Passo::Formulario>
                <form id="form-convidar" on:submit=move |ev| avancar.run(ev)>
                    <label for="convite-papel">"Tipo de usuário"</label>
                    <select id="convite-papel" on:change=move |ev| papel.set(event_target_value(&ev))>
                        {com_cpf.then(|| view! { <option value=OPERADOR_CPF selected=move || papel.get() == OPERADOR_CPF>"Operador (só o CPF)"</option> })}
                        {opcoes.iter().map(|(v, r, _)| { let v = *v; view! { <option value=v selected=move || papel.get() == v>{*r}</option> } }).collect_view()}
                    </select>
                    <p class="peq">{descricao}</p>
                    <Show when=modo_cpf>
                        <Campo rotulo="CPF do operador" id="convite-cpf" valor=cpf mascara=mascara_cpf_cnpj placeholder="000.000.000-00" erro=erro_cpf />
                    </Show>
                    <Show when=move || !modo_cpf()>
                        <Campo rotulo="Nome completo" id="convite-nome" valor=nome placeholder="Ex.: João Silva" />
                        <Campo rotulo="E-mail de acesso" id="convite-email" tipo="email" valor=email placeholder="usuario@aplicativo.com"
                            dica="E-mail único por aplicativo: o mesmo e-mail pode ser usado em aplicativos diferentes, mas não pode se repetir dentro deste aplicativo." />
                    </Show>
                    <div class="aviso">
                        <b>{if usa_codigo { "Entra só com o código de artista" } else { "Verificação em duas etapas" }}</b><br />
                        {move || if usa_codigo { "O convite gera o código AW-XXXX-XXXX-XXXX e o envia a esse e-mail. Em cada aparelho novo, o pedido de liberação chega aqui no LoginHUB para você aprovar. Não há senha nem código por e-mail." }
                            else if modo_cpf() { "O servidor gera o código do Google Authenticator do operador agora e o guarda na pasta 2fa-operador (fora do git). Depois é só cadastrar esse segredo no celular dele." }
                            else { "A pessoa entra com o e-mail e um código de 6 dígitos enviado a esse mesmo e-mail, sem aplicativo extra." }}
                    </div>
                    <button type="submit" id="convite-avancar" disabled=move || carregando.get()>{move || if modo_cpf() { if carregando.get() { "Criando…" } else { "Criar operador" } } else { "Pré-visualizar" }}</button>
                    <button type="button" class="sec" on:click=move |_| ao_fechar.run(())>"Cancelar"</button>
                </form>
            </Show>
            <Show when=move || passo.get() == Passo::Previa>
                <div class="bloco">
                    <p class="aviso">{move || format!("Este e-mail será enviado para {}. O link de acesso (Magic Link) é gerado automaticamente e inserido no template no momento do envio.", email.get())}</p>
                    <iframe id="convite-previa" title="Pré-visualização do e-mail" class="previa-email" sandbox="" srcdoc=previa></iframe>
                    <button type="button" id="convite-enviar" disabled=move || carregando.get() on:click=move |_| enviar.run(())>{move || if carregando.get() { "Enviando…" } else { "Enviar convite" }}</button>
                    <button type="button" class="sec" disabled=move || carregando.get() on:click=move |_| passo.set(Passo::Formulario)>"Voltar"</button>
                </div>
            </Show>
        </Folha>
    }
}

fn api_msg(v: &Value, padrao: &str) -> String {
    crate::api::mensagem(v, padrao)
}

#[component]
pub fn EditarUsuario(token: StoredValue<String>, usuario: Value, app_id: String, ao_fechar: Callback<()>, ao_salvo: Callback<()>) -> impl IntoView {
    let id = num(&usuario, "id");
    let atual = opt(&usuario, "role").unwrap_or_else(|| "user".into());
    let nome = RwSignal::new(txt(&usuario, "nome"));
    let email = RwSignal::new(txt(&usuario, "email"));
    let telefone = RwSignal::new(mascara_telefone(&txt(&usuario, "telefone")));
    let papel = RwSignal::new(atual.clone());
    let erro = RwSignal::new(None::<String>);
    let carregando = RwSignal::new(false);
    let oferta = papeis_do_app(&app_id);
    // Papel que o app não oferece some do select, mas o papel ATUAL do usuário fica.
    let oferece = {
        let atual = atual.clone();
        move |r: &str| oferta.is_none_or(|o| o.contains(&r)) || atual == r
    };
    let subtitulo = txt(&usuario, "email");

    let salvar = Callback::new(move |ev: SubmitEvent| {
        ev.prevent_default();
        carregando.set(true);
        erro.set(None);
        let tel: String = telefone.get_untracked().chars().filter(char::is_ascii_digit).collect();
        let mut corpo = json!({ "nome": nome.get_untracked(), "email": email.get_untracked(), "role": papel.get_untracked() });
        if !tel.is_empty() {
            corpo["telefone"] = json!(tel);
        }
        chamar(token, "PUT", format!("/admin/users/{id}"), corpo, move |s, _| {
            if ok(s) {
                ao_salvo.run(());
                ao_fechar.run(());
            } else {
                erro.set(Some("Não foi possível atualizar o usuário. Verifique os dados e tente novamente.".into()));
            }
            carregando.set(false);
        });
    });

    view! {
        <Folha titulo="Editar usuário".to_string() subtitulo=subtitulo ao_fechar=ao_fechar>
            <form id="form-editar-usuario" on:submit=move |ev| salvar.run(ev)>
                <Show when=move || erro.get().is_some()><p class="erro esq" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                <Campo rotulo="Nome completo" id="ed-user-nome" valor=nome />
                <Campo rotulo="E-mail de acesso" id="ed-user-email" tipo="email" valor=email />
                <label for="ed-user-papel">"Nível de acesso"</label>
                <select id="ed-user-papel" on:change=move |ev| papel.set(event_target_value(&ev))>
                    {[("user", "Usuário"), ("operador", "Operador"), ("admin", "Administrador"), ("suporte", "Suporte"), ("motorista", "Motorista"), ("master", "Master")].into_iter()
                        .filter(|(v, _)| oferece(v) && (!matches!(*v, "motorista" | "master") || atual == *v))
                        .map(|(v, r)| view! { <option value=v selected=move || papel.get() == v>{r}</option> }).collect_view()}
                </select>
                <Campo rotulo="Telefone / WhatsApp" id="ed-user-telefone" tipo="tel" valor=telefone mascara=mascara_telefone placeholder="(00) 00000-0000" />
                <button type="submit" id="salvar-usuario" disabled=move || carregando.get()>{move || if carregando.get() { "Salvando…" } else { "Salvar alterações" }}</button>
                <button type="button" class="sec" disabled=move || carregando.get() on:click=move |_| ao_fechar.run(())>"Cancelar"</button>
            </form>
        </Folha>
    }
}
