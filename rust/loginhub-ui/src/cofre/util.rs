//! Auxiliares do cofre: tipos de item (cartão, documento, campos extras de `tipos.ts`), aparência dos cofres (`aparencia.ts`),
//! mensagens de erro, relógio do TOTP ao vivo e cópia com limpeza da área de transferência.

use super::estado::Falha;
use leptos::prelude::*;
use loginhub_core::totp;
use serde_json::Value;

pub fn t(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

pub const ICONES: [(&str, &str, &str); 26] = [
    ("carteira", "Carteira", "👛"), ("casa", "Casa", "🏠"), ("trabalho", "Trabalho", "💼"), ("empresa", "Empresa", "🏢"), ("pessoas", "Pessoas", "👥"),
    ("rosto", "Pessoal", "🙂"), ("computador", "Computador", "🖥️"), ("celular", "Celular", "📱"), ("servidor", "Servidor", "🗄️"), ("terminal", "Terminal", "⌨️"),
    ("codigo", "Código", "💻"), ("nuvem", "Nuvem", "☁️"), ("rede", "Rede", "📶"), ("web", "Sites", "🌐"), ("email", "E-mail", "✉️"),
    ("documento", "Documentos", "📄"), ("banco", "Banco", "💵"), ("cartao", "Cartões", "💳"), ("compras", "Compras", "🛒"), ("musica", "Música", "🎵"),
    ("estudo", "Estudo", "🎓"), ("chave", "Chaves", "🔑"), ("escudo", "Segurança", "🛡️"), ("fogo", "Fogo", "🔥"), ("coracao", "Coração", "❤️"), ("estrela", "Estrela", "⭐"),
];

pub const CORES: [(&str, &str, &str); 10] = [
    ("roxo", "Roxo", "#8B5CF6"), ("azul", "Azul", "#3B82F6"), ("ciano", "Ciano", "#06B6D4"), ("verde", "Verde", "#22C55E"), ("lima", "Lima", "#65A30D"),
    ("ambar", "Âmbar", "#D97706"), ("laranja", "Laranja", "#F97316"), ("vermelho", "Vermelho", "#EF4444"), ("rosa", "Rosa", "#EC4899"), ("cinza", "Cinza", "#8E8E93"),
];

pub fn emoji_do_cofre(id: Option<&str>) -> &'static str {
    ICONES.iter().find(|i| Some(i.0) == id).map(|i| i.2).unwrap_or("👛")
}

pub fn cor_do_cofre(id: Option<&str>) -> &'static str {
    CORES.iter().find(|c| Some(c.0) == id).map(|c| c.2).unwrap_or("#8B5CF6")
}

