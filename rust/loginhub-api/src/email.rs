//! Envio de e-mail pelo SMTP (porte do `EmailService`) e os modelos do login.
//!
//! O remetente sai da config do app (`SMTP_APP_<id>_USER/PASS/FROM/HOST/PORT`) quando existe; sem ela, do SMTP padrão do hub
//! (`SMTP_HOST`, `SMTP_PORT`, `SMTP_USER`, `SMTP_PASS`). Sem SMTP configurado o e-mail é só registrado no log (como na Node) e o envio
//! devolve `false`. Imagens `data:` do HTML viram anexos inline (`cid:`). O transporte dedicado do app recusado cai no padrão do hub.

use lettre::{
    message::{header::ContentType, Attachment, Mailbox, MultiPart, SinglePart},
    transport::smtp::authentication::Credentials,
    Message, SmtpTransport, Transport,
};

const PLACEHOLDERS: [&str; 4] = ["__DEFINIR__", "senha-da-caixa-aqui", "changeme", "***"];

/// Valor do ambiente, ignorando vazio e valor de exemplo (um placeholder ligaria um SMTP que só falha).
fn limpo(nome: &str) -> Option<String> {
    std::env::var(nome).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && !PLACEHOLDERS.contains(&v.as_str()))
}

#[derive(Clone, Default)]
pub struct Remetente {
    pub app_id: Option<i32>,
    pub app_nome: Option<String>,
}

struct Servidor {
    host: String,
    porta: u16,
    usuario: String,
    senha: String,
}

fn padrao() -> Option<Servidor> {
    let host = limpo("SMTP_HOST").or_else(|| limpo("SMTP_SERVER"))?;
    Some(Servidor { host, porta: limpo("SMTP_PORT")?.parse().ok()?, usuario: limpo("SMTP_USER")?, senha: limpo("SMTP_PASS")? })
}

/// De onde sai: o transporte do app (caixa própria) ou o padrão do hub, e o cabeçalho `From`.
fn resolver(r: &Remetente) -> (Option<Servidor>, Option<Servidor>, String) {
    let padrao_from = std::env::var("SMTP_USER").unwrap_or_default();
    let Some(id) = r.app_id else { return (padrao(), None, padrao_from) };
    let (from, user, pass) = (limpo(&format!("SMTP_APP_{id}_FROM")), limpo(&format!("SMTP_APP_{id}_USER")), limpo(&format!("SMTP_APP_{id}_PASS")));
    let Some(endereco) = from.or_else(|| user.clone()) else { return (padrao(), None, padrao_from) };
    let from = match &r.app_nome {
        Some(n) => format!("\"{}\" <{endereco}>", n.replace('"', "")),
        None => endereco,
    };
    if let (Some(usuario), Some(senha)) = (user, pass) {
        let host = limpo(&format!("SMTP_APP_{id}_HOST")).or_else(|| limpo("SMTP_HOST")).or_else(|| limpo("SMTP_SERVER"));
        let porta = limpo(&format!("SMTP_APP_{id}_PORT")).or_else(|| limpo("SMTP_PORT")).and_then(|p| p.parse().ok()).unwrap_or(587);
        if let Some(host) = host {
            return (Some(Servidor { host, porta, usuario, senha }), padrao(), from);
        }
    }
    (padrao(), None, from)
}

/// Troca as imagens `data:image/<ext>;base64,<dados>` do HTML por `cid:img_N` e devolve (html, [(cid, extensão, bytes)]).
fn separar_imagens(html: &str) -> (String, Vec<(String, String, Vec<u8>)>) {
    use base64::Engine;
    let (mut saida, mut anexos, mut resto) = (String::new(), Vec::new(), html);
    while let Some(i) = resto.find("src=\"data:image/") {
        let inicio = i + "src=\"".len();
        let Some(fim_rel) = resto[inicio..].find('"') else { break };
        let uri = &resto[inicio..inicio + fim_rel];
        let (cab, dados) = uri.split_once(";base64,").unwrap_or(("", ""));
        let ext = cab.trim_start_matches("data:image/");
        match base64::engine::general_purpose::STANDARD.decode(dados) {
            Ok(bytes) if !ext.is_empty() => {
                let cid = format!("img_{}", anexos.len());
                saida.push_str(&resto[..inicio]);
                saida.push_str(&format!("cid:{cid}"));
                anexos.push((cid, ext.to_string(), bytes));
            }
            _ => saida.push_str(&resto[..inicio + fim_rel]),
        }
        resto = &resto[inicio + fim_rel..];
    }
    saida.push_str(resto);
    (saida, anexos)
}

