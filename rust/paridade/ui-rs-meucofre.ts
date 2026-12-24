/**
 * `/meu-cofre` da tela em Rust: entrada de quem é usuário de um app com o cofre liberado (e-mail e senha), a aba "Organização", a entrada
 * do master, o cofre pessoal (criar, kit, item) e sair. Contra o ambiente de TESTE.
 *
 *   node --experimental-strip-types ui-rs-meucofre.ts <porta DevTools> <endereço da tela> <chave master> <marca>
 */
import { execFileSync } from 'node:child_process';
import { abrir } from './cdp.ts';
import { BANCO, semear } from './semente.ts';
import { createHmac } from 'node:crypto';
const b32 = (s: string) => { const A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'; let bits = ''; for (const c of s.replace(/=+$/, '').toUpperCase()) bits += A.indexOf(c).toString(2).padStart(5, '0'); const o: number[] = []; for (let i = 0; i + 8 <= bits.length; i += 8) o.push(parseInt(bits.slice(i, i + 8), 2)); return Buffer.from(o); };
const totp = (segredo: string) => { const t = Buffer.alloc(8); t.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30000))); const h = createHmac('sha1', b32(segredo)).update(t).digest(); const o = h[h.length - 1]! & 15; return String((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000).padStart(6, '0'); };
const dorme = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** O app exige o código por e-mail (sem SMTP no teste): a conta ganha o autenticador (TOTP) pela API, como no primeiro acesso. */
async function ativar2fa(api: string, ip: string, email: string, senha: string, appId: string, usuarioId: string, sql: (q: string) => string) {
    sql(`insert into usuarios_2fa (usuario_id, ativo, obrigatorio) values (${Number(usuarioId)}, false, true) on conflict (usuario_id) do update set obrigatorio = true`);
    const cab = { 'content-type': 'application/json', 'x-real-ip': ip };
    const l = (await (await fetch(`${api}/auth/login`, { method: 'POST', headers: cab, body: JSON.stringify({ email, password: senha, app_id: appId }) })).json()) as any;
    const s = (await (await fetch(`${api}/auth/2fa/setup`, { method: 'POST', headers: { ...cab, authorization: `Bearer ${l.setupToken}` }, body: '{}' })).json()) as any;
    const v = await fetch(`${api}/auth/2fa/verify-setup`, { method: 'POST', headers: { ...cab, authorization: `Bearer ${l.setupToken}` }, body: JSON.stringify({ codigo: totp(s.secret) }) });
    return { segredo: s.secret as string, ok: v.status < 300 };
}