/// `Some(texto)` só com um motivo que a tela sabe explicar; `None` cai na mensagem padrão do passo.
pub fn mensagem_de(e: &Falha, padrao: &str) -> String {
    let m = match e.codigo.as_str() {
        "DIGITAL_SEM_SUPORTE" => "Este navegador não tem passkey. Use a palavra-passe.".to_string(),
        "DIGITAL_SEM_PRF" => "Este aparelho (ou o gerenciador de senhas dele) não devolve o segredo da digital (PRF). Use Senhas do iCloud ou do Google, ou a palavra-passe.".into(),
        "DIGITAL_CANCELADA" => String::new(),
        "DIGITAL_NAO_ABRE" => "Esta digital não abre o cofre neste aparelho. Abra com a palavra-passe, toque no ícone da digital, tire a digital deste aparelho (se estiver na lista) e ative de novo.".into(),
        "SEM_DIGITAL" => "Nenhuma digital abre este cofre ainda.".into(),
        "OFFLINE_SEM_SENHA" => "Sem internet: abra o cofre pela digital (Face ID). A palavra-passe só funciona com rede.".into(),
        "OFFLINE" => "Sem internet: o cofre está só para leitura. Sincronize quando a rede voltar.".into(),
        "SOMENTE_LEITURA" => "Você só tem acesso de leitura a este cofre.".into(),
        "SEM_PAR" => "Esta conta ainda não tem as chaves de compartilhamento. Sincronize o cofre e tente de novo.".into(),
        "PAI_INVALIDO" => "Esse cofre não pode ficar dentro do cofre escolhido.".into(),
        "PAI_E_SUBCOFRE" => "Só há um nível: um sub-cofre não pode ter sub-cofres dentro.".into(),
        "COFRE_TEM_SUBCOFRES" => "Este cofre já tem sub-cofres, então não pode ficar dentro de outro. Mova ou tire os sub-cofres antes.".into(),
        "SO_O_DONO" => "Só o dono do cofre pode fazer isto.".into(),
        "CHAVE_GIRADA" => "O dono mudou o cofre. Já baixei a versão nova: tente de novo.".into(),
        "CHAVE_ERRADA" => "Palavra-passe errada.".into(),
        "KIT_INVALIDO" | "BASE32_INVALIDO" => "Kit de recuperação incompleto ou com caractere errado.".into(),
        "SOU_EU" => "Esse é o seu próprio e-mail.".into(),
        "PEDIDO_ADULTERADO" => "O pedido não confere com o código: não aprove.".into(),
        "MEMBRO_ADULTERADO" => "O servidor trocou a chave de alguém neste cofre. Nada foi feito.".into(),
        "ITENS_ILEGIVEIS" => "Há itens que não abrem neste cofre: girar a chave os perderia.".into(),
        "SEM_PERMISSAO" if !e.mensagem.is_empty() => e.mensagem.clone(),
        _ if !e.mensagem.is_empty() && e.status != 0 => e.mensagem.clone(),
        _ => padrao.to_string(),
    };
    if m.is_empty() { padrao.to_string() } else if e.codigo.starts_with("DIGITAL_") && !e.mensagem.is_empty() && e.codigo != "DIGITAL_NAO_ABRE" { format!("{m} [{}]", e.mensagem) } else { m }
}

/// Código TOTP ao vivo e segundos que faltam; `None` se o item não tem 2FA válido.
pub fn codigo_de(totp_txt: &str, agora_ms: u64) -> Option<(String, u64)> {
    let t = totp::ler_totp(totp_txt)?;
    Some((totp::codigo_totp(&t, agora_ms).ok()?, totp::segundos_restantes(&t, agora_ms)))
}

/// O relógio da tela (1 s), compartilhado: o TOTP e o "há 5 min" andam por ele.
pub fn relogio() -> RwSignal<u64> {
    let agora = RwSignal::new(js_sys::Date::now() as u64);
    let h = set_interval_with_handle(move || agora.set(js_sys::Date::now() as u64), std::time::Duration::from_secs(1));
    if let Ok(h) = h {
        on_cleanup(move || h.clear());
    }
    agora
}

pub fn soh_digitos(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

pub fn luhn_ok(numero: &str) -> bool {
    let n = soh_digitos(numero);
    if n.len() < 13 || n.len() > 19 { return false; }
    let (mut soma, mut dobra) = (0u32, false);
    for c in n.chars().rev() {
        let mut d = c.to_digit(10).unwrap_or(0);
        if dobra { d *= 2; if d > 9 { d -= 9; } }
        soma += d;
        dobra = !dobra;
    }
    soma % 10 == 0
}

pub fn bandeira_de(numero: &str) -> &'static str {
    let n = soh_digitos(numero);
    let ini = |p: &[&str]| p.iter().any(|x| n.starts_with(x));
    if ini(&["636368", "438935", "504175", "451416", "636297", "5067", "4576", "4011", "506699"]) { "Elo" }
    else if ini(&["606282", "3841"]) { "Hipercard" }
    else if ini(&["34", "37"]) { "Amex" }
    else if n.len() >= 2 && ((51..=55).contains(&n[..2].parse::<u32>().unwrap_or(0)) || (n.len() >= 4 && (2221..=2720).contains(&n[..4].parse::<u32>().unwrap_or(0)))) { "Mastercard" }
    else if ini(&["4"]) { "Visa" }
    else { "" }
}