fn montar(from: &str, para: &str, assunto: &str, html: &str) -> Result<Message, String> {
    let (html, imagens) = separar_imagens(html);
    let corpo = SinglePart::html(html);
    let mut rel = MultiPart::related().singlepart(corpo);
    for (cid, ext, bytes) in imagens {
        let tipo = ContentType::parse(&format!("image/{ext}")).unwrap_or_else(|_| ContentType::parse("application/octet-stream").expect("tipo"));
        rel = rel.singlepart(Attachment::new_inline(cid).body(bytes, tipo));
    }
    Message::builder()
        .from(from.parse::<Mailbox>().map_err(|e| e.to_string())?)
        .to(para.parse::<Mailbox>().map_err(|e| e.to_string())?)
        .subject(assunto)
        .multipart(rel)
        .map_err(|e| e.to_string())
}

fn transporte(s: &Servidor) -> Result<SmtpTransport, String> {
    let cred = Credentials::new(s.usuario.clone(), s.senha.clone());
    let b = if s.porta == 465 { SmtpTransport::relay(&s.host) } else { SmtpTransport::starttls_relay(&s.host) };
    Ok(b.map_err(|e| e.to_string())?.port(s.porta).credentials(cred).build())
}

fn enviar_sincrono(para: &str, assunto: &str, html: &str, r: &Remetente) -> bool {
    let (servidor, reserva, from) = resolver(r);
    let Some(servidor) = servidor else {
        eprintln!("[EmailService] (Simulated) Sending email to: {para}");
        eprintln!("[EmailService] Subject: {assunto}");
        return false;
    };
    let tentar = |s: &Servidor, from: &str| -> Result<(), String> {
        let msg = montar(from, para, assunto, html)?;
        transporte(s)?.send(&msg).map(|_| ()).map_err(|e| e.to_string())
    };
    match tentar(&servidor, &from) {
        Ok(()) => {
            eprintln!("[EmailService] Email sent successfully to {para} (from: {from})");
            true
        }
        Err(e) => {
            eprintln!("[EmailService] Error sending email to {para}: {e}");
            // O transporte DEDICADO do app foi recusado: melhor chegar do remetente padrão do hub do que não chegar.
            if let Some(r2) = reserva {
                let padrao_from = std::env::var("SMTP_USER").unwrap_or_default();
                match tentar(&r2, &padrao_from) {
                    Ok(()) => {
                        eprintln!("[EmailService] Email sent successfully to {para} (from: {padrao_from}, fallback)");
                        return true;
                    }
                    Err(e2) => eprintln!("[EmailService] Fallback também falhou para {para}: {e2}"),
                }
            }
            false
        }
    }
}

/// Envia o e-mail. `true` quando o SMTP aceitou; `false` quando não há SMTP configurado ou o envio falhou.
pub async fn enviar(para: &str, assunto: &str, html: &str, r: Remetente) -> bool {
    let (p, a, h) = (para.to_string(), assunto.to_string(), html.to_string());
    tokio::task::spawn_blocking(move || enviar_sincrono(&p, &a, &h, &r)).await.unwrap_or(false)
}

// ------------------------------------------------------------------ modelos

