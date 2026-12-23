/**
 * Capturas de tela (PNG) da tela em Rust, contra o ambiente de TESTE: login, painel, usuários do app e o cofre aberto com itens de exemplo
 * (fictícios), em desktop (1440x900) e celular (390x844), claro e escuro. Só ajuda a olhar o visual; não confere nada.
 * Saída: /tmp/claude-1000/capturas/*.png
 *
 *   node --experimental-strip-types capturas.ts <porta DevTools> <endereço da tela> <chave master> <marca>
 */
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { abrir } from './cdp.ts';
import { BANCO, semear } from './semente.ts';

const [portaCdp, tela, chave, marca] = process.argv.slice(2) as [string, string, string, string];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
process.on('uncaughtException', (e) => { resultados.push(['exceção no roteiro', false, String(e)]); console.log(JSON.stringify(resultados)); process.exit(0); });
const sql = (q: string) => execFileSync('docker', ['exec', 'server_db_postgres', 'psql', '-U', 'admin_root', '-d', BANCO, '-At', '-c', q]).toString().trim();
const SAIDA = process.env.CAPTURAS_DIR ?? '/tmp/claude-1000/capturas';
mkdirSync(SAIDA, { recursive: true });
const API = 'http://127.0.0.1:3015/api';
const IP = `10.254.${Number(marca) % 200}.1`;
const PALAVRA = `Palavra-${marca}-das-capturas`;

