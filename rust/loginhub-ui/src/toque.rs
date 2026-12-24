//! Retorno de toque, portado do `useToque.ts` da tela em Vue (pedidos do dono de 01, 03 e 05/12/2026): "tic" ao clicar em qualquer botão e um toque
//! bem mais baixo ao passar o mouse nos itens da lista e nos campos do detalhe. Som sintetizado (Web Audio), sem arquivo; sem áudio, fica o visual.

use std::cell::{Cell, RefCell};
use wasm_bindgen::{prelude::Closure, JsCast, JsValue};
use web_sys::{AudioContext, AudioContextState, Element, Event, Node, OscillatorType, PointerEvent};

const ALVO_CLIQUE: &str = "button, [role=\"button\"], input[type=\"submit\"], input[type=\"button\"], summary, a.botao, .linha.copiavel, .linha-extra";
const ALVO_HOVER: &str = ".item-linha .item-botao, .detalhe .linha";

thread_local! {
    static CTX: RefCell<Option<AudioContext>> = const { RefCell::new(None) };
    static ULTIMO_HOVER: Cell<f64> = const { Cell::new(0.0) };
}

/// Um seno curto: começa em `ini` segundos, sobe até `volume` em `subida` e some em `fim`.
fn nota(ctx: &AudioContext, freq: f32, ini: f64, volume: f32, subida: f64, fim: f64) -> Result<(), JsValue> {
    let t = ctx.current_time() + ini;
    let (osc, ganho) = (ctx.create_oscillator()?, ctx.create_gain()?);
    osc.set_type(OscillatorType::Sine);
    osc.frequency().set_value(freq);
    let g = ganho.gain();
    g.set_value_at_time(0.0001, t)?;
    g.exponential_ramp_to_value_at_time(volume, t + subida)?;
    g.exponential_ramp_to_value_at_time(0.0001, t + fim)?;
    osc.connect_with_audio_node(&ganho)?;
    ganho.connect_with_audio_node(&ctx.destination())?;
    osc.start_with_when(t)?;
    osc.stop_with_when(t + fim + 0.01)
}

/// "Tic" do clique: dois senos subindo (~90 ms). O navegador só libera o áudio num gesto do usuário, e o clique já é um.
fn tic() {
    CTX.with_borrow_mut(|c| {
        if c.is_none() { *c = AudioContext::new().ok(); }
        let Some(ctx) = c else { return };
        if ctx.state() == AudioContextState::Suspended { let _ = ctx.resume(); }
        let _ = nota(ctx, 880.0, 0.0, 0.12, 0.008, 0.07).and_then(|_| nota(ctx, 1320.0, 0.045, 0.12, 0.008, 0.07));
    });
}

/// Toque do hover: um seno curto e bem mais baixo. Mudo até o primeiro clique liberar o áudio.
fn tick_hover() {
    CTX.with_borrow(|c| {
        let Some(ctx) = c.as_ref().filter(|x| x.state() == AudioContextState::Running) else { return };
        let agora = js_sys::Date::now();
        if agora - ULTIMO_HOVER.get() < 60.0 { return; }
        ULTIMO_HOVER.set(agora);
        let _ = nota(ctx, 1040.0, 0.0, 0.025, 0.006, 0.04);
    });
}

/// Há texto selecionado na página (a pessoa arrastou para selecionar, não clicou).
pub fn selecionando() -> bool {
    web_sys::window().and_then(|w| w.get_selection().ok().flatten()).is_some_and(|s| !s.is_collapsed())
}

fn alvo(e: &Event, seletor: &str) -> Option<Element> {
    e.target()?.dyn_into::<Element>().ok()?.closest(seletor).ok().flatten()
}

/// Dois ouvintes só, no documento. O do clique é na CAPTURA: o botão que se desabilita ao rodar a própria ação já estaria mudo na borbulha.
pub fn ligar() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let clique = Closure::<dyn Fn(Event)>::new(|e: Event| {
        if alvo(&e, ALVO_CLIQUE).is_some_and(|el| !el.matches(":disabled, [aria-disabled=\"true\"]").unwrap_or(false) && !(selecionando() && el.matches(".copiavel, .linha-extra").unwrap_or(false))) { tic(); }
    });
    let _ = doc.add_event_listener_with_callback_and_bool("click", clique.as_ref().unchecked_ref(), true);
    clique.forget();
    let hover = Closure::<dyn Fn(PointerEvent)>::new(|e: PointerEvent| {
        if e.pointer_type() != "mouse" { return; }
        let Some(el) = alvo(&e, ALVO_HOVER) else { return };
        // Uma vez por entrada: passar por cima dos filhos do mesmo elemento não repete.
        if e.related_target().and_then(|r| r.dyn_into::<Node>().ok()).is_some_and(|de| el.contains(Some(&de))) { return; }
        tick_hover();
    });
    let _ = doc.add_event_listener_with_callback("pointerover", hover.as_ref().unchecked_ref());
    hover.forget();
}
