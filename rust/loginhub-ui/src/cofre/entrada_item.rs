//! Entrar num app com o login guardado num item (porte de `entradaPorItem.ts` e `logarNoApp.ts`): o cofre entra no app uma vez com o usuário,
//! a senha e o 2FA do item, guarda a chave de entrada (Ed25519) e, das próximas vezes, só assina o desafio do app.

use super::estado::{req, Cofre, Falha, R};
use super::util::{nome_do_aparelho, t};
use crate::api;
use loginhub_core::{cofre::ItemAberto, totp};
use serde_json::{json, Value};

fn host_de(endereco: &str) -> Option<String> {
    let e = endereco.trim();
    let com = if e.to_ascii_lowercase().starts_with("http://") || e.to_ascii_lowercase().starts_with("https://") { e.to_string() } else { format!("https://{e}") };
    let resto = com.split_once("://")?.1;
    let host = resto.split(['/', '?', '#']).next()?.rsplit('@').next()?.split(':').next()?.to_lowercase();
    (!host.is_empty()).then_some(host)
}

/// Itens de login (com usuário, senha e site) que apontam para o host do app.
pub fn itens_de_login_do_app(itens: &[ItemAberto], origem: &str) -> Vec<ItemAberto> {
    let Some(h) = host_de(origem) else { return vec![] };
    itens.iter().filter(|i| i.dados.get("entrada").is_none_or(|e| e.is_null()) && !i.texto("usuario").trim().is_empty() && !i.texto("senha").is_empty() && host_de(&i.texto("url")).as_deref() == Some(&h)).cloned().collect()
}

pub fn pode_logar_no_app(i: &ItemAberto) -> bool {
    i.dados.get("entrada").is_some_and(|e| e.is_object()) || (!i.texto("usuario").trim().is_empty() && !i.texto("senha").is_empty())
}

fn falha(codigo: &str, m: &str) -> Falha {
    Falha { codigo: codigo.into(), mensagem: m.into(), status: 400 }
}

async fn chamar(caminho: &str, corpo: &Value, token: Option<&str>) -> R<Value> {
    match api::post(caminho, corpo, token).await {
        Ok((s, v)) if (200..300).contains(&s) => Ok(v),
        Ok((_, v)) => Err(falha(v.get("error").and_then(|e| e.as_str()).unwrap_or("ERRO"), &api::mensagem(&v, "O login do item não foi aceito."))),
        Err(_) => Err(falha("REDE", "Sem conexão com o servidor de login.")),
    }
}

/// Entra no app com o login do item e devolve o passe de cadastro da chave de entrada.
pub async fn passe_de_cadastro_pelo_item(item: &ItemAberto, app_id: i64) -> R<String> {
    let login = chamar("/auth/login", &json!({ "email": item.texto("usuario").trim(), "password": item.texto("senha"), "app_id": app_id.to_string() }), None).await?;
    let mut token = t(&login, "token");
    if login.get("requires2FA") == Some(&Value::Bool(true)) && !t(&login, "challengeToken").is_empty() {
        let tt = totp::ler_totp(&item.texto("totp")).ok_or_else(|| falha("SEM_2FA", "A conta pede o código do autenticador e este item não tem o 2FA guardado."))?;
        let cod = totp::codigo_totp(&tt, js_sys::Date::now() as u64).map_err(|_| falha("SEM_2FA", "Não consegui calcular o código do 2FA."))?;
        token = t(&chamar("/auth/2fa/verify", &json!({ "challengeToken": t(&login, "challengeToken"), "codigo": cod }), None).await?, "token");
    } else if login.get("require2FASetup") == Some(&Value::Bool(true)) {
        return Err(falha("SEM_2FA", "A conta ainda não ativou o autenticador. Conclua o primeiro acesso no aplicativo."));
    }
    if token.is_empty() { return Err(falha("ERRO", "O servidor de login não devolveu a sessão.")); }
    let r = chamar("/auth/cofre-entrada/registro/opcoes", &json!({}), Some(&token)).await;
    let _ = chamar("/auth/logout", &json!({}), Some(&token)).await;
    let passe = t(&r?, "passe");
    if passe.is_empty() { Err(falha("ERRO", "O servidor de login não devolveu o pedido de cadastro.")) } else { Ok(passe) }
}

/// Guarda a entrada do item (se faltar) e vai para o app já assinado. Devolve o endereço de destino.
pub async fn logar_no_app(c: Cofre, item: &ItemAberto, app_id: i64) -> R<String> {
    let r = chamar("/auth/cofre-entrada/login/opcoes", &json!({ "app_id": app_id }), None).await.map_err(|e| if e.codigo == "REDE" { e } else { falha("ERRO", &if e.mensagem.is_empty() { "O aplicativo não aceita entrada pelo cofre.".to_string() } else { e.mensagem }) })?;
    let passe = t(&r, "passe");
    let pedido = req("POST", "/cofre/entradas/pedido", &json!({ "passe": passe })).await?;
    if t(&pedido, "acao") != "entrar" || pedido["app"]["id"].as_i64() != Some(app_id) { return Err(Falha::cod("PASSE_INVALIDO")); }
    let mut chave: Option<ItemAberto> = item.dados.get("entrada").filter(|e| e["app_id"].as_i64() == Some(app_id)).map(|_| item.clone());
    if chave.is_none() {
        let passe_c = passe_de_cadastro_pelo_item(item, app_id).await?;
        let cadastro = req("POST", "/cofre/entradas/pedido", &json!({ "passe": passe_c })).await?;
        if t(&cadastro, "acao") != "cadastro" || cadastro["app"]["id"].as_i64() != Some(app_id) { return Err(Falha::cod("PASSE_INVALIDO")); }
        c.guardar_entrada(&passe_c, &cadastro, &format!("Cofre do LoginHUB · {}", nome_do_aparelho())).await?;
        let uid = cadastro["conta"]["id"].as_i64();
        chave = c.entradas_do_app(app_id).into_iter().find(|i| i.dados["entrada"]["usuario_id"].as_i64() == uid);
    }
    let chave = chave.ok_or_else(|| Falha::cod("SEM_ENTRADA"))?;
    let (entrada_id, assinatura) = c.assinar_para_entrar(&chave, &passe)?;
    let hash = format!("cofre-passe={}&cofre-entrada={}&cofre-assinatura={}", js_sys::encode_uri_component(&passe), js_sys::encode_uri_component(&entrada_id), js_sys::encode_uri_component(&assinatura));
    c.trancar();
    Ok(format!("{}/entrar#{hash}", t(&pedido["app"], "origem").trim_end_matches('/')))
}
