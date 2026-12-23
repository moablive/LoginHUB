//! A digital que abre o cofre (porte de `digital.ts`): passkey do aparelho com a extensão PRF. O segredo que o aparelho devolve para o
//! "sal" de cada digital desembrulha a chave da conta; o servidor só guarda o sal e o embrulho.

use crate::webauthn::{self, b64u_codificar, b64u_decodificar, buffer, dicas, pedir, pr};
use js_sys::{Array, ArrayBuffer, Object, Reflect, Uint8Array};
use loginhub_core::cripto::aleatorio;
use wasm_bindgen::{JsCast, JsValue};

#[derive(Clone, Debug, PartialEq)]
pub enum ErroDigital {
    SemSuporte(Option<String>),
    SemPrf,
    Cancelado(Option<String>),
}

impl ErroDigital {
    pub fn detalhe(&self) -> Option<&str> {
        match self {
            ErroDigital::SemSuporte(d) | ErroDigital::Cancelado(d) => d.as_deref(),
            ErroDigital::SemPrf => None,
        }
    }

    /// O texto que a tela mostra (o `CANCELADO` fica vazio: quem decide a mensagem é a tela).
    pub fn mensagem(&self) -> String {
        let base = match self {
            ErroDigital::SemSuporte(_) => "Este navegador não tem passkey. Use a palavra-passe.",
            ErroDigital::SemPrf => "Este aparelho (ou o gerenciador de senhas dele) não devolve o segredo da digital (PRF). Use Senhas do iCloud ou do Google, ou a palavra-passe.",
            ErroDigital::Cancelado(_) => "",
        };
        match self.detalhe() {
            Some(d) if !base.is_empty() => format!("{base} [{d}]"),
            _ => base.to_string(),
        }
    }
}

impl From<webauthn::Erro> for ErroDigital {
    fn from(e: webauthn::Erro) -> Self {
        match e {
            webauthn::Erro::Cancelado(d) => ErroDigital::Cancelado(d),
            webauthn::Erro::SemSuporte(d) | webauthn::Erro::JaCadastrada(d) => ErroDigital::SemSuporte(d),
        }
    }
}

pub fn suportada() -> bool {
    webauthn::suportado()
}

fn host() -> String {
    web_sys::window().and_then(|w| w.location().hostname().ok()).unwrap_or_default()
}

fn ab(bytes: &[u8]) -> JsValue {
    Uint8Array::from(bytes).buffer().into()
}

fn prf_de(c: &JsValue) -> Option<JsValue> {
    let f = Reflect::get(c, &"getClientExtensionResults".into()).ok()?.dyn_into::<js_sys::Function>().ok()?;
    let r = f.call0(c).ok()?;
    Reflect::get(&r, &"prf".into()).ok().filter(|p| !p.is_undefined() && !p.is_null())
}

fn rand(n: usize) -> Result<Vec<u8>, ErroDigital> {
    aleatorio(n).map_err(|_| ErroDigital::SemSuporte(None))
}

