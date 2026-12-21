//! Erros do CLI, leitura de argumentos (igual ao `args()` do hub-pass.ts), comparação de nomes e percent-decode.

use std::collections::HashMap;
use icu_collator::{options::{CollatorOptions, Strength}, Collator, CollatorBorrowed, CollatorPreferences};
use icu_locale::locale;

#[derive(Debug)]
pub struct ErroCli {
    pub msg: String,
    pub codigo: i32,
}

pub fn erro<T>(msg: impl Into<String>) -> Result<T, ErroCli> {
    Err(ErroCli { msg: msg.into(), codigo: 1 })
}

impl From<ErroCli> for String {
    fn from(e: ErroCli) -> String {
        e.msg
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opc {
    Texto(String),
    Flag,
}

pub type Opcoes = HashMap<String, Opc>;

/// `--k=v`, `--k v` (se o próximo não começar com `--`) ou `--k` sozinho; o resto vai para os posicionais.
pub fn args(lista: &[String]) -> (Vec<String>, Opcoes) {
    let (mut pos, mut op) = (Vec::new(), Opcoes::new());
    let mut i = 0;
    while i < lista.len() {
        let a = &lista[i];
        if a == "--" {
            pos.extend(lista[i..].iter().cloned());
            break;
        }
        if let Some(resto) = a.strip_prefix("--") {
            if let Some((k, v)) = resto.split_once('=') {
                op.insert(k.to_string(), Opc::Texto(v.to_string()));
            } else if lista.get(i + 1).is_some_and(|p| !p.starts_with("--")) {
                op.insert(resto.to_string(), Opc::Texto(lista[i + 1].clone()));
                i += 1;
            } else {
                op.insert(resto.to_string(), Opc::Flag);
            }
        } else {
            pos.push(a.clone());
        }
        i += 1;
    }
    (pos, op)
}

/// Valor de texto da primeira opção presente entre `nomes` (aceita os nomes do pass-cli).
pub fn opcao<'a>(op: &'a Opcoes, nomes: &[&str]) -> Option<&'a str> {
    nomes.iter().find_map(|n| match op.get(*n) {
        Some(Opc::Texto(t)) => Some(t.as_str()),
        _ => None,
    })
}

/// Colação do Unicode (CLDR) em pt-BR, a mesma que o `localeCompare` do JavaScript usa: ordem de símbolos e emoji,
/// dígitos antes de letras, sem distinguir caixa nem acento na ordem.
fn colador(forca: Strength) -> CollatorBorrowed<'static> {
    let mut opcoes = CollatorOptions::default();
    opcoes.strength = Some(forca);
    Collator::try_new(CollatorPreferences::from(locale!("pt-BR")), opcoes).expect("dados de colação embutidos")
}

thread_local! {
    static TERCIARIO: CollatorBorrowed<'static> = colador(Strength::Tertiary);
    static SECUNDARIO: CollatorBorrowed<'static> = colador(Strength::Secondary);
}

/// `a.localeCompare(b, 'pt-BR')`: a ordem de cofres e itens.
pub fn comparar(a: &str, b: &str) -> std::cmp::Ordering {
    TERCIARIO.with(|c| c.compare(a, b))
}

/// `localeCompare('pt-BR', { sensitivity: 'accent' }) === 0`: ignora caixa, não ignora acento.
pub fn igual(a: &str, b: &str) -> bool {
    SECUNDARIO.with(|c| c.compare(a, b)) == std::cmp::Ordering::Equal
}

/// `decodeURIComponent`.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && s.is_char_boundary(i + 1) && s.is_char_boundary(i + 3) {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn v(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn args_le_as_tres_formas_e_o_separador() {
        let (pos, op) = args(&v(&["--vault", "Sul", "--item=a b", "--json", "--password", "x", "--", "ls", "-l"]));
        assert_eq!(opcao(&op, &["vault"]), Some("Sul"));
        assert_eq!(opcao(&op, &["item"]), Some("a b"));
        assert_eq!(op.get("json"), Some(&Opc::Flag));
        assert_eq!(pos, v(&["--", "ls", "-l"]));
        let (pos, _) = args(&v(&["solto", "--flag"]));
        assert_eq!(pos, v(&["solto"]));
    }

    #[test]
    fn valor_que_comeca_com_dois_hifens_vira_flag() {
        let (_, op) = args(&v(&["--note", "--x"]));
        assert_eq!(op.get("note"), Some(&Opc::Flag));
    }

    #[test]
    fn igual_ignora_caixa_mas_nao_acento() {
        assert!(igual("Sul Alientos", "sul alientos"));
        assert!(!igual("cafe", "café"));
        assert!(igual("café", "CAFÉ"));
    }

    #[test]
    fn ordem_igual_a_do_javascript_com_emoji() {
        // Resultado conferido no Node: ["🧾 a","🛜 a"] (o recibo vem antes do wifi), símbolos < dígitos < letras.
        let mut v = vec!["zebra", "Água", "9 itens", "🛜 wifi", "abc", "🧾 nota"];
        v.sort_by(|a, b| comparar(a, b));
        assert_eq!(v, vec!["🧾 nota", "🛜 wifi", "9 itens", "abc", "Água", "zebra"]);
    }

    #[test]
    fn percent_decode_igual_ao_decodeuricomponent() {
        assert_eq!(percent_decode("Sul%20Alientos"), "Sul Alientos");
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%C3%A7"), "ç");
        assert_eq!(percent_decode("%zz"), "%zz");
    }
}