pub fn agrupar_numero(numero: &str) -> String {
    let n: String = soh_digitos(numero).chars().take(19).collect();
    if n.starts_with("34") || n.starts_with("37") {
        return [n.get(..4), n.get(4..10), n.get(10..15)].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    }
    n.as_bytes().chunks(4).map(|g| String::from_utf8_lossy(g).into_owned()).collect::<Vec<_>>().join(" ")
}

pub fn final_de(numero: &str) -> String {
    let n = soh_digitos(numero);
    n[n.len().saturating_sub(4)..].to_string()
}

pub fn validade_cartao_ok(v: &str) -> bool {
    v.len() == 5 && v.as_bytes()[2] == b'/' && v[..2].parse::<u32>().is_ok_and(|m| (1..=12).contains(&m)) && v[3..].parse::<u32>().is_ok()
}

pub fn formatar_validade(v: &str) -> String {
    let d: String = soh_digitos(v).chars().take(4).collect();
    if d.len() > 2 { format!("{}/{}", &d[..2], &d[2..]) } else { d }
}

pub fn cpf_valido(cpf: &str) -> bool {
    let c: Vec<u32> = soh_digitos(cpf).chars().filter_map(|x| x.to_digit(10)).collect();
    if c.len() != 11 || c.iter().all(|d| *d == c[0]) { return false; }
    let dv = |n: usize| { let s: u32 = (0..n).map(|i| c[i] * (n as u32 + 1 - i as u32)).sum(); let r = (s * 10) % 11; if r == 10 { 0 } else { r } };
    dv(9) == c[9] && dv(10) == c[10]
}

pub fn formatar_cpf(cpf: &str) -> String {
    let c = soh_digitos(cpf);
    let c = &c[..c.len().min(11)];
    let mut o = String::new();
    for (i, ch) in c.chars().enumerate() {
        if i == 3 || i == 6 { o.push('.'); }
        if i == 9 { o.push('-'); }
        o.push(ch);
    }
    o
}

pub fn mascara_documento(tipo: &str, numero: &str) -> String {
    let n: String = numero.split_whitespace().collect();
    if n.is_empty() { return "—".into(); }
    let d = soh_digitos(&n);
    if tipo == "cpf" && d.len() == 11 { return format!("•••.•••.{}-{}", &d[6..9], &d[9..]); }
    let cauda: String = n.chars().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{}{}", "•".repeat(n.chars().count().saturating_sub(3).max(4)), cauda)
}

pub const TIPOS_DOCUMENTO: [(&str, &str); 5] = [("cnh", "CNH"), ("rg", "RG"), ("cpf", "CPF"), ("passaporte", "Passaporte"), ("outro", "Outro")];

pub fn nome_do_tipo_documento(t: &str) -> &'static str {
    TIPOS_DOCUMENTO.iter().find(|x| x.0 == t).map(|x| x.1).unwrap_or("Documento")
}

pub fn br_data(iso: &str) -> String {
    let p: Vec<&str> = iso.split('-').collect();
    if p.len() == 3 && iso.len() == 10 { format!("{}/{}/{}", p[2], p[1], p[0]) } else { String::new() }
}

/// Tipos de campo extra: (id, rótulo, entrada HTML, secreto, multilinha).
pub const TIPOS_CAMPO: [(&str, &str, &str, bool, bool); 8] = [
    ("texto", "Texto", "text", false, false), ("senha", "Senha", "text", true, false), ("url", "Link", "url", false, false), ("email", "E-mail", "email", false, false),
    ("telefone", "Telefone", "tel", false, false), ("data", "Data", "date", false, false), ("numero", "Número", "text", false, false), ("nota", "Nota longa", "text", false, true),
];

pub fn info_campo(tipo: &str) -> (&'static str, &'static str, &'static str, bool, bool) {
    TIPOS_CAMPO.iter().find(|x| x.0 == tipo).copied().unwrap_or(TIPOS_CAMPO[0])
}

