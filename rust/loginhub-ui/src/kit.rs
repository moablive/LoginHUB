//! Peças comuns das telas: máscaras de CPF/CNPJ e telefone, campo de formulário, cabeçalho com "voltar" e a leitura/redução de logo.

use leptos::prelude::*;
use wasm_bindgen::{closure::Closure, JsCast};

fn digitos(v: &str) -> String {
    v.chars().filter(char::is_ascii_digit).collect()
}

pub fn mascara_cpf_cnpj(v: &str) -> String {
    let d = digitos(v);
    let d = &d[..d.len().min(14)];
    let c: Vec<char> = d.chars().collect();
    let mut o = String::new();
    if c.len() <= 11 {
        for (i, ch) in c.iter().enumerate() {
            if i == 3 || i == 6 { o.push('.'); }
            if i == 9 { o.push('-'); }
            o.push(*ch);
        }
    } else {
        for (i, ch) in c.iter().enumerate() {
            if i == 2 || i == 5 { o.push('.'); }
            if i == 8 { o.push('/'); }
            if i == 12 { o.push('-'); }
            o.push(*ch);
        }
    }
    o
}

pub fn mascara_telefone(v: &str) -> String {
    let d = digitos(v);
    let c: Vec<char> = d.chars().take(11).collect();
    let mut o = String::new();
    for (i, ch) in c.iter().enumerate() {
        if i == 0 { o.push('('); }
        if i == 2 { o.push_str(") "); }
        if i == 7 && c.len() == 11 || i == 6 && c.len() < 11 { o.push('-'); }
        o.push(*ch);
    }
    o
}

/// Campo de formulário ligado a um sinal de texto; `mascara` reescreve o valor a cada tecla.
#[component]
pub fn Campo(
    rotulo: &'static str,
    valor: RwSignal<String>,
    #[prop(optional)] id: Option<&'static str>,
    #[prop(default = "text")] tipo: &'static str,
    #[prop(optional)] dica: Option<&'static str>,
    #[prop(optional)] placeholder: Option<&'static str>,
    #[prop(optional)] mascara: Option<fn(&str) -> String>,
    #[prop(optional)] erro: Option<RwSignal<Option<String>>>,
) -> impl IntoView {
    view! {
        <label for=id>{rotulo}</label>
        <input id=id type=tipo placeholder=placeholder prop:value=move || valor.get()
            on:input=move |ev| {
                let v = event_target_value(&ev);
                valor.set(match mascara { Some(m) => m(&v), None => v });
            } />
        {dica.map(|d| view! { <p class="peq">{d}</p> })}
        {erro.map(|e| view! { <Show when=move || e.get().is_some()><p class="erro esq">{move || e.get().unwrap_or_default()}</p></Show> })}
    }
}

/// Cabeçalho das telas do painel: título, subtítulo e o link de voltar.
#[component]
pub fn Cabecalho(titulo: &'static str, subtitulo: &'static str, voltar: &'static str, voltar_texto: &'static str) -> impl IntoView {
    view! {
        <div class="cabecalho">
            <a class="voltar" href=voltar>"‹ "{voltar_texto}</a>
            <h1>{titulo}</h1>
            <p class="sub esq">{subtitulo}</p>
        </div>
    }
}

/// Lê o arquivo escolhido como `data:` URL; PNG/JPG/WEBP são reduzidos a `max` pixels no maior lado (SVG segue como veio).
pub fn ler_logo(input: web_sys::HtmlInputElement, max: u32, ao_pronto: impl Fn(Result<String, String>) + Clone + 'static) {
    let Some(arquivo) = input.files().and_then(|f| f.get(0)) else { return };
    if !["image/png", "image/jpeg", "image/jpg", "image/webp", "image/svg+xml"].contains(&arquivo.type_().as_str()) {
        return ao_pronto(Err("Formato não suportado. Use PNG, JPG, WEBP ou SVG.".into()));
    }
    if arquivo.size() > 2.0 * 1024.0 * 1024.0 {
        return ao_pronto(Err("A imagem passa de 2 MB.".into()));
    }
    let svg = arquivo.type_() == "image/svg+xml";
    let Ok(leitor) = web_sys::FileReader::new() else { return };
    let l2 = leitor.clone();
    let cb = ao_pronto.clone();
    let fim = Closure::once_into_js(move || {
        let url = l2.result().ok().and_then(|r| r.as_string()).unwrap_or_default();
        if svg {
            return cb(Ok(url));
        }
        let img = web_sys::HtmlImageElement::new().unwrap();
        let i2 = img.clone();
        let cb2 = cb.clone();
        let carregou = Closure::once_into_js(move || {
            let (w, h) = (i2.natural_width() as f64, i2.natural_height() as f64);
            let r = (max as f64 / w).min(max as f64 / h).min(1.0);
            let (nw, nh) = ((w * r).round().max(1.0) as u32, (h * r).round().max(1.0) as u32);
            let doc = web_sys::window().unwrap().document().unwrap();
            let canvas: web_sys::HtmlCanvasElement = doc.create_element("canvas").unwrap().unchecked_into();
            canvas.set_width(nw);
            canvas.set_height(nh);
            let ctx = canvas.get_context("2d").ok().flatten().and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok());
            match ctx {
                Some(c) if c.draw_image_with_html_image_element_and_dw_and_dh(&i2, 0.0, 0.0, nw as f64, nh as f64).is_ok() => cb2(canvas.to_data_url().map_err(|_| "Não foi possível processar a imagem.".to_string())),
                _ => cb2(Err("Não foi possível processar a imagem.".into())),
            }
        });
        let cb3 = cb.clone();
        let erro = Closure::once_into_js(move || cb3(Err("Imagem inválida.".into())));
        img.set_onload(Some(carregou.unchecked_ref()));
        img.set_onerror(Some(erro.unchecked_ref()));
        img.set_src(&url);
    });
    leitor.set_onload(Some(fim.unchecked_ref()));
    let _ = leitor.read_as_data_url(&arquivo);
}

/// Folha (janela por cima da tela): título, conteúdo e fechar. `ao_fechar` roda no "×", no fundo escurecido e no Esc.
#[component]
pub fn Folha(titulo: String, #[prop(optional)] subtitulo: Option<String>, ao_fechar: Callback<()>, children: Children) -> impl IntoView {
    let aria = titulo.clone();
    view! {
        <div class="veu" on:click=move |_| ao_fechar.run(())>
            <div class="folha" role="dialog" aria-label=aria on:click=|ev| ev.stop_propagation()>
                <div class="folha-topo">
                    <div><h2>{titulo}</h2>{subtitulo.map(|s| view! { <p class="peq">{s}</p> })}</div>
                    <button type="button" class="mini sec" aria-label="Fechar" on:click=move |_| ao_fechar.run(())>"×"</button>
                </div>
                {children()}
            </div>
        </div>
    }
}
