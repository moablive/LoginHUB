//! Folha "Digital do master" do painel: cada aparelho do master cadastra a própria digital (passkey) e passa a entrar sem digitar a Master Key.
//! A chave continua valendo como reserva. O pedido ao aparelho mora em `webauthn.rs`.

use crate::{
    api,
    kit::{Confirmar, Folha},
    uteis::*,
    webauthn,
};
use leptos::{prelude::*, task::spawn_local};
use std::cell::RefCell;
use serde_json::{json, Value};

/// "Mac · Chrome", "iPhone · Safari"… a partir do user agent (o nome sugerido para o aparelho).
fn nome_do_aparelho() -> String {
    let Some(n) = web_sys::window().map(|w| w.navigator()) else { return "Aparelho".into() };
    let ua = n.user_agent().unwrap_or_default();
    let toque = js_sys::Reflect::get(&n, &"maxTouchPoints".into()).ok().and_then(|v| v.as_f64()).unwrap_or(0.0) > 1.0;
    let sistema = if ua.contains("iPhone") { "iPhone" } else if ua.contains("iPad") || (ua.contains("Macintosh") && toque) { "iPad" } else if ua.contains("Android") { "Android" } else if ua.contains("Macintosh") { "Mac" } else if ua.contains("Windows") { "Windows" } else if ua.contains("Linux") { "Linux" } else { "Aparelho" };
    let nav = if ua.contains("Edg/") { "Edge" } else if ua.contains("CriOS") || ua.contains("Chrome/") { "Chrome" } else if ua.contains("FxiOS") || ua.contains("Firefox/") { "Firefox" } else if ua.contains("Safari/") { "Safari" } else { "navegador" };
    format!("{sistema} · {nav}")
}

/// "23/12/26 09:30" (ou "—").
fn data_hora_curta(iso: &str) -> String {
    if iso.is_empty() { return "—".into() }
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_str(iso));
    if d.get_time().is_nan() { return "—".into() }
    format!("{:02}/{:02}/{:02} {:02}:{:02}", d.get_date(), d.get_month() + 1, d.get_full_year() % 100, d.get_hours(), d.get_minutes())
}

