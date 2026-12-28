//! WebAuthn (passkey) no navegador: monta o pedido para `navigator.credentials` com as opções que o hub mandou (JSON) e devolve a resposta
//! do aparelho em JSON (base64url), do jeito que a tela Vue fazia. Quem confere a assinatura é o servidor.

use js_sys::{Array, ArrayBuffer, Function, Object, Reflect, Uint8Array};
use serde_json::{json, Map, Value};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// Por que a digital não saiu. `detalhe` é o erro cru do navegador e quanto a janela durou ("NotAllowedError, 0,3 s").
#[derive(Clone, Debug, PartialEq)]
pub enum Erro {
    SemSuporte(Option<String>),
    Cancelado(Option<String>),
    JaCadastrada(Option<String>),
}

impl Erro {
    pub fn detalhe(&self) -> Option<&str> {
        match self {
            Erro::SemSuporte(d) | Erro::Cancelado(d) | Erro::JaCadastrada(d) => d.as_deref(),
        }
    }
}

const ALFABETO: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn b64u_codificar(b: &[u8]) -> String {
    let mut o = String::with_capacity(b.len() * 4 / 3 + 3);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            o.push(ALFABETO[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    o
}

pub fn b64u_decodificar(s: &str) -> Option<Vec<u8>> {
    let mut saida = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for ch in s.trim_end_matches('=').chars() {
        let v = match ch {
            'A'..='Z' => ch as u32 - 'A' as u32,
            'a'..='z' => ch as u32 - 'a' as u32 + 26,
            '0'..='9' => ch as u32 - '0' as u32 + 52,
            '-' | '+' => 62,
            '_' | '/' => 63,
            _ => return None,
        };
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            saida.push((acc >> bits & 0xff) as u8);
        }
    }
    Some(saida)
}

/// O navegador tem passkey e a página está em contexto seguro (https ou localhost)?
pub fn suportado() -> bool {
    let Some(w) = web_sys::window() else { return false };
    let seguro = Reflect::get(&w, &"isSecureContext".into()).ok().and_then(|v| v.as_bool()).unwrap_or(false);
    let tem_pk = Reflect::get(&w, &"PublicKeyCredential".into()).map(|v| !v.is_undefined() && !v.is_null()).unwrap_or(false);
    let creds = Reflect::get(&w.navigator(), &"credentials".into()).map(|v| !v.is_undefined() && !v.is_null()).unwrap_or(false);
    seguro && tem_pk && creds
}

pub(crate) fn buffer(b64u: &str) -> Result<JsValue, Erro> {
    let bytes = b64u_decodificar(b64u).ok_or(Erro::SemSuporte(Some("opção ilegível".into())))?;
    Ok(Uint8Array::from(&bytes[..]).buffer().into())
}

fn para_js(v: &Value) -> JsValue {
    js_sys::JSON::parse(&v.to_string()).unwrap_or(JsValue::UNDEFINED)
}

pub(crate) fn pr(o: &Object, k: &str, v: JsValue) {
    let _ = Reflect::set(o, &k.into(), &v);
}

fn texto<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default()
}

/// `allowCredentials`/`excludeCredentials` do hub em objetos do navegador (ids em ArrayBuffer).
fn credenciais(lista: Option<&Value>, transportes_padrao: Option<&[&str]>) -> Result<Array, Erro> {
    let a = Array::new();
    for x in lista.and_then(|l| l.as_array()).map(Vec::as_slice).unwrap_or_default() {
        let o = Object::new();
        pr(&o, "type", "public-key".into());
        pr(&o, "id", buffer(texto(x, "id"))?);
        match x.get("transports").filter(|t| t.is_array()) {
            Some(t) => pr(&o, "transports", para_js(t)),
            None => {
                if let Some(p) = transportes_padrao {
                    pr(&o, "transports", p.iter().map(|s| JsValue::from_str(s)).collect::<Array>().into());
                }
            }
        }
        a.push(&o);
    }
    Ok(a)
}

pub(crate) fn dicas() -> JsValue {
    ["client-device"].iter().map(|s| JsValue::from_str(s)).collect::<Array>().into()
}

fn traduzir(e: JsValue, inicio: f64) -> Erro {
    let nome = Reflect::get(&e, &"name".into()).ok().and_then(|n| n.as_string()).unwrap_or_else(|| "erro".into());
    let detalhe = Some(format!("{nome}, {} s", format!("{:.1}", (js_sys::Date::now() - inicio) / 1000.0).replace('.', ",")));
    match nome.as_str() {
        "NotAllowedError" | "AbortError" => Erro::Cancelado(detalhe),
        "InvalidStateError" => Erro::JaCadastrada(detalhe),
        _ => Erro::SemSuporte(detalhe),
    }
}

