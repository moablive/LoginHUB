//! A borda da API, como a Node a monta em `app.ts`: cabeçalhos de segurança do `helmet`, CORS por origem, corpo JSON (até 5 MB, só objeto ou
//! lista), as páginas de erro do Express (404 "Cannot GET /x", 400 "Bad Request", 413 "Payload Too Large", 500) e as métricas em `/metrics`.

use axum::{
    body::{to_bytes, Body},
    extract::Request,
    http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex, OnceLock,
};
use std::collections::BTreeMap;

const LIMITE_JSON: usize = 5 * 1024 * 1024;

/// Os cabeçalhos que o `helmet` 8 manda por padrão.
const HELMET: [(&str, &str); 12] = [
    ("content-security-policy", "default-src 'self';base-uri 'self';font-src 'self' https: data:;form-action 'self';frame-ancestors 'self';img-src 'self' data:;object-src 'none';script-src 'self';script-src-attr 'none';style-src 'self' https: 'unsafe-inline';upgrade-insecure-requests"),
    ("cross-origin-opener-policy", "same-origin"),
    ("cross-origin-resource-policy", "same-origin"),
    ("origin-agent-cluster", "?1"),
    ("referrer-policy", "no-referrer"),
    ("strict-transport-security", "max-age=31536000; includeSubDomains"),
    ("x-content-type-options", "nosniff"),
    ("x-dns-prefetch-control", "off"),
    ("x-download-options", "noopen"),
    ("x-frame-options", "SAMEORIGIN"),
    ("x-permitted-cross-domain-policies", "none"),
    ("x-xss-protection", "0"),
];

fn aplicar_helmet(h: &mut HeaderMap) {
    for (k, v) in HELMET {
        let nome = HeaderName::from_static(k);
        if !h.contains_key(&nome) {
            h.insert(nome, HeaderValue::from_static(v));
        }
    }
}

/// `^https:\/\/([\w-]+\.)*astralwavelabel\.com$`
fn da_zona_astralwave(o: &str) -> bool {
    let Some(host) = o.strip_prefix("https://") else { return false };
    let Some(prefixo) = host.strip_suffix("astralwavelabel.com") else { return false };
    prefixo.is_empty() || (prefixo.ends_with('.') && prefixo[..prefixo.len() - 1].split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')))
}

/// Origem da lista `CORS_EXTRA_ORIGINS`: a exata ou a curinga de domínio (`*.exemplo.com`, que cobre o apex e os subdomínios, só em https).
fn casa_com_padrao(origem: &str, padrao: &str) -> bool {
    if padrao == origem {
        return true;
    }
    let Some(base) = padrao.strip_prefix("*.") else { return false };
    let Some(resto) = origem.strip_prefix("https://") else { return false };
    let host = resto.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map(|(_, h)| h).unwrap_or(host).split(':').next().unwrap_or("").to_lowercase();
    host == base || host.ends_with(&format!(".{base}"))
}

fn origem_permitida(o: &str) -> bool {
    if o.starts_with("http://localhost") || o.starts_with("http://127.0.0.1") || da_zona_astralwave(o) {
        return true;
    }
    std::env::var("CORS_EXTRA_ORIGINS").unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty()).any(|p| casa_com_padrao(o, p))
}

/// A página de erro que o Express (finalhandler) devolve em produção.
pub fn pagina_de_erro(status: StatusCode, texto: &str) -> Response {
    let corpo = format!("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>Error</title>\n</head>\n<body>\n<pre>{texto}</pre>\n</body>\n</html>\n");
    let mut r = Response::new(Body::from(corpo));
    *r.status_mut() = status;
    let h = r.headers_mut();
    aplicar_helmet(h);
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    r
}

fn nao_achou(metodo: &Method, caminho: &str) -> Response {
    // O que o navegador digitou vai no corpo escapado, como o finalhandler faz.
    let seguro = caminho.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;");
    pagina_de_erro(StatusCode::NOT_FOUND, &format!("Cannot {metodo} {seguro}"))
}

/// Fallback das rotas que não existem.
pub async fn rota_inexistente(req: Request) -> Response {
    nao_achou(req.method(), req.uri().path())
}

fn contadores() -> &'static Mutex<BTreeMap<(String, u16), u64>> {
    static C: OnceLock<Mutex<BTreeMap<(String, u16), u64>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

static INICIO: AtomicU64 = AtomicU64::new(0);

/// GET /metrics — contagem de pedidos por método e status, no formato do Prometheus.
pub async fn metricas() -> Response {
    let mut t = String::from("# HELP http_requests_total Pedidos HTTP atendidos\n# TYPE http_requests_total counter\n");
    for ((m, s), n) in contadores().lock().unwrap_or_else(|e| e.into_inner()).iter() {
        t.push_str(&format!("http_requests_total{{method=\"{m}\",status_code=\"{s}\"}} {n}\n"));
    }
    t.push_str(&format!("# HELP process_start_time_seconds Início do processo\n# TYPE process_start_time_seconds gauge\nprocess_start_time_seconds {}\n", INICIO.load(Ordering::Relaxed)));
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")], t).into_response()
}

pub fn marcar_inicio() {
    INICIO.store(crate::jwt::agora_s() as u64, Ordering::Relaxed);
}

/// `express.json()` com `strict`: só objeto ou lista; vazio vira `{}`. Devolve a página de erro quando o corpo não presta.
fn corpo_json_valido(bytes: &[u8]) -> bool {
    let texto = bytes.iter().position(|b| !b.is_ascii_whitespace()).map(|i| &bytes[i..]).unwrap_or(&[]);
    texto.is_empty() || (matches!(texto[0], b'{' | b'[') && serde_json::from_slice::<serde_json::Value>(bytes).is_ok())
}