/// Pede o segredo PRF de uma das digitais (`(credencial_id em base64url, sal)`); devolve a que o aparelho usou e o segredo.
pub async fn pedir_segredo(credenciais: &[(String, Vec<u8>)]) -> Result<(String, Vec<u8>), ErroDigital> {
    if !suportada() {
        return Err(ErroDigital::SemSuporte(None));
    }
    let prf = Object::new();
    if let [(_, sal)] = credenciais {
        let e = Object::new();
        pr(&e, "first", ab(sal));
        pr(&prf, "eval", e.into());
    } else {
        let por = Object::new();
        for (id, sal) in credenciais {
            let e = Object::new();
            pr(&e, "first", ab(sal));
            pr(&por, id, e.into());
        }
        pr(&prf, "evalByCredential", por.into());
    }
    let ext = Object::new();
    pr(&ext, "prf", prf.into());
    let pk = Object::new();
    pr(&pk, "challenge", ab(&rand(32)?));
    pr(&pk, "rpId", host().into());
    pr(&pk, "userVerification", "required".into());
    pr(&pk, "timeout", 60000.into());
    let permitidas = Array::new();
    for (id, _) in credenciais {
        let o = Object::new();
        pr(&o, "type", "public-key".into());
        pr(&o, "id", buffer(id).map_err(ErroDigital::from)?);
        pr(&o, "transports", ["internal", "hybrid"].iter().map(|s| JsValue::from_str(s)).collect::<Array>().into());
        permitidas.push(&o);
    }
    pr(&pk, "allowCredentials", permitidas.into());
    pr(&pk, "hints", dicas());
    pr(&pk, "extensions", ext.into());
    let c = pedir("get", pk).await?;
    let primeiro = prf_de(&c).and_then(|p| Reflect::get(&p, &"results".into()).ok()).and_then(|r| Reflect::get(&r, &"first".into()).ok()).and_then(|f| f.dyn_into::<ArrayBuffer>().ok());
    let Some(primeiro) = primeiro else { return Err(ErroDigital::SemPrf) };
    let raw = Reflect::get(&c, &"rawId".into()).ok().and_then(|r| r.dyn_into::<ArrayBuffer>().ok()).ok_or(ErroDigital::Cancelado(None))?;
    Ok((b64u_codificar(&Uint8Array::new(&raw).to_vec()), Uint8Array::new(&primeiro).to_vec()))
}

/// Cria a passkey deste aparelho pedindo o PRF com o `sal`; devolve o id da credencial (base64url).
pub async fn criar_digital(dono: &str, nome: &str, sal: &[u8]) -> Result<String, ErroDigital> {
    if !suportada() {
        return Err(ErroDigital::SemSuporte(None));
    }
    let rp = Object::new();
    pr(&rp, "id", host().into());
    pr(&rp, "name", "Cofre do LoginHUB".into());
    let user = Object::new();
    pr(&user, "id", ab(&rand(16)?));
    pr(&user, "name", format!("cofre {dono} · {nome}").into());
    pr(&user, "displayName", "Cofre do LoginHUB".into());
    let algs = Array::new();
    for a in [-7, -257] {
        let o = Object::new();
        pr(&o, "type", "public-key".into());
        pr(&o, "alg", a.into());
        algs.push(&o);
    }
    let sel = Object::new();
    pr(&sel, "authenticatorAttachment", "platform".into());
    pr(&sel, "residentKey", "preferred".into());
    pr(&sel, "userVerification", "required".into());
    let eval = Object::new();
    pr(&eval, "first", ab(sal));
    let prf = Object::new();
    pr(&prf, "eval", eval.into());
    let ext = Object::new();
    pr(&ext, "prf", prf.into());
    let pk = Object::new();
    pr(&pk, "rp", rp.into());
    pr(&pk, "user", user.into());
    pr(&pk, "challenge", ab(&rand(32)?));
    pr(&pk, "pubKeyCredParams", algs.into());
    pr(&pk, "timeout", 60000.into());
    pr(&pk, "attestation", "none".into());
    pr(&pk, "authenticatorSelection", sel.into());
    pr(&pk, "hints", dicas());
    pr(&pk, "extensions", ext.into());
    let c = pedir("create", pk).await?;
    if prf_de(&c).and_then(|p| Reflect::get(&p, &"enabled".into()).ok()).and_then(|e| e.as_bool()) == Some(false) {
        return Err(ErroDigital::SemPrf);
    }
    let raw = Reflect::get(&c, &"rawId".into()).ok().and_then(|r| r.dyn_into::<ArrayBuffer>().ok()).ok_or(ErroDigital::Cancelado(None))?;
    Ok(b64u_codificar(&Uint8Array::new(&raw).to_vec()))
}

#[allow(dead_code)]
fn _usa() { let _ = b64u_decodificar; }
