//! O que o cofre guarda NESTE aparelho (porte de `local.ts`, mesmo banco `loginhub-cofre` do IndexedDB e mesmas chaves do localStorage,
//! para quem já usa o cofre não perder nada na troca da tela): a cópia do estado cifrado (abre sem rede, sem os embrulhos da palavra-passe
//! e do kit), a sessão (chave da conta cifrada com uma chave AES-GCM NÃO extraível do WebCrypto) e os códigos de dono fixados.
//! O IndexedDB e o WebCrypto não têm ponte pronta no web-sys para objetos `CryptoKey` guardados em loja: a cola é um módulo JS pequeno
//! embutido; toda a decisão (quando guardar, quando vale, o que cortar) é Rust. Tudo falha em silêncio, como no TypeScript.

use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen(inline_js = r#"
const BANCO = 'loginhub-cofre';
const abrir = () => new Promise((ok, err) => {
  const r = indexedDB.open(BANCO, 1);
  r.onupgradeneeded = () => { for (const n of ['copias', 'sessao', 'chaves']) if (!r.result.objectStoreNames.contains(n)) r.result.createObjectStore(n); };
  r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error);
});
async function ler(loja, chave) {
  const db = await abrir();
  try { return await new Promise((ok, err) => { const r = db.transaction(loja, 'readonly').objectStore(loja).get(chave); r.onsuccess = () => ok(r.result); r.onerror = () => err(r.error); }); }
  finally { db.close(); }
}
async function gravar(loja, chave, valor) {
  const db = await abrir();
  try { await new Promise((ok, err) => { const t = db.transaction(loja, 'readwrite'); t.objectStore(loja).put(valor, chave); t.oncomplete = () => ok(); t.onerror = () => err(t.error); t.onabort = () => err(t.error); }); }
  finally { db.close(); }
}
async function limpar(loja) {
  const db = await abrir();
  try { await new Promise((ok, err) => { const t = db.transaction(loja, 'readwrite'); t.objectStore(loja).clear(); t.oncomplete = () => ok(); t.onerror = () => err(t.error); }); }
  finally { db.close(); }
}
const ad = (dono) => new TextEncoder().encode('loginhub-cofre-sessao:' + dono);
async function chaveDoAparelho() {
  const e = await ler('chaves', 'aes');
  if (e) return e;
  const n = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
  await gravar('chaves', 'aes', n);
  return n;
}
export async function idb_guardar_copia(dono, json) { try { await gravar('copias', dono, JSON.parse(json)); return true; } catch { return false; } }
export async function idb_ler_copia(dono) { try { const c = await ler('copias', dono); return c ? JSON.stringify(c) : ''; } catch { return ''; } }
export async function idb_guardar_sessao(dono, chaveConta) {
  try {
    const chave = await chaveDoAparelho(); const iv = crypto.getRandomValues(new Uint8Array(12));
    const cifrado = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: ad(dono) }, chave, chaveConta);
    await gravar('sessao', 'atual', { dono, iv, cifrado, ultimoUso: Date.now() });
  } catch {}
}
export async function idb_tocar_sessao() { try { const s = await ler('sessao', 'atual'); if (s) await gravar('sessao', 'atual', { ...s, ultimoUso: Date.now() }); } catch {} }
export async function idb_apagar_sessao() { try { await limpar('sessao'); } catch {} }
export async function idb_ler_sessao(dono, janelaMs) {
  try {
    const s = await ler('sessao', 'atual');
    if (!s) return new Uint8Array(0);
    if (s.dono !== dono || Date.now() - s.ultimoUso > janelaMs) { await limpar('sessao'); return new Uint8Array(0); }
    const chave = await chaveDoAparelho();
    return new Uint8Array(await crypto.subtle.decrypt({ name: 'AES-GCM', iv: s.iv, additionalData: ad(dono) }, chave, s.cifrado));
  } catch { try { await limpar('sessao'); } catch {} return new Uint8Array(0); }
}
export async function idb_apagar_tudo() { try { await Promise.all([limpar('copias'), limpar('sessao'), limpar('chaves')]); } catch {} }
export function pedir_persistencia() { try { navigator.storage?.persist?.(); } catch {} }
"#)]
extern "C" {
    async fn idb_guardar_copia(dono: &str, json: &str) -> JsValue;
    async fn idb_ler_copia(dono: &str) -> JsValue;
    async fn idb_guardar_sessao(dono: &str, chave: &[u8]);
    async fn idb_tocar_sessao();
    async fn idb_apagar_sessao();
    async fn idb_ler_sessao(dono: &str, janela_ms: f64) -> JsValue;
    async fn idb_apagar_tudo();
    fn pedir_persistencia();
}

#[allow(dead_code)]
fn _usa(_: JsFuture) {}

