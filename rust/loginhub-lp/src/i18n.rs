//! Idiomas da página (pt-BR e en). Os textos moram em i18n/*.json (convertidos dos dicionários TypeScript da página antiga) e são
//! lidos por caminho com pontos ("hero.title", "faq.items.0.q"). O idioma é um sinal no contexto: trocar re-renderiza o que o lê.

use leptos::prelude::*;
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Idioma {
    Pt,
    En,
}

impl Idioma {
    pub fn codigo(self) -> &'static str {
        match self {
            Idioma::Pt => "pt-BR",
            Idioma::En => "en",
        }
    }
}

/// `-v2`: a chave antiga guardava também o idioma que o navegador tinha adivinhado; só se grava o que sai do seletor ou de `?lang=`.
const CHAVE: &str = "aw-security-locale-v2";

static PT: OnceLock<Value> = OnceLock::new();
static EN: OnceLock<Value> = OnceLock::new();

fn dicionario(i: Idioma) -> &'static Value {
    match i {
        Idioma::Pt => PT.get_or_init(|| serde_json::from_str(include_str!("../i18n/pt-BR.json")).expect("pt-BR.json inválido")),
        Idioma::En => EN.get_or_init(|| serde_json::from_str(include_str!("../i18n/en.json")).expect("en.json inválido")),
    }
}

/// Valor no caminho dado (segmento numérico indexa lista); ausente vira `Null`, nunca pânico.
pub fn buscar(raiz: &'static Value, caminho: &str) -> &'static Value {
    let mut v = raiz;
    for seg in caminho.split('.').filter(|s| !s.is_empty()) {
        v = match seg.parse::<usize>() {
            Ok(n) if v.is_array() => &v[n],
            _ => &v[seg],
        };
    }
    v
}

pub fn idioma() -> RwSignal<Idioma> {
    expect_context::<RwSignal<Idioma>>()
}

/// Valor do dicionário no idioma atual (lê o sinal: dentro de closure reativa, re-executa na troca).
pub fn d(caminho: &str) -> &'static Value {
    buscar(dicionario(idioma().get()), caminho)
}

/// Texto no caminho dado, no idioma atual.
pub fn t(caminho: &str) -> String {
    d(caminho).as_str().unwrap_or("").to_string()
}

/// Campo de texto de um valor já buscado.
pub fn txt(v: &'static Value, campo: &str) -> String {
    buscar(v, campo).as_str().unwrap_or("").to_string()
}

/// Itens de uma lista do dicionário.
pub fn lista(v: &'static Value) -> Vec<&'static Value> {
    v.as_array().map(|a| a.iter().collect()).unwrap_or_default()
}

/// Textos de uma lista de strings.
pub fn textos(v: &'static Value) -> Vec<String> {
    lista(v).into_iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()
}

/// Closure reativa de texto, pronta para `{tt("hero.title")}` no `view!`.
pub fn tt(caminho: impl Into<String>) -> impl Fn() -> String + Clone + 'static {
    let caminho: String = caminho.into();
    move || t(&caminho)
}

fn armazenado() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

fn da_consulta() -> Option<Idioma> {
    let busca = web_sys::window()?.location().search().ok()?;
    let params = web_sys::UrlSearchParams::new_with_str(&busca).ok()?;
    let lang = params.get("lang")?.to_lowercase();
    if lang.starts_with("pt") {
        Some(Idioma::Pt)
    } else if lang.starts_with("en") {
        Some(Idioma::En)
    } else {
        None
    }
}

/// `?lang=` na frente de tudo (é a URL que o hreflang anuncia); depois a escolha guardada; o padrão é o português, seja qual for o navegador.
pub fn detectar() -> Idioma {
    if let Some(i) = da_consulta() {
        return i;
    }
    match armazenado().and_then(|s| s.get_item(CHAVE).ok().flatten()).as_deref() {
        Some("en") => Idioma::En,
        _ => Idioma::Pt,
    }
}

/// Só a escolha explícita (seletor ou `?lang=`) sobrevive à sessão; o padrão não vira preferência gravada.
pub fn definir(sinal: RwSignal<Idioma>, novo: Idioma) {
    sinal.set(novo);
    if let Some(s) = armazenado() {
        let _ = s.set_item(CHAVE, novo.codigo());
    }
}

/// Mantém <html lang>, título e metas coerentes com o idioma (o que os crawlers sem JS leem está estático no index.html).
pub fn instalar_seo() {
    Effect::new(move |_| {
        let i = idioma().get();
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
        let tr = |c: &str| txt(dicionario(i), c);
        doc.set_title(&tr("meta.title"));
        if let Some(raiz) = doc.document_element() {
            let _ = raiz.set_attribute("lang", i.codigo());
        }
        let metas: [(&str, &str, String); 7] = [
            ("name", "description", tr("meta.description")),
            ("property", "og:title", tr("meta.title")),
            ("property", "og:description", tr("meta.description")),
            ("property", "og:locale", tr("meta.ogLocale")),
            ("property", "og:url", crate::links::SITE_URL.to_string()),
            ("name", "twitter:title", tr("meta.title")),
            ("name", "twitter:description", tr("meta.description")),
        ];
        for (attr, chave, valor) in metas {
            let seletor = format!("meta[{attr}=\"{chave}\"]");
            let el = doc.head().and_then(|h| h.query_selector(&seletor).ok().flatten()).or_else(|| {
                let novo = doc.create_element("meta").ok()?;
                novo.set_attribute(attr, chave).ok()?;
                doc.head()?.append_child(&novo).ok()?;
                Some(novo)
            });
            if let Some(el) = el {
                let _ = el.set_attribute("content", &valor);
            }
        }
    });
}
