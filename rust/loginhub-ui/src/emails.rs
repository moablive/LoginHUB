//! Os dois e-mails que o painel monta para o admin (convite e redefinição de senha), com o mesmo HTML da tela Vue.
//! O link vai como `__MAGIC_LINK__` quando o texto segue para a API (ela troca pelo passe verdadeiro) ou como um passe de mostra na prévia.

use crate::uteis::esc;

fn logo(logo: Option<&str>, app: &str) -> String {
    match logo.filter(|l| !l.is_empty()) {
        Some(l) => format!("<div style=\"text-align:center;margin-bottom:20px\"><img src=\"{}\" alt=\"{}\" style=\"max-width:120px;max-height:120px;border-radius:8px\"/></div>", esc(l), esc(&format!("Logo {app}"))),
        None => String::new(),
    }
}

fn botao(url: &str, texto: &str) -> String {
    format!("<div style=\"text-align:center;margin-top:30px\"><a href=\"{}\" style=\"background-color:#3b82f6;color:#fff;padding:12px 24px;text-decoration:none;border-radius:6px;font-weight:bold;display:inline-block\">{texto}</a></div>", esc(url))
}

/// Convite padrão do hub.
pub fn convite(email: &str, app: &str, token: &str, login_url: Option<&str>, bot_url: Option<&str>, app_logo: Option<&str>) -> String {
    let base = login_url.filter(|u| !u.is_empty()).unwrap_or("http://localhost:3006").trim_end_matches('/');
    let final_url = format!("{base}/setup-password?token={token}");
    format!(
        "<div style=\"font-family:sans-serif;padding:20px;color:#333\"><div style=\"max-width:600px;margin:0 auto;border:1px solid #eee;border-radius:8px;padding:20px;background-color:#fff\">{}\
<h2 style=\"color:#0f172a;border-bottom:1px solid #eee;padding-bottom:10px\">Bem-vindo(a) ao {}!</h2>\
<p style=\"font-size:16px;line-height:1.5\">Seu acesso foi liberado com sucesso. Para acessar sua conta, clique no botão abaixo e defina sua senha:</p>\
<div style=\"background-color:#f8fafc;padding:15px;border-radius:6px;margin:20px 0\"><p style=\"margin:0 0 10px 0\"><strong>Login:</strong> {}</p></div>\
<p style=\"font-size:14px;color:#64748b\">Este link é seguro e só pode ser usado uma vez. Se você não solicitou este acesso, ignore este e-mail.</p>{}{}</div></div>",
        logo(app_logo, app),
        esc(app),
        esc(email),
        botao(&final_url, "Definir minha senha"),
        match bot_url.filter(|b| !b.is_empty()) {
            Some(b) => format!("<div style=\"text-align:center;margin-top:12px\"><a href=\"{}\" style=\"background-color:#0ea5e9;color:#fff;padding:10px 22px;text-decoration:none;border-radius:6px;font-weight:bold;display:inline-block;font-size:14px\">Acessar Bot</a></div>", esc(b)),
            None => String::new(),
        }
    )
}

/// Redefinição de senha feita pelo administrador. Sem `login_url`, o link aponta para o próprio hub (`origem`).
pub fn redefinicao(email: &str, app: &str, token: &str, login_url: Option<&str>, origem: &str, app_logo: Option<&str>) -> String {
    let base = login_url.filter(|u| !u.is_empty()).unwrap_or(origem).trim_end_matches('/');
    let final_url = format!("{base}/setup-password?token={token}");
    format!(
        "<div style=\"font-family:sans-serif;padding:20px;color:#333\"><div style=\"max-width:600px;margin:0 auto;border:1px solid #eee;border-radius:8px;padding:20px;background-color:#fff\">{}\
<h2 style=\"color:#0f172a;border-bottom:1px solid #eee;padding-bottom:10px\">Redefinição de Senha - {}</h2>\
<p style=\"font-size:16px;line-height:1.5\">Olá, sua senha foi redefinida por um administrador.</p>\
<div style=\"background-color:#f8fafc;padding:15px;border-radius:6px;margin:20px 0\"><p style=\"margin:0 0 10px 0\"><strong>Login:</strong> {}</p></div>\
<p style=\"font-size:14px;color:#64748b\">Por favor, utilize o botão abaixo para definir sua nova senha e acessar o sistema. Este link é seguro e só pode ser usado uma vez.</p>{}</div></div>",
        logo(app_logo, app),
        esc(app),
        esc(email),
        botao(&final_url, "Definir nova senha"),
    )
}
