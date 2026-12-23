//! Destinos externos num lugar só (como lp/src/links.ts). Trocar aqui muda a página inteira.

pub const LOGINHUB_URL: &str = "https://loginhub.astralwavelabel.com/";
/// O app completo (painel e cofre): o botão Entrar abre a tela de login do hub, no mesmo host.
pub const LOGIN_URL: &str = "/login";
pub const LABEL_URL: &str = "https://astralwavelabel.com/";
pub const ARTIST_URL: &str = "https://artist.astralwavelabel.com/";
pub const CONTACT_URL: &str = "https://astralwavelabel.com/contact";
pub const PRIVACY_URL: &str = "/privacidade";
pub const TERMS_URL: &str = "/termos";
pub const SITE_URL: &str = "https://loginhub.astralwavelabel.com/";

/// Os produtos da Astrał wave, na ordem em que o seletor do cabeçalho mostra (nomes e descrições no dicionário, `products.*`).
pub const PRODUTOS: [(&str, &str); 3] = [("label", LABEL_URL), ("security", "#topo"), ("artist", ARTIST_URL)];