#[component]
pub fn DigitalMaster(token: String, ao_fechar: Callback<()>) -> impl IntoView {
    let token = StoredValue::new(token);
    let digitais = RwSignal::new(Vec::<Value>::new());
    let nome = RwSignal::new(nome_do_aparelho());
    let erro = RwSignal::new(None::<String>);
    let aviso = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let a_tirar = RwSignal::new(None::<Value>);

    let carregar = Callback::new(move |_: ()| {
        chamar(token, "GET", "/admin/master-passkeys".into(), json!({}), move |s, v| match v {
            Value::Array(l) if s == 200 => digitais.set(l),
            v => erro.set(Some(api::mensagem(&v, "Não foi possível listar as digitais do master."))),
        });
    });
    carregar.run(());

    let ativar = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        ocupado.set(true);
        erro.set(None);
        aviso.set(None);
        let nome_final: String = nome.get_untracked().trim().chars().take(120).collect();
        spawn_local(async move {
            let t = token.get_value();
            let r: Result<(), String> = async {
                let (s, o) = api::post("/admin/master-passkeys/registro/opcoes", &json!({}), Some(&t)).await.map_err(|x| format!("Sem conexão com o servidor ({x})."))?;
                if !ok(s) { return Err(api::mensagem(&o, "Não foi possível cadastrar a digital.")) }
                let resposta = webauthn::criar(o.get("opcoes").unwrap_or(&Value::Null)).await.map_err(|e| webauthn::mensagem_do_cadastro(&e))?;
                let corpo = json!({ "challengeToken": txt(&o, "challengeToken"), "resposta": resposta, "nome": if nome_final.is_empty() { "Aparelho".to_string() } else { nome_final } });
                let (s, v) = api::post("/admin/master-passkeys/registro/verificar", &corpo, Some(&t)).await.map_err(|x| format!("Sem conexão com o servidor ({x})."))?;
                if ok(s) { Ok(()) } else { Err(api::mensagem(&v, "Não foi possível cadastrar a digital.")) }
            }
            .await;
            match r {
                Ok(()) => {
                    aviso.set(Some("Pronto: neste aparelho, a tela de entrada passa a ter o botão Entrar com a digital.".into()));
                    carregar.run(());
                }
                Err(m) => erro.set(Some(m)),
            }
            ocupado.set(false);
        });
    };

    let tirar = Callback::new(move |_: ()| {
        let Some(d) = a_tirar.get_untracked() else { return };
        ocupado.set(true);
        chamar(token, "DELETE", format!("/admin/master-passkeys/{}", num(&d, "id")), json!({}), move |s, v| {
            if ok(s) { carregar.run(()) } else { erro.set(Some(api::mensagem(&v, "Não foi possível tirar a digital."))) }
            ocupado.set(false);
            a_tirar.set(None);
        });
    });

    view! {
        <Folha titulo="Digital do master".to_string() subtitulo="Entrar no painel com Touch ID, Face ID ou digital".to_string() ao_fechar=ao_fechar>
            <p class="aviso">"Cada aparelho cadastra a própria digital. Depois, na tela de entrada, aparece "<b>"Entrar com a digital"</b>". A Master Key continua valendo como reserva: se perder os aparelhos, você entra com ela e cadastra a digital de novo."</p>
            <Show when=move || !webauthn::suportado() fallback=move || view! {
                <form on:submit=ativar>
                    <label for="digital-nome">"Nome deste aparelho"</label>
                    <input id="digital-nome" maxlength="120" required prop:value=move || nome.get() on:input=move |ev| nome.set(event_target_value(&ev)) />
                    <button type="submit" id="ativar-digital" disabled=move || ocupado.get()>{move || if ocupado.get() { "Aguardando o aparelho…" } else { "Ativar a digital do master neste aparelho" }}</button>
                </form>
            }>
                <p class="erro esq" id="sem-passkey">"Este navegador não tem passkey."</p>
            </Show>
            <Show when=move || aviso.get().is_some()><p class="ok-txt" id="digital-aviso">{move || aviso.get().unwrap_or_default()}</p></Show>
            <Show when=move || erro.get().is_some()><p class="erro esq" id="digital-erro">{move || erro.get().unwrap_or_default()}</p></Show>
            <Show when=move || digitais.get().is_empty()><p class="sub esq" id="digital-vazio">"Nenhuma digital entra no painel ainda."</p></Show>
            <div class="lista">
                {move || digitais.get().into_iter().map(|d| {
                    let d2 = d.clone();
                    view! {
                        <div class="linha" data-digital=num(&d, "id").to_string()>
                            <span>"🖐"</span>
                            <div class="meio"><b>{txt(&d, "nome")}</b><p class="peq">{format!("cadastrada {} · último uso {}", data_hora_curta(&txt(&d, "criado_em")), data_hora_curta(&txt(&d, "ultimo_uso")))}</p></div>
                            <button type="button" class="mini perigo tirar-digital" on:click=move |_| a_tirar.set(Some(d2.clone()))>"Tirar"</button>
                        </div>
                    }
                }).collect_view()}
            </div>
            {move || a_tirar.get().map(|d| view! { <Confirmar titulo="Tirar esta digital?".to_string() mensagem="Este aparelho deixa de entrar no painel com a digital. A Master Key continua valendo.".to_string() destaque=txt(&d, "nome") confirmar="Tirar" ocupado=ocupado ao_confirmar=tirar ao_fechar=Callback::new(move |_| a_tirar.set(None)) /> })}
        </Folha>
    }
}

thread_local! {
    /// O segredo PRF que a biometria do login master já entregou: o cofre (próxima tela) abre com ele, sem pedir a digital de novo.
    static PONTE: RefCell<Option<(String, Vec<u8>)>> = const { RefCell::new(None) };
}

/// Pega (uma vez) o segredo PRF deixado pelo login master.
pub fn tomar_ponte() -> Option<(String, Vec<u8>)> {
    PONTE.with(|p| p.borrow_mut().take())
}

/// Entrada do master pela digital: devolve o token. Se a passkey também abre o cofre, o segredo vai para a ponte (uma biometria só).
pub async fn entrar_como_master() -> Result<String, String> {
    let sem_conexao = |x: String| format!("Sem conexão com o servidor ({x}).");
    let (s, o) = api::post("/auth/master-passkey/login/opcoes", &json!({}), None).await.map_err(sem_conexao)?;
    if s != 200 { return Err(api::mensagem(&o, "Não foi possível confirmar a biometria. Tente de novo.")) }
    let sais = o.get("prfSais").filter(|v| v.as_object().is_some_and(|m| !m.is_empty()));
    let (resposta, segredo) = webauthn::assinar_prf(o.get("opcoes").unwrap_or(&Value::Null), sais).await.map_err(|e| webauthn::mensagem_da_entrada(&e))?;
    let (s, v) = api::post("/auth/master-passkey/login/verificar", &json!({ "challengeToken": o.get("challengeToken"), "resposta": resposta }), None).await.map_err(sem_conexao)?;
    if s != 200 { return Err(api::mensagem(&v, "Não foi possível confirmar a biometria. Tente de novo.")) }
    let token = v.get("token").and_then(|t| t.as_str()).ok_or("O servidor não devolveu a sessão.")?.to_string();
    PONTE.with(|p| *p.borrow_mut() = segredo);
    Ok(token)
}