/// `navigator.credentials.<metodo>({ publicKey })`; devolve a credencial ou o erro já traduzido.
pub(crate) async fn pedir(metodo: &str, pk: Object) -> Result<JsValue, Erro> {
    let w = web_sys::window().ok_or(Erro::SemSuporte(None))?;
    let creds = Reflect::get(&w.navigator(), &"credentials".into()).map_err(|_| Erro::SemSuporte(None))?;
    let f: Function = Reflect::get(&creds, &metodo.into()).ok().and_then(|f| f.dyn_into().ok()).ok_or(Erro::SemSuporte(None))?;
    let opcoes = Object::new();
    pr(&opcoes, "publicKey", pk.into());
    let inicio = js_sys::Date::now();
    let promessa = f.call1(&creds, &opcoes).map_err(|e| traduzir(e, inicio))?;
    let r = JsFuture::from(js_sys::Promise::from(promessa)).await.map_err(|e| traduzir(e, inicio))?;
    if r.is_null() || r.is_undefined() {
        return Err(Erro::Cancelado(None));
    }
    Ok(r)
}

fn b64u_de(o: &JsValue, k: &str) -> Option<String> {
    let v = Reflect::get(o, &k.into()).ok()?;
    if v.is_null() || v.is_undefined() {
        return None;
    }
    let b: ArrayBuffer = v.dyn_into().ok()?;
    Some(b64u_codificar(&Uint8Array::new(&b).to_vec()))
}

fn base(c: &JsValue) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("id".into(), json!(Reflect::get(c, &"id".into()).ok().and_then(|v| v.as_string())));
    m.insert("rawId".into(), json!(b64u_de(c, "rawId")));
    m.insert("type".into(), json!(Reflect::get(c, &"type".into()).ok().and_then(|v| v.as_string())));
    m.insert("clientExtensionResults".into(), json!({}));
    m
}

/// Entrar: o aparelho assina o desafio do hub. Devolve a `resposta` para o `/login/verificar`.
pub async fn assinar(opcoes: &Value) -> Result<Value, Erro> {
    assinar_prf(opcoes, None).await.map(|(r, _)| r)
}

/// Como `assinar`, e, se `sais` (`credencial -> sal` em base64) for dado, pede na MESMA biometria o segredo PRF da passkey usada:
/// devolve também `(credencial, segredo)` quando o aparelho o entregou.
pub async fn assinar_prf(opcoes: &Value, sais: Option<&Value>) -> Result<(Value, Option<(String, Vec<u8>)>), Erro> {
    if !suportado() {
        return Err(Erro::SemSuporte(None));
    }
    let pk = Object::new();
    pr(&pk, "challenge", buffer(texto(opcoes, "challenge"))?);
    pr(&pk, "rpId", texto(opcoes, "rpId").into());
    if let Some(t) = opcoes.get("timeout").and_then(|t| t.as_f64()) {
        pr(&pk, "timeout", t.into());
    }
    pr(&pk, "userVerification", "required".into());
    pr(&pk, "allowCredentials", credenciais(opcoes.get("allowCredentials"), Some(&["internal", "hybrid"]))?.into());
    pr(&pk, "hints", dicas());
    let por = Object::new();
    for (id, sal) in sais.and_then(|s| s.as_object()).into_iter().flatten() {
        let Some(bytes) = sal.as_str().and_then(b64u_decodificar) else { continue };
        let e = Object::new();
        pr(&e, "first", Uint8Array::from(&bytes[..]).buffer().into());
        pr(&por, id, e.into());
    }
    if Object::keys(&por).length() > 0 {
        let prf = Object::new();
        let chaves = Object::keys(&por);
        if chaves.length() == 1 {
            // Uma só passkey com PRF: `eval` simples (o Safari do iPhone aceita melhor que o `evalByCredential`). Se o aparelho
            // usar outra passkey, o segredo não serve e a tela só pede a biometria do cofre como antes.
            if let Some(e) = Reflect::get(&por, &chaves.get(0)).ok().filter(|e| e.is_object()) { pr(&prf, "eval", e); }
        } else {
            pr(&prf, "evalByCredential", por.into());
        }
        let ext = Object::new();
        pr(&ext, "prf", prf.into());
        pr(&pk, "extensions", ext.into());
    }
    let c = pedir("get", pk).await?;
    let segredo = Reflect::get(&c, &"getClientExtensionResults".into()).ok().and_then(|f| f.dyn_into::<Function>().ok()).and_then(|f| f.call0(&c).ok())
        .and_then(|r| Reflect::get(&r, &"prf".into()).ok()).and_then(|p| Reflect::get(&p, &"results".into()).ok()).and_then(|r| Reflect::get(&r, &"first".into()).ok())
        .and_then(|f| f.dyn_into::<ArrayBuffer>().ok())
        .and_then(|b| Some((Reflect::get(&c, &"id".into()).ok()?.as_string()?, Uint8Array::new(&b).to_vec())));
    let r = Reflect::get(&c, &"response".into()).map_err(|_| Erro::SemSuporte(None))?;
    let mut m = base(&c);
    let mut resp = Map::new();
    for (k, chave) in [("clientDataJSON", "clientDataJSON"), ("authenticatorData", "authenticatorData"), ("signature", "signature"), ("userHandle", "userHandle")] {
        if let Some(v) = b64u_de(&r, chave) {
            resp.insert(k.into(), json!(v));
        }
    }
    m.insert("response".into(), Value::Object(resp));
    Ok((Value::Object(m), segredo))
}

