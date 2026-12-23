//! Arquivos anexados a documentos (porte de `anexos.ts`): a foto é reduzida a 2000 px e o arquivo é cifrado AQUI, antes de subir;
//! o servidor só guarda os bytes. Abrir confere o hash, decifra e confere o tipo antes de mostrar.

use crate::{api, sessao};
use js_sys::{Array, Promise, Uint8Array};
use loginhub_core::{anexos as nucleo, cripto};
use serde_json::{json, Value};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

pub const MAX_ANEXO_BYTES: usize = 10 * 1024 * 1024;
const LADO_MAX: f64 = 2000.0;

/// Arquivo pronto para subir: a referência que vai no item e os bytes já cifrados.
#[derive(Clone)]
pub struct Pendente {
    pub referencia: Value,
    pub cifrado: Vec<u8>,
}

async fn bytes_do_arquivo(f: &web_sys::File) -> Result<Vec<u8>, String> {
    let ab = JsFuture::from(f.array_buffer()).await.map_err(|_| "Não consegui ler o arquivo.".to_string())?;
    Ok(Uint8Array::new(&ab).to_vec())
}

/// Reduz a foto a no máximo 2000 px e recodifica em JPEG (fundo branco).
async fn reduzir_imagem(f: &web_sys::File) -> Result<Vec<u8>, String> {
    let ruim = || "Não consegui ler essa imagem. Use JPG, PNG ou WebP.".to_string();
    let url = web_sys::Url::create_object_url_with_blob(f).map_err(|_| ruim())?;
    let img = web_sys::HtmlImageElement::new().map_err(|_| ruim())?;
    let (i2, u2) = (img.clone(), url.clone());
    let carregada = Promise::new(&mut |ok, err| {
        img.set_onload(Some(&ok));
        img.set_onerror(Some(&err));
    });
    img.set_src(&u2);
    let r = JsFuture::from(carregada).await;
    let _ = web_sys::Url::revoke_object_url(&url);
    r.map_err(|_| ruim())?;
    let (w, h) = (i2.natural_width() as f64, i2.natural_height() as f64);
    if w < 1.0 || h < 1.0 { return Err(ruim()); }
    let escala = (LADO_MAX / w.max(h)).min(1.0);
    let (nw, nh) = ((w * escala).round().max(1.0) as u32, (h * escala).round().max(1.0) as u32);
    let doc = web_sys::window().and_then(|w| w.document()).ok_or_else(ruim)?;
    let canvas: web_sys::HtmlCanvasElement = doc.create_element("canvas").map_err(|_| ruim())?.unchecked_into();
    canvas.set_width(nw);
    canvas.set_height(nh);
    let ctx = canvas.get_context("2d").ok().flatten().and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()).ok_or_else(|| "Este navegador não consegue preparar a imagem.".to_string())?;
    ctx.set_fill_style_str("#ffffff");
    ctx.fill_rect(0.0, 0.0, nw as f64, nh as f64);
    ctx.draw_image_with_html_image_element_and_dw_and_dh(&i2, 0.0, 0.0, nw as f64, nh as f64).map_err(|_| ruim())?;
    let url = canvas.to_data_url_with_type_and_encoder_options("image/jpeg", &JsValue::from_f64(0.85)).map_err(|_| ruim())?;
    let b64 = url.split_once(',').map(|x| x.1).ok_or_else(ruim)?;
    cripto::de_b64(b64).map_err(|_| ruim())
}