/// Resumo de uma linha do item na lista.
pub fn resumo_do_item(d: &Value) -> String {
    match t(d, "tipo").as_str() {
        "cartao" if d.get("cartao").is_some_and(|c| c.is_object()) => {
            let c = &d["cartao"];
            let b = t(c, "bandeira");
            format!("{} •••• {} · {}", if b.is_empty() { "Cartão".into() } else { b }, final_de(&t(c, "numero")), t(c, "validade"))
        }
        "documento" if d.get("documento").is_some_and(|c| c.is_object()) => {
            let c = &d["documento"];
            let n = c.get("anexos").and_then(|a| a.as_array()).map(|a| a.len()).unwrap_or(0);
            format!("{} {}{}", nome_do_tipo_documento(&t(c, "tipo")), mascara_documento(&t(c, "tipo"), &t(c, "numero")), if n > 0 { format!(" · {n} arquivo{}", if n > 1 { "s" } else { "" }) } else { String::new() })
        }
        _ => { let u = t(d, "usuario"); if !u.is_empty() { u } else { let l = t(d, "url"); if l.is_empty() { "sem usuário".into() } else { l } } }
    }
}

/// Força da senha: (rótulo, cor) por entropia aproximada.
pub fn forca_da_senha(s: &str) -> (&'static str, &'static str) {
    let mut conj = 0u32;
    if s.chars().any(|c| c.is_ascii_lowercase()) { conj += 26; }
    if s.chars().any(|c| c.is_ascii_uppercase()) { conj += 26; }
    if s.chars().any(|c| c.is_ascii_digit()) { conj += 10; }
    if s.chars().any(|c| !c.is_ascii_alphanumeric()) { conj += 32; }
    let bits = if conj == 0 { 0.0 } else { s.chars().count() as f64 * (conj as f64).log2() };
    if bits < 40.0 { ("Fraca", "#b91c1c") } else if bits < 60.0 { ("Média", "#a16207") } else if bits < 80.0 { ("Boa", "#15803d") } else { ("Forte", "#15803d") }
}

pub fn url_http(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

/// O clique num campo do detalhe copia o valor? Não quando caiu num botão ou link do campo, nem quando a pessoa está selecionando texto.
pub fn clique_no_campo(e: &leptos::ev::MouseEvent) -> bool {
    use wasm_bindgen::JsCast;
    let em_controle = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).and_then(|x| x.closest("button, a, input").ok().flatten()).is_some();
    !em_controle && !crate::toque::selecionando()
}

/// Copia e, 30 s depois, limpa a área de transferência (como o `copiar` da Vue).
pub fn copiar_e_limpar(texto: String, depois: impl FnOnce() + 'static) {
    crate::uteis::copiar(texto, move || {
        depois();
        set_timeout(
            || {
                if let Some(w) = web_sys::window() {
                    let _ = w.navigator().clipboard().write_text("");
                }
            },
            std::time::Duration::from_secs(30),
        );
    });
}

/// Nome do aparelho para a digital e para a entrada pelo cofre ("Mac · Chrome").
pub fn nome_do_aparelho() -> String {
    let ua = web_sys::window().and_then(|w| w.navigator().user_agent().ok()).unwrap_or_default();
    let sis = if ua.contains("iPhone") { "iPhone" } else if ua.contains("iPad") { "iPad" } else if ua.contains("Android") { "Android" } else if ua.contains("Macintosh") { "Mac" } else if ua.contains("Windows") { "Windows" } else if ua.contains("Linux") { "Linux" } else { "Aparelho" };
    let nav = if ua.contains("Edg/") { "Edge" } else if ua.contains("CriOS") || ua.contains("Chrome/") { "Chrome" } else if ua.contains("FxiOS") || ua.contains("Firefox/") { "Firefox" } else if ua.contains("Safari/") { "Safari" } else { "navegador" };
    format!("{sis} · {nav}")
}
