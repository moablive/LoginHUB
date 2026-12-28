//! A criptografia da extensão: o mesmo núcleo do hub-pass (`loginhub-core`) compilado para WebAssembly. Tudo entra e sai em JSON
//! (texto), para o TypeScript não precisar conhecer os tipos do Rust.

use loginhub_core::{
    cripto::{ad_cofre, ad_item, de_b64, decifrar_json, novo_id as novo_id_core},
    pareamento::{abrir_selo, ad_selo, codigo_do_pedido as codigo_do_pedido_core, formatar_codigo as formatar_codigo_core, novo_par as novo_par_core, Conteudo, Par},
    totp::{codigo_totp, ler_totp, segundos_restantes},
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
fn inicio() {
    console_error_panic_hook::set_once();
}

fn falha(e: impl ToString) -> JsError {
    JsError::new(&e.to_string())
}

/// Um id novo (UUID v4) para a máquina.
#[wasm_bindgen]
pub fn novo_id() -> String {
    novo_id_core()
}

/// O par X25519 da máquina: `{ publica, privada }`.
#[wasm_bindgen]
pub fn novo_par() -> Result<String, JsError> {
    serde_json::to_string(&novo_par_core().map_err(falha)?).map_err(falha)
}

/// O código de 12 letras do pedido (o mesmo que o hub confere), sem hífens.
#[wasm_bindgen]
pub fn codigo_do_pedido(id: &str, publica: &str) -> String {
    codigo_do_pedido_core(id, publica)
}

/// "ABCD-EFGH-IJKL".
#[wasm_bindgen]
pub fn formatar_codigo(codigo: &str) -> String {
    formatar_codigo_core(codigo)
}

#[derive(Deserialize)]
struct Sessao {
    aparelho_id: String,
    publica: String,
    privada: String,
}

#[derive(Deserialize)]
struct RegCofre {
    id: String,
    dados: String,
}

#[derive(Deserialize)]
struct RegItem {
    id: String,
    cofre_id: String,
    dados: String,
}

#[derive(Deserialize)]
struct RegAparelho {
    selo: Option<String>,
}

#[derive(Deserialize)]
struct Estado {
    dono: String,
    aparelho: Option<RegAparelho>,
    #[serde(default)]
    cofres: Vec<RegCofre>,
    #[serde(default)]
    itens: Vec<RegItem>,
}

#[derive(Deserialize)]
struct DadosCofre {
    nome: String,
    chave: String,
    icone: Option<String>,
    cor: Option<String>,
    pai: Option<String>,
    ordem: Option<f64>,
}

/// O que a extensão mostra de cada cofre (a chave fica só aqui dentro).
struct CofreInfo {
    id: String,
    nome: String,
    chave: Vec<u8>,
    icone: Option<String>,
    cor: Option<String>,
    pai: Option<String>,
    ordem: Option<f64>,
}

fn texto(d: &Map<String, Value>, k: &str) -> String {
    d.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// Abre o `GET /cofre` com a chave desta máquina (porte de `abrir_estado` do hub-pass).
/// Devolve `{ dono, cofres: [{id, nome}], itens: [{id, cofre, titulo, usuario, senha, url, totp, tipo}] }` só com os itens de login.
#[wasm_bindgen]
pub fn abrir_estado(estado: &str, sessao: &str) -> Result<String, JsError> {
    let estado: Estado = serde_json::from_str(estado).map_err(|e| falha(format!("estado do cofre inesperado: {e}")))?;
    let s: Sessao = serde_json::from_str(sessao).map_err(falha)?;
    let selo = estado.aparelho.and_then(|a| a.selo).filter(|s| !s.is_empty()).ok_or_else(|| falha("SEM_SELO"))?;
    let par = Par { publica: s.publica, privada: s.privada };
    let conteudo = abrir_selo(&par, &selo, &ad_selo(&estado.dono, &s.aparelho_id)).map_err(|_| falha("CHAVE_NAO_ABRE"))?;
    // (id, nome, chave do cofre)
    let mut cofres: Vec<CofreInfo> = Vec::new();
    match conteudo {
        Conteudo::Conta { chave } => {
            let conta = de_b64(&chave).map_err(falha)?;
            for r in &estado.cofres {
                if let Ok(d) = decifrar_json::<DadosCofre>(&conta, &r.dados, &ad_cofre(&estado.dono, &r.id)) {
                    cofres.push(CofreInfo { id: r.id.clone(), nome: d.nome, chave: de_b64(&d.chave).map_err(falha)?, icone: d.icone, cor: d.cor, pai: d.pai, ordem: d.ordem });
                }
            }
        }
        Conteudo::Cofres { cofres: lista } => {
            for c in lista.into_iter().filter(|c| estado.cofres.iter().any(|x| x.id == c.id)) {
                cofres.push(CofreInfo { id: c.id, nome: c.nome, chave: de_b64(&c.chave).map_err(falha)?, icone: None, cor: None, pai: None, ordem: None });
            }
        }
    }
    let mut itens = Vec::new();
    for i in &estado.itens {
        let Some(chave) = cofres.iter().find(|c| c.id == i.cofre_id).map(|c| &c.chave) else { continue };
        let Ok(d) = decifrar_json::<Map<String, Value>>(chave.as_slice(), &i.dados, &ad_item(&i.cofre_id, &i.id)) else { continue };
        let tipo = texto(&d, "tipo");
        // Só o que serve para preencher: logins (o tipo antigo não tinha o campo).
        if !(tipo.is_empty() || tipo == "login") {
            continue;
        }
        itens.push(json!({
            "id": i.id, "cofre": i.cofre_id, "titulo": texto(&d, "titulo"), "usuario": texto(&d, "usuario"),
            "senha": texto(&d, "senha"), "url": texto(&d, "url"), "totp": texto(&d, "totp"),
        }));
    }
    let cofres: Vec<Value> = cofres.iter().map(|c| json!({ "id": c.id, "nome": c.nome, "icone": c.icone, "cor": c.cor, "pai": c.pai, "ordem": c.ordem })).collect();
    Ok(json!({ "dono": estado.dono, "cofres": cofres, "itens": itens }).to_string())
}

/// O código 2FA de agora: `{ codigo, restante, periodo }`, ou texto vazio se `entrada` não for um segredo válido.
#[wasm_bindgen]
pub fn codigo_2fa(entrada: &str, agora_ms: f64) -> String {
    let Some(t) = ler_totp(entrada) else { return String::new() };
    let agora = agora_ms as u64;
    match codigo_totp(&t, agora) {
        Ok(c) => json!({ "codigo": c, "restante": segundos_restantes(&t, agora), "periodo": t.periodo }).to_string(),
        Err(_) => String::new(),
    }
}