for (const t of ['cofre_anexos', 'cofre_envios', 'cofre_entradas', 'cofre_membros', 'cofre_itens', 'cofre_aparelhos', 'cofre_aparelho_pedidos', 'cofre_digitais', 'cofre_chaves_pessoa', 'cofre_cofres', 'cofre_contas']) sql(`DELETE FROM ${t}`);
const apps = await semear(tela, chave);
const entrar = await fetch(`${API}/auth/login`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-real-ip': IP }, body: JSON.stringify({ email: 'master@infra.local', password: chave }) });
const token = ((await entrar.json()) as any).token as string;

const b = await abrir(portaCdp);
await b.cmd('Page.enable');
const tamanho = (w: number, h: number, movel: boolean) => b.cmd('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: movel });
const tema = (escuro: boolean) => b.cmd('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: escuro ? 'dark' : 'light' }] });
const foto = async (nome: string) => {
    await new Promise((r) => setTimeout(r, 450));
    const r = await b.cmd('Page.captureScreenshot', { format: 'png' });
    writeFileSync(`${SAIDA}/${nome}.png`, Buffer.from(r.data, 'base64'));
};
const variantes: Array<[string, number, number, boolean, boolean]> = [
    ['desktop-claro', 1440, 900, false, false], ['desktop-escuro', 1440, 900, false, true],
    ['celular-claro', 390, 844, true, false], ['celular-escuro', 390, 844, true, true],
];
const todas = async (nome: string, prepara?: () => Promise<unknown>, quais = variantes) => {
    for (const [sufixo, w, h, movel, escuro] of quais) { await tamanho(w, h, movel); await tema(escuro); if (prepara) await prepara(); await foto(`${nome}-${sufixo}`); }
};
const clica = (id: string) => b.js(`(() => { const x = document.getElementById(${JSON.stringify(id)}); if (!x) return false; x.click(); return true; })()`);
const clicaTexto = (sel: string, texto: string) => b.js(`(() => { const x = [...document.querySelectorAll(${JSON.stringify(sel)})].find((e) => e.innerText.includes(${JSON.stringify(texto)})); if (!x) return false; x.click(); return true; })()`);
const existe = (id: string, ms = 8000) => b.esperar(`!!document.getElementById(${JSON.stringify(id)})`, ms);
const LENTO = 60000;

// ---- login (sem sessão)
await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`, 12000);
await b.js(`localStorage.clear(); true`);
await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`, 12000);
await todas('login');

// ---- enrolar 2FA sem passe (página pública)
await b.ir(`${tela}/enrolar-2fa`);
await b.esperar(`document.body.innerText.includes('Link inválido')`, 8000);
await todas('publica-enrolar', undefined, [variantes[0]!, variantes[3]!]);

// ---- painel
await b.js(`localStorage.setItem('loginhub.rs.token', JSON.stringify(${JSON.stringify(token)})); true`);
await b.ir(`${tela}/dashboard`);
confere('painel carrega', await b.esperar(`document.querySelectorAll('.linha-app').length > 3`, 12000), await b.js('document.body.innerText'));
await todas('painel');

// ---- usuários do app
const alvo = apps.find((a: any) => a.id === 3) ?? apps[2];
for (const [i, n] of ['Ana Souza', 'Bruno Lima', 'Carla Dias', 'Diego Rocha'].entries()) {
    await fetch(`${tela}/api/admin/users`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': `10.254.9.${i + 1}` }, body: JSON.stringify({ app_id: String(alvo.id), nome: n, email: `${n.split(' ')[0]!.toLowerCase()}@exemplo.invalid`, role: i === 0 ? 'admin' : 'user' }) });
}
await b.ir(`${tela}/apps/${alvo.id}/users`);
await b.esperar(`document.querySelectorAll('.linha-user').length > 1`, 12000);
await todas('usuarios');

// ---- cofre
await b.ir(`${tela}/cofre`);
await tamanho(1440, 900, false); await tema(false);
confere('sem cofre: tela de criar', await existe('cofre-criar', 12000), await b.js('document.body.innerText'));
await todas('cofre-criar', undefined, [variantes[0]!, variantes[3]!]);
await tamanho(1440, 900, false); await tema(false);
await b.preencher('pp', PALAVRA);
await b.preencher('pp2', PALAVRA);
await clica('cofre-criar-ok');
await existe('kit-texto', LENTO);
await todas('cofre-kit', undefined, [variantes[0]!]);
await b.js(`(() => { const c = document.getElementById('kit-guardei'); c.checked = true; c.dispatchEvent(new Event('change', { bubbles: true })); })()`);
await clica('kit-continuar');
await existe('novo-item', 12000);
await todas('cofre-vazio', undefined, [variantes[0]!, variantes[2]!]);
await tamanho(1440, 900, false); await tema(false);

const logins: Array<[string, string, string, string, string]> = [
    ['GitHub', 'ana@exemplo.com', 'https://github.com/login', 'JBSWY3DPEHPK3PXP', 'Conta pessoal'],
    ['Netflix', 'familia@exemplo.com', 'https://netflix.com', '', ''],
    ['Banco do Brasil', 'ana.souza', 'https://bb.com.br', '', 'Agência 1234'],
    ['Gmail', 'ana.souza@gmail.com', 'https://mail.google.com', 'GEZDGNBVGY3TQOJQ', ''],
    ['AWS Console', 'admin-aws', 'https://console.aws.amazon.com', '', ''],
    ['AnyDesk', 'ana.souza@gmail.com', '', '', 'Acesso remoto do escritório'],
    ['Outlook', 'ana.souza@outlook.com', 'https://outlook.live.com', '', ''],
];
for (const [titulo, usuario, url, totp, notas] of logins) {
    await clica('novo-item'); await clica('novo-login'); await existe('form-item');
    await b.preencher('f-titulo', titulo); await b.preencher('f-usuario', usuario); await clica('f-gerar');
    if (url) await b.preencher('f-url', url);
    if (totp) await b.preencher('f-totp', totp);
    if (notas) await b.preencher('f-notas', notas);
    await clica('f-salvar');
    await b.esperar(`[...document.querySelectorAll('#cofre-itens .item-botao')].some((x) => x.innerText.includes(${JSON.stringify(titulo)}))`, 8000);
}
await clica('novo-item'); await clica('novo-cartao'); await existe('form-item');
await b.preencher('f-titulo', 'Cartão Nubank'); await b.preencher('f-titular', 'ANA SOUZA'); await b.preencher('f-numero', '4111111111111111'); await b.preencher('f-validade', '1230'); await clica('f-salvar');
await b.esperar(`document.body.innerText.includes('Visa')`, 8000);
await clica('novo-item'); await clica('novo-documento'); await existe('form-item');
await b.preencher('f-titulo', 'CNH'); await b.preencher('f-dnome', 'Ana Souza'); await b.preencher('f-dnumero', '12345678900'); await clica('f-salvar');
await b.esperar(`[...document.querySelectorAll('#cofre-itens .item-botao')].some((x) => x.innerText.includes('CNH'))`, 8000);
confere('itens criados', (await b.js(`document.querySelectorAll('#cofre-itens .item-botao').length`)) === 9, await b.js('document.body.innerText'));

await todas('cofre-lista');
await tamanho(1440, 900, false); await tema(false); await clica('cofres-ordenar'); await foto('cofre-ordenar-desktop-claro'); await clica('cofres-ordenar');
// detalhe do item com 2FA ao vivo
await clicaTexto('#cofre-itens .item-botao', 'GitHub');
await b.esperar(`!!document.querySelector('.detalhe')`);
await todas('cofre-detalhe');
// campos revelados (celular: o detalhe cobre a lista)
await b.js(`[...document.querySelectorAll('.detalhe button')].find((x) => x.innerText === 'Mostrar')?.click()`);
await todas('cofre-detalhe-senha', undefined, [variantes[0]!, variantes[2]!]);
// folha de editar
await b.js(`[...document.querySelectorAll('.detalhe button')].find((x) => x.innerText === 'Editar')?.click()`);
await existe('form-item');
await todas('cofre-editar', undefined, [variantes[0]!, variantes[1]!, variantes[2]!]);
await b.js(`document.querySelector('.folha [aria-label=Fechar]')?.click()`);
// menu Mais
await tamanho(1440, 900, false); await tema(false);
await clica('cofre-mais');
await todas('cofre-mais', undefined, [variantes[0]!, variantes[2]!]);
await clica('cofre-mais');
// cartão selecionado
await clicaTexto('#cofre-itens .item-botao', 'Cartão Nubank');
await b.esperar(`!!document.querySelector('.detalhe')`);
await todas('cofre-cartao', undefined, [variantes[0]!]);
// trancado e /meu-cofre (entrada de usuário)
await clica('cofre-trancar');
await existe('cofre-trancado', 8000);
await todas('cofre-trancado', undefined, [variantes[0]!, variantes[3]!]);
await b.ir(`${tela}/meu-cofre`);
await existe('meu-cofre-login', 12000);
await todas('meu-cofre-entrada', undefined, [variantes[0]!, variantes[2]!]);
resultados.push(['capturas salvas em ' + SAIDA, true]);
console.log(JSON.stringify(resultados));
b.fechar();