const [portaCdp, tela, chave, marca] = process.argv.slice(2) as [string, string, string, string];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
process.on('uncaughtException', (e) => { resultados.push(['exceção no roteiro', false, String(e)]); console.log(JSON.stringify(resultados)); process.exit(0); });
const sql = (q: string) => execFileSync('docker', ['exec', 'server_db_postgres', 'psql', '-U', 'admin_root', '-d', BANCO, '-At', '-c', q]).toString().trim();
const API = 'http://127.0.0.1:3015/api';
const IP = `10.249.${Number(marca) % 200}.1`;
const cab = { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': IP };
const PALAVRA = `Palavra-${marca}-do-usuario-rust`;

const apps = await semear(tela, chave);
const app = apps[0];
await fetch(`${API}/admin/apps/${app.id}`, { method: 'PUT', headers: cab, body: JSON.stringify({ cofre_liberado: true }) });
const email = `rsteste-mc-${marca}@exemplo.invalid`;
const senha = `Mc-${marca}-Rust-9`;
const convite = (await (await fetch(`${API}/admin/users`, { method: 'POST', headers: cab, body: JSON.stringify({ app_id: Number(app.id), email, name: 'Rsteste Meu Cofre', role: 'user' }) })).json()) as any;
const def = await fetch(`${API}/auth/setup-password`, { method: 'POST', headers: cab, body: JSON.stringify({ token: convite.magicLinkToken, novaSenha: senha }) });
confere('o usuário do app (cofre liberado) existe com senha', def.status < 300, await def.text());
const a2 = await ativar2fa(API, IP, email, senha, String(app.id), sql(`select id from usuarios where email = '${email}'`), sql);
confere('a conta ganha o autenticador (o app exige o 2º fator)', a2.ok, a2);

const b = await abrir(portaCdp);
const texto = () => b.js('document.body.innerText') as Promise<string>;
const clica = (id: string) => b.js(`(() => { const x = document.getElementById(${JSON.stringify(id)}); if (!x) return false; x.click(); return true; })()`);
const existe = (id: string, ms = 10000) => b.esperar(`!!document.getElementById(${JSON.stringify(id)})`, ms);
const LENTO = 60000;
const irMeu = async () => { await b.ir(`${tela}/meu-cofre`); await new Promise((r) => setTimeout(r, 600)); };

await b.ir(`${tela}/login`);
await existe('email');
await b.js(`localStorage.clear(); true`);
await irMeu();
confere('sem sessão, /meu-cofre mostra a entrada com as abas', await existe('meu-cofre-login') && (await texto()).includes('Organização') && (await texto()).includes('Cofre'), await texto());
await clica('aba-org');
confere('a aba "Organização" leva ao /login', await b.esperar(`location.pathname === '/login'`), await b.js('location.href'));
await irMeu();
await clica('mc-master');
confere('"Entrar como master" abre a entrada do master', await existe('master-form'), await texto());
await b.preencher('master-chave', 'chave-errada');
await b.js(`document.getElementById('master-entrar').click()`);
confere('Master Key errada: erro', await b.esperar(`!!document.querySelector('#master-form .erro')`), await texto());
await clica('mc-master');

await b.preencher('mc-email', email);
await b.preencher('mc-senha', 'senha-errada');
await clica('mc-entrar');
confere('senha errada: "E-mail ou senha incorretos."', await b.esperar(`document.body.innerText.includes('E-mail ou senha incorretos')`), await texto());
await b.preencher('mc-senha', senha);
await clica('mc-entrar');
confere('senha certa: a conta com 2FA pede o código', await existe('codigo', 15000), await texto());
await dorme(31000);
await b.preencher('codigo', totp(a2.segredo));
await b.js(`document.querySelector('form button[type=submit]').click()`);
confere('com o código certo o usuário chega ao cofre (ainda sem cofre: criar)', await existe('cofre-criar', 15000), await texto());
await b.preencher('pp', PALAVRA);
await b.preencher('pp2', PALAVRA);
await clica('cofre-criar-ok');
confere('o kit é mostrado', await existe('kit-texto', LENTO), await texto());
await b.js(`(() => { const c = document.getElementById('kit-guardei'); c.checked = true; c.dispatchEvent(new Event('change', { bubbles: true })); })()`);
await new Promise((r) => setTimeout(r, 400));
await clica('kit-continuar');
confere('o cofre pessoal abre, com o botão de sair', await existe('novo-item') && (await b.js(`document.getElementById('cofre-mais').click(); true`)) && (await texto()).includes('Sair da conta'), await texto());
await b.js(`document.getElementById('cofre-mais').click()`);
await clica('novo-item');
await clica('novo-login');
await existe('form-item');
await b.preencher('f-titulo', 'Item do usuário');
await b.preencher('f-senha', 'segredo-do-usuario');
await clica('f-salvar');
confere('o item é salvo no cofre do usuário', await b.esperar(`document.body.innerText.includes('Item do usuário')`), await texto());
const sessaoDoUsuario = (await b.js(`localStorage.getItem('loginhub.rs.token')`)) as string;
// compartilhar: o usuário já tem o par de chaves (gerado ao abrir) e vê o próprio código
await b.js(`[...document.querySelectorAll('.chip')].find((x) => x.innerText.includes('Geral')).click()`);
await clica('cofre-compartilhar');
confere('a folha de compartilhar mostra o código de verificação do usuário (par X25519 criado no navegador)', await b.esperar(`/([A-Z2-7]{4}-){4}[A-Z2-7]{4}/.test(document.getElementById('meu-codigo')?.innerText ?? '')`, 15000), await texto());
await b.js(`document.querySelector('[aria-label=Fechar]').click()`);
await b.js(`document.getElementById('cofre-mais').click()`);
await b.js(`[...document.querySelectorAll('.item-botao')].find((x) => x.innerText.includes('Sair da conta')).click()`);
confere('"Sair da conta" volta para a entrada', await existe('meu-cofre-login'), await texto());
await irMeu();
confere('depois de sair, a sessão não volta sozinha', await existe('meu-cofre-login'), await texto());

// ---- assinante/usuário de app só tem o cofre: nenhuma tela de administração abre, nem pisca
await b.cmd('Page.enable');
await b.cmd('Page.addScriptToEvaluateOnNewDocument', { source: `window.__menuAdmin = false; new MutationObserver(() => { if (document.querySelector('.casca, .lateral .marca-lateral, .cofre-lateral a[href="/dashboard"]')) window.__menuAdmin = true; }).observe(document, { childList: true, subtree: true });` });
const comSessao = (t: string) => b.js(`localStorage.setItem('loginhub.rs.token', ${JSON.stringify(t)}); localStorage.removeItem('loginhub.rs.master'); true`);
await comSessao(sessaoDoUsuario);
for (const rota of ['/dashboard', '/apps/new', `/apps/${app.id}/users`, `/apps/${app.id}/vendas`, '/seguranca']) {
    await b.ir(`${tela}${rota}`);
    confere(`usuário comum em ${rota.replace(String(app.id), ':id')}: vai para o próprio cofre, sem o menu de admin`, (await b.esperar(`location.pathname === '/meu-cofre' && !!document.querySelector('.meu-cofre')`, 12000)) && (await b.js(`window.__menuAdmin`)) === false, await b.js(`JSON.stringify([location.pathname, window.__menuAdmin, document.body.innerText.slice(0, 200)])`));
}
await b.ir(`${tela}/cofre`);
confere('usuário comum em /cofre (o do painel): vai para o próprio cofre', await b.esperar(`location.pathname === '/meu-cofre' && !!document.querySelector('.meu-cofre')`, 12000), await b.js('location.href'));
const adm = await Promise.all(['/admin/apps', '/admin/eu', '/admin/users', '/admin/categorias', `/admin/apps/${app.id}/users`, `/admin/apps/${app.id}/vendas`].map(async (r) => (await fetch(`${API}${r}`, { headers: { authorization: `Bearer ${JSON.parse(sessaoDoUsuario)}`, 'x-real-ip': IP } })).status));
confere('a API recusa (403) as rotas de admin com essa sessão', adm.every((x) => x === 403), adm);
await fetch(`${API}/admin/apps/${app.id}`, { method: 'PUT', headers: cab, body: JSON.stringify({ cofre_liberado: false }) });
await b.ir(`${tela}/dashboard`);
confere('app sem o cofre liberado: a pessoa vê o aviso, não o painel', await b.esperar(`location.pathname === '/meu-cofre' && document.body.innerText.includes('não está liberado')`, 12000), await texto());
await fetch(`${API}/admin/apps/${app.id}`, { method: 'PUT', headers: cab, body: JSON.stringify({ cofre_liberado: true }) });
await comSessao(JSON.stringify('sessao-que-nao-existe'));
await b.ir(`${tela}/dashboard`);
confere('sessão inválida volta ao login', await b.esperar(`location.pathname === '/login'`, 12000), await b.js('location.href'));
const mestre = ((await (await fetch(`${API}/auth/login`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-real-ip': IP }, body: JSON.stringify({ email: 'master@infra.local', password: chave }) })).json()) as any).token as string;
await comSessao(JSON.stringify(mestre));
await b.ir(`${tela}/dashboard`);
confere('o master continua com o painel completo', await b.esperar(`location.pathname === '/dashboard' && document.querySelector('.lateral')?.innerText.includes('Aplicativos')`, 12000), await texto());
await b.js(`localStorage.clear(); true`);
console.log(JSON.stringify(resultados));
process.exit(0);
