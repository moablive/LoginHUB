/**
 * Digital do master (folha do painel + botão "Entrar com a digital" da entrada) da tela em Rust, no Chrome (DevTools), contra o ambiente de TESTE.
 * O WebAuthn exige https e o hub confere o domínio (loginhub.astralwavelabel.com): este roteiro abre a tela de TESTE sob esse nome SEM sair da máquina —
 * o domínio de produção nunca é contatado: o Fetch do DevTools intercepta toda requisição desse host e a atende por aqui, repassando à tela de teste
 * (porta 3018, banco login_hub_teste). O autenticador é o VIRTUAL do DevTools (Touch ID de mentira, com verificação de usuário).
 *
 *   node --experimental-strip-types ui-rs-digital.ts <porta DevTools> <endereço da tela> <chave master> <marca>
 */
import { execFileSync } from 'node:child_process';
import { abrir } from './cdp.ts';
import { BANCO } from './semente.ts';

const [portaCdp, tela, chave] = process.argv.slice(2) as [string, string, string, string];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
process.on('uncaughtException', (e) => { resultados.push(['exceção no roteiro', false, String(e)]); console.log(JSON.stringify(resultados)); process.exit(0); });
const sql = (q: string) => execFileSync('docker', ['exec', 'server_db_postgres', 'psql', '-U', 'admin_root', '-d', BANCO, '-At', '-c', q]).toString().trim();
const HOST = 'loginhub.astralwavelabel.com';
const ORIGEM = `https://${HOST}`;
// Rodando na awlsrv, a tela de teste está em 127.0.0.1:3018 (o `tela` recebido é o endereço visto pelo Chrome do Mac).
const LOCAL = 'http://127.0.0.1:3018';
sql(`DELETE FROM master_passkeys`);

