//! Folha de criar e editar item: login (usuário, senha com gerador, site, 2FA, notas, ícone, campos extras), cartão e documento (com
//! arquivos cifrados). Campos que a tela não conhece ficam como estavam: o item volta ao servidor com o que veio mais o que mudou.

use super::anexos::{self, Pendente};
use super::estado::Cofre;
use super::pagina::{rodar, EdicaoDeItem};
use super::util::*;
use crate::kit::Folha;
use leptos::{prelude::*, task::spawn_local};
use loginhub_core::{cripto, totp};
use serde_json::{json, Value};

#[derive(Clone, Copy)]
struct CampoForm {
    chave: u32,
    rotulo: RwSignal<String>,
    valor: RwSignal<String>,
    secreto: RwSignal<bool>,
    tipo: RwSignal<String>,
    visto: RwSignal<bool>,
}

fn campo_de(chave: u32, v: &Value) -> CampoForm {
    let tipo = t(v, "tipo");
    CampoForm {
        chave,
        rotulo: RwSignal::new(t(v, "rotulo")),
        valor: RwSignal::new(t(v, "valor")),
        secreto: RwSignal::new(v.get("secreto") == Some(&Value::Bool(true))),
        tipo: RwSignal::new(if tipo.is_empty() { "texto".into() } else { tipo }),
        visto: RwSignal::new(false),
    }
}

