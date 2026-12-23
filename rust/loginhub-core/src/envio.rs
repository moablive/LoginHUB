//! Envio de senha por link com validade (db/028), porte de `envio.ts`: o conteúdo é cifrado com uma chave nova que mora só no
//! fragmento (`#`) do link; o servidor guarda apenas o texto cifrado.

use crate::cripto::{self, Erro};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConteudoEnvio {
    pub v: u8,
    pub titulo: String,
    pub usuario: String,
    pub senha: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icone: Option<String>,
}

fn ad_envio(id: &str) -> String {
    format!("cofre-envio:{id}")
}

fn para_b64_url(bytes: &[u8]) -> String {
    cripto::b64(bytes).replace('+', "-").replace('/', "_").trim_end_matches('=').to_string()
}

fn de_b64_url(s: &str) -> Result<Vec<u8>, Erro> {
    let mut t = s.replace('-', "+").replace('_', "/");
    while t.len() % 4 != 0 {
        t.push('=');
    }
    cripto::de_b64(&t)
}

/// Só imagem embutida (png, jpeg, webp): nunca vira outro esquema de URL.
pub fn icone_valido(i: &str) -> bool {
    ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/webp;base64,"]
        .iter()
        .any(|p| i.to_ascii_lowercase().starts_with(p))
        && i.split(',').nth(1).is_some_and(|b| !b.is_empty() && b.chars().all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)))
}

pub struct EnvioMontado {
    pub id: String,
    pub cifra: String,
    pub link: String,
}

/// Cifra o conteúdo com uma chave nova e devolve o id, o texto cifrado e o link completo (a chave só existe nele).
pub fn montar_envio(item: &ConteudoEnvio, origem: &str) -> Result<EnvioMontado, Erro> {
    let id = cripto::novo_id();
    let chave = cripto::nova_chave()?;
    let mut c = item.clone();
    c.v = 1;
    c.totp = c.totp.map(|t| t.trim().to_string()).filter(|t| crate::totp::ler_totp(t).is_some());
    c.icone = c.icone.filter(|i| icone_valido(i));
    let cifra = cripto::cifrar_json(&chave, &c, &ad_envio(&id))?;
    Ok(EnvioMontado { link: format!("{origem}/e/{id}#{}", para_b64_url(&chave)), id, cifra })
}

/// Lê a chave do fragmento ("#<chave>"); `None` se faltar ou não for uma chave de 256 bits.
pub fn chave_do_fragmento(fragmento: &str) -> Option<Vec<u8>> {
    let limpo = fragmento.trim_start_matches('#').trim();
    if limpo.len() != 43 || !limpo.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    de_b64_url(limpo).ok().filter(|k| k.len() == 32)
}

pub fn abrir_envio(id: &str, chave: &[u8], cifra: &str) -> Result<ConteudoEnvio, Erro> {
    let c: ConteudoEnvio = cripto::decifrar_json(chave, cifra, &ad_envio(id))?;
    if c.v != 1 {
        return Err(Erro::EnvelopeDesconhecido);
    }
    Ok(c)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn item() -> ConteudoEnvio {
        ConteudoEnvio { v: 1, titulo: "Painel".into(), usuario: "ana@exemplo.com".into(), senha: "S3nha!".into(), url: "https://x.com".into(), totp: Some("JBSWY3DPEHPK3PXP".into()), icone: Some("javascript:1".into()) }
    }

    #[test]
    fn ida_e_volta_pelo_link() {
        let m = montar_envio(&item(), "https://hub").unwrap();
        let (base, frag) = m.link.split_once('#').unwrap();
        assert_eq!(base, format!("https://hub/e/{}", m.id));
        let chave = chave_do_fragmento(frag).unwrap();
        let aberto = abrir_envio(&m.id, &chave, &m.cifra).unwrap();
        assert_eq!(aberto.senha, "S3nha!");
        assert_eq!(aberto.totp.as_deref(), Some("JBSWY3DPEHPK3PXP"));
        assert_eq!(aberto.icone, None, "ícone fora do padrão é descartado");
    }

    #[test]
    fn id_trocado_ou_chave_errada_nao_abrem() {
        let m = montar_envio(&item(), "https://hub").unwrap();
        let chave = chave_do_fragmento(m.link.split_once('#').unwrap().1).unwrap();
        assert!(abrir_envio("outro-id", &chave, &m.cifra).is_err());
        assert!(abrir_envio(&m.id, &[7u8; 32], &m.cifra).is_err());
    }

    #[test]
    fn fragmento_invalido() {
        assert!(chave_do_fragmento("").is_none());
        assert!(chave_do_fragmento("#curta").is_none());
    }
}