pub fn escapar_html(v: &str) -> String {
    v.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// E-mail do código de login (db/024). O código vai no CORPO, nunca no assunto, que aparece na tela bloqueada.
pub fn codigo_login(app_nome: &str, app_logo: Option<&str>, nome: Option<&str>, codigo: &str, minutos: i64) -> String {
    let app = escapar_html(app_nome);
    let saudacao = nome.filter(|n| !n.is_empty()).map(|n| format!("Olá, <strong>{}</strong>!", escapar_html(n))).unwrap_or_else(|| "Olá!".into());
    let logo = app_logo.filter(|l| !l.is_empty()).map(|l| format!("<img src=\"{}\" alt=\"{app}\" height=\"80\" style=\"height:80px;width:auto;display:block;margin:0 auto 12px;border:0;\" />", escapar_html(l))).unwrap_or_default();
    format!(
        r#"
<!doctype html>
<html lang="pt-BR">
  <body style="margin:0;padding:0;background:#f5f5f5;font-family:Arial,Helvetica,sans-serif;">
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="padding:32px 16px;">
      <tr>
        <td align="center">
          <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:520px;background:#ffffff;border-radius:12px;overflow:hidden;">
            <tr><td style="background:#2563eb;height:4px;line-height:4px;font-size:0;">&nbsp;</td></tr>
            <tr>
              <td style="background:#ffffff;padding:28px 24px 8px;text-align:center;">
                {logo}
                <h1 style="margin:0;color:#0f172a;font-size:20px;">{app}</h1>
              </td>
            </tr>
            <tr>
              <td style="padding:20px 28px 32px;color:#334155;font-size:15px;line-height:1.6;">
                <p style="margin:0 0 16px;">{saudacao}</p>
                <p style="margin:0 0 20px;">Use este código para entrar no <strong>{app}</strong>:</p>
                <p style="margin:0 0 20px;text-align:center;font-size:34px;letter-spacing:6px;font-weight:bold;color:#0f172a;font-family:'Courier New',monospace;">{codigo}</p>
                <p style="margin:0 0 16px;color:#64748b;font-size:13px;">Vale por {minutos} minutos e só pode ser usado uma vez.</p>
                <p style="margin:0;padding:12px 16px;background:#fef2f2;border-left:3px solid #dc2626;color:#7f1d1d;font-size:13px;line-height:1.5;">
                  <strong>Ninguém do suporte pede este código.</strong> Se você não tentou entrar,
                  ignore este e-mail: sua conta continua protegida.
                </p>
              </td>
            </tr>
          </table>
        </td>
      </tr>
    </table>
  </body>
</html>
"#
    )
}

/// E-mail com o código de acesso do artista (db/034).
pub fn codigo_artista(app_nome: &str, app_logo: Option<&str>, nome: Option<&str>, codigo: &str, dias: i64) -> String {
    let app = escapar_html(app_nome);
    let saudacao = nome.filter(|n| !n.is_empty()).map(|n| format!("Olá, <strong>{}</strong>!", escapar_html(n))).unwrap_or_else(|| "Olá!".into());
    let logo = app_logo.filter(|l| !l.is_empty()).map(|l| format!("<img src=\"{}\" alt=\"{app}\" height=\"72\" style=\"height:72px;width:auto;display:block;margin:0 auto 12px;border:0;\" />", escapar_html(l))).unwrap_or_default();
    let codigo = escapar_html(codigo);
    format!(
        r#"<!doctype html>
<html lang="pt-BR">
  <body style="margin:0;padding:0;background:#f5f5f5;font-family:Arial,Helvetica,sans-serif;">
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="padding:32px 16px;">
      <tr><td align="center">
        <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:520px;background:#ffffff;border-radius:12px;overflow:hidden;">
          <tr><td style="background:#0a0a0a;height:4px;line-height:4px;font-size:0;">&nbsp;</td></tr>
          <tr><td style="padding:28px 24px 8px;text-align:center;">{logo}<h1 style="margin:0;color:#0f172a;font-size:20px;">{app}</h1></td></tr>
          <tr><td style="padding:20px 28px 32px;color:#334155;font-size:15px;line-height:1.6;">
            <p style="margin:0 0 16px;">{saudacao}</p>
            <p style="margin:0 0 20px;">Este é o seu <strong>código de artista</strong>. É com ele que você entra no {app}, sem senha:</p>
            <p style="margin:0 0 20px;text-align:center;font-size:26px;font-weight:bold;letter-spacing:2px;font-family:Consolas,monospace;color:#0f172a;">{codigo}</p>
            <p style="margin:0 0 16px;padding:12px 16px;background:#eff6ff;border-left:3px solid #2563eb;color:#1e3a5f;font-size:13px;line-height:1.5;">
              No primeiro acesso em cada aparelho a Astral Wave precisa liberar a entrada: digite o código e aguarde a liberação.
              Use o código em até {dias} dias. Ele é só seu; ninguém da equipe pede esse código.
            </p>
          </td></tr>
        </table>
      </td></tr>
    </table>
  </body>
</html>"#
    )
}

/// Aviso de que o app autenticador foi ativado ou desativado: quem não fez isso percebe na hora.
pub fn aviso_2fa(app_nome: &str, evento: &str) -> String {
    let app = escapar_html(app_nome);
    let texto = if evento == "ativado" {
        "A verificação em duas etapas por <strong>aplicativo autenticador</strong> foi <strong>ativada</strong> na sua conta.".to_string()
    } else {
        "A verificação em duas etapas por <strong>aplicativo autenticador</strong> foi <strong>desativada</strong> na sua conta. Os acessos voltam a pedir o código enviado ao seu e-mail.".to_string()
    };
    format!(
        "<!doctype html><html lang=\"pt-BR\"><body style=\"margin:0;padding:24px;background:#f5f5f5;font-family:Arial,Helvetica,sans-serif;\"><div style=\"max-width:520px;margin:0 auto;background:#fff;border-radius:12px;padding:28px;color:#334155;font-size:15px;line-height:1.6;\"><h1 style=\"margin:0 0 16px;color:#0f172a;font-size:20px;\">{app}</h1><p style=\"margin:0 0 16px;\">{texto}</p><p style=\"margin:0;padding:12px 16px;background:#fef2f2;border-left:3px solid #dc2626;color:#7f1d1d;font-size:13px;\">Não foi você? Responda este e-mail agora para bloquearmos o acesso.</p></div></body></html>"
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn imagens_data_viram_cid() {
        let (html, anexos) = separar_imagens("<img src=\"data:image/png;base64,aGVsbG8=\"> e <img src=\"https://x/y.png\">");
        assert_eq!(html, "<img src=\"cid:img_0\"> e <img src=\"https://x/y.png\">");
        assert_eq!(anexos.len(), 1);
        assert_eq!(anexos[0].2, b"hello");
    }

    #[test]
    fn modelo_do_codigo_escapa_e_traz_o_codigo_no_corpo() {
        let h = codigo_login("A<b>", None, Some("Ana & Cia"), "123456", 5);
        assert!(h.contains("A&lt;b&gt;") && h.contains("Ana &amp; Cia") && h.contains(">123456<") && h.contains("Vale por 5 minutos"));
    }

    #[test]
    fn mensagem_monta_com_remetente_com_nome() {
        assert!(montar("\"Sul\" <a@b.com>", "x@y.com", "Oi", "<p>oi</p>").is_ok());
        assert!(montar("lixo", "x@y.com", "Oi", "<p>oi</p>").is_err());
    }
}

/// Convite padrão (e a senha redefinida pelo painel), para quem não manda HTML próprio. O `__MAGIC_LINK__` vira o token na hora do envio.
pub fn convite(app_nome: &str, plataforma_url: &str, app_logo: Option<&str>, nome: Option<&str>, reset: bool) -> String {
    let app = escapar_html(app_nome);
    let base = plataforma_url.trim_end_matches('/');
    let saudacao = nome.filter(|n| !n.is_empty()).map(|n| format!("Olá, <strong>{}</strong>!", escapar_html(n))).unwrap_or_else(|| "Olá!".into());
    let logo = app_logo.filter(|l| !l.is_empty()).map(|l| format!("<img src=\"{}\" alt=\"{app}\" height=\"80\" style=\"height:80px;width:auto;display:block;margin:0 auto 12px;border:0;\" />", escapar_html(l))).unwrap_or_default();
    let texto = if reset {
        format!("Sua senha do <strong>{app}</strong> foi redefinida. Clique no botão\n                  abaixo para criar uma senha nova.")
    } else {
        format!("Seu acesso ao <strong>{app}</strong> foi criado. Clique no botão\n                  abaixo para definir sua senha e começar a usar o sistema.")
    };
    let botao = if reset { "Criar senha nova" } else { "Definir minha senha" };
    format!(
        r#"
<!doctype html>
<html lang="pt-BR">
  <body style="margin:0;padding:0;background:#f5f5f5;font-family:Arial,Helvetica,sans-serif;">
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="padding:32px 16px;">
      <tr>
        <td align="center">
          <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:520px;background:#ffffff;border-radius:12px;overflow:hidden;">
            <tr>
              <td style="background:#2563eb;height:4px;line-height:4px;font-size:0;">&nbsp;</td>
            </tr>
            <tr>
              <td style="background:#ffffff;padding:28px 24px 8px;text-align:center;">
                {logo}
                <h1 style="margin:0;color:#0f172a;font-size:20px;">{app}</h1>
              </td>
            </tr>
            <tr>
              <td style="padding:20px 28px 32px;color:#334155;font-size:15px;line-height:1.6;">
                <p style="margin:0 0 16px;">{saudacao}</p>
                <p style="margin:0 0 24px;">
                  {texto}
                </p>
                <p style="margin:0 0 24px;text-align:center;">
                  <a href="{base}/setup-password?token=__MAGIC_LINK__"
                     style="display:inline-block;background:#2563eb;color:#ffffff;text-decoration:none;padding:14px 28px;border-radius:8px;font-weight:bold;">
                    {botao}
                  </a>
                </p>
                <p style="margin:0 0 16px;padding:12px 16px;background:#eff6ff;border-left:3px solid #2563eb;color:#1e3a5f;font-size:13px;line-height:1.5;">
                  <strong>Sem aplicativo extra.</strong> Em cada acesso enviamos um código de
                  6 dígitos para este e-mail; é só digitá-lo para entrar no <strong>{app}</strong>.
                </p>
                <p style="margin:0;color:#64748b;font-size:13px;">
                  Este link é de uso único e expira em 24 horas. Se você não esperava
                  este e-mail, pode ignorá-lo com segurança.
                </p>
              </td>
            </tr>
          </table>
        </td>
      </tr>
    </table>
  </body>
</html>
"#
    )
}

/// `valor.toLocaleString('pt-BR', { style: 'currency', currency: 'BRL' })`: `R$ 1.234,50`, com o espaço sem quebra depois do símbolo.
pub fn dinheiro_br(valor: f64) -> String {
    let centavos = (valor.abs() * 100.0).round() as u64;
    let (inteiro, frac) = (centavos / 100, centavos % 100);
    let digitos = inteiro.to_string();
    let mut com_pontos = String::new();
    for (i, c) in digitos.chars().enumerate() {
        if i > 0 && (digitos.len() - i) % 3 == 0 {
            com_pontos.push('.');
        }
        com_pontos.push(c);
    }
    format!("{}R$\u{a0}{com_pontos},{frac:02}", if valor < 0.0 { "-" } else { "" })
}

/// `x.toLocaleString('pt-BR', { maximumFractionDigits: 2 })`.
fn numero_br(x: f64) -> String {
    let arredondado = (x * 100.0).round() / 100.0;
    let mut t = format!("{arredondado:.2}");
    while t.ends_with('0') {
        t.pop();
    }
    if t.ends_with('.') {
        t.pop();
    }
    t.replace('.', ",")
}

fn botao_do_email(href: &str, texto: &str, cor: &str) -> String {
    format!("\n                <p style=\"margin:0 0 24px;text-align:center;\">\n                  <a href=\"{href}\"\n                     style=\"display:inline-block;background:{cor};color:#ffffff;text-decoration:none;padding:14px 28px;border-radius:8px;font-weight:bold;\">\n                    {texto}\n                  </a>\n                </p>")
}

fn passo_do_email(numero: u32, titulo: &str, corpo: &str) -> String {
    format!("\n                  <tr>\n                    <td width=\"36\" valign=\"top\" style=\"padding:0 0 16px;\">\n                      <div style=\"width:26px;height:26px;line-height:26px;border-radius:13px;background:#111113;color:#c6f135;font-weight:bold;font-size:13px;text-align:center;\">{numero}</div>\n                    </td>\n                    <td valign=\"top\" style=\"padding:2px 0 16px;color:#334155;font-size:14px;line-height:1.55;\">\n                      <strong style=\"color:#0f172a;\">{titulo}</strong><br />{corpo}\n                    </td>\n                  </tr>")
}

pub struct AssinaturaEmail<'a> {
    pub app_nome: &'a str,
    pub plataforma_url: &'a str,
    pub bot_url: Option<&'a str>,
    pub app_logo: Option<&'a str>,
    pub nome: Option<&'a str>,
    pub email: &'a str,
    pub valor: f64,
    pub reativada: bool,
}

/// E-mail de quem acabou de assinar um app: conta nova (botão com o `__MAGIC_LINK__`) ou assinatura reativada (só "Entrar").
pub fn assinatura(i: &AssinaturaEmail) -> String {
    let app = escapar_html(i.app_nome);
    let base = i.plataforma_url.trim_end_matches('/');
    let bot = i.bot_url.filter(|b| !b.is_empty()).map(escapar_html).unwrap_or_default();
    let saudacao = i.nome.filter(|n| !n.is_empty()).map(|n| format!("Olá, <strong>{}</strong>!", escapar_html(n))).unwrap_or_else(|| "Olá!".into());
    let logo = i.app_logo.filter(|l| !l.is_empty()).map(|l| format!("<img src=\"{}\" alt=\"{app}\" height=\"80\" style=\"height:80px;width:auto;display:block;margin:0 auto 12px;border:0;\" />", escapar_html(l))).unwrap_or_default();
    let abertura = if i.reativada {
        format!("Sua assinatura do <strong>{app}</strong> está ativa de novo. Sua conta é a mesma de antes, com a mesma senha.")
    } else {
        format!("Sua assinatura do <strong>{app}</strong> está ativa. Falta só definir a sua senha para começar.")
    };
    let acao = if i.reativada { botao_do_email(&format!("{base}/login"), &format!("Entrar no {app}"), "#111113") } else { botao_do_email(&format!("{base}/setup-password?token=__MAGIC_LINK__"), "Definir minha senha", "#111113") };
    let email = escapar_html(i.email);
    let sem_https = |u: &str| u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).unwrap_or(u).to_string();
    let mut passos = vec![if i.reativada {
        passo_do_email(1, "Entre com o seu e-mail", &format!("Seu login é <strong>{email}</strong>. Esqueceu a senha? Responda este e-mail que enviamos um link novo."))
    } else {
        passo_do_email(1, "Defina a senha", &format!("Seu login é <strong>{email}</strong>. O botão acima abre a página da senha. Em cada acesso enviamos um código de 6 dígitos para este e-mail: é a sua verificação em duas etapas, sem aplicativo extra."))
    }];
    passos.push(passo_do_email(2, "Instale o aplicativo", &format!("Abra <a href=\"{base}/\" style=\"color:#2563eb;font-weight:bold;\">{}</a> no celular ou no computador e toque em <strong>Instalar</strong>. No iPhone: Compartilhar → Adicionar à Tela de Início.", sem_https(base))));
    if !bot.is_empty() {
        passos.push(passo_do_email(3, "Conecte o bot do Telegram", &format!("Lance gastos por mensagem, áudio ou foto do comprovante: <a href=\"{bot}\" style=\"color:#2563eb;font-weight:bold;\">{}</a>. Para ligar o bot à sua conta, entre no aplicativo e abra Configurações → Telegram.", sem_https(&bot))));
    }
    let passos = passos.join("");
    let autenticador = if i.reativada { String::new() } else { "\n                <p style=\"margin:0 0 16px;padding:12px 16px;background:#eff6ff;border-left:3px solid #2563eb;color:#1e3a5f;font-size:13px;line-height:1.5;\">\n                  <strong>Sem aplicativo extra.</strong> Para entrar, enviamos um código de 6 dígitos para este e-mail; é só digitá-lo.\n                </p>".to_string() };
    let rodape = if i.reativada { "Se você não reconhece esta assinatura, responda este e-mail." } else { "O link da senha é de uso único e expira em 24 horas. Se ele expirar, responda este e-mail que enviamos outro." };
    let titulo = if i.reativada { "Assinatura reativada".to_string() } else { format!("Bem-vindo(a) ao {app}") };
    let valor = dinheiro_br(i.valor);
    format!(
        r#"
<!doctype html>
<html lang="pt-BR">
  <body style="margin:0;padding:0;background:#f3f4ee;font-family:Arial,Helvetica,sans-serif;">
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="padding:32px 16px;">
      <tr>
        <td align="center">
          <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:560px;background:#ffffff;border-radius:16px;overflow:hidden;">
            <tr>
              <td style="background:#c6f135;height:6px;line-height:6px;font-size:0;">&nbsp;</td>
            </tr>
            <tr>
              <td style="background:#ffffff;padding:28px 24px 8px;text-align:center;">
                {logo}
                <h1 style="margin:0;color:#0f172a;font-size:22px;">{titulo}</h1>
              </td>
            </tr>
            <tr>
              <td style="padding:20px 28px 28px;color:#334155;font-size:15px;line-height:1.6;">
                <p style="margin:0 0 16px;">{saudacao}</p>
                <p style="margin:0 0 24px;">{abertura}</p>
                {acao}
                <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="margin:0 0 8px;">
                  {passos}
                </table>
                {autenticador}
                <p style="margin:0 0 16px;padding:12px 16px;background:#f8fafc;border-radius:8px;color:#475569;font-size:13px;line-height:1.5;">
                  <strong>Sua assinatura:</strong> {valor} por mês, cobrados
                  automaticamente no cartão pelo Mercado Pago. Para cancelar, responda este
                  e-mail ou cancele na sua conta do Mercado Pago, em Assinaturas.
                </p>
                <p style="margin:0;color:#64748b;font-size:13px;">{rodape}</p>
              </td>
            </tr>
          </table>
        </td>
      </tr>
    </table>
  </body>
</html>
"#
    )
}

