/**
 * E-mail com o código de acesso do artista (db/034). Usado quando o convite não traz `emailHtml` próprio e no
 * reenvio. O código vai no CORPO, nunca no assunto.
 */

const escapeHtml = (value: string) =>
    value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

export interface CodigoArtistaEmailInput {
    appName: string;
    appLogo?: string | null;
    nome?: string | null;
    codigo: string;
    dias: number;
}

export const buildCodigoArtistaEmail = ({ appName, appLogo, nome, codigo, dias }: CodigoArtistaEmailInput): string => {
    const app = escapeHtml(appName);
    const saudacao = nome ? `Olá, <strong>${escapeHtml(nome)}</strong>!` : 'Olá!';
    const logo = appLogo
        ? `<img src="${escapeHtml(appLogo)}" alt="${app}" height="72" style="height:72px;width:auto;display:block;margin:0 auto 12px;border:0;" />`
        : '';
    return `<!doctype html>
<html lang="pt-BR">
  <body style="margin:0;padding:0;background:#f5f5f5;font-family:Arial,Helvetica,sans-serif;">
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="padding:32px 16px;">
      <tr><td align="center">
        <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:520px;background:#ffffff;border-radius:12px;overflow:hidden;">
          <tr><td style="background:#0a0a0a;height:4px;line-height:4px;font-size:0;">&nbsp;</td></tr>
          <tr><td style="padding:28px 24px 8px;text-align:center;">${logo}<h1 style="margin:0;color:#0f172a;font-size:20px;">${app}</h1></td></tr>
          <tr><td style="padding:20px 28px 32px;color:#334155;font-size:15px;line-height:1.6;">
            <p style="margin:0 0 16px;">${saudacao}</p>
            <p style="margin:0 0 20px;">Este é o seu <strong>código de artista</strong>. É com ele que você entra no ${app}, sem senha:</p>
            <p style="margin:0 0 20px;text-align:center;font-size:26px;font-weight:bold;letter-spacing:2px;font-family:Consolas,monospace;color:#0f172a;">${escapeHtml(codigo)}</p>
            <p style="margin:0 0 16px;padding:12px 16px;background:#eff6ff;border-left:3px solid #2563eb;color:#1e3a5f;font-size:13px;line-height:1.5;">
              No primeiro acesso em cada aparelho a Astral Wave precisa liberar a entrada: digite o código e aguarde a liberação.
              Use o código em até ${dias} dias. Ele é só seu; ninguém da equipe pede esse código.
            </p>
          </td></tr>
        </table>
      </td></tr>
    </table>
  </body>
</html>`;
};