#[component]
pub fn FormularioItem(edicao: EdicaoDeItem, ao_fechar: Callback<()>) -> impl IntoView {
    let c = use_context::<Cofre>().expect("Cofre no contexto");
    let d = edicao.dados.clone();
    let tipo = edicao.tipo.clone();
    let novo = edicao.id.is_none();
    let item_id = edicao.id.clone().unwrap_or_else(cripto::novo_id);
    let cofre_id = RwSignal::new(edicao.cofre_id.clone());
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let titulo = RwSignal::new(t(&d, "titulo"));
    let usuario = RwSignal::new(t(&d, "usuario"));
    let senha = RwSignal::new(t(&d, "senha"));
    let url = RwSignal::new(t(&d, "url"));
    let totp_txt = RwSignal::new(t(&d, "totp"));
    let notas = RwSignal::new(t(&d, "notas"));
    let icone = RwSignal::new(d.get("icone").and_then(|i| i.as_str()).map(String::from));
    let ver_senha = RwSignal::new(false);
    let contador = StoredValue::new(0u32);
    let campos = RwSignal::new(d.get("campos").and_then(|x| x.as_array()).cloned().unwrap_or_default().iter().map(|v| { contador.update_value(|n| *n += 1); campo_de(contador.get_value(), v) }).collect::<Vec<_>>());
    let cartao = d.get("cartao").cloned().unwrap_or(Value::Null);
    let (titular, numero, validade, banco, cvv, pin) = (RwSignal::new(t(&cartao, "titular")), RwSignal::new(t(&cartao, "numero")), RwSignal::new(t(&cartao, "validade")), RwSignal::new(t(&cartao, "banco")), RwSignal::new(t(&cartao, "cvv")), RwSignal::new(t(&cartao, "pin")));
    let doc = d.get("documento").cloned().unwrap_or(Value::Null);
    let doc_tipo = RwSignal::new(if t(&doc, "tipo").is_empty() { "cnh".to_string() } else { t(&doc, "tipo") });
    let (doc_nome, doc_numero, doc_cat, doc_orgao, doc_emissao, doc_validade, doc_nasc) = (RwSignal::new(t(&doc, "nome")), RwSignal::new(t(&doc, "numero")), RwSignal::new(t(&doc, "categoria")), RwSignal::new(t(&doc, "orgao")), RwSignal::new(t(&doc, "emissao")), RwSignal::new(t(&doc, "validade")), RwSignal::new(t(&doc, "nascimento")));
    let refs = RwSignal::new(doc.get("anexos").and_then(|a| a.as_array()).cloned().unwrap_or_default());
    let pendentes = RwSignal::new(Vec::<Pendente>::new());
    let item_id_anexo = item_id.clone();
    let escolher_arquivo = move |ev: leptos::ev::Event| {
        let input: web_sys::HtmlInputElement = event_target(&ev);
        let Some(arq) = input.files().and_then(|f| f.get(0)) else { return };
        input.set_value("");
        if refs.get_untracked().len() + pendentes.get_untracked().len() >= 10 { return erro.set(Some("No máximo 10 arquivos por item.".into())); }
        let id = item_id_anexo.clone();
        spawn_local(async move {
            match anexos::preparar(arq, &id).await {
                Ok(p) => { pendentes.update(|v| v.push(p.clone())); refs.update(|r| r.push(p.referencia)); erro.set(None); }
                Err(m) => erro.set(Some(m)),
            }
        });
    };
    let item_id2 = item_id.clone();
    let escolher_icone = move |ev: leptos::ev::Event| {
        let input: web_sys::HtmlInputElement = event_target(&ev);
        crate::kit::ler_logo(input, 64, move |r| match r { Ok(u) => { icone.set(Some(u)); erro.set(None) } Err(m) => erro.set(Some(m)) });
    };

    let tipo_salvar = tipo.clone();
    let dados_base = d.clone();
    let salvar = move |_| {
        let mut dados = dados_base.clone();
        if !dados.is_object() { dados = json!({}); }
        let titulo_v = titulo.get_untracked().trim().to_string();
        if titulo_v.is_empty() { return erro.set(Some("Dê um título ao item.".into())); }
        dados["titulo"] = json!(titulo_v);
        dados["notas"] = json!(notas.get_untracked());
        let mut ids_anexos: Option<Vec<String>> = None;
        match tipo_salvar.as_str() {
            "cartao" => {
                let n = numero.get_untracked();
                if !luhn_ok(&n) { return erro.set(Some("O número do cartão não confere.".into())); }
                if !validade_cartao_ok(&validade.get_untracked()) { return erro.set(Some("Validade do cartão no formato MM/AA.".into())); }
                let mut cartao = json!({ "titular": titular.get_untracked().trim(), "numero": soh_digitos(&n), "bandeira": bandeira_de(&n), "validade": validade.get_untracked(), "banco": banco.get_untracked().trim() });
                if !cvv.get_untracked().is_empty() { cartao["cvv"] = json!(cvv.get_untracked()); }
                if !pin.get_untracked().is_empty() { cartao["pin"] = json!(pin.get_untracked()); }
                dados["cartao"] = cartao;
                dados["tipo"] = json!("cartao");
            }
            "documento" => {
                let (tp, nu) = (doc_tipo.get_untracked(), doc_numero.get_untracked());
                if (tp == "cpf" && !cpf_valido(&nu)) || (tp != "cpf" && tp != "outro" && nu.trim().len() < 3) { return erro.set(Some("O número do documento não confere.".into())); }
                let mut documento = json!({ "tipo": tp, "nome": doc_nome.get_untracked().trim(), "numero": nu.trim(), "anexos": refs.get_untracked() });
                for (k, s) in [("categoria", doc_cat), ("orgao", doc_orgao), ("emissao", doc_emissao), ("validade", doc_validade), ("nascimento", doc_nasc)] {
                    if !s.get_untracked().trim().is_empty() { documento[k] = json!(s.get_untracked().trim()); }
                }
                ids_anexos = Some(refs.get_untracked().iter().map(|r| t(r, "id")).collect());
                dados["documento"] = documento;
                dados["tipo"] = json!("documento");
            }
            _ => {
                if !totp_txt.get_untracked().trim().is_empty() && totp::ler_totp(&totp_txt.get_untracked()).is_none() { return erro.set(Some("A chave do 2FA não é válida (base32 ou otpauth://).".into())); }
                dados["usuario"] = json!(usuario.get_untracked().trim());
                dados["senha"] = json!(senha.get_untracked());
                dados["url"] = json!(url.get_untracked().trim());
                dados["totp"] = json!(totp_txt.get_untracked().trim());
                match icone.get_untracked() { Some(i) => dados["icone"] = json!(i), None => { dados.as_object_mut().map(|o| o.remove("icone")); } }
                let extras: Vec<Value> = campos.get_untracked().iter().filter(|f| !f.rotulo.get_untracked().trim().is_empty() || !f.valor.get_untracked().is_empty()).map(|f| {
                    let tp = f.tipo.get_untracked();
                    let mut o = json!({ "rotulo": f.rotulo.get_untracked().trim(), "valor": f.valor.get_untracked(), "secreto": f.secreto.get_untracked() });
                    if tp != "texto" { o["tipo"] = json!(tp); }
                    o
                }).collect();
                if extras.is_empty() { dados.as_object_mut().map(|o| o.remove("campos")); } else { dados["campos"] = json!(extras); }
            }
        }
        let (alvo, id) = (cofre_id.get_untracked(), item_id2.clone());
        let novos: Vec<Pendente> = pendentes.get_untracked();
        rodar(ocupado, erro, "Não foi possível salvar o item.", async move {
            let ids_novos: Vec<String> = novos.iter().map(|p| t(&p.referencia, "id")).collect();
            if !novos.is_empty() {
                // só sobem os que ainda estão no item (o usuário pode ter tirado o arquivo antes de salvar)
                let vivos: Vec<Pendente> = novos.into_iter().filter(|p| ids_anexos.as_ref().is_some_and(|l| l.contains(&t(&p.referencia, "id")))).collect();
                anexos::enviar(&vivos, &alvo, &id).await.map_err(|m| super::estado::Falha { codigo: "ANEXO".into(), mensagem: m, status: 400 })?;
            }
            if let Err(e) = c.salvar_item(&alvo, &dados, Some(&id), ids_anexos).await {
                anexos::descartar(&ids_novos).await;
                return Err(e);
            }
            ao_fechar.run(());
            Ok(())
        });
    };

    let gerar = move |_| { if let Ok(s) = cripto::gerar_senha(24) { senha.set(s); ver_senha.set(true); } };
    let tipo_v = tipo.clone();
    let cofres_escrita = c.aberto.with_untracked(|a| a.cofres.iter().map(|x| (x.id.clone(), x.nome.clone())).chain(a.compartilhados.iter().filter(|x| x.papel != "leitura").map(|x| (x.base.id.clone(), x.base.nome.clone()))).collect::<Vec<_>>());
    let titulo_folha = match (novo, tipo.as_str()) { (true, "cartao") => "Novo cartão", (true, "documento") => "Novo documento", (true, _) => "Novo item", (false, _) => "Editar item" };
    view! {
        <Folha titulo=Signal::derive(move || titulo_folha.to_string()) ao_fechar=ao_fechar>
            <div id="form-item">
                {(novo && cofres_escrita.len() > 1).then(|| view! {
                    <label for="f-cofre">"Cofre"</label>
                    <select id="f-cofre" on:change=move |ev| cofre_id.set(event_target_value(&ev))>
                        {cofres_escrita.iter().map(|(i, n)| { let (i2, i3) = (i.clone(), i.clone()); view! { <option value=i2 selected=move || cofre_id.get() == i3>{n.clone()}</option> } }).collect_view()}
                    </select>
                })}
                <label for="f-titulo">"Título"</label>
                <input id="f-titulo" prop:value=move || titulo.get() on:input=move |ev| titulo.set(event_target_value(&ev)) />
                {if tipo_v == "cartao" { view! {
                    <label for="f-titular">"Titular"</label><input id="f-titular" prop:value=move || titular.get() on:input=move |ev| titular.set(event_target_value(&ev)) />
                    <label for="f-numero">"Número do cartão"</label>
                    <input id="f-numero" inputmode="numeric" autocomplete="off" prop:value=move || agrupar_numero(&numero.get()) on:input=move |ev| numero.set(soh_digitos(&event_target_value(&ev))) />
                    <p class="peq">{move || { let b = bandeira_de(&numero.get()); if b.is_empty() { String::new() } else { format!("Bandeira: {b}") } }}</p>
                    <label for="f-validade">"Validade (MM/AA)"</label><input id="f-validade" inputmode="numeric" prop:value=move || validade.get() on:input=move |ev| validade.set(formatar_validade(&event_target_value(&ev))) />
                    <label for="f-banco">"Banco"</label><input id="f-banco" prop:value=move || banco.get() on:input=move |ev| banco.set(event_target_value(&ev)) />
                    <label for="f-cvv">"CVV"</label><input id="f-cvv" inputmode="numeric" maxlength="4" prop:value=move || cvv.get() on:input=move |ev| cvv.set(soh_digitos(&event_target_value(&ev))) />
                    <label for="f-pin">"PIN"</label><input id="f-pin" inputmode="numeric" prop:value=move || pin.get() on:input=move |ev| pin.set(soh_digitos(&event_target_value(&ev))) />
                }.into_any() } else if tipo_v == "documento" { view! {
                    <label for="f-dtipo">"Tipo"</label>
                    <select id="f-dtipo" on:change=move |ev| doc_tipo.set(event_target_value(&ev))>{TIPOS_DOCUMENTO.iter().map(|(i, n)| { let i = *i; view! { <option value=i selected=move || doc_tipo.get() == i>{*n}</option> } }).collect_view()}</select>
                    <label for="f-dnome">"Nome no documento"</label><input id="f-dnome" prop:value=move || doc_nome.get() on:input=move |ev| doc_nome.set(event_target_value(&ev)) />
                    <label for="f-dnumero">"Número"</label>
                    <input id="f-dnumero" prop:value=move || doc_numero.get() on:input=move |ev| { let v = event_target_value(&ev); doc_numero.set(if doc_tipo.get_untracked() == "cpf" { formatar_cpf(&v) } else { v }) } />
                    <label for="f-dcat">"Categoria"</label><input id="f-dcat" prop:value=move || doc_cat.get() on:input=move |ev| doc_cat.set(event_target_value(&ev)) />
                    <label for="f-dorg">"Órgão emissor"</label><input id="f-dorg" prop:value=move || doc_orgao.get() on:input=move |ev| doc_orgao.set(event_target_value(&ev)) />
                    <label for="f-dem">"Emissão"</label><input id="f-dem" type="date" prop:value=move || doc_emissao.get() on:input=move |ev| doc_emissao.set(event_target_value(&ev)) />
                    <label for="f-dval">"Validade"</label><input id="f-dval" type="date" prop:value=move || doc_validade.get() on:input=move |ev| doc_validade.set(event_target_value(&ev)) />
                    <label for="f-dnasc">"Nascimento"</label><input id="f-dnasc" type="date" prop:value=move || doc_nasc.get() on:input=move |ev| doc_nasc.set(event_target_value(&ev)) />
                    <label>"Arquivos (foto ou PDF, até 10 MB cada, cifrados aqui)"</label>
                    <ul class="cats">{move || refs.get().into_iter().map(|r| { let id = t(&r, "id"); view! { <li class="cat"><span class="meio">{t(&r, "nome")}</span>
                        <button type="button" class="mini perigo-txt" on:click=move |_| { let id2 = id.clone(); refs.update(|l| l.retain(|x| t(x, "id") != id2)); }>"Tirar"</button></li> } }).collect_view()}</ul>
                    <input id="f-anexo" type="file" accept="image/jpeg,image/png,image/webp,application/pdf" on:change=escolher_arquivo />
                }.into_any() } else { view! {
                    <label for="f-usuario">"Usuário / e-mail"</label><input id="f-usuario" autocomplete="off" autocapitalize="none" prop:value=move || usuario.get() on:input=move |ev| usuario.set(event_target_value(&ev)) />
                    <label for="f-senha">"Senha"</label>
                    <div class="linha-form"><input id="f-senha" type=move || if ver_senha.get() { "text" } else { "password" } autocomplete="new-password" prop:value=move || senha.get() on:input=move |ev| senha.set(event_target_value(&ev)) />
                        <button type="button" class="mini sec" on:click=move |_| ver_senha.update(|v| *v = !*v)>{move || if ver_senha.get() { "Esconder" } else { "Ver" }}</button>
                        <button type="button" class="mini" id="f-gerar" on:click=gerar>"Gerar"</button></div>
                    <p class="peq">{move || { let s = senha.get(); if s.is_empty() { String::new() } else { format!("Força: {}", forca_da_senha(&s).0) } }}</p>
                    <label for="f-url">"Site"</label><input id="f-url" type="url" autocapitalize="none" prop:value=move || url.get() on:input=move |ev| url.set(event_target_value(&ev)) />
                    <label for="f-totp">"Chave do 2FA (base32 ou otpauth://)"</label><input id="f-totp" autocomplete="off" prop:value=move || totp_txt.get() on:input=move |ev| totp_txt.set(event_target_value(&ev)) />
                    <Show when=move || !totp_txt.get().trim().is_empty() && totp::ler_totp(&totp_txt.get()).is_none()><p class="erro esq">"Chave de 2FA inválida."</p></Show>
                    <label>"Ícone (opcional)"</label>
                    <div class="foto-edicao">{move || icone.get().map(|i| view! { <img class="previa" src=i alt="" /> })}<input type="file" accept="image/png,image/jpeg,image/webp,image/svg+xml" on:change=escolher_icone />
                        <Show when=move || icone.get().is_some()><button type="button" class="mini sec" on:click=move |_| icone.set(None)>"Tirar"</button></Show></div>
                    <label>"Campos extras"</label>
                    <For each=move || campos.get() key=|f| f.chave children=move |f| view! {
                        <div class="cat"><input placeholder="Rótulo" prop:value=move || f.rotulo.get() on:input=move |ev| f.rotulo.set(event_target_value(&ev)) />
                            <input type=move || if f.secreto.get() && !f.visto.get() { "password" } else { info_campo(&f.tipo.get()).2 } placeholder="Valor" prop:value=move || f.valor.get() on:input=move |ev| f.valor.set(event_target_value(&ev)) />
                            <select on:change=move |ev| { let v = event_target_value(&ev); f.secreto.set(info_campo(&v).3); f.tipo.set(v); }>{TIPOS_CAMPO.iter().map(|x| { let id = x.0; view! { <option value=id selected=move || f.tipo.get() == id>{x.1}</option> } }).collect_view()}</select>
                            <label class="marca"><input type="checkbox" prop:checked=move || f.secreto.get() on:change=move |ev| f.secreto.set(event_target_checked(&ev)) /><span>"Esconder"</span></label>
                            <button type="button" class="mini perigo-txt" on:click=move |_| campos.update(|l| l.retain(|x| x.chave != f.chave))>"Tirar"</button></div> } />
                    <button type="button" class="mini" id="f-campo-novo" on:click=move |_| { contador.update_value(|n| *n += 1); let k = contador.get_value(); campos.update(|l| l.push(campo_de(k, &json!({})))); }>"+ Campo"</button>
                }.into_any() }}
                <label for="f-notas">"Notas"</label>
                <textarea id="f-notas" rows="3" prop:value=move || notas.get() on:input=move |ev| notas.set(event_target_value(&ev))></textarea>
                <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                <button type="button" id="f-salvar" disabled=move || ocupado.get() on:click=salvar>{move || if ocupado.get() { "Salvando…" } else { "Salvar" }}</button>
            </div>
        </Folha>
    }
}