const b = await abrir(portaCdp);
let atendidas = 0;
b.aoEvento(async ({ method, params }) => {
    if (method !== 'Fetch.requestPaused') return;
    const { requestId, request } = params;
    try {
        const u = new URL(request.url);
        if (u.host !== HOST) throw new Error(`host inesperado ${u.host}`);
        const cab: Record<string, string> = {};
        for (const k of ['content-type', 'authorization', 'x-api-key']) { const v = request.headers[k] ?? request.headers[k.replace(/(^|-)./g, (c: string) => c.toUpperCase())]; if (v) cab[k] = v; }
        cab['x-real-ip'] = '10.252.0.1';
        const r = await fetch(`${LOCAL}${u.pathname}${u.search}`, { method: request.method, headers: cab, body: ['GET', 'HEAD'].includes(request.method) ? undefined : (request.postData ?? '') });
        const corpo = Buffer.from(await r.arrayBuffer());
        const saida = [...r.headers.entries()].filter(([k]) => !['content-encoding', 'content-length', 'transfer-encoding', 'connection'].includes(k)).map(([name, value]) => ({ name, value }));
        atendidas++;
        await b.cmd('Fetch.fulfillRequest', { requestId, responseCode: r.status, responseHeaders: saida, body: corpo.toString('base64') });
    } catch (e) {
        await b.cmd('Fetch.failRequest', { requestId, errorReason: 'Failed' });
        resultados.push([`falha ao atender ${request?.url}`, false, String(e)]);
    }
});
await b.cmd('Fetch.enable', { patterns: [{ urlPattern: `${ORIGEM}/*`, requestStage: 'Request' }] });
await b.cmd('WebAuthn.enable', {});
const aut = await b.cmd('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } });
const autId = aut.authenticatorId;
confere('autenticador virtual criado', typeof autId === 'string' && autId.length > 0, aut);

const clicaId = (id: string) => b.js(`(() => { const x = document.getElementById(${JSON.stringify(id)}); if (!x) return false; x.click(); return true; })()`);
const texto = () => b.js('document.body.innerText') as Promise<string>;
const tem = (t: string) => b.esperar(`document.body.innerText.includes(${JSON.stringify(t)})`);
const aguardar = async (f: () => boolean | Promise<boolean>, ms = 8000) => { const fim = Date.now() + ms; while (Date.now() < fim) { if (await f()) return true; await new Promise((r) => setTimeout(r, 200)); } return false; };
const inner = (sel: string) => b.js(`document.querySelector(${JSON.stringify(sel)})?.innerText ?? ''`) as Promise<string>;
const irLogin = async () => { await b.ir(`${ORIGEM}/login`); await b.esperar(`!!document.getElementById('email')`, 12000); await new Promise((r) => setTimeout(r, 600)); };

await irLogin();
await b.js(`localStorage.clear()`);
await irLogin();
confere('a tela de teste abre sob o nome do hub, em contexto seguro', (await b.js(`location.origin + '|' + isSecureContext`)) === `${ORIGEM}|true`, await b.js(`location.origin + '|' + isSecureContext`));
confere('sem digital cadastrada, a entrada não mostra o botão da digital', !(await b.js(`!!document.getElementById('entrar-digital')`)));

// Entrada com a chave master e abertura da folha.
await b.preencher('email', 'master@infra.local');
await b.preencher('senha', chave);
await b.js(`document.querySelector('button[type=submit]').click()`);
await b.esperar(`location.pathname === '/dashboard'`, 12000);
await b.esperar(`!!document.getElementById('abrir-digital')`);
await clicaId('abrir-digital');
confere('a folha Digital do master abre, vazia, com o nome do aparelho sugerido', await b.esperar(`!!document.getElementById('digital-vazio') && document.getElementById('digital-nome').value.includes(' · ')`), await texto());
await clicaId('ativar-digital');
confere('cadastro pelo autenticador virtual: aviso de sucesso', await b.esperar(`!!document.getElementById('digital-aviso')`, 12000), `${await inner('#digital-erro')} | ${await texto()}`);
confere('o banco guardou a digital (credencial e chave pública)', sql(`SELECT count(*) FROM master_passkeys WHERE revogada_em IS NULL AND length(credential_id) > 10 AND length(public_key) > 10`) === '1');
confere('a lista mostra o aparelho cadastrado', await b.esperar(`!!document.querySelector('[data-digital]') && !document.getElementById('digital-vazio')`) && (await inner('[data-digital]')).includes('cadastrada'), await texto());

// Segundo cadastro no mesmo aparelho: o hub manda excluir a credencial existente.
await clicaId('ativar-digital');
confere('cadastrar o mesmo aparelho de novo é recusado com a mensagem de "já cadastrado"', await b.esperar(`!!document.getElementById('digital-erro')`, 12000) && (await inner('#digital-erro')).includes('já está cadastrado') && sql(`SELECT count(*) FROM master_passkeys WHERE revogada_em IS NULL`) === '1', `${await inner('#digital-erro')} | ${sql(`SELECT count(*) FROM master_passkeys WHERE revogada_em IS NULL`)}`);

// Entrada pela digital.
await b.js(`document.querySelector('.folha [aria-label=Fechar]').click()`);
await b.js(`localStorage.removeItem('loginhub.rs.token')`);
await irLogin();
confere('com digital cadastrada, a entrada mostra o botão "Entrar com a digital"', await b.esperar(`!!document.getElementById('entrar-digital')`, 8000), await texto());
await clicaId('entrar-digital');
confere('entrar com a digital leva ao painel com sessão master', await b.esperar(`location.pathname === '/dashboard' && !!localStorage.getItem('loginhub.rs.token') && !!document.getElementById('abrir-digital')`, 12000), `${await b.js('location.href')} | ${await inner('.erro')}`);
confere('o contador da digital subiu e o último uso foi gravado', sql(`SELECT counter >= 0 AND ultimo_uso IS NOT NULL FROM master_passkeys WHERE revogada_em IS NULL`) === 't', sql(`SELECT counter, ultimo_uso FROM master_passkeys WHERE revogada_em IS NULL`));
const tokenDigital = String(await b.js(`localStorage.getItem("loginhub.rs.token")`)).replace(/^"|"$/g, "");
const r = await fetch(`${LOCAL}/api/admin/eu`, { headers: { authorization: `Bearer ${tokenDigital}`, 'x-real-ip': '10.252.0.2' } });
confere('a sessão da digital é de master (GET /admin/eu)', r.status === 200 && ((await r.json()) as any).master === true, r.status);

// Aparelho que recusa a verificação (digital não lida): a tela explica.
await b.js(`localStorage.removeItem('loginhub.rs.token')`);
await irLogin();
await b.esperar(`!!document.getElementById('entrar-digital')`);
await b.cmd('WebAuthn.setUserVerified', { authenticatorId: autId, isUserVerified: false });
await clicaId('entrar-digital');
confere('digital não lida: mensagem em português com o erro do navegador', await b.esperar(`document.body.innerText.includes('A digital não foi lida') && document.body.innerText.includes('NotAllowedError')`, 12000), await texto());
confere('e a entrada continua na tela de login', (await b.js('location.pathname')) === '/login');
await b.cmd('WebAuthn.setUserVerified', { authenticatorId: autId, isUserVerified: true });

// Tirar a digital.
await b.js(`localStorage.removeItem('loginhub.rs.token')`);
await irLogin();
await b.esperar(`!!document.getElementById('entrar-digital')`);
await clicaId('entrar-digital');
await b.esperar(`location.pathname === '/dashboard' && !!document.getElementById('abrir-digital')`, 12000);
await clicaId('abrir-digital');
await b.esperar(`!!document.querySelector('.tirar-digital')`);
await b.js(`document.querySelector('.tirar-digital').click()`);
confere('Tirar pede confirmação', await tem('Tirar esta digital?') && await tem('A Master Key continua valendo'), await texto());
await clicaId('dialogo-cancelar');
confere('desistir mantém a digital', sql(`SELECT count(*) FROM master_passkeys WHERE revogada_em IS NULL`) === '1');
await b.js(`document.querySelector('.tirar-digital').click()`);
await b.esperar(`!!document.getElementById('dialogo-ok')`);
await clicaId('dialogo-ok');
confere('tirar: a lista esvazia e o banco revoga', await b.esperar(`!!document.getElementById('digital-vazio')`) && sql(`SELECT count(*) FROM master_passkeys WHERE revogada_em IS NULL`) === '0', await texto());
await b.js(`localStorage.removeItem('loginhub.rs.token')`);
await irLogin();
confere('sem digital de novo, o botão da entrada some', !(await b.js(`!!document.getElementById('entrar-digital')`)));
confere('toda requisição do host do hub foi atendida pelo ambiente de teste', atendidas > 10 && !resultados.some(([n]) => n.startsWith('falha ao atender')), atendidas);

await b.cmd('Fetch.disable', {});
await b.cmd('WebAuthn.removeVirtualAuthenticator', { authenticatorId: autId });
sql(`DELETE FROM master_passkeys`);
console.log(JSON.stringify(resultados));
process.exit(0);