const ULTIMO_DONO: &str = "loginhub.cofre.ultimo-dono";
const DONO_FIXO: &str = "loginhub.cofre.dono-fixo:";
const TEMPO_TRANCA: &str = "loginhub.cofre.tranca-min";
const DIGITAL_LOCAL: &str = "cofre_digital_local";
const ULTIMA_ROTA: &str = "loginhub.cofre.ultima-rota";

/// O servidor não respondeu: erro de rede (status 0) ou 5xx. Com o awlsrv desligado a Cloudflare não dá erro de rede, devolve
/// 530/502 (túnel fora do ar), e é isso que tem de abrir a cópia do aparelho em vez de mostrar erro.
pub fn sem_servidor(status: u16) -> bool {
    status == 0 || status >= 500
}

/// Onde o cofre foi aberto por último (`/cofre` ou `/meu-cofre`): o `/` do PWA, sem servidor, volta para lá.
pub fn lembrar_rota(rota: &str) {
    gravar_ls(ULTIMA_ROTA, rota);
}

pub fn ultima_rota() -> &'static str {
    if ler_ls(ULTIMA_ROTA).as_deref() == Some("/cofre") { "/cofre" } else { "/meu-cofre" }
}

fn ls() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn ler_ls(k: &str) -> Option<String> {
    ls()?.get_item(k).ok().flatten()
}

fn gravar_ls(k: &str, v: &str) {
    if let Some(s) = ls() { let _ = s.set_item(k, v); }
}

fn apagar_ls(k: &str) {
    if let Some(s) = ls() { let _ = s.remove_item(k); }
}

pub const TEMPOS_TRANCA_MIN: [u32; 5] = [5, 10, 15, 30, 60];

pub fn tempo_tranca() -> u32 {
    ler_ls(TEMPO_TRANCA).and_then(|s| s.parse().ok()).filter(|n| TEMPOS_TRANCA_MIN.contains(n)).unwrap_or(5)
}

pub fn gravar_tempo_tranca(min: u32) {
    gravar_ls(TEMPO_TRANCA, &min.to_string());
}

pub fn ultimo_dono() -> Option<String> {
    ler_ls(ULTIMO_DONO)
}

pub fn codigo_fixado(membro: &str, dono: &str) -> Option<String> {
    ler_ls(&format!("{DONO_FIXO}{membro}:{dono}"))
}

pub fn fixar_codigo(membro: &str, dono: &str, codigo: &str) {
    gravar_ls(&format!("{DONO_FIXO}{membro}:{dono}"), codigo);
}

pub fn digital_local() -> Option<String> {
    ler_ls(DIGITAL_LOCAL)
}

pub fn lembrar_digital_local(id: &str) {
    gravar_ls(DIGITAL_LOCAL, id);
}

pub fn esquecer_digital_local(id: Option<&str>) {
    if id.is_none() || ler_ls(DIGITAL_LOCAL).as_deref() == id {
        apagar_ls(DIGITAL_LOCAL);
    }
}

/// Guarda a cópia do estado sem os embrulhos da palavra-passe e do kit (não há motivo para deixar no aparelho um alvo de força bruta).
pub async fn guardar_copia(estado: &Value) {
    let mut e = estado.clone();
    if let Some(c) = e.get_mut("conta").filter(|c| c.is_object()) {
        c["chave_por_senha"] = Value::String(String::new());
        c["chave_por_kit"] = Value::String(String::new());
    }
    let dono = e.get("dono").and_then(|d| d.as_str()).unwrap_or_default().to_string();
    let em = js_sys::Date::new_0().to_iso_string().as_string().unwrap_or_default();
    let doc = serde_json::json!({ "estado": e, "em": em });
    if idb_guardar_copia(&dono, &doc.to_string()).await.as_bool() == Some(true) {
        gravar_ls(ULTIMO_DONO, &dono);
    }
}

/// (estado, quando o servidor o entregou).
pub async fn ler_copia(dono: &str) -> Option<(Value, String)> {
    let txt = idb_ler_copia(dono).await.as_string().filter(|s| !s.is_empty())?;
    let v: Value = serde_json::from_str(&txt).ok()?;
    Some((v.get("estado")?.clone(), v.get("em")?.as_str()?.to_string()))
}

pub async fn guardar_sessao(dono: &str, chave: &[u8]) {
    idb_guardar_sessao(dono, chave).await;
}

pub async fn tocar_sessao() {
    idb_tocar_sessao().await;
}

pub async fn apagar_sessao() {
    idb_apagar_sessao().await;
}

pub async fn ler_sessao(dono: &str, janela_ms: f64) -> Option<Vec<u8>> {
    let v = idb_ler_sessao(dono, janela_ms).await;
    let a = js_sys::Uint8Array::new(&v);
    (a.length() > 0).then(|| a.to_vec())
}

pub async fn apagar_tudo_local() {
    idb_apagar_tudo().await;
    apagar_ls(ULTIMO_DONO);
}

pub fn persistir() {
    pedir_persistencia();
}
