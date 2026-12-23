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
pub fn Folha(#[prop(into)] titulo: Signal<String>, #[prop(optional)] subtitulo: Option<String>, ao_fechar: Callback<()>, children: Children) -> impl IntoView {
    let aria = titulo.get_untracked();
    view! {
        <div class="veu" on:click=move |_| ao_fechar.run(())>
            <div class="folha" role="dialog" aria-label=aria on:click=|ev| ev.stop_propagation()>
                <div class="folha-topo">
                    <div><h2>{move || titulo.get()}</h2>{subtitulo.map(|s| view! { <p class="peq">{s}</p> })}</div>
                    <button type="button" class="mini sec fechar" aria-label="Fechar" on:click=move |_| ao_fechar.run(())>"×"</button>
                </div>
                <div class="folha-corpo">{children()}</div>
            </div>
        </div>
    }
}

/// Janela de confirmação (ou de aviso, com `cancelar=false`): título, mensagem e, opcionalmente, um destaque (nome da pessoa, e-mail…).
#[component]
pub fn Confirmar(
    titulo: String,
    mensagem: String,
    #[prop(optional)] destaque: Option<String>,
    confirmar: &'static str,
    #[prop(default = true)] perigo: bool,
    #[prop(default = true)] cancelar: bool,
    #[prop(optional)] ocupado: Option<RwSignal<bool>>,
    ao_confirmar: Callback<()>,
    ao_fechar: Callback<()>,
) -> impl IntoView {
    let aria = titulo.clone();
    view! {
        <div class="veu veu-alto" on:click=move |_| ao_fechar.run(())>
            <div class="cartao dialogo" role="alertdialog" aria-label=aria on:click=|ev| ev.stop_propagation()>
                <h2>{titulo}</h2>
                <p class="sub texto-quebra">{mensagem}</p>
                {destaque.map(|d| view! { <p class="destaque">{d}</p> })}
                <button type="button" id="dialogo-ok" class=if perigo { "perigo" } else { "" } disabled=move || ocupado.is_some_and(|o| o.get()) on:click=move |_| ao_confirmar.run(())>{confirmar}</button>
                {cancelar.then(|| view! { <button type="button" class="sec" id="dialogo-cancelar" on:click=move |_| ao_fechar.run(())>"Cancelar"</button> })}
            </div>
        </div>
    }
}

/// Lê a imagem escolhida e devolve um quadrado de 160 px (recorte central) em WebP, ou JPEG se o navegador não gerar WebP.
pub fn quadrado(input: web_sys::HtmlInputElement, ao_pronto: impl Fn(Result<String, String>) + Clone + 'static) {
    ler_quadrado(input, ao_pronto, false)
}

/// Como `quadrado`, mas a imagem inteira cabe no quadrado (sem recorte) sobre fundo branco: para logos, que costumam ser largos (cofres).
pub fn quadrado_inteiro(input: web_sys::HtmlInputElement, ao_pronto: impl Fn(Result<String, String>) + Clone + 'static) {
    ler_quadrado(input, ao_pronto, true)
}

fn ler_quadrado(input: web_sys::HtmlInputElement, ao_pronto: impl Fn(Result<String, String>) + Clone + 'static, inteiro: bool) {
    const LADO: u32 = 160;
    let Some(arquivo) = input.files().and_then(|f| f.get(0)) else { return };
    input.set_value("");
    if !arquivo.type_().starts_with("image/") {
        return ao_pronto(Err("Escolha um arquivo de imagem (JPG, PNG ou WebP).".into()));
    }
    let Ok(leitor) = web_sys::FileReader::new() else { return };
    let l2 = leitor.clone();
    let cb = ao_pronto.clone();
    let fim = Closure::once_into_js(move || {
        let url = l2.result().ok().and_then(|r| r.as_string()).unwrap_or_default();
        let img = web_sys::HtmlImageElement::new().unwrap();
        let i2 = img.clone();
        let cb2 = cb.clone();
        let carregou = Closure::once_into_js(move || {
            if inteiro {
                return cb2(desenhar_quadrado(&i2));
            }
            let (w, h) = (i2.natural_width() as f64, i2.natural_height() as f64);
            let lado = w.min(h);
            let doc = web_sys::window().unwrap().document().unwrap();
            let canvas: web_sys::HtmlCanvasElement = doc.create_element("canvas").unwrap().unchecked_into();
            canvas.set_width(LADO);
            canvas.set_height(LADO);
            let ctx = canvas.get_context("2d").ok().flatten().and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok());
            let desenhou = ctx.is_some_and(|c| c.draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(&i2, (w - lado) / 2.0, (h - lado) / 2.0, lado, lado, 0.0, 0.0, LADO as f64, LADO as f64).is_ok());
            if !desenhou {
                return cb2(Err("Não foi possível processar a imagem neste navegador.".into()));
            }
            let webp = canvas.to_data_url_with_type_and_encoder_options("image/webp", &wasm_bindgen::JsValue::from_f64(0.8)).unwrap_or_default();
            cb2(if webp.starts_with("data:image/webp") { Ok(webp) } else { canvas.to_data_url_with_type_and_encoder_options("image/jpeg", &wasm_bindgen::JsValue::from_f64(0.8)).map_err(|_| "Não foi possível processar a imagem.".to_string()) });
        });
        let cb3 = cb.clone();
        let erro = Closure::once_into_js(move || cb3(Err("Arquivo de imagem inválido ou corrompido.".into())));
        img.set_onload(Some(carregou.unchecked_ref()));
        img.set_onerror(Some(erro.unchecked_ref()));
        img.set_src(&url);
    });
    leitor.set_onload(Some(fim.unchecked_ref()));
    let _ = leitor.read_as_data_url(&arquivo);
}