/// E-mail de quem se cadastrou como afiliado pela página de venda: o link dela e quanto ganha por indicação.
pub fn afiliado(app_nome: &str, app_logo: Option<&str>, nome: &str, link: &str, comissao_pct: f64, valor: f64) -> String {
    let app = escapar_html(app_nome);
    let link = escapar_html(link);
    let pct = numero_br(comissao_pct);
    let ganho = dinheiro_br((valor * comissao_pct).round() / 100.0);
    let logo = app_logo.filter(|l| !l.is_empty()).map(|l| format!("<img src=\"{}\" alt=\"{app}\" height=\"80\" style=\"height:80px;width:auto;display:block;margin:0 auto 12px;border:0;\" />", escapar_html(l))).unwrap_or_default();
    let nome = escapar_html(nome);
    let valor_br = dinheiro_br(valor);
    format!(
        r#"
<!doctype html>
<html lang="pt-BR">
  <body style="margin:0;padding:0;background:#f3f4ee;font-family:Arial,Helvetica,sans-serif;">
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="padding:32px 16px;">
      <tr>
        <td align="center">
          <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:560px;background:#ffffff;border-radius:16px;overflow:hidden;">
            <tr>
              <td style="background:#c6f135;height:6px;line-height:6px;font-size:0;">&nbsp;</td>
            </tr>
            <tr>
              <td style="background:#ffffff;padding:28px 24px 8px;text-align:center;">
                {logo}
                <h1 style="margin:0;color:#0f172a;font-size:22px;">Seu link de afiliado do {app}</h1>
              </td>
            </tr>
            <tr>
              <td style="padding:20px 28px 28px;color:#334155;font-size:15px;line-height:1.6;">
                <p style="margin:0 0 16px;">Olá, <strong>{nome}</strong>!</p>
                <p style="margin:0 0 20px;">
                  Seu cadastro de afiliado está ativo. Divulgue o link abaixo: quem assinar o
                  <strong>{app}</strong> por ele conta como indicação sua.
                </p>
                <p style="margin:0 0 20px;padding:14px 16px;background:#f8fafc;border-radius:8px;text-align:center;word-break:break-all;">
                  <a href="{link}" style="color:#2563eb;font-weight:bold;">{link}</a>
                </p>
                <p style="margin:0 0 16px;padding:12px 16px;background:#eff6ff;border-left:3px solid #2563eb;color:#1e3a5f;font-size:13px;line-height:1.5;">
                  <strong>Quanto você ganha:</strong> {pct}% de cada mensalidade paga pelos seus indicados, todo mês,
                  enquanto a assinatura estiver ativa. Com a mensalidade de hoje ({valor_br}), são
                  {ganho} por assinante por mês.
                </p>
                <p style="margin:0;color:#64748b;font-size:13px;">
                  O repasse é feito por Pix. Para combinar a chave e tirar dúvidas, responda este e-mail.
                  Se você não fez este cadastro, responda avisando.
                </p>
              </td>
            </tr>
          </table>
        </td>
      </tr>
    </table>
  </body>
</html>
"#
    )
}
