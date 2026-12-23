/**
 * Capturas do editor de cofre e dos sub-cofres (PNG) da tela em Rust, contra o ambiente de TESTE: login, painel, usuários do app e o cofre aberto com itens de exemplo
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
const SAIDA = process.env.CAPTURAS_DIR ?? "/tmp/claude-1000/capturas-sub";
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

await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`, 12000);
await b.js(`localStorage.setItem('loginhub.rs.token', JSON.stringify(${JSON.stringify(token)})); true`);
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

const nome = (n: string) => b.preencher('cf-nome', n);
await clica('novo-cofre'); await existe('cf-nome'); await nome('Sul Alimentos');
await b.js(`document.querySelector('.ed-ico[aria-label="Empresa"]').click(); document.querySelector('.ed-cor[aria-label="Verde"]').click()`);
await todas('editor-novo', undefined, [variantes[0]!, variantes[1]!, variantes[2]!]);
await clica('cf-salvar'); await b.esperar(`[...document.querySelectorAll('.chip-nome')].some((x) => x.innerText.trim() === 'Sul Alimentos')`);
for (const [n, ic, co] of [['NETWORK', 'Rede', 'Azul'], ['Financeiro', 'Banco', 'Âmbar']] as const) {
    await b.js(`[...document.querySelectorAll('.chip-linha')].find((l) => l.querySelector('.chip-nome').innerText.trim() === 'Sul Alimentos').querySelector('[aria-label="Novo sub-cofre"]').click()`);
    await existe('cf-nome'); await nome(n);
    await b.js(`document.querySelector('.ed-ico[aria-label="${ic}"]').click(); document.querySelector('.ed-cor[aria-label="${co}"]').click()`);
    await clica('cf-salvar'); await b.esperar(`[...document.querySelectorAll('.chip-nome')].some((x) => x.innerText.trim() === ${JSON.stringify(n)})`);
}
await b.js(`[...document.querySelectorAll('.chip-linha')].find((l) => l.querySelector('.chip-nome').innerText.trim() === 'Sul Alimentos').querySelector('.chip').click()`);
await todas('barra-subcofres', undefined, [variantes[0]!, variantes[1]!]);
confere('medidas', false, await b.js(`[...document.querySelectorAll('.cofre-lateral .nav > *')].map((l) => { const r = l.getBoundingClientRect(); const cs = getComputedStyle(l); return [l.className, l.innerText.trim().slice(0, 12), Math.round(r.top), Math.round(r.height), cs.marginTop, cs.marginBottom, cs.paddingTop].join('|'); })`));
await b.js(`[...document.querySelectorAll('.chip-linha')].find((l) => l.querySelector('.chip-nome').innerText.trim() === 'NETWORK').querySelector('[aria-label="Editar o cofre"]').click()`);
await existe('cf-pai');
await todas('editor-subcofre', undefined, [variantes[0]!, variantes[1]!, variantes[2]!]);
console.log(JSON.stringify(resultados));
process.exit(0);
