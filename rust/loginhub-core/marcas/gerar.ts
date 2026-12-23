/**
 * Gera `src/marcas.rs`: o catálogo de apps e sites conhecidos (ícone da marca no item do cofre). Os logos vêm do pacote `simple-icons` (CC0-1.0):
 * só o caminho do desenho (viewBox 24x24) e a cor oficial entram no binário; nada é buscado na internet para mostrar o ícone.
 *
 *   node --experimental-strip-types gerar.ts <pasta do pacote simple-icons>   (ex.: /tmp/x/package)
 *
 * Cada marca: `hosts` (o endereço do site termina com um deles) e `palavras` (frases no título do item, em minúsculas e sem acento, com limite de
 * palavra). Marca sem logo no simple-icons (retirado por direitos da marca) fica só com a cor e a inicial (`slug` vazio, `hex` obrigatório).
 * O Gmail e o Outlook têm desenho próprio na tela (marcas.rs só marca o `id`).
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

type Marca = { id: string; nome: string; slug?: string; hex?: string; hosts?: string[]; palavras?: string[] };
const m = (id: string, nome: string, hosts: string[], palavras: string[], extra: Partial<Marca> = {}): Marca => ({ id, nome, hosts, palavras, slug: id, ...extra });
const semLogo = (id: string, nome: string, hex: string, hosts: string[], palavras: string[]): Marca => ({ id, nome, hex, hosts, palavras });

const CATALOGO: Marca[] = [
    // acesso remoto, desenvolvimento e infraestrutura
    m('anydesk', 'AnyDesk', ['anydesk.com'], ['anydesk', 'any desk']),
    m('teamviewer', 'TeamViewer', ['teamviewer.com'], ['teamviewer', 'team viewer']),
    m('rustdesk', 'RustDesk', ['rustdesk.com'], ['rustdesk']),
    m('github', 'GitHub', ['github.com', 'githubusercontent.com'], ['github']),
    m('githubcopilot', 'GitHub Copilot', [], ['copilot']),
    m('gitlab', 'GitLab', ['gitlab.com'], ['gitlab']),
    m('bitbucket', 'Bitbucket', ['bitbucket.org'], ['bitbucket']),
    m('docker', 'Docker', ['docker.com', 'hub.docker.com'], ['docker', 'dockerhub']),
    m('cloudflare', 'Cloudflare', ['cloudflare.com', 'cloudflareaccess.com'], ['cloudflare']),
    m('tailscale', 'Tailscale', ['tailscale.com'], ['tailscale']),
    m('nextcloud', 'Nextcloud', ['nextcloud.com'], ['nextcloud']),
    m('digitalocean', 'DigitalOcean', ['digitalocean.com'], ['digitalocean', 'digital ocean']),
    m('hetzner', 'Hetzner', ['hetzner.com', 'hetzner.cloud'], ['hetzner']),
    m('ovh', 'OVHcloud', ['ovh.com', 'ovhcloud.com'], ['ovh', 'ovhcloud']),
    m('vultr', 'Vultr', ['vultr.com'], ['vultr']),
    m('contabo', 'Contabo', ['contabo.com'], ['contabo']),
    m('godaddy', 'GoDaddy', ['godaddy.com'], ['godaddy', 'go daddy']),
    m('namecheap', 'Namecheap', ['namecheap.com'], ['namecheap']),
    m('hostinger', 'Hostinger', ['hostinger.com', 'hostinger.com.br'], ['hostinger']),
    m('vercel', 'Vercel', ['vercel.com'], ['vercel']),
    m('netlify', 'Netlify', ['netlify.com'], ['netlify']),
    m('firebase', 'Firebase', ['firebase.google.com', 'console.firebase.google.com'], ['firebase']),
    m('supabase', 'Supabase', ['supabase.com'], ['supabase']),
    m('npm', 'npm', ['npmjs.com'], ['npm', 'npmjs']),
    m('sentry', 'Sentry', ['sentry.io'], ['sentry']),
    m('grafana', 'Grafana', ['grafana.com'], ['grafana']),
    m('proxmox', 'Proxmox', ['proxmox.com'], ['proxmox']),
    m('portainer', 'Portainer', ['portainer.io'], ['portainer']),
    m('synology', 'Synology', ['synology.com', 'quickconnect.to'], ['synology']),
    m('qnap', 'QNAP', ['qnap.com'], ['qnap']),
    m('truenas', 'TrueNAS', ['truenas.com'], ['truenas']),
    m('plex', 'Plex', ['plex.tv'], ['plex']),
    m('jellyfin', 'Jellyfin', ['jellyfin.org'], ['jellyfin']),
    m('n8n', 'n8n', ['n8n.io', 'n8n.cloud'], ['n8n']),
    m('mikrotik', 'MikroTik', ['mikrotik.com'], ['mikrotik']),
    m('ubiquiti', 'Ubiquiti', ['ui.com', 'ubnt.com'], ['ubiquiti', 'unifi']),
    m('tplink', 'TP-Link', ['tp-link.com'], ['tp-link', 'tplink', 'tp link']),
    m('nordvpn', 'NordVPN', ['nordvpn.com'], ['nordvpn']),
    m('expressvpn', 'ExpressVPN', ['expressvpn.com'], ['expressvpn']),
    m('protonvpn', 'Proton VPN', ['protonvpn.com'], ['protonvpn', 'proton vpn']),
    m('bitwarden', 'Bitwarden', ['bitwarden.com'], ['bitwarden']),
    m('1password', '1Password', ['1password.com'], ['1password']),
    m('lastpass', 'LastPass', ['lastpass.com'], ['lastpass']),
    m('wordpress', 'WordPress', ['wordpress.com', 'wordpress.org'], ['wordpress']),
    m('shopify', 'Shopify', ['shopify.com', 'myshopify.com'], ['shopify']),
    m('wix', 'Wix', ['wix.com'], ['wix']),
    m('squarespace', 'Squarespace', ['squarespace.com'], ['squarespace']),
    m('mailchimp', 'Mailchimp', ['mailchimp.com'], ['mailchimp']),
    m('stripe', 'Stripe', ['stripe.com'], ['stripe']),
    m('openai', 'OpenAI', ['openai.com', 'chatgpt.com'], ['openai', 'chatgpt'], { slug: undefined, hex: '10A37F' }),
    m('anthropic', 'Anthropic', ['anthropic.com', 'console.anthropic.com'], ['anthropic']),
    m('claude', 'Claude', ['claude.ai'], ['claude']),
    m('huggingface', 'Hugging Face', ['huggingface.co'], ['hugging face', 'huggingface']),
    semLogo('aws', 'AWS', 'FF9900', ['aws.amazon.com', 'amazonaws.com', 'awsapps.com'], ['aws', 'amazon web services']),
    semLogo('azure', 'Microsoft Azure', '0078D4', ['azure.com', 'portal.azure.com'], ['azure']),
    semLogo('microsoft', 'Microsoft', '5E5E5E', ['microsoft.com', 'office.com', 'microsoftonline.com'], ['microsoft', 'office 365', 'microsoft 365', 'office365']),
    semLogo('oracle', 'Oracle', 'F80000', ['oracle.com', 'oraclecloud.com'], ['oracle']),
    semLogo('adobe', 'Adobe', 'FF0000', ['adobe.com'], ['adobe']),
    semLogo('canva', 'Canva', '00C4CC', ['canva.com'], ['canva']),
    semLogo('slack', 'Slack', '4A154B', ['slack.com'], ['slack']),
    semLogo('linkedin', 'LinkedIn', '0A66C2', ['linkedin.com'], ['linkedin']),
    semLogo('twilio', 'Twilio', 'F22F46', ['twilio.com'], ['twilio']),
    semLogo('sendgrid', 'SendGrid', '1A82E2', ['sendgrid.com'], ['sendgrid']),
    // trabalho e produtividade
    m('zoom', 'Zoom', ['zoom.us'], ['zoom']),
    m('notion', 'Notion', ['notion.so', 'notion.com'], ['notion']),
    m('figma', 'Figma', ['figma.com'], ['figma']),
    m('trello', 'Trello', ['trello.com'], ['trello']),
    m('asana', 'Asana', ['asana.com'], ['asana']),
    m('jira', 'Jira', ['jira.com'], ['jira']),
    m('atlassian', 'Atlassian', ['atlassian.com', 'atlassian.net'], ['atlassian']),
    m('dropbox', 'Dropbox', ['dropbox.com'], ['dropbox']),
    // Google e Apple
    m('google', 'Google', ['google.com', 'accounts.google.com'], ['google']),
    m('googledrive', 'Google Drive', ['drive.google.com'], ['google drive', 'gdrive']),
    m('googlecloud', 'Google Cloud', ['console.cloud.google.com', 'cloud.google.com'], ['google cloud', 'gcp']),
    m('youtube', 'YouTube', ['youtube.com', 'youtu.be'], ['youtube']),
    m('googlechrome', 'Chrome', ['chrome.google.com'], ['chrome']),
    m('apple', 'Apple', ['apple.com', 'appleid.apple.com'], ['apple', 'apple id', 'appleid']),
    m('icloud', 'iCloud', ['icloud.com'], ['icloud']),
    m('applemusic', 'Apple Music', ['music.apple.com'], ['apple music']),
    m('samsung', 'Samsung', ['samsung.com'], ['samsung']),
    m('proton', 'Proton', ['proton.me', 'account.proton.me'], ['proton']),
    m('protonmail', 'Proton Mail', ['mail.proton.me', 'protonmail.com'], ['protonmail', 'proton mail']),
    // redes sociais e mensagens
    m('facebook', 'Facebook', ['facebook.com', 'fb.com', 'business.facebook.com'], ['facebook']),
    m('instagram', 'Instagram', ['instagram.com'], ['instagram']),
    m('x', 'X', ['x.com', 'twitter.com'], ['twitter']),
    m('tiktok', 'TikTok', ['tiktok.com'], ['tiktok', 'tik tok']),
    m('pinterest', 'Pinterest', ['pinterest.com'], ['pinterest']),
    m('snapchat', 'Snapchat', ['snapchat.com'], ['snapchat']),
    m('reddit', 'Reddit', ['reddit.com'], ['reddit']),
    m('telegram', 'Telegram', ['telegram.org', 'web.telegram.org', 't.me'], ['telegram']),
    m('whatsapp', 'WhatsApp', ['whatsapp.com', 'web.whatsapp.com'], ['whatsapp', 'whats app']),
    m('signal', 'Signal', ['signal.org'], ['signal']),
    m('discord', 'Discord', ['discord.com', 'discordapp.com'], ['discord']),
    m('twitch', 'Twitch', ['twitch.tv'], ['twitch']),
    m('threads', 'Threads', ['threads.net'], ['threads']),
    // entretenimento
    m('netflix', 'Netflix', ['netflix.com'], ['netflix']),
    m('spotify', 'Spotify', ['spotify.com'], ['spotify']),
    m('deezer', 'Deezer', ['deezer.com'], ['deezer']),
    m('soundcloud', 'SoundCloud', ['soundcloud.com'], ['soundcloud']),
    m('vimeo', 'Vimeo', ['vimeo.com'], ['vimeo']),
    m('hbomax', 'Max', ['max.com', 'hbomax.com'], ['hbo max', 'hbomax']),
    m('paramountplus', 'Paramount+', ['paramountplus.com'], ['paramount']),
    m('steam', 'Steam', ['steampowered.com', 'steamcommunity.com'], ['steam']),
    m('epicgames', 'Epic Games', ['epicgames.com'], ['epic games', 'epicgames']),
    m('playstation', 'PlayStation', ['playstation.com'], ['playstation', 'psn']),
    semLogo('xbox', 'Xbox', '107C10', ['xbox.com'], ['xbox']),
    semLogo('nintendo', 'Nintendo', 'E60012', ['nintendo.com'], ['nintendo']),
    // pagamentos, bancos e cripto
    m('paypal', 'PayPal', ['paypal.com'], ['paypal']),
    m('mercadopago', 'Mercado Pago', ['mercadopago.com.br', 'mercadopago.com'], ['mercado pago', 'mercadopago']),
    m('pagseguro', 'PagBank', ['pagseguro.uol.com.br', 'pagbank.com.br'], ['pagbank', 'pagseguro']),
    m('picpay', 'PicPay', ['picpay.com'], ['picpay']),
    m('nubank', 'Nubank', ['nubank.com.br'], ['nubank']),
    m('wise', 'Wise', ['wise.com'], ['wise']),
    m('revolut', 'Revolut', ['revolut.com'], ['revolut']),
    m('binance', 'Binance', ['binance.com'], ['binance']),
    m('coinbase', 'Coinbase', ['coinbase.com'], ['coinbase']),
    semLogo('itau', 'Itaú', 'EC7000', ['itau.com.br'], ['itau']),
    semLogo('bradesco', 'Bradesco', 'CC092F', ['bradesco.com.br'], ['bradesco']),
    semLogo('santander', 'Santander', 'EC0000', ['santander.com.br'], ['santander']),
    semLogo('caixa', 'Caixa', '005CA9', ['caixa.gov.br'], ['caixa economica', 'caixa econômica']),
    semLogo('bancodobrasil', 'Banco do Brasil', '0038A8', ['bb.com.br'], ['banco do brasil']),
    semLogo('inter', 'Inter', 'FF7A00', ['inter.co', 'bancointer.com.br'], ['banco inter']),
    semLogo('c6bank', 'C6 Bank', '242424', ['c6bank.com.br'], ['c6 bank', 'c6bank']),
    semLogo('sicredi', 'Sicredi', '3FA110', ['sicredi.com.br'], ['sicredi']),
    semLogo('sicoob', 'Sicoob', '003641', ['sicoob.com.br'], ['sicoob']),
    // compras, delivery e transporte
    semLogo('amazon', 'Amazon', 'FF9900', ['amazon.com', 'amazon.com.br'], ['amazon']),
    semLogo('mercadolivre', 'Mercado Livre', 'FFE600', ['mercadolivre.com.br', 'mercadolibre.com'], ['mercado livre', 'mercadolivre']),
    m('shopee', 'Shopee', ['shopee.com.br', 'shopee.com'], ['shopee']),
    m('aliexpress', 'AliExpress', ['aliexpress.com'], ['aliexpress']),
    m('ebay', 'eBay', ['ebay.com'], ['ebay']),
    semLogo('magalu', 'Magalu', '0086FF', ['magazineluiza.com.br', 'magalu.com'], ['magalu', 'magazine luiza']),
    semLogo('americanas', 'Americanas', 'E60014', ['americanas.com.br'], ['americanas']),
    m('ifood', 'iFood', ['ifood.com.br'], ['ifood']),
    m('uber', 'Uber', ['uber.com'], ['uber']),
    // telefonia
    m('vivo', 'Vivo', ['vivo.com.br'], ['vivo']),
    semLogo('claro', 'Claro', 'E4002B', ['claro.com.br'], ['claro']),
    semLogo('tim', 'TIM', '004691', ['tim.com.br'], []),
    semLogo('oi', 'Oi', 'FF7F00', ['oi.com.br'], []),
];

const pasta = process.argv[2];
if (!pasta) throw new Error('uso: gerar.ts <pasta do pacote simple-icons>');
const dados = JSON.parse(readFileSync(join(pasta, 'data/simple-icons.json'), 'utf8')) as Array<{ slug: string; hex: string }>;
const hexDe = new Map(dados.map((d) => [d.slug, d.hex]));
const rs = (t: string) => JSON.stringify(t);
const lista = (v: string[] = []) => `&[${v.map(rs).join(', ')}]`;
const linhas: string[] = [];
const faltou: string[] = [];
const ids = new Set<string>();
for (const c of CATALOGO) {
    if (ids.has(c.id)) throw new Error(`id repetido: ${c.id}`);
    ids.add(c.id);
    let caminho = '';
    let hex = c.hex ?? '';
    if (c.slug) {
        try {
            const svg = readFileSync(join(pasta, 'icons', `${c.slug}.svg`), 'utf8');
            caminho = /<path d="([^"]+)"/.exec(svg)?.[1] ?? '';
            hex = hex || hexDe.get(c.slug) || '';
        } catch { faltou.push(c.id); }
    }
    if (!hex) throw new Error(`sem cor para ${c.id}`);
    linhas.push(`    Marca { id: ${rs(c.id)}, nome: ${rs(c.nome)}, hex: ${rs(hex.toUpperCase())}, caminho: ${rs(caminho)}, hosts: ${lista(c.hosts)}, palavras: ${lista(c.palavras)} },`);
}
if (faltou.length) console.error('sem logo no simple-icons (ficam com a inicial):', faltou.join(', '));
const saida = `// GERADO por marcas/gerar.ts (não edite à mão): catálogo de marcas conhecidas. Logos: simple-icons (CC0-1.0), viewBox 24x24.
use crate::cofre::Marca;

pub static MARCAS: &[Marca] = &[
${linhas.join('\n')}
];
`;
writeFileSync(join(dirname(fileURLToPath(import.meta.url)), '../src/marcas.rs'), saida);
console.log(`${CATALOGO.length} marcas gravadas`);