/// Cadastrar: o aparelho cria a passkey. Devolve a `resposta` para o `/registro/verificar`.
pub async fn criar(opcoes: &Value) -> Result<Value, Erro> {
    criar_prf(opcoes, None).await
}

/// Como `criar`, pedindo a extensão PRF com o `sal` (a passkey passa a poder abrir o cofre).
pub async fn criar_prf(opcoes: &Value, sal: Option<&[u8]>) -> Result<Value, Erro> {
    if !suportado() {
        return Err(Erro::SemSuporte(None));
    }
    let pk = Object::new();
    pr(&pk, "rp", para_js(opcoes.get("rp").unwrap_or(&Value::Null)));
    let u = opcoes.get("user").cloned().unwrap_or(Value::Null);
    let usuario = Object::new();
    pr(&usuario, "id", buffer(texto(&u, "id"))?);
    pr(&usuario, "name", texto(&u, "name").into());
    pr(&usuario, "displayName", texto(&u, "displayName").into());
    pr(&pk, "user", usuario.into());
    pr(&pk, "challenge", buffer(texto(opcoes, "challenge"))?);
    pr(&pk, "pubKeyCredParams", para_js(opcoes.get("pubKeyCredParams").unwrap_or(&json!([]))));
    if let Some(t) = opcoes.get("timeout").and_then(|t| t.as_f64()) {
        pr(&pk, "timeout", t.into());
    }
    pr(&pk, "attestation", "none".into());
    // A digital que também abre o cofre (com PRF) nasce ao lado da passkey antiga do aparelho, não no lugar dela: sem `excludeCredentials`,
    // o iPhone não recusa com "este aparelho já está cadastrado".
    if sal.is_none() {
        pr(&pk, "excludeCredentials", credenciais(opcoes.get("excludeCredentials"), None)?.into());
    }
    if let Some(s) = opcoes.get("authenticatorSelection") {
        pr(&pk, "authenticatorSelection", para_js(s));
    }
    pr(&pk, "hints", dicas());
    if let Some(sal) = sal {
        let e = Object::new();
        pr(&e, "first", Uint8Array::from(sal).buffer().into());
        let prf = Object::new();
        pr(&prf, "eval", e.into());
        let ext = Object::new();
        pr(&ext, "prf", prf.into());
        pr(&pk, "extensions", ext.into());
    }
    let c = pedir("create", pk).await?;
    let r = Reflect::get(&c, &"response".into()).map_err(|_| Erro::SemSuporte(None))?;
    let mut m = base(&c);
    let mut resp = Map::new();
    for k in ["clientDataJSON", "attestationObject"] {
        if let Some(v) = b64u_de(&r, k) {
            resp.insert(k.into(), json!(v));
        }
    }
    if let Some(f) = Reflect::get(&r, &"getTransports".into()).ok().and_then(|f| f.dyn_into::<Function>().ok()) {
        if let Ok(t) = f.call0(&r) {
            if let Some(v) = js_sys::JSON::stringify(&t).ok().and_then(|s| s.as_string()).and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
                resp.insert("transports".into(), v);
            }
        }
    }
    m.insert("response".into(), Value::Object(resp));
    Ok(Value::Object(m))
}

/// Mensagem em português para cada erro (a da Vue), com o detalhe técnico entre colchetes.
pub fn mensagem_do_cadastro(e: &Erro) -> String {
    let (base, dica) = match e {
        Erro::SemSuporte(_) => ("Este navegador não conseguiu usar a digital.", ""),
        Erro::Cancelado(d) => ("A digital não foi lida: o leitor foi fechado. Tente de novo.", if d.is_some() { " Se a janela do Touch ID nem chegou a abrir, a extensão de senhas (Proton Pass, 1Password) pode ter tomado o pedido: desligue-a para este site ou use outro navegador." } else { "" }),
        Erro::JaCadastrada(_) => ("Este aparelho já está cadastrado.", ""),
    };
    format!("{base}{dica}{}", e.detalhe().map(|d| format!(" [{d}]")).unwrap_or_default())
}

pub fn mensagem_da_entrada(e: &Erro) -> String {
    let d = e.detalhe().map(|d| format!(" [{d}]")).unwrap_or_default();
    match e {
        Erro::Cancelado(_) => format!("A digital não foi lida: o leitor foi fechado ou este aparelho não tem a digital do master. Tente de novo ou use a Master Key.{d}"),
        _ => format!("Este navegador não conseguiu usar a digital. Use a Master Key.{d}"),
    }
}