/// Cifra o arquivo escolhido para o item `item_id`.
pub async fn preparar(f: web_sys::File, item_id: &str) -> Result<Pendente, String> {
    let mime = f.type_();
    if !nucleo::MIMES.contains(&mime.as_str()) { return Err("Use foto (JPG, PNG, WebP) ou PDF.".into()); }
    if f.size() > (MAX_ANEXO_BYTES * 3) as f64 { return Err("Arquivo grande demais.".into()); }
    let (bytes, mime, nome) = if mime == "application/pdf" {
        let b = bytes_do_arquivo(&f).await?;
        if !b.starts_with(b"%PDF") { return Err("Este arquivo não é um PDF válido.".into()); }
        (b, mime, f.name())
    } else {
        let nome = f.name();
        let base = nome.rsplit_once('.').map(|x| x.0.to_string()).unwrap_or(nome);
        (reduzir_imagem(&f).await?, "image/jpeg".to_string(), format!("{base}.jpg"))
    };
    if bytes.len() > MAX_ANEXO_BYTES { return Err("O arquivo passa de 10 MB.".into()); }
    let id = cripto::novo_id();
    let (cifrado, chave) = nucleo::cifrar_bytes(&bytes, item_id, &id).map_err(|e| e.to_string())?;
    Ok(Pendente { referencia: json!({ "id": id, "nome": if nome.is_empty() { "arquivo".to_string() } else { nome }, "mime": mime, "tamanho": bytes.len(), "chave": chave, "sha256": nucleo::sha256_hex(&cifrado) }), cifrado })
}

/// Sobe os arquivos cifrados ANTES de o item ser gravado; se um falhar, apaga os que já subiram.
pub async fn enviar(pendentes: &[Pendente], cofre_id: &str, item_id: &str) -> Result<(), String> {
    let token = sessao::ler().unwrap_or_default();
    let mut subidos: Vec<String> = vec![];
    for p in pendentes {
        let id = p.referencia["id"].as_str().unwrap_or_default().to_string();
        let sha = p.referencia["sha256"].as_str().unwrap_or_default();
        let consulta = format!("?cofre_id={cofre_id}&item_id={item_id}&sha256={sha}");
        match api::enviar_bytes(&format!("/cofre/anexos/{id}"), &consulta, &p.cifrado, &token).await {
            Ok((s, _)) if (200..300).contains(&s) => subidos.push(id),
            outro => {
                descartar(&subidos).await;
                return Err(match outro { Ok((_, v)) => api::mensagem(&v, "Não foi possível enviar o arquivo."), Err(e) => e });
            }
        }
    }
    Ok(())
}

pub async fn descartar(ids: &[String]) {
    let token = sessao::ler();
    for id in ids {
        let _ = api::enviar("DELETE", &format!("/cofre/anexos/{id}"), &Value::Null, token.as_deref()).await;
    }
}

/// Baixa, confere o hash, decifra, confere o tipo e abre numa aba nova.
pub async fn abrir(referencia: &Value, item_id: &str) -> Result<(), String> {
    let g = |k: &str| referencia.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    let (id, mime, sha, chave) = (g("id"), g("mime"), g("sha256"), g("chave"));
    if !nucleo::conferir_ref(&id, &mime, &sha, &chave) { return Err("A referência deste arquivo está inválida.".into()); }
    let token = sessao::ler().unwrap_or_default();
    let cifrado = api::baixar_bytes(&format!("/cofre/anexos/{id}"), &token).await?.ok_or("Não consegui baixar o arquivo.")?;
    if nucleo::sha256_hex(&cifrado) != sha { return Err("O arquivo guardado foi alterado. Não vou abrir.".into()); }
    let claro = nucleo::decifrar_bytes(&cifrado, &chave, item_id, &id).map_err(|_| "Não consegui abrir o arquivo (chave ou item não conferem).".to_string())?;
    if !nucleo::tipo_confere(&claro, &mime) { return Err("O conteúdo do arquivo não é do tipo que o item informa. Não vou abrir.".into()); }
    let partes = Array::new();
    partes.push(&Uint8Array::from(&claro[..]));
    let opc = web_sys::BlobPropertyBag::new();
    opc.set_type(&mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&partes, &opc).map_err(|_| "Não consegui abrir o arquivo.".to_string())?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| "Não consegui abrir o arquivo.".to_string())?;
    if let Some(w) = web_sys::window() {
        let _ = w.open_with_url_and_target(&url, "_blank");
        let u2 = url.clone();
        let revogar = Closure::once_into_js(move || { let _ = web_sys::Url::revoke_object_url(&u2); });
        let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(revogar.unchecked_ref(), 60_000);
    }
    Ok(())
}