/// Encaixa a imagem INTEIRA num quadrado de 160 px (sem recorte e sem moldura; as sobras levam a cor do canto da imagem) e devolve WebP (ou JPEG) como `data:` URL, pronto para ir cifrado no cofre (até 28 KB).
fn desenhar_quadrado(img: &web_sys::HtmlImageElement) -> Result<String, String> {
    const LADO: u32 = 160;
    let (w, h) = (img.natural_width() as f64, img.natural_height() as f64);
    if w < 1.0 || h < 1.0 {
        return Err("A imagem veio vazia.".into());
    }
    let doc = web_sys::window().and_then(|w| w.document()).ok_or("sem documento")?;
    let canvas: web_sys::HtmlCanvasElement = doc.create_element("canvas").map_err(|_| "sem canvas")?.unchecked_into();
    canvas.set_width(LADO);
    canvas.set_height(LADO);
    let ctx = canvas.get_context("2d").ok().flatten().and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()).ok_or("Não foi possível processar a imagem neste navegador.")?;
    // A imagem inteira cabe no quadrado, sem recorte e sem moldura: o que sobra (logo largo) é preenchido com a cor do canto da própria imagem
    // (logo preto fica preto, logo branco fica branco); canto transparente = branco, legível no tema claro e no escuro.
    ctx.set_fill_style_str(&cor_do_canto(&doc, img));
    ctx.fill_rect(0.0, 0.0, LADO as f64, LADO as f64);
    let escala = (LADO as f64 / w).min(LADO as f64 / h);
    let (dw, dh) = (w * escala, h * escala);
    ctx.draw_image_with_html_image_element_and_dw_and_dh(img, (LADO as f64 - dw) / 2.0, (LADO as f64 - dh) / 2.0, dw, dh)
        .map_err(|_| "Não foi possível processar a imagem neste navegador.".to_string())?;
    let webp = canvas.to_data_url_with_type_and_encoder_options("image/webp", &wasm_bindgen::JsValue::from_f64(0.8)).unwrap_or_default();
    if webp.starts_with("data:image/webp") {
        return Ok(webp);
    }
    canvas.to_data_url_with_type_and_encoder_options("image/jpeg", &wasm_bindgen::JsValue::from_f64(0.8)).map_err(|_| "Não foi possível processar a imagem.".to_string())
}

/// Cor do pixel do canto superior esquerdo da imagem (`rgb(r, g, b)`); transparente ou ilegível (canvas marcado pelo CORS) = branco.
fn cor_do_canto(doc: &web_sys::Document, img: &web_sys::HtmlImageElement) -> String {
    let branco = || "#ffffff".to_string();
    let Some(c) = doc.create_element("canvas").ok().map(|e| e.unchecked_into::<web_sys::HtmlCanvasElement>()) else { return branco() };
    c.set_width(1);
    c.set_height(1);
    let Some(x) = c.get_context("2d").ok().flatten().and_then(|x| x.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()) else { return branco() };
    if x.draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(img, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0).is_err() { return branco() }
    match x.get_image_data(0.0, 0.0, 1.0, 1.0).map(|d| d.data().0) {
        Ok(p) if p.len() == 4 && p[3] >= 250 => format!("rgb({}, {}, {})", p[0], p[1], p[2]),
        _ => branco(),
    }
}

/// Baixa uma imagem de um endereço `https://…` NO NAVEGADOR (só funciona quando o site de origem libera o CORS) e a reduz como `quadrado`.
/// Quando o site não libera, o navegador nem entrega a imagem: a mensagem manda baixar e enviar o arquivo.
pub fn quadrado_da_url(url: &str, ao_pronto: impl Fn(Result<String, String>) + Clone + 'static) {
    let u = url.trim().to_string();
    let minusculo = u.to_ascii_lowercase();
    if !(minusculo.starts_with("https://") || minusculo.starts_with("http://")) || u.len() < 10 {
        return ao_pronto(Err("Cole o endereço completo da imagem, começando com https://".into()));
    }
    let img = web_sys::HtmlImageElement::new().unwrap();
    img.set_cross_origin(Some("anonymous"));
    let i2 = img.clone();
    let cb = ao_pronto.clone();
    let carregou = Closure::once_into_js(move || cb(desenhar_quadrado(&i2)));
    let erro = Closure::once_into_js(move || ao_pronto(Err("Não consegui carregar a imagem desse endereço (o site pode bloquear o uso em outros sites). Baixe a imagem e envie o arquivo.".into())));
    img.set_onload(Some(carregou.unchecked_ref()));
    img.set_onerror(Some(erro.unchecked_ref()));
    img.set_src(&u);
}
