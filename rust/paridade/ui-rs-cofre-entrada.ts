/**
 * `/cofre/entrada` da tela em Rust: o app manda o usuário com um passe. Cadastro (guardar a chave de entrada no cofre), entrada (o cofre assina
 * e o hub aceita a assinatura), entrada pelo login guardado num item, sem sessão e passe inválido. O cofre do master é criado pelo `cripto.ts`
 * (esbuild + @noble em NOBLE_PATH, ver ui-rs-cofre.ts). Contra o ambiente de TESTE.
 *
 *   node --experimental-strip-types ui-rs-cofre-entrada.ts <porta DevTools> <endereço da tela> <chave master> <marca>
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
// O app volta ao hub só por https e dentro do domínio do rp: o app de teste mora num nome falso e o Fetch do DevTools atende os dois hosts
// (o do hub repassa à tela de teste; o do app devolve uma página vazia). Nada sai da máquina.
const HOST = 'loginhub.astralwavelabel.com';
const ORIGEM = `https://${HOST}`;
const APPHOST = 'app-rsteste.astralwavelabel.com';
const LOCAL = 'http://127.0.0.1:3018';
const IP = `10.248.${Number(marca) % 200}.1`;
const cabM = { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': IP };
const PALAVRA = `Palavra-${marca}-da-entrada-rust`;
for (const t of ['cofre_entradas', 'cofre_itens', 'cofre_cofres', 'cofre_contas', 'cofre_chaves_pessoa']) sql(`DELETE FROM ${t}`);

const NOBLE = process.env.NOBLE_PATH ?? '/tmp/claude-1000/noble/node_modules';
const REPO = new URL('../../', import.meta.url).pathname;
execFileSync(`${REPO}node_modules/.bin/esbuild`, [`${REPO}rust/paridade/cofre-ponte.ts`, '--bundle', '--platform=node', '--format=esm', `--outfile=/tmp/lh-cofre-ponte-e${marca}.mjs`, '--log-level=error'], { env: { ...process.env, NODE_PATH: NOBLE } });
const TS: any = await import(`/tmp/lh-cofre-ponte-e${marca}.mjs`);

const apps = await semear(tela, chave);
const app = apps[0];
sql(`UPDATE aplicativos SET cofre_liberado = true, usa_login_hub = true, platform_url = 'https://${APPHOST}', webauthn_rp_id = 'astralwavelabel.com' WHERE id = ${Number(app.id)}`);
const email = `rsteste-en-${marca}@exemplo.invalid`;
const senha = `En-${marca}-Rust-9`;
const convite = (await (await fetch(`${API}/admin/users`, { method: 'POST', headers: cabM, body: JSON.stringify({ app_id: Number(app.id), email, name: 'Rsteste Entrada', role: 'user' }) })).json()) as any;
await fetch(`${API}/auth/setup-password`, { method: 'POST', headers: cabM, body: JSON.stringify({ token: convite.magicLinkToken, novaSenha: senha }) });
const a2 = await ativar2fa(API, IP, email, senha, String(app.id), sql(`select id from usuarios where email = '${email}'`), sql);
await dorme(31000);
const desafio = (await (await fetch(`${API}/auth/login`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-real-ip': IP }, body: JSON.stringify({ email, password: senha, app_id: String(app.id) }) })).json()) as any;
const entrouApp = (await (await fetch(`${API}/auth/2fa/verify`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-real-ip': IP }, body: JSON.stringify({ challengeToken: desafio.challengeToken, codigo: totp(a2.segredo) }) })).json()) as any;
confere('o usuário do app entra pela API', !!entrouApp.token, entrouApp);
const passeCadastro = async () => ((await (await fetch(`${API}/auth/cofre-entrada/registro/opcoes`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${entrouApp.token}`, 'x-real-ip': IP }, body: '{}' })).json()) as any).passe as string;
const passeEntrada = async () => ((await (await fetch(`${API}/auth/cofre-entrada/login/opcoes`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-real-ip': IP }, body: JSON.stringify({ app_id: String(app.id) }) })).json()) as any).passe as string;

// cofre do master criado pelo TypeScript (com um item de login do app, para o "entrar pelo login guardado")
const tm = ((await (await fetch(`${API}/auth/login`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-real-ip': IP }, body: JSON.stringify({ email: 'master@infra.local', password: chave }) })).json()) as any).token as string;
const cab = { 'content-type': 'application/json', authorization: `Bearer ${tm}`, 'x-real-ip': IP };
{
    const e = (await (await fetch(`${API}/cofre`, { headers: cab })).json()) as any;
    const kdf = TS.novosParametrosKdf();
    const conta = TS.novaChave();
    const kit = TS.novoKit();
    await fetch(`${API}/cofre/conta`, { method: 'POST', headers: cab, body: JSON.stringify({ kdf, chave_por_senha: TS.cifrar(await TS.chaveMestraDe(PALAVRA, kdf), conta, TS.adContaSenha(e.dono)), chave_por_kit: TS.cifrar(TS.chaveDoKit(kit.bytes), conta, TS.adContaKit(e.dono)) }) });
    const idCofre = '00000000-0000-4000-8000-0000000000e1';
    const chaveCofre = TS.novaChave();
    await fetch(`${API}/cofre/cofres/${idCofre}`, { method: 'PUT', headers: cab, body: JSON.stringify({ dados: TS.cifrarJson(conta, { nome: 'Geral', chave: TS.b64(chaveCofre), ordem: 0 }, TS.adCofre(e.dono, idCofre)) }) });
    const idItem = '00000000-0000-4000-8000-0000000000e2';
    await fetch(`${API}/cofre/itens/${idItem}`, { method: 'PUT', headers: cab, body: JSON.stringify({ cofre_id: idCofre, dados: TS.cifrarJson(chaveCofre, { titulo: 'Login do app', usuario: email, senha, url: `https://${APPHOST}`, totp: a2.segredo, notas: '' }, TS.adItem(idCofre, idItem)) }) });
}

const b = await abrir(portaCdp);
b.aoEvento(async ({ method, params }) => {
    if (method !== 'Fetch.requestPaused') return;
    const { requestId, request } = params;
    try {
        const u = new URL(request.url);
        if (u.host === APPHOST) { await b.cmd('Fetch.fulfillRequest', { requestId, responseCode: 200, responseHeaders: [{ name: 'content-type', value: 'text/html' }], body: Buffer.from('<!doctype html><title>app de teste</title>').toString('base64') }); return; }
        if (u.host !== HOST) throw new Error(`host inesperado ${u.host}`);
        const h: Record<string, string> = {};
        for (const k of ['content-type', 'authorization', 'x-api-key']) { const v = request.headers[k] ?? request.headers[k.replace(/(^|-)./g, (c: string) => c.toUpperCase())]; if (v) h[k] = v; }
        h['x-real-ip'] = IP;
        const r = await fetch(`${LOCAL}${u.pathname}${u.search}`, { method: request.method, headers: h, body: ['GET', 'HEAD'].includes(request.method) ? undefined : (request.postData ?? '') });
        const corpo = Buffer.from(await r.arrayBuffer());
        const saida = [...r.headers.entries()].filter(([k]) => !['content-encoding', 'content-length', 'transfer-encoding', 'connection'].includes(k)).map(([name, value]) => ({ name, value }));
        await b.cmd('Fetch.fulfillRequest', { requestId, responseCode: r.status, responseHeaders: saida, body: corpo.toString('base64') });
    } catch (e) {
        await b.cmd('Fetch.failRequest', { requestId, errorReason: 'Failed' });
        resultados.push([`falha ao atender ${request?.url}`, false, String(e)]);
    }
});
await b.cmd('Fetch.enable', { patterns: [{ urlPattern: `${ORIGEM}/*`, requestStage: 'Request' }, { urlPattern: `https://${APPHOST}/*`, requestStage: 'Request' }] });
const texto = () => b.js('document.body.innerText') as Promise<string>;
const clica = (id: string) => b.js(`(() => { const x = document.getElementById(${JSON.stringify(id)}); if (!x) return false; x.click(); return true; })()`);
const existe = (id: string, ms = 10000) => b.esperar(`!!document.getElementById(${JSON.stringify(id)})`, ms);
const LENTO = 60000;
const verifica = async (hash: string) => {
    const p = new URLSearchParams(hash.replace(/^#/, ''));
    const r = await fetch(`${API}/auth/cofre-entrada/login/verificar`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-real-ip': IP }, body: JSON.stringify({ app_id: String(app.id), passe: p.get('cofre-passe'), entrada_id: p.get('cofre-entrada'), assinatura: p.get('cofre-assinatura') }) });
    return { status: r.status, corpo: (await r.json().catch(() => ({}))) as any };
};
const abrirCofre = async () => { await existe('entrada-abrir-senha', 15000); await b.preencher('ent-pp', PALAVRA); await clica('entrada-abrir-senha'); };

await b.ir(`${ORIGEM}/login`);
await existe('email');
await b.js(`localStorage.clear(); true`);
await b.ir(`${ORIGEM}/cofre/entrada?passe=qualquer`);
confere('sem sessão: oferece entrar no LoginHUB', await existe('entrada-hub', 12000), await texto());
await clica('entrada-hub');
confere('o botão leva ao /meu-cofre com o caminho de volta', await b.esperar(`location.pathname === '/meu-cofre' && location.search.includes('volta=')`), await b.js('location.href'));
await b.js(`localStorage.setItem('loginhub.rs.token', JSON.stringify(${JSON.stringify(tm)})); true`);
await b.ir(`${ORIGEM}/cofre/entrada`);
confere('sem passe no link: erro claro', await existe('entrada-erro', 12000), await texto());
await b.ir(`${ORIGEM}/cofre/entrada?passe=passe-invalido`);
confere('passe inválido: o pedido não vale mais', await existe('entrada-erro', 12000), await texto());

// ---- cadastro
await b.ir(`${ORIGEM}/cofre/entrada?passe=${encodeURIComponent(await passeCadastro())}`);
confere('o cadastro pede para abrir o cofre', await existe('entrada-abrir-senha', 12000) && (await texto()).includes('Guardar a entrada do'), await texto());
await abrirCofre();
confere('cofre aberto: mostra a conta e o botão "Guardar no cofre"', await existe('entrada-guardar', LENTO) && (await texto()).includes(email), await texto());
await clica('entrada-guardar');
confere('guardar devolve o usuário ao app com #cofre-entrada=guardada', await b.esperar(`location.hash.includes('cofre-entrada=guardada')`, 15000), await b.js('location.href'));
confere('a chave de entrada está no hub e o item no cofre (cifrado)', sql('SELECT count(*) FROM cofre_entradas') === '1' && sql('SELECT count(*) FROM cofre_itens') === '2', `${sql('SELECT count(*) FROM cofre_entradas')} / ${sql('SELECT count(*) FROM cofre_itens')}`);

// ---- entrar com a chave guardada
await b.ir(`${ORIGEM}/cofre/entrada?passe=${encodeURIComponent(await passeEntrada())}`);
await abrirCofre();
confere('com a entrada guardada, o botão "Entrar como <conta>" aparece', await b.esperar(`!!document.querySelector('.entrar-como')`, LENTO), await texto());
await b.js(`document.querySelector('.entrar-como').click()`);
confere('o cofre devolve ao app em /entrar com passe, entrada e assinatura', await b.esperar(`location.pathname === '/entrar' && location.hash.includes('cofre-assinatura=')`, 15000), await b.js('location.href'));
const h1 = (await b.js('location.hash')) as string;
const v1 = await verifica(h1);
confere('o hub aceita a assinatura Ed25519 feita no navegador (200 com sessão)', v1.status === 200 && !!v1.corpo.token, v1);

// ---- entrar pelo login guardado num item (sem chave de entrada ainda)
sql('DELETE FROM cofre_entradas');
sql(`DELETE FROM cofre_itens WHERE id <> '00000000-0000-4000-8000-0000000000e2'`);
await dorme(31000);
await b.ir(`${ORIGEM}/cofre/entrada?passe=${encodeURIComponent(await passeEntrada())}`);
await abrirCofre();
confere('sem chave de entrada, o cofre oferece o login guardado do app', await b.esperar(`!!document.querySelector('.entrar-item')`, LENTO), await texto());
await b.js(`document.querySelector('.entrar-item').click()`);
confere('entrar pelo item: devolve ao app já assinado', await b.esperar(`location.pathname === '/entrar' && location.hash.includes('cofre-assinatura=')`, 20000), `${await b.js('location.href')} ${await texto()}`);
const v2 = await verifica((await b.js('location.hash')) as string);
confere('o hub aceita a entrada feita pelo login do item (e a chave nova ficou guardada)', v2.status === 200 && !!v2.corpo.token && sql('SELECT count(*) FROM cofre_entradas') === '1', v2);
console.log(JSON.stringify(resultados));
process.exit(0);