fn com_cors(mut r: Response, cors: &dyn Fn(&mut HeaderMap)) -> Response {
    cors(r.headers_mut());
    r
}

/// A camada global: helmet, CORS, corpo JSON e as páginas de erro do Express.
pub async fn borda(mut req: Request, next: Next) -> Response {
    // O Express não distingue `/x/` de `/x` (roteamento não estrito): a barra final sai antes de rotear.
    if req.uri().path().len() > 1 && req.uri().path().ends_with('/') {
        let limpo = req.uri().path().trim_end_matches('/').to_string();
        let novo = match req.uri().query() {
            Some(q) => format!("{limpo}?{q}"),
            None => limpo,
        };
        if let Ok(uri) = novo.parse() {
            *req.uri_mut() = uri;
        }
    }
    let origem = req.headers().get(header::ORIGIN).and_then(|o| o.to_str().ok()).map(str::to_string);
    let metodo = req.method().clone();
    let caminho = req.uri().path().to_string();

    if let Some(o) = &origem {
        if !origem_permitida(o) {
            eprintln!("[CORS] Origem recusada: {o}");
            return pagina_de_erro(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error");
        }
    }
    let cors = |h: &mut HeaderMap| {
        if let Some(o) = origem.as_deref().and_then(|o| HeaderValue::from_str(o).ok()) {
            h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, o);
        }
        h.append(header::VARY, HeaderValue::from_static("Origin"));
        h.insert(header::ACCESS_CONTROL_ALLOW_CREDENTIALS, HeaderValue::from_static("true"));
    };
    if metodo == Method::OPTIONS {
        // Preflight: a lista de métodos e de cabeçalhos é fixa, como na Node; responde 200 sem corpo.
        let mut r = Response::new(Body::empty());
        let h = r.headers_mut();
        aplicar_helmet(h);
        cors(h);
        h.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET,POST,PUT,PATCH,DELETE,OPTIONS"));
        h.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("Content-Type,Authorization,x-api-key,x-master-key"));
        h.insert(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
        return r;
    }

    // Corpo JSON: até 5 MB e só objeto ou lista.
    let eh_json = req.headers().get(header::CONTENT_TYPE).and_then(|c| c.to_str().ok()).map(|c| c.to_lowercase().starts_with("application/json")).unwrap_or(false);
    let req = if eh_json {
        let (partes, corpo) = req.into_parts();
        let bytes = match to_bytes(corpo, LIMITE_JSON).await {
            Ok(b) => b,
            Err(_) => return com_cors(pagina_de_erro(StatusCode::PAYLOAD_TOO_LARGE, "Payload Too Large"), &cors),
        };
        if !corpo_json_valido(&bytes) {
            return com_cors(pagina_de_erro(StatusCode::BAD_REQUEST, "Bad Request"), &cors);
        }
        Request::from_parts(partes, Body::from(bytes))
    } else {
        req
    };

    let mut resp = next.run(req).await;
    // Rota que existe com outro método: o Express responde 404 "Cannot POST /x", não 405.
    if resp.status() == StatusCode::METHOD_NOT_ALLOWED {
        resp = nao_achou(&metodo, &caminho);
    } else if resp.status() == StatusCode::NOT_FOUND && resp.headers().get(header::CONTENT_TYPE).is_none() {
        resp = nao_achou(&metodo, &caminho);
    }
    let status = resp.status().as_u16();
    {
        let mut c = contadores().lock().unwrap_or_else(|e| e.into_inner());
        *c.entry((metodo.to_string(), status)).or_insert(0) += 1;
    }
    let h = resp.headers_mut();
    aplicar_helmet(h);
    cors(h);
    // O Express manda o JSON com o charset.
    if h.get(header::CONTENT_TYPE).map(|c| c.as_bytes() == b"application/json").unwrap_or(false) {
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
    }
    h.remove(header::ALLOW);
    resp
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn zona_astralwave_so_https_e_subdominios() {
        assert!(da_zona_astralwave("https://astralwavelabel.com"));
        assert!(da_zona_astralwave("https://loginhub.astralwavelabel.com"));
        assert!(da_zona_astralwave("https://a.b-c.astralwavelabel.com"));
        assert!(!da_zona_astralwave("http://loginhub.astralwavelabel.com"));
        assert!(!da_zona_astralwave("https://evilastralwavelabel.com"));
        assert!(!da_zona_astralwave("https://astralwavelabel.com.mau.invalid"));
        assert!(!da_zona_astralwave("https://.astralwavelabel.com"));
    }

    #[test]
    fn curinga_cobre_o_apex_e_os_subdominios_em_https() {
        assert!(casa_com_padrao("https://app.exemplo.com", "*.exemplo.com"));
        assert!(casa_com_padrao("https://exemplo.com", "*.exemplo.com"));
        assert!(!casa_com_padrao("http://app.exemplo.com", "*.exemplo.com"));
        assert!(!casa_com_padrao("https://malexemplo.com", "*.exemplo.com"));
        assert!(casa_com_padrao("https://x.y", "https://x.y"));
    }

    #[test]
    fn json_estrito_como_o_express() {
        assert!(corpo_json_valido(b""));
        assert!(corpo_json_valido(b"  {\"a\":1} "));
        assert!(corpo_json_valido(b"[1]"));
        assert!(!corpo_json_valido(b"{ruim"));
        assert!(!corpo_json_valido(b"5"));
        assert!(!corpo_json_valido(b"\"texto\""));
    }
}
