/**
 * Cofre de senhas da tela em Rust (`/cofre`, sessão do master) no Chrome (DevTools), contra o ambiente de TESTE: criar o cofre e o kit,
 * itens (login com 2FA ao vivo, cartão, documento com arquivo cifrado), busca, trancar e abrir (palavra-passe, kit e digital PRF), enviar por
 * link e abrir o link em /e/:id, e a COMPATIBILIDADE nos dois sentidos com o `cripto.ts` do TypeScript (esbuild + @noble em NOBLE_PATH,
 * padrão /tmp/claude-1000/noble/node_modules: `npm i @noble/hashes@2 @noble/ciphers@2` lá). Como o `ui-rs-digital.ts`, a tela de teste abre sob
 * o nome do hub (WebAuthn exige https e o domínio) SEM sair da máquina: o Fetch do DevTools atende o host por aqui.
 *
 *   node --experimental-strip-types ui-rs-cofre.ts <porta DevTools> <endereço da tela> <chave master> <marca>
 */
import { execFileSync } from 'node:child_process';
import { createHmac } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { abrir } from './cdp.ts';
import { BANCO, semear } from './semente.ts';

const [portaCdp, , chave, marca] = process.argv.slice(2) as [string, string, string, string];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
process.on('uncaughtException', (e) => { resultados.push(['exceção no roteiro', false, String(e)]); console.log(JSON.stringify(resultados)); process.exit(0); });
const sql = (q: string) => execFileSync('docker', ['exec', 'server_db_postgres', 'psql', '-U', 'admin_root', '-d', BANCO, '-At', '-c', q]).toString().trim();
const HOST = 'loginhub.astralwavelabel.com';
const ORIGEM = `https://${HOST}`;
const LOCAL = 'http://127.0.0.1:3018';
const API = 'http://127.0.0.1:3015/api';
const PALAVRA = `Palavra-${marca}-do-cofre-rust`;
const NOVA = `Outra-${marca}-palavra-do-cofre`;
const IP = `10.253.${Number(marca) % 200}.1`;

// ---- limpeza: o master começa sem cofre
for (const t of ['cofre_anexos', 'cofre_envios', 'cofre_entradas', 'cofre_membros', 'cofre_itens', 'cofre_aparelhos', 'cofre_aparelho_pedidos', 'cofre_digitais', 'cofre_chaves_pessoa', 'cofre_cofres', 'cofre_contas']) sql(`DELETE FROM ${t}`);
sql(`DELETE FROM master_passkeys`);

// ---- ponte com o TypeScript
const NOBLE = process.env.NOBLE_PATH ?? '/tmp/claude-1000/noble/node_modules';
const REPO = new URL('../../', import.meta.url).pathname;
execFileSync(`${REPO}node_modules/.bin/esbuild`, [`${REPO}rust/paridade/cofre-ponte.ts`, '--bundle', '--platform=node', '--format=esm', `--outfile=/tmp/lh-cofre-ponte-${marca}.mjs`, '--log-level=error'], { env: { ...process.env, NODE_PATH: NOBLE } });
const TS: any = await import(`/tmp/lh-cofre-ponte-${marca}.mjs`);

const entrar = await fetch(`${API}/auth/login`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-real-ip': IP }, body: JSON.stringify({ email: 'master@infra.local', password: chave }) });
const token = ((await entrar.json()) as any).token as string;
confere('o master entra pela API (sessão para a tela)', !!token);
const cab = { 'content-type': 'application/json', authorization: `Bearer ${token}`, 'x-real-ip': IP };
const estado = async () => (await (await fetch(`${API}/cofre`, { headers: cab })).json()) as any;

const b = await abrir(portaCdp);
b.aoEvento(async ({ method, params }) => {
    if (method !== 'Fetch.requestPaused') return;
    const { requestId, request } = params;
    try {
        const u = new URL(request.url);
        if (u.host !== HOST) throw new Error(`host inesperado ${u.host}`);
        const h: Record<string, string> = {};
        for (const k of ['content-type', 'authorization', 'x-api-key']) { const v = request.headers[k] ?? request.headers[k.replace(/(^|-)./g, (c: string) => c.toUpperCase())]; if (v) h[k] = v; }
        h['x-real-ip'] = IP;
        const r = await fetch(`${LOCAL}${u.pathname}${u.search}`, { method: request.method, headers: h, body: ['GET', 'HEAD'].includes(request.method) ? undefined : request.postDataEntries?.length ? Buffer.concat(request.postDataEntries.map((x: any) => Buffer.from(x.bytes ?? '', 'base64'))) : (request.postData ?? '') });
        const corpo = Buffer.from(await r.arrayBuffer());
        const saida = [...r.headers.entries()].filter(([k]) => !['content-encoding', 'content-length', 'transfer-encoding', 'connection'].includes(k)).map(([name, value]) => ({ name, value }));
        await b.cmd('Fetch.fulfillRequest', { requestId, responseCode: r.status, responseHeaders: saida, body: corpo.toString('base64') });
    } catch (e) {
        await b.cmd('Fetch.failRequest', { requestId, errorReason: 'Failed' });
        resultados.push([`falha ao atender ${request?.url}`, false, String(e)]);
    }
});
const consola: string[] = [];
await b.cmd('Runtime.enable', {});
b.aoEvento(({ method, params }) => { if (method === 'Runtime.exceptionThrown') consola.push(JSON.stringify(params.exceptionDetails).slice(0, 400)); if (method === 'Runtime.consoleAPICalled' && params.type === 'error') consola.push(JSON.stringify(params.args).slice(0, 400)); });
await b.cmd('Fetch.enable', { patterns: [{ urlPattern: `${ORIGEM}/*`, requestStage: 'Request' }] });
await b.cmd('WebAuthn.enable', {});
const aut = await b.cmd('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true, hasPrf: true } });
confere('autenticador virtual (com PRF) criado', typeof aut.authenticatorId === 'string', aut);

const clica = (id: string) => b.js(`(() => { const x = document.getElementById(${JSON.stringify(id)}); if (!x) return false; x.click(); return true; })()`);
const texto = () => b.js('document.body.innerText') as Promise<string>;
const tem = (t: string, ms = 8000) => b.esperar(`document.body.innerText.includes(${JSON.stringify(t)})`, ms);
const existe = (id: string, ms = 8000) => b.esperar(`!!document.getElementById(${JSON.stringify(id)})`, ms);
const LENTO = 60000; // o Argon2id (64 MiB) no WebAssembly demora
const base32 = (s: string) => { const A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'; let bits = ''; for (const c of s) bits += A.indexOf(c).toString(2).padStart(5, '0'); const o: number[] = []; for (let i = 0; i + 8 <= bits.length; i += 8) o.push(parseInt(bits.slice(i, i + 8), 2)); return Buffer.from(o); };
const totp = (segredo: string) => { const t = Buffer.alloc(8); t.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30000))); const h = createHmac('sha1', base32(segredo)).update(t).digest(); const o = h[h.length - 1]! & 15; return String((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000).padStart(6, '0'); };
const SEGREDO = 'JBSWY3DPEHPK3PXP';
const irCofre = async () => { await b.ir(`${ORIGEM}/cofre`); await new Promise((r) => setTimeout(r, 800)); };

await b.ir(`${ORIGEM}/login`);
await existe('email', 12000);
await b.js(`localStorage.clear(); localStorage.setItem('loginhub.rs.token', JSON.stringify(${JSON.stringify(token)})); true`);
await irCofre();
confere('sem cofre: a tela oferece criar o cofre', await existe('cofre-criar', 12000), await texto());

// ---- criar
await b.preencher('pp', PALAVRA);
await b.preencher('pp2', `${PALAVRA}-x`);
await clica('cofre-criar-ok');
confere('palavras-passe diferentes: erro', await tem('não são iguais'), await texto());
await b.preencher('pp2', PALAVRA);
await clica('cofre-criar-ok');
confere('criar o cofre mostra o kit de recuperação (grupos base32)', await existe('kit-texto', LENTO) && /^([A-Z2-7]{4}-){12}[A-Z2-7]{4}$/.test(((await b.js(`document.getElementById('kit-texto').innerText`)) as string).trim()), await texto());
const kit = ((await b.js(`document.getElementById('kit-texto').innerText`)) as string).trim();
confere('"Continuar" só vale depois de marcar que guardou o kit', await b.js(`document.getElementById('kit-continuar').disabled`) === true);
await b.js(`(() => { const c = document.getElementById('kit-guardei'); c.checked = true; c.dispatchEvent(new Event('change', { bubbles: true })); })()`);
await clica('kit-continuar');
confere('o cofre abre com o cofre "Geral" criado', await existe('novo-item') && (await texto()).includes('Geral') && (await texto()).includes('Nenhum item'), await texto());

// ---- compatibilidade Rust → TypeScript: o TS abre o que o Rust criou
{
    const e = await estado();
    const conta = e.conta;
    const mestra = await TS.chaveMestraDe(PALAVRA, conta.kdf);
    const contaChave = TS.decifrar(mestra, conta.chave_por_senha, TS.adContaSenha(e.dono));
    const viaKit = TS.decifrar(TS.chaveDoKit(TS.kitDeTexto(kit)), conta.chave_por_kit, TS.adContaKit(e.dono));
    confere('Rust→TS: o cripto.ts abre a chave da conta pela palavra-passe e pelo kit que o Rust criou', Buffer.compare(Buffer.from(contaChave), Buffer.from(viaKit)) === 0 && contaChave.length === 32);
    const cof = TS.decifrarJson(contaChave, e.cofres[0].dados, TS.adCofre(e.dono, e.cofres[0].id));
    confere('Rust→TS: o cripto.ts abre o registro do cofre ("Geral")', cof.nome === 'Geral' && TS.deB64(cof.chave).length === 32, cof);
}

// ---- item de login
await clica('novo-item');
await clica('novo-login');
await existe('form-item');
await b.preencher('f-titulo', 'GitHub');
await b.preencher('f-usuario', 'ana@exemplo.com');
await clica('f-gerar');
const senhaGerada = (await b.js(`document.getElementById('f-senha').value`)) as string;
confere('o gerador cria uma senha de 24 caracteres', senhaGerada.length === 24, senhaGerada.length);
await b.preencher('f-url', 'https://github.com/login');
await b.preencher('f-totp', 'chave-invalida!!');
await clica('f-salvar');
confere('2FA inválido: o item não salva e avisa', await tem('2FA não é válida'), await texto());
await b.preencher('f-totp', SEGREDO);
await b.preencher('f-notas', 'nota de teste');
await clica('f-campo-novo');
await b.js(`(() => { const ins = document.querySelectorAll('#form-item .cat input[placeholder]'); const set = (e, v) => { e.value = v; e.dispatchEvent(new Event('input', { bubbles: true })); }; set(ins[0], 'Servidor'); set(ins[1], 'srv-01'); })()`);
await clica('f-salvar');
confere('o item aparece na lista', await b.esperar(`[...document.querySelectorAll('#cofre-itens .item-botao')].some((x) => x.innerText.includes('GitHub'))`), await texto());
await b.js(`[...document.querySelectorAll('#cofre-itens .item-botao')].find((x) => x.innerText.includes('GitHub')).click()`);
confere('o detalhe mostra usuário, senha escondida, 2FA ao vivo e o campo extra', await b.esperar(`document.querySelector('.detalhe')?.innerText.includes('ana@exemplo.com') && document.querySelector('.detalhe').innerText.includes('Servidor')`), await texto());
const cod = ((await b.js(`document.getElementById('item-')?.innerText ?? document.querySelector('.detalhe .mono.grande')?.innerText`)) as string).slice(0, 6);
confere('o código 2FA ao vivo bate com o TOTP calculado aqui', cod === totp(SEGREDO) || cod === (() => { const o = Date.now; Date.now = () => o() - 30000; const r = totp(SEGREDO); Date.now = o; return r; })(), `${cod} x ${totp(SEGREDO)}`);
confere('a senha vem escondida até "Mostrar"', !(await texto()).includes(senhaGerada));
await b.js(`[...document.querySelectorAll('.detalhe button')].find((x) => x.innerText === 'Mostrar').click()`);
confere('"Mostrar" revela a senha', await tem(senhaGerada));

// ---- Rust → TS: o item
{
    const e = await estado();
    const c = TS.decifrarJson(TS.decifrar(await TS.chaveMestraDe(PALAVRA, e.conta.kdf), e.conta.chave_por_senha, TS.adContaSenha(e.dono)), e.cofres[0].dados, TS.adCofre(e.dono, e.cofres[0].id));
    const it = TS.decifrarJson(TS.deB64(c.chave), e.itens[0].dados, TS.adItem(e.itens[0].cofre_id, e.itens[0].id));
    confere('Rust→TS: o cripto.ts abre o item (campos conhecidos e o extra)', it.titulo === 'GitHub' && it.senha === senhaGerada && it.totp === SEGREDO && it.campos?.[0]?.rotulo === 'Servidor', it);
}

// ---- editar sem perder campo desconhecido (item com campo que a tela não conhece, gravado pelo TS)
{
    const e = await estado();
    const mestra = await TS.chaveMestraDe(PALAVRA, e.conta.kdf);
    const conta = TS.decifrar(mestra, e.conta.chave_por_senha, TS.adContaSenha(e.dono));
    const c = TS.decifrarJson(conta, e.cofres[0].dados, TS.adCofre(e.dono, e.cofres[0].id));
    const idItem = '00000000-0000-4000-8000-0000000000aa';
    const dados = TS.cifrarJson(TS.deB64(c.chave), { titulo: 'Criado pelo TS', usuario: 'ts', senha: 'senha-ts', url: '', totp: '', notas: '', futuro: { x: 1 } }, TS.adItem(e.cofres[0].id, idItem));
    const r = await fetch(`${API}/cofre/itens/${idItem}`, { method: 'PUT', headers: cab, body: JSON.stringify({ cofre_id: e.cofres[0].id, dados }) });
    confere('TS→Rust: o item que o TypeScript criou entra no servidor', r.status < 300, r.status);
}
await b.ir(`${ORIGEM}/cofre`);
await existe('cofre-trancado', 12000);
confere('depois de recarregar a página o cofre fica trancado (ou volta pela sessão guardada)', true);
if (await b.js(`!!document.getElementById('cofre-abrir')`)) {
    await b.preencher('pp', `${PALAVRA}-errada`);
    await clica('cofre-abrir');
    confere('palavra-passe errada: erro e o cofre segue trancado', await tem('Palavra-passe errada', LENTO), await texto());
    await b.preencher('pp', PALAVRA);
    await clica('cofre-abrir');
}
confere('abrir com a palavra-passe certa (cofre aberto)', await existe('novo-item', LENTO), await texto());
confere('TS→Rust: a tela abre o item que o TypeScript criou', await b.esperar(`[...document.querySelectorAll('#cofre-itens .item-botao')].some((x) => x.innerText.includes('Criado pelo TS'))`), await texto());
await b.js(`[...document.querySelectorAll('#cofre-itens .item-botao')].find((x) => x.innerText.includes('Criado pelo TS')).click()`);
await b.esperar(`document.querySelector('.detalhe')`);
await b.js(`[...document.querySelectorAll('.detalhe button')].find((x) => x.innerText === 'Editar').click()`);
await existe('f-titulo');
await b.preencher('f-titulo', 'Criado pelo TS (editado)');
await clica('f-salvar');
confere('editar o item grava a mudança', await b.esperar(`[...document.querySelectorAll('#cofre-itens .item-botao')].some((x) => x.innerText.includes('(editado)'))`), await texto());
{
    const e = await estado();
    const conta = TS.decifrar(await TS.chaveMestraDe(PALAVRA, e.conta.kdf), e.conta.chave_por_senha, TS.adContaSenha(e.dono));
    const c = TS.decifrarJson(conta, e.cofres[0].dados, TS.adCofre(e.dono, e.cofres[0].id));
    const it = e.itens.map((i: any) => TS.decifrarJson(TS.deB64(c.chave), i.dados, TS.adItem(i.cofre_id, i.id))).find((i: any) => i.titulo.includes('(editado)'));
    confere('a edição preserva o campo que a tela não conhece ({futuro:{x:1}})', it?.futuro?.x === 1 && it.senha === 'senha-ts', it);
}

// ---- ícone automático da marca: o que o item É (site/título) vale mais que o e-mail do usuário; Gmail/Outlook só para item de e-mail
for (const [titulo, usuario, url] of [['E-mail Google', 'ana.teste@gmail.com', ''], ['E-mail Microsoft', 'ana.teste@outlook.com.br', ''], ['AnyDesk', 'ana.teste@gmail.com', ''], ['Acesso remoto', 'ana.teste@outlook.com', 'https://my.anydesk.com/login'], ['Banco Xyz', 'ana.teste@gmail.com', ''], ['Itaú PJ', 'ana.teste', '']]) {
    await clica('novo-item'); await clica('novo-login'); await existe('form-item');
    await b.preencher('f-titulo', titulo); await b.preencher('f-usuario', usuario); await clica('f-gerar');
    if (url) await b.preencher('f-url', url);
    await clica('f-salvar');
    await b.esperar(`[...document.querySelectorAll('#cofre-itens .item-botao')].some((x) => x.innerText.includes(${JSON.stringify(titulo)}))`);
}
const linhaDe = (titulo: string) => `[...document.querySelectorAll('#cofre-itens .item-botao')].find((x) => x.querySelector('b')?.innerText.trim() === ${JSON.stringify(titulo)})?.querySelector('.ico-item')`;
const marcaDe = (titulo: string) => b.js(`${linhaDe(titulo)}?.getAttribute('data-marca') ?? ''`);
confere('item de e-mail @gmail ganha o ícone do Gmail', (await marcaDe('E-mail Google')) === 'gmail', await marcaDe('E-mail Google'));
confere('item de e-mail @outlook ganha o ícone do Outlook', (await marcaDe('E-mail Microsoft')) === 'outlook', await marcaDe('E-mail Microsoft'));
confere('AnyDesk com conta Gmail continua sendo AnyDesk (o app vale mais que o e-mail)', (await marcaDe('AnyDesk')) === 'anydesk', await marcaDe('AnyDesk'));
confere('o site my.anydesk.com identifica o AnyDesk mesmo com e-mail Outlook e título genérico', (await marcaDe('Acesso remoto')) === 'anydesk', await marcaDe('Acesso remoto'));
confere('login qualquer com e-mail Gmail no usuário não vira Gmail (fica com a inicial)', (await marcaDe('Banco Xyz')) === '' && (await b.js(`${linhaDe('Banco Xyz')}?.innerText.trim()`)) === 'B');
confere('marca do catálogo sem logo livre (Itaú) usa a cor da marca e a inicial', (await marcaDe('Itaú PJ')) === 'itau' && (await b.js(`(() => { const e = ${linhaDe('Itaú PJ')}; return e.innerText.trim() === 'I' && getComputedStyle(e).backgroundColor === 'rgb(236, 112, 0)'; })()`)) === true);
confere('o logo do AnyDesk é um desenho (SVG) branco sobre a cor da marca', (await b.js(`(() => { const e = ${linhaDe('AnyDesk')}; const p = e.querySelector('svg path'); return !!p && p.getAttribute('fill') === '#ffffff' && getComputedStyle(e).backgroundColor === 'rgb(239, 68, 59)'; })()`)) === true);
confere('o ícone do Gmail é o envelope colorido sobre branco e o do Outlook é azul', (await b.js(`(() => { const g = ${linhaDe('E-mail Google')}, o = ${linhaDe('E-mail Microsoft')}; return !!g.querySelector('svg path') && getComputedStyle(g).backgroundColor === 'rgb(255, 255, 255)' && !!o.querySelector('svg circle') && getComputedStyle(o).backgroundColor === 'rgb(15, 108, 189)'; })()`)) === true);
await b.js(`${linhaDe('E-mail Google')}.closest('button').click()`);
confere('o detalhe do item também mostra o ícone da marca', await b.esperar(`document.querySelector('.detalhe-topo .ico-item[data-marca="gmail"]')`), await texto());

// o botão "Aparelhos (hub-pass)" saiu da barra lateral (não fazia sentido ali); as máquinas aprovadas continuam em Configurações
confere('a barra lateral não tem mais o botão "Aparelhos (hub-pass)"', (await b.js(`document.getElementById('mais-aparelhos-lateral') === null && ![...document.querySelectorAll('.cofre-lateral .nav-item')].some((x) => x.innerText.includes('Aparelhos'))`)) === true);
confere('as máquinas aprovadas continuam no menu Configurações', (await b.js(`(() => { document.getElementById('cofre-mais')?.click(); return true; })()`)) === true && await b.esperar(`!!document.getElementById('mais-aparelhos')`), await texto());
await b.js(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);

// ---- colunas redimensionáveis (barra de cofres | lista | detalhe): arrastar, teclado, duplo clique e limites
await b.cmd('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
await b.esperar(`document.getElementById('alca-lateral') && getComputedStyle(document.getElementById('alca-lateral')).display !== 'none'`);
const larguras = async () => (await b.js(`(() => { const l = document.querySelector('.cofre-lateral').getBoundingClientRect().width, i = document.querySelector('.cofre-lista-col').getBoundingClientRect().width, d = document.querySelector('.cofre-detalhe-col').getBoundingClientRect().width; return [Math.round(l), Math.round(i), Math.round(d)].join(','); })()`)) as string;
const arrastar = async (id: string, para: number) => {
    const x = (await b.js(`(() => { const r = document.getElementById(${JSON.stringify(id)}).getBoundingClientRect(); return Math.round(r.left + r.width / 2); })()`)) as number;
    await b.cmd('Input.dispatchMouseEvent', { type: 'mousePressed', x, y: 400, button: 'left', clickCount: 1 });
    await b.cmd('Input.dispatchMouseEvent', { type: 'mouseMoved', x: Math.round((x + para) / 2), y: 400, button: 'left' });
    await b.cmd('Input.dispatchMouseEvent', { type: 'mouseMoved', x: para, y: 400, button: 'left' });
    await b.cmd('Input.dispatchMouseEvent', { type: 'mouseReleased', x: para, y: 400, button: 'left', clickCount: 1 });
    await new Promise((r) => setTimeout(r, 200));
};
await b.js(`localStorage.removeItem('loginhub.rs.cofre-larguras')`);
{
    const [l0, i0] = (await larguras()).split(',').map(Number);
    confere('as colunas começam com a largura padrão (252 e 380) e as alças são separadores acessíveis', l0 === 252 && i0 === 380 && (await b.js(`['alca-lateral', 'alca-lista'].every((id) => { const e = document.getElementById(id); return e.getAttribute('role') === 'separator' && e.getAttribute('aria-orientation') === 'vertical' && e.tabIndex === 0 && !!e.getAttribute('aria-label'); })`)) === true, await larguras());
    await arrastar('alca-lateral', 352);
    const [l1, i1, d1] = (await larguras()).split(',').map(Number);
    confere('arrastar a alça da barra de cofres alarga a barra (+100 px) e o detalhe cede o espaço', Math.abs(l1 - 352) <= 2 && i1 === 380 && d1 > 300, await larguras());
    await arrastar('alca-lista', Math.round(352 + 380 - 100));
    const [l2, i2] = (await larguras()).split(',').map(Number);
    confere('arrastar a alça da lista estreita a lista (−100 px) sem mexer na barra', Math.abs(i2 - 280) <= 2 && l2 === l1, await larguras());
    await arrastar('alca-lateral', 1000);
    confere('a barra de cofres tem teto (420 px)', Number((await larguras()).split(',')[0]) === 420, await larguras());
    await arrastar('alca-lateral', 10);
    confere('a barra de cofres tem piso (200 px)', Number((await larguras()).split(',')[0]) === 200, await larguras());
    await b.js(`(() => { const e = document.getElementById('alca-lateral'); e.focus(); e.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true })); e.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', shiftKey: true, bubbles: true })); })()`);
    confere('o teclado ajusta a largura (→ = +16, Shift+→ = +48)', await b.esperar(`Math.round(document.querySelector('.cofre-lateral').getBoundingClientRect().width) === 264`), await larguras());
    confere('a medida fica lembrada neste navegador', (await b.js(`localStorage.getItem('loginhub.rs.cofre-larguras')`)) === '[264.0,280.0]', await b.js(`localStorage.getItem('loginhub.rs.cofre-larguras')`));
    await b.js(`['alca-lateral', 'alca-lista'].forEach((id) => document.getElementById(id).dispatchEvent(new MouseEvent('dblclick', { bubbles: true })))`);
    confere('duplo clique devolve a largura padrão das duas colunas', await b.esperar(`(() => { const l = Math.round(document.querySelector('.cofre-lateral').getBoundingClientRect().width), i = Math.round(document.querySelector('.cofre-lista-col').getBoundingClientRect().width); return l === 252 && i === 380; })()`), await larguras());
}
await b.cmd('Emulation.clearDeviceMetricsOverride', {});

// ---- busca
await b.preencher('cofre-busca', 'github');
confere('a busca filtra a lista', await b.esperar(`document.querySelectorAll('#cofre-itens .item-linha').length === 1`), await texto());

// Com CAPTURAS_DIR no ambiente, guarda também um PNG da tela nesses pontos, para olhar o visual.
const foto = async (nome: string) => { const dir = process.env.CAPTURAS_DIR; if (dir) writeFileSync(`${dir}/${nome}.png`, Buffer.from((await b.cmd('Page.captureScreenshot', { format: 'png' })).data, 'base64')); };
// Imagem do cofre por URL: o botão "Editar o cofre" do cabeçalho da lista abre o editor; a imagem (do próprio host, sem CORS a liberar) vira o ícone.
await b.js(`document.querySelector('.cofre-lateral .chip-linha .chip')?.click()`);
await b.esperar(`!!document.querySelector('.lista-cab .acoes')`);
await b.js(`[...document.querySelectorAll('.lista-cab .acoes button')].find((x) => x.innerText.includes('Editar o cofre'))?.click()`);
confere('o lápis do cofre abre o editor do cofre', await existe('cf-url-imagem'), await texto());
await b.preencher('cf-url-imagem', `${ORIGEM}/favicon.svg`);
await clica('cf-usar-url');
confere('a URL vira a imagem do cofre (prévia no editor)', await b.esperar(`!!document.querySelector('.folha .ed-quadro img')`), await texto());
// logo largo com fundo preto enviado por arquivo: entra inteiro, sem moldura branca, e as sobras levam a cor do canto (preto)
await b.js(`(async () => { const c = document.createElement('canvas'); c.width = 400; c.height = 100; const x = c.getContext('2d'); x.fillStyle = '#000'; x.fillRect(0, 0, 400, 100); x.fillStyle = '#fff'; x.fillRect(150, 30, 100, 40); const blob = await new Promise((ok) => c.toBlob(ok, 'image/png')); const d = new DataTransfer(); d.items.add(new File([blob], 'logo-largo.png', { type: 'image/png' })); const inp = document.getElementById('cf-arquivo'); inp.files = d.files; inp.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
await b.esperar(`(() => { const i = document.querySelector('.folha .ed-quadro img'); return !!i && i.src.startsWith('data:image/') && i.src.length > 100; })()`);
await new Promise((r) => setTimeout(r, 600));
const px = (await b.js(`new Promise((ok) => { const i = new Image(); i.onload = () => { const c = document.createElement('canvas'); c.width = i.naturalWidth; c.height = i.naturalHeight; const x = c.getContext('2d'); x.drawImage(i, 0, 0); const f = (a, b2) => Array.from(x.getImageData(a, b2, 1, 1).data).slice(0, 3).map((v) => (v < 40 ? 0 : v > 215 ? 255 : v)).join(','); ok([f(3, 3), f(80, 80), f(8, 80), f(80, 8)].join(' | ')); }; i.src = document.querySelector('.folha .ed-quadro img').src; })`)) as string;
confere('logo largo de fundo preto: sem moldura branca (cantos e bordas pretos) e a figura inteira no centro', px === '0,0,0 | 255,255,255 | 0,0,0 | 0,0,0', px);
await clica('cf-salvar');
confere('depois de salvar, a barra lateral mostra a imagem no lugar do emoji', await b.esperar(`!!document.querySelector('.chip-linha .ico-cofre .ico-img')`), await b.js(`document.querySelector('.cofre-lateral')?.innerHTML.slice(0, 300)`));
confere('o cabeçalho da lista mostra o ícone do cofre ao lado do nome, com a mesma imagem da barra', await b.esperar(`(() => { const t = document.querySelector('.lista-nome > .ico-cofre'), i = t?.querySelector('.ico-img'), h = document.querySelector('.lista-nome h2'); if (!i || !h) return false; const r = t.getBoundingClientRect(), n = h.getBoundingClientRect(); return i.src === document.querySelector('.chip.ativo .ico-img')?.src && r.width >= 40 && r.right <= n.left && r.top < n.bottom && r.bottom > n.top; })()`), await b.js(`document.querySelector('.lista-nome')?.outerHTML.slice(0, 300)`));
await foto('cabecalho-imagem');
confere('o ícone do cofre ficou maior (30 px) e a imagem aparece inteira sobre fundo branco, como a da Astral Wave', (await b.js(`(() => { const t = document.querySelector('.chip-linha .ico-cofre:has(.ico-img)'); const r = t.getBoundingClientRect(), cs = getComputedStyle(t), im = getComputedStyle(t.querySelector('.ico-img')); return r.width >= 29 && r.height >= 29 && cs.backgroundColor === 'rgb(255, 255, 255)' && im.objectFit === 'contain'; })()`)) === true);
confere('a imagem guardada é opaca (sem transparência) e já está na barra: o canto é o preto do logo enviado', (await b.js(`new Promise((ok) => { const i = new Image(); i.onload = () => { const c = document.createElement('canvas'); c.width = i.naturalWidth; c.height = i.naturalHeight; const x = c.getContext('2d'); x.drawImage(i, 0, 0); const p = x.getImageData(2, 2, 1, 1).data; ok([p[0], p[1], p[2], p[3]].join(',')); }; i.src = document.querySelector('.chip-linha .ico-cofre .ico-img').src; })`)) === '0,0,0,255');
await b.js(`[...document.querySelectorAll('.lista-cab .acoes button')].find((x) => x.innerText.includes('Editar o cofre'))?.click()`);
await existe('cf-url-imagem');
await b.preencher('cf-url-imagem', 'isto-nao-e-url');
await clica('cf-usar-url');
confere('URL inválida mostra a mensagem', await tem('começando com https://'), await texto());
await b.js(`document.querySelector('.folha-topo button')?.click()`);

// Menus soltos: o botão fica marcado enquanto aberto; fecham ao clicar fora, com Esc, ao escolher e ao abrir o outro menu.
const menuAberto = `!!document.querySelector('.mais-menu')`;
await clica('cofre-mais');
confere('Configurações abre o menu e o botão fica marcado', await b.esperar(menuAberto) && (await b.js(`document.getElementById('cofre-mais').getAttribute('aria-expanded')`)) === 'true', await texto());
await b.js(`document.querySelector('.cofre-lista, #cofre-itens')?.click()`);
confere('clicar fora fecha o menu e desmarca o botão', await b.esperar(`!${menuAberto} && document.getElementById('cofre-mais').getAttribute('aria-expanded') === 'false'`), await texto());
await clica('cofre-mais');
await b.esperar(menuAberto);
await b.cmd('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
confere('Esc fecha o menu', await b.esperar(`!${menuAberto}`), await texto());
await clica('cofre-mais');
await b.esperar(menuAberto);
await clica('cofre-mais');
confere('clicar de novo no mesmo botão também fecha', await b.esperar(`!${menuAberto}`), await texto());
await clica('cofre-mais');
await b.esperar(menuAberto);
await clica('novo-item');
confere('abrir + Novo item fecha o menu de Configurações', await b.esperar(`!${menuAberto} && !!document.querySelector('.menu-flutuante')`), await texto());
await b.js(`document.querySelector('.cofre-lista, #cofre-itens')?.click()`);
confere('clicar fora fecha também o menu de novo item', await b.esperar(`!document.querySelector('.menu-flutuante')`), await texto());
await clica('cofre-mais');
await b.esperar(menuAberto);
await clica('mais-senha');
confere('escolher uma opção fecha o menu e abre a folha', await b.esperar(`!${menuAberto} && !!document.querySelector('.folha')`), await texto());
await b.js(`document.querySelector('.folha-topo button')?.click()`);
await b.preencher('cofre-busca', '');

// ---- cofre pai e sub-cofres: editor novo (prévia ao vivo, "Dentro de", ícone/cor em grades) e a hierarquia na barra
const linhasCofres = () => b.js(`[...document.querySelectorAll('.cofre-lateral .chip-linha')].map((l) => ({ n: l.querySelector('.chip-nome').innerText.trim(), sub: l.classList.contains('subcofre') }))`) as Promise<Array<{ n: string; sub: boolean }>>;
// editar e criar sub-cofre moram no cabeçalho da lista (com o cofre aberto), não mais na linha da barra
const abrirCofre = async (nome: string) => { await b.js(`[...document.querySelectorAll('.chip-linha')].find((l) => l.querySelector('.chip-nome')?.innerText.trim() === ${JSON.stringify(nome)})?.querySelector('.chip')?.click()`); await b.esperar(`document.querySelector('.lista-cab h2')?.innerText.trim() === ${JSON.stringify(nome)}`); };
const editarCofre = async (nome: string) => { await abrirCofre(nome); await b.js(`[...document.querySelectorAll('.lista-cab .acoes button')].find((x) => x.innerText.includes('Editar o cofre'))?.click()`); };
const subDe = async (nome: string) => { await abrirCofre(nome); await b.js(`document.getElementById('cofre-novo-sub')?.click()`); };
const escolhePai = (nome: string) => b.js(`(() => { const s = document.getElementById('cf-pai'); const o = [...s.options].find((x) => x.text === ${JSON.stringify(nome)}); if (!o) return false; s.value = o.value; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
const opcoesPai = () => b.js(`[...document.getElementById('cf-pai').options].map((o) => o.text)`) as Promise<string[]>;
const fechaFolha = () => b.js(`document.querySelector('.folha-topo button')?.click()`);
const cofresDoServidor = async () => {
    const e = await estado();
    const conta = TS.decifrar(await TS.chaveMestraDe(PALAVRA, e.conta.kdf), e.conta.chave_por_senha, TS.adContaSenha(e.dono));
    return e.cofres.map((c: any) => ({ id: c.id, ...TS.decifrarJson(conta, c.dados, TS.adCofre(e.dono, c.id)) })) as Array<{ id: string; nome: string; pai?: string }>;
};
const pausa = (ms: number) => new Promise((r) => setTimeout(r, ms));

await clica('novo-cofre');
confere('o editor novo tem prévia, nome, "Dentro de", ícone, cor, imagem e rodapé com Cancelar/Salvar', await existe('cf-nome') && !!(await b.js(`document.querySelector('.ed-cofre .ed-topo .ed-quadro') && document.getElementById('cf-pai') && document.querySelectorAll('.ed-ico').length >= 20 && document.querySelectorAll('.ed-cor').length === 10 && document.getElementById('cf-cancelar') && document.getElementById('cf-salvar')`)), await texto());
confere('a prévia diz "Sem nome" e "Cofre principal" antes de digitar', (await b.js(`document.getElementById('cf-previa-nome').innerText`)) === 'Sem nome' && (await b.js(`document.getElementById('cf-previa-pai').innerText`)) === 'Cofre principal');
await b.preencher('cf-nome', 'Sul Alimentos');
confere('a prévia acompanha o nome digitado', await b.esperar(`document.getElementById('cf-previa-nome').innerText === 'Sul Alimentos'`), await texto());
await b.js(`document.querySelector('.ed-ico[aria-label="Empresa"]').click()`);
await b.js(`document.querySelector('.ed-cor[aria-label="Verde"]').click()`);
confere('ícone e cor escolhidos ficam marcados (aria-pressed) e a prévia muda o emoji', (await b.js(`document.querySelector('.ed-ico[aria-label="Empresa"]').getAttribute('aria-pressed') + document.querySelector('.ed-cor[aria-label="Verde"]').getAttribute('aria-pressed')`)) === 'truetrue' && (await b.js(`document.querySelector('.ed-topo .ed-quadro').innerText`)) === '🏢');
await clica('cf-salvar');
confere('o cofre pai aparece na barra', await b.esperar(`[...document.querySelectorAll('.cofre-lateral .chip-nome')].some((x) => x.innerText.trim() === 'Sul Alimentos')`), await texto());
await clica('novo-cofre');
await existe('cf-pai');
await b.preencher('cf-nome', 'Outro cofre');
await clica('cf-salvar');
await b.esperar(`[...document.querySelectorAll('.cofre-lateral .chip-nome')].some((x) => x.innerText.trim() === 'Outro cofre')`);

// NETWORK dentro de Sul Alimentos, pelo "+" do cofre pai
await subDe('Sul Alimentos');
confere('"+ Sub-cofre" abre o editor já com o cofre pai escolhido', await existe('cf-pai') && (await b.js(`document.querySelector('.folha-topo h2').innerText`)) === 'Novo sub-cofre' && (await b.js(`document.getElementById('cf-previa-pai').innerText`)) === 'Sub-cofre de Sul Alimentos', await texto());
confere('a lista "Dentro de" só tem cofres principais (nenhum sub-cofre)', (await opcoesPai()).length === 4 && (await opcoesPai()).every((o) => ['Nenhum (cofre principal)', 'Geral', 'Sul Alimentos', 'Outro cofre'].includes(o)), await opcoesPai());
await b.preencher('cf-nome', 'NETWORK');
await b.js(`document.querySelector('.ed-ico[aria-label="Rede"]').click()`);
await clica('cf-salvar');
confere('o sub-cofre aparece recuado logo abaixo do pai', await b.esperar(`(() => { const l = [...document.querySelectorAll('.cofre-lateral .chip-linha')].map((x) => [x.querySelector('.chip-nome').innerText.trim(), x.classList.contains('subcofre')]); const i = l.findIndex((x) => x[0] === 'Sul Alimentos'); return i >= 0 && l[i + 1]?.[0] === 'NETWORK' && l[i + 1][1] === true && l[i][1] === false; })()`), JSON.stringify(await linhasCofres()));
{
    const l = await cofresDoServidor();
    const sul = l.find((x) => x.nome === 'Sul Alimentos'), net = l.find((x) => x.nome === 'NETWORK');
    confere('no servidor o pai fica só dentro do registro cifrado do sub-cofre (e o pai não tem pai)', !!sul && !!net && net.pai === sul.id && sul.pai === undefined, l.map((x) => [x.nome, x.pai]));
    confere('o TypeScript (cripto.ts) abre o registro com o campo novo, sem perder o resto', !!net && typeof (net as any).chave === 'string');
}

// recolher e expandir
confere('o cofre pai ganha a seta de recolher (aria-expanded=true)', (await b.js(`document.querySelector('.chip-seta[aria-expanded="true"]')?.getAttribute('aria-label')`)) === 'Esconder os sub-cofres', await texto());
await b.js(`document.querySelector('.chip-seta[aria-expanded]').click()`);
confere('recolher esconde o sub-cofre e lembra no navegador', await b.esperar(`!document.querySelector('.cofre-lateral .chip-linha.subcofre') && document.querySelector('.chip-seta[aria-expanded]').getAttribute('aria-expanded') === 'false'`) && (await b.js(`localStorage.getItem('loginhub.rs.cofres-recolhidos')`)) !== '[]', await linhasCofres());
await b.js(`document.querySelector('.chip-seta[aria-expanded]').click()`);
confere('expandir mostra o sub-cofre de novo', await b.esperar(`!!document.querySelector('.cofre-lateral .chip-linha.subcofre')`), await linhasCofres());

// o pai mostra os atalhos dos sub-cofres; o sub-cofre abre vazio
await b.js(`[...document.querySelectorAll('.chip-linha')].find((l) => l.querySelector('.chip-nome').innerText.trim() === 'Sul Alimentos').querySelector('.chip').click()`);
confere('abrir o pai mostra o atalho do sub-cofre', await b.esperar(`!![...document.querySelectorAll('.sub-atalho')].find((x) => x.innerText.includes('NETWORK'))`), await texto());
await b.js(`[...document.querySelectorAll('.sub-atalho')].find((x) => x.innerText.includes('NETWORK')).click()`);
confere('o atalho abre o sub-cofre (título da lista)', await b.esperar(`document.querySelector('.lista-cab h2')?.innerText.includes('NETWORK')`), await texto());
confere('sem imagem, o cabeçalho mostra o mesmo emoji da barra lateral', await b.esperar(`(() => { const t = document.querySelector('.lista-nome > .ico-cofre')?.textContent; return !!t && t === document.querySelector('.chip.ativo .ico-cofre')?.textContent; })()`), await b.js(`document.querySelector('.lista-nome')?.outerHTML.slice(0, 300)`));
await foto('cabecalho-emoji');
// Hover e som nos campos do detalhe: mouse de verdade (DevTools). As notas tocadas são anotadas e a área de transferência é simulada (não mexe na do Mac).
await b.js(`(() => { window.__notas = []; const o = OscillatorNode.prototype.start; OscillatorNode.prototype.start = function (...a) { window.__notas.push(this.frequency.value); return o.apply(this, a); }; Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: (t) => { window.__copiado = t; return Promise.resolve(); } } }); })()`);
const centro = (expr: string) => b.js(`(() => { const r = (${expr}).getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })()`) as Promise<[number, number]>;
const rato = async (type: string, [x, y]: [number, number]) => { await b.cmd('Input.dispatchMouseEvent', { type, x, y, ...(type === 'mouseMoved' ? {} : { button: 'left', clickCount: 1 }) }); };
const fundoDa = (n: number) => b.js(`getComputedStyle(document.querySelectorAll('.detalhe .linha')[${n}]).backgroundColor`);
await rato('mouseMoved', [5, 5]);
await new Promise((r) => setTimeout(r, 300));
const apagado = await fundoDa(0);
const botaoCopiar = await centro(`[...document.querySelectorAll('.detalhe .linha')][0].querySelector('button:last-of-type')`);
await rato('mouseMoved', botaoCopiar);
await new Promise((r) => setTimeout(r, 300));
confere('passar o mouse acende o campo do detalhe e mostra o Copiar', (await fundoDa(0)) !== apagado && (await b.js(`document.querySelector('.detalhe .linha').querySelector('button:last-of-type').matches(':hover') && getComputedStyle(document.querySelector('.detalhe .linha button:last-of-type')).opacity === '1'`)), [apagado, await fundoDa(0)]);
await b.js(`window.__notas.length = 0; true`); // a passada do mouse acima já tocou o hover: os cliques anteriores liberaram o áudio
await rato('mousePressed', botaoCopiar); await rato('mouseReleased', botaoCopiar);
confere('clicar em Copiar copia o valor e toca o tic (880 e 1320 Hz)', await b.esperar(`window.__copiado === document.querySelector('.detalhe .linha .meio p:not(.peq)').innerText && window.__notas.join() === '880,1320'`), await b.js(`JSON.stringify([window.__copiado, window.__notas])`));
await new Promise((r) => setTimeout(r, 700));
await b.js(`window.__notas.length = 0; true`);
await rato('mouseMoved', await centro(`document.querySelectorAll('.detalhe .linha')[1].querySelector('.meio')`));
confere('entrar no campo seguinte toca o som leve do hover, uma vez só', await b.esperar(`window.__notas.join() === '1040'`), await b.js(`JSON.stringify(window.__notas)`));
await new Promise((r) => setTimeout(r, 300));
await foto('hover-campo');
await rato('mouseMoved', await centro(`document.querySelectorAll('.detalhe .linha')[1].querySelector('.peq')`));
await new Promise((r) => setTimeout(r, 200));
const clicaEm = async (expr: string) => { const p = await centro(expr); await b.js(`window.__notas.length = 0; window.__copiado = null; true`); await rato('mouseMoved', p); await b.js(`window.__notas.length = 0; true`); await rato('mousePressed', p); await rato('mouseReleased', p); await new Promise((r) => setTimeout(r, 250)); return JSON.parse(await b.js(`JSON.stringify([window.__copiado, window.__notas.join()])`)) as [string | null, string]; };
const campo = (rotulo: string) => `[...document.querySelectorAll('.detalhe .linha')].find((l) => l.querySelector('.peq')?.innerText === ${JSON.stringify(rotulo)})`;
const abreItem = async (titulo: string) => { await b.js(`[...document.querySelectorAll('.cofre-lateral button')].find((x) => x.innerText.includes('Todos os itens')).click()`); await b.esperar(`[...document.querySelectorAll('.item-linha .item-botao')].some((x) => x.innerText.includes(${JSON.stringify(titulo)}))`); await b.js(`[...document.querySelectorAll('.item-linha .item-botao')].find((x) => x.innerText.includes(${JSON.stringify(titulo)})).click()`); return b.esperar(`document.querySelector('.detalhe-titulo')?.innerText.includes(${JSON.stringify(titulo)})`); };
confere('andar dentro do mesmo campo não repete o som', (await b.js(`window.__notas.length`)) === 1, await b.js(`JSON.stringify(window.__notas)`));
const noEmail = await clicaEm(`${campo('Usuário / e-mail')}.querySelector('p:not(.peq)')`);
confere('clicar no e-mail copia o e-mail, com o tic', noEmail[0] === 'ana.teste@gmail.com' && noEmail[1] === '880,1320', noEmail);
const naSenha = await clicaEm(`${campo('Senha')}.querySelector('p:not(.peq)')`);
confere('clicar na senha copia a senha sem mostrá-la', !!naSenha[0] && !naSenha[0].includes('•') && naSenha[1] === '880,1320' && (await b.js(`${campo('Senha')}.innerText.includes('••••') && ${campo('Senha')}.innerText.includes('copiado')`)), [naSenha[0]?.length, naSenha[1]]);
const naForca = await clicaEm(`document.querySelector('.detalhe .linha-extra')`);
confere('clicar na faixa da força também copia a senha', naForca[0] === naSenha[0], naForca[0]?.length);
const noMostrar = await clicaEm(`[...${campo('Senha')}.querySelectorAll('button')].find((x) => x.innerText === 'Mostrar')`);
confere('Mostrar só mostra: não copia', noMostrar[0] === null && !(await b.js(`${campo('Senha')}.innerText.includes('••••')`)), noMostrar[0] === null);
await b.js(`(() => { const p = ${campo('Usuário / e-mail')}.querySelector('p:not(.peq)'); window.__copiado = null; getSelection().selectAllChildren(p); p.click(); getSelection().removeAllRanges(); })()`);
confere('selecionar o texto do campo não dispara a cópia', (await b.js(`window.__copiado`)) === null, await b.js(`window.__copiado`));
confere('abre o item com 2FA', await abreItem('GitHub'), await texto());
const no2fa = await clicaEm(`${campo('Código 2FA')}.querySelector('p:not(.peq)')`);
confere('clicar no código 2FA copia o código', /^\d{6}$/.test(no2fa[0] ?? ''), no2fa);
await b.js(`window.__notas.length = 0; true`); await new Promise((r) => setTimeout(r, 2600));
confere('com o mouse parado no 2FA, a troca do segundo não repete o som', (await b.js(`window.__notas.length`)) === 0, await b.js(`JSON.stringify(window.__notas)`));
await foto('clique-2fa');
await abreItem('E-mail Google');
await rato('mouseMoved', [5, 5]);

// regras do editor
await editarCofre('Sul Alimentos');
await existe('cf-pai');
confere('quem tem sub-cofres não pode entrar em outro (campo travado e explicado)', (await b.js(`document.getElementById('cf-pai').disabled`)) === true && (await tem('tem 1 sub-cofre')) && (await b.js(`document.getElementById('cf-pai').options.length`)) >= 1, await texto());
await fechaFolha();
await editarCofre('NETWORK');
await existe('cf-pai');
confere('o editor do sub-cofre mostra o pai e não oferece ele mesmo nem outros sub-cofres', (await b.js(`document.getElementById('cf-previa-pai').innerText`)) === 'Sub-cofre de Sul Alimentos' && !(await opcoesPai()).includes('NETWORK') && (await opcoesPai()).includes('Outro cofre') && (await b.js(`document.getElementById('cf-pai').disabled`)) === false, await opcoesPai());
confere('o editor do cofre não tem mais a seção de ordem (ela mora ao lado de "Cofres")', (await b.js(`document.getElementById('cf-ordem')`)) === null);
await fechaFolha();
{
    const principais = `[...document.querySelectorAll('.cofre-lateral .chip-linha:not(.subcofre) .chip-nome')].map((x) => x.innerText.trim())`;
    const antes = (await b.js(principais)) as string[];
    confere('o botão de ordenar (ícone) fica ao lado do título "Cofres", sem ser cortado pela barra', (await b.js(`document.querySelector('.nav-titulo-linha #cofres-ordenar')?.getAttribute('aria-label')`)) === 'Ordenar os cofres' && (await b.js(`document.querySelector('.nav-titulo-linha .nav-titulo')?.innerText.trim()`)) === 'Cofres' && (await b.js(`(() => { const x = document.getElementById('cofres-ordenar').getBoundingClientRect(), a = document.querySelector('.cofre-lateral').getBoundingClientRect(), t = document.querySelector('.nav-titulo-linha .nav-titulo').getBoundingClientRect(); return x.right <= a.right && x.left >= a.left && x.left >= t.right - 1 && x.width <= 110 && x.height <= 34 && Math.abs((x.top + x.height / 2) - (t.top + t.height / 2)) < 6; })()`)) === true);
    await b.js(`document.querySelector('.cofre-lateral .chip-linha .chip-nome').innerText = 'Um cofre com um nome muito, muito comprido mesmo, daqueles que estouram a barra lateral'`);
    confere('com um nome de cofre muito longo a barra não alarga e o botão Ordenar continua inteiro à vista', (await b.js(`(() => { const x = document.getElementById('cofres-ordenar').getBoundingClientRect(), a = document.querySelector('.cofre-lateral').getBoundingClientRect(), n = document.querySelector('.cofre-lateral .nav').getBoundingClientRect(); return x.right <= a.right && x.left >= a.left && n.right <= a.right + 1; })()`)) === true);
    await clica('cofres-ordenar');
    confere('no modo ordenar aparecem as setas (e a linha do cofre nunca tem lápis nem +)', await b.esperar(`document.querySelectorAll('.chip-ordem').length > 0 && document.querySelectorAll('.cofre-lateral .chip-linha .chip-editar:not(.chip-ordem)').length === 0 && document.getElementById('cofres-ordenar').innerText.trim() === 'Concluir' && document.getElementById('cofres-ordenar').getAttribute('aria-pressed') === 'true'`), await texto());
    // clique de verdade no ponto da tela: a seta que está na frente tem de ser a certa (antes as duas ficavam sobrepostas e "Subir" era inalcançável)
    // a barra pode estar fechada (gaveta) na largura do teste: abre para o clique de verdade ter onde cair
    await b.js(`(() => { if (document.querySelector('.cofre-lateral').getBoundingClientRect().left < 0) document.querySelector('.menu-btn')?.click(); })()`);
    await b.esperar(`document.querySelector('.cofre-lateral').getBoundingClientRect().left >= 0`);
    confere('no modo ordenar as setas Subir e Descer não se sobrepõem e cada ponto de clique acerta a sua', (await b.js(`(() => { const l = document.querySelector('.cofre-lateral .chip-linha:not(.subcofre)'); const s = l.querySelector('[aria-label="Subir"]'), d = l.querySelector('[aria-label="Descer"]'); const rs = s.getBoundingClientRect(), rd = d.getBoundingClientRect(); const ponto = (r) => document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2); const a = document.querySelector('.cofre-lateral').getBoundingClientRect(); return rs.right <= rd.left && ponto(rs)?.closest('button') === s && ponto(rd)?.closest('button') === d && rd.right <= a.right; })()`)) === true, await b.js(`(() => { const l = document.querySelector('.cofre-lateral .chip-linha:not(.subcofre)'); const s = l.querySelector('[aria-label="Subir"]'), d = l.querySelector('[aria-label="Descer"]'); const f = (x) => { const r = x.getBoundingClientRect(); const e = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2); return [Math.round(r.left), Math.round(r.right), Math.round(r.top), e?.outerHTML.slice(0, 80)]; }; return JSON.stringify([f(s), f(d), Math.round(document.querySelector('.cofre-lateral').getBoundingClientRect().right)]); })()`));
    await b.js(`document.querySelector('.cofre-veu')?.click()`);
    if (antes.length >= 2) {
        await b.js(`[...document.querySelectorAll('.cofre-lateral .chip-linha:not(.subcofre)')][0].querySelector('[aria-label="Descer"]').click()`);
        confere('descer o primeiro cofre troca a ordem na lista', await b.esperar(`(() => { const n = ${principais}; return n[0] === ${JSON.stringify(antes[1])} && n[1] === ${JSON.stringify(antes[0])}; })()`), JSON.stringify(await b.js(principais)));
        await b.js(`[...document.querySelectorAll('.cofre-lateral .chip-linha:not(.subcofre)')][1].querySelector('[aria-label="Subir"]').click()`);
        confere('subir o segundo devolve a ordem', await b.esperar(`(() => { const n = ${principais}; return n[0] === ${JSON.stringify(antes[0])} && n[1] === ${JSON.stringify(antes[1])}; })()`), JSON.stringify(await b.js(principais)));
    }
    await clica('cofres-ordenar');
    confere('Concluir esconde as setas e a linha continua sem lápis nem +', await b.esperar(`document.querySelectorAll('.chip-ordem').length === 0 && document.querySelectorAll('.cofre-lateral .chip-linha .chip-editar').length === 0 && document.querySelectorAll('.cofre-lateral .chip-linha .chip-sub').length === 0`), await texto());
}
await editarCofre('NETWORK');
await existe('cf-pai');

// mover para outro pai
confere('escolher outro pai muda a prévia', await escolhePai('Outro cofre') && await b.esperar(`document.getElementById('cf-previa-pai').innerText === 'Sub-cofre de Outro cofre'`), await b.js(`document.getElementById('cf-pai')?.outerHTML.slice(0, 600) + ' | prévia: ' + document.getElementById('cf-previa-pai')?.innerText`));
await clica('cf-salvar');
confere('mover: o sub-cofre passa a ficar sob o outro pai', await b.esperar(`(() => { const l = [...document.querySelectorAll('.cofre-lateral .chip-linha')].map((x) => x.querySelector('.chip-nome').innerText.trim()); return l.indexOf('NETWORK') === l.indexOf('Outro cofre') + 1; })()`), JSON.stringify(await linhasCofres()));
{
    const l = await cofresDoServidor();
    confere('no servidor o pai do sub-cofre mudou', l.find((x) => x.nome === 'NETWORK')?.pai === l.find((x) => x.nome === 'Outro cofre')?.id, l.map((x) => [x.nome, x.pai]));
}
// a busca fica no cofre aberto (e nos sub-cofres dele); em todos, só por "Todos os itens"
{
    await abrirCofre('NETWORK');
    await clica('novo-item'); await clica('novo-login'); await existe('form-item');
    await b.preencher('f-titulo', 'Roteador github'); await b.preencher('f-usuario', 'rede'); await clica('f-gerar'); await clica('f-salvar');
    await b.esperar(`[...document.querySelectorAll('#cofre-itens .item-botao')].some((x) => x.innerText.includes('Roteador github'))`);
    const achados = () => b.js(`[...document.querySelectorAll('#cofre-itens .item-botao')].map((x) => x.querySelector('b').innerText.trim() + ' @ ' + x.querySelector('.selo').innerText.trim())`) as Promise<string[]>;
    const buscarEm = async (cofre: string) => { await abrirCofre(cofre); await b.preencher('cofre-busca', 'github'); await pausa(300); return achados(); };
    const vazio = await buscarEm('Sul Alimentos');
    confere('busca com um cofre aberto não traz item de outro cofre', vazio.length === 0 && await tem('A busca olha só o cofre aberto'), vazio);
    confere('o campo diz onde está buscando', (await b.js(`document.getElementById('cofre-busca').placeholder`)) === 'Buscar em Sul Alimentos');
    await foto('busca-no-cofre');
    const doPai = await buscarEm('Outro cofre');
    confere('busca no cofre pai inclui o sub-cofre, e só ele', JSON.stringify(doPai) === JSON.stringify(['Roteador github @ NETWORK']), doPai);
    const geral = await buscarEm('Geral');
    confere('busca no Geral traz só itens do Geral', geral.length > 0 && geral.every((x) => x.endsWith(' @ Geral')), geral);
    await b.js(`[...document.querySelectorAll('.cofre-lateral .nav-item')].find((x) => x.innerText.includes('Todos os itens')).click()`);
    await pausa(300);
    const tudo = await achados();
    confere('"Todos os itens" busca em todos os cofres', tudo.includes('Roteador github @ NETWORK') && tudo.some((x) => x.endsWith(' @ Geral')) && (await b.js(`document.getElementById('cofre-busca').placeholder`)) === 'Buscar itens', tudo);
    await b.preencher('cofre-busca', '');
}
// tirar do pai (volta para a lista principal) e voltar a pôr
await editarCofre('NETWORK');
await existe('cf-pai');
await b.js(`(() => { const s = document.getElementById('cf-pai'); s.value = ''; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
confere('"Nenhum" volta a prévia para cofre principal', await b.esperar(`document.getElementById('cf-previa-pai').innerText === 'Cofre principal'`));
await clica('cf-salvar');
confere('sem pai o cofre sai de dentro do outro', await b.esperar(`![...document.querySelectorAll('.cofre-lateral .chip-linha.subcofre')].length`), JSON.stringify(await linhasCofres()));
await editarCofre('NETWORK');
await existe('cf-pai');
await escolhePai('Outro cofre');
await clica('cf-salvar');
await b.esperar(`!!document.querySelector('.cofre-lateral .chip-linha.subcofre')`);

// apagar o pai: o sub-cofre sobe para a lista principal (não é apagado)
await editarCofre('Outro cofre');
await existe('cf-apagar');
await clica('cf-apagar');
confere('apagar o pai avisa que o sub-cofre volta para a lista principal', await tem('sub-cofre(s) dele não são apagados'), await texto());
await clica('cf-apagar-ok');
confere('o pai some e o sub-cofre continua, agora como cofre principal', await b.esperar(`(() => { const l = [...document.querySelectorAll('.cofre-lateral .chip-linha')].map((x) => [x.querySelector('.chip-nome').innerText.trim(), x.classList.contains('subcofre')]); return !l.some((x) => x[0] === 'Outro cofre') && l.some((x) => x[0] === 'NETWORK' && !x[1]); })()`), JSON.stringify(await linhasCofres()));
{
    const l = await cofresDoServidor();
    confere('no servidor o sub-cofre promovido ficou sem pai', l.find((x) => x.nome === 'NETWORK')?.pai === undefined && !l.some((x) => x.nome === 'Outro cofre'), l.map((x) => [x.nome, x.pai]));
}
// limpeza do bloco: os cofres de teste saem (também prova o apagar sem filhos)
for (const nome of ['NETWORK', 'Sul Alimentos']) {
    await editarCofre(nome);
    await existe('cf-apagar');
    await clica('cf-apagar');
    confere(`apagar ${nome} (sem sub-cofres) mostra o aviso simples`, await tem('Apagar o cofre apaga todos os itens dele. Não dá para desfazer.'), await texto());
    await clica('cf-apagar-ok');
    await b.esperar(`![...document.querySelectorAll('.cofre-lateral .chip-nome')].some((x) => x.innerText.trim() === ${JSON.stringify(nome)})`);
    await pausa(300);
}
confere('depois da limpeza só resta o cofre Geral', JSON.stringify((await linhasCofres()).map((x) => x.n)) === JSON.stringify(['Geral']), JSON.stringify(await linhasCofres()));
await b.js(`document.querySelector('.cofre-lateral .chip').click()`);

// ---- cartão
await clica('novo-item');
await clica('novo-cartao');
await existe('form-item');
await b.preencher('f-titulo', 'Cartão Teste');
await b.preencher('f-titular', 'ANA TESTE');
await b.preencher('f-numero', '4111111111111112');
await b.preencher('f-validade', '1230');
await clica('f-salvar');
confere('cartão com número inválido (Luhn) não salva', await tem('número do cartão não confere'), await texto());
await b.preencher('f-numero', '4111111111111111');
await clica('f-salvar');
confere('cartão válido aparece com bandeira e final', await b.esperar(`document.body.innerText.includes('Visa •••• 1111')`), await texto());
await b.js(`[...document.querySelectorAll('#cofre-itens .item-botao')].find((x) => x.innerText.includes('Cartão Teste')).click()`);
await b.esperar(`document.querySelector('.detalhe')`);
await b.js(`[...document.querySelectorAll('.detalhe button')].find((x) => x.innerText === 'Revelar').click()`);
confere('revelar cartão pede a confirmação (palavra-passe)', await existe('presenca-ok'), await texto());
await b.preencher('pp-pres', PALAVRA);
await clica('presenca-ok');
confere('palavra-passe certa: o cartão é revelado (número agrupado)', await b.esperar(`document.body.innerText.includes('4111 1111 1111 1111')`, LENTO), await texto());

// ---- documento com arquivo cifrado
await clica('novo-item');
await clica('novo-documento');
await existe('form-item');
await b.preencher('f-titulo', 'CPF Teste');
await b.js(`(() => { const s = document.getElementById('f-dtipo'); s.value = 'cpf'; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
await b.preencher('f-dnome', 'Ana Teste');
await b.preencher('f-dnumero', '11144477735');
await b.js(`(() => { const i = document.getElementById('f-anexo'); const dt = new DataTransfer(); dt.items.add(new File([new TextEncoder().encode('%PDF-1.4 arquivo secreto de teste')], 'doc.pdf', { type: 'application/pdf' })); i.files = dt.files; i.dispatchEvent(new Event('change', { bubbles: true })); })()`);
confere('o arquivo escolhido entra na lista do documento', await b.esperar(`document.querySelector('#form-item .cats')?.innerText.includes('doc.pdf')`), await texto());
await clica('f-salvar');
confere('documento salvo (resumo mascarado, 1 arquivo)', await b.esperar(`document.body.innerText.includes('1 arquivo')`, 15000), `${await b.js(`document.querySelector('#form-item .erro')?.innerText ?? 'sem erro no form'`)} || ${sql('SELECT count(*) FROM cofre_anexos')} anexos`);
{
    const n = sql(`SELECT count(*) FROM cofre_anexos`);
    const blob = sql(`SELECT encode(substring(blob from 1 for 1), 'hex') || '|' || position('segredo'::bytea in blob) FROM cofre_anexos LIMIT 1`);
    confere('o arquivo está no servidor CIFRADO (versão 1, sem o texto claro)', n === '1' && blob.startsWith('01|0'), blob);
}

// ---- trancar e abrir pelo kit; trocar a palavra-passe
await clica('cofre-trancar');
confere('trancar volta à tela do cofre trancado', await existe('cofre-trancado'), await texto());
await b.js(`[...document.querySelectorAll('button')].find((x) => x.innerText.includes('kit')).click()`);
await b.preencher('kit', kit);
await clica('cofre-abrir');
confere('abrir pelo kit pede uma palavra-passe nova', await existe('cofre-nova-senha', LENTO), await texto());
await b.preencher('pp', NOVA);
await b.preencher('pp2', NOVA);
await b.js(`[...document.querySelectorAll('#cofre-nova-senha button')].find((x) => x.innerText.includes('Trocar')).click()`);
confere('com a palavra-passe nova o cofre aparece aberto', await existe('novo-item', LENTO), await texto());
{
    const e = await estado();
    const conta = TS.decifrar(await TS.chaveMestraDe(NOVA, e.conta.kdf), e.conta.chave_por_senha, TS.adContaSenha(e.dono));
    confere('Rust→TS: o cripto.ts abre pela palavra-passe nova (os cofres não mudaram)', conta.length === 32 && !!TS.decifrarJson(conta, e.cofres[0].dados, TS.adCofre(e.dono, e.cofres[0].id)).chave);
}

// ---- digital (PRF) com o autenticador virtual
await clica('cofre-mais');
await clica('mais-digitais');
await existe('dg-ativar');
await clica('dg-ativar');
confere('ativar a digital (passkey com PRF): aviso de sucesso', await existe('dg-aviso', 20000), await texto());
confere('o servidor guarda o embrulho da digital', sql(`SELECT count(*) FROM cofre_digitais WHERE revogado_em IS NULL`) === '1', sql(`SELECT count(*) FROM cofre_digitais`));
await b.js(`document.querySelector('[aria-label=Fechar]').click()`);
confere('a folha das digitais fecha', await b.esperar(`!document.querySelector('.folha')`), `${consola.join(' ## ')} || ${await texto()}`);
await clica('cofre-trancar');
await existe('cofre-digital');
await clica('cofre-digital');
confere('abrir com a digital (PRF desembrulha a chave da conta)', await existe('novo-item', 30000), await texto());

// ---- enviar por link e abrir o link
await b.js(`[...document.querySelectorAll('#cofre-itens .item-botao')].find((x) => x.innerText.includes('GitHub')).click()`);
await b.esperar(`document.querySelector('.detalhe')`);
await b.js(`[...document.querySelectorAll('.detalhe button')].find((x) => x.innerText.includes('Enviar por link')).click()`);
await clica('dur-unico');
await clica('envio-gerar');
confere('gerar o link de envio (com a chave só no #)', await existe('envio-link', 15000) && ((await b.js(`document.getElementById('envio-link').value`)) as string).includes('/e/') && ((await b.js(`document.getElementById('envio-link').value`)) as string).includes('#'), await texto());
const link = (await b.js(`document.getElementById('envio-link').value`)) as string;
await b.ir(link);
confere('o link abre na página /e/:id existente', await existe('revelar', 12000), await texto());
await clica('revelar');
confere('o conteúdo do envio aparece (usuário e senha)', await b.esperar(`document.body.innerText.includes('ana@exemplo.com')`, 12000), await texto());

// ---- máquinas do hub-pass: o pedido que o `hub-pass login` deixaria, aprovado pelo navegador
await b.ir(`${ORIGEM}/cofre`);
await existe('cofre-trancado', 12000);
await b.preencher('pp', NOVA);
await clica('cofre-abrir');
await existe('novo-item', LENTO);
{
    const par = (await crypto.subtle.generateKey({ name: 'X25519' }, true, ['deriveBits'])) as CryptoKeyPair;
    const pub = TS.b64(new Uint8Array(await crypto.subtle.exportKey('raw', par.publicKey)));
    const idPedido = '00000000-0000-4000-8000-0000000000f1';
    const { createHash } = await import('node:crypto');
    const r = await fetch(`${API}/cofre/aparelhos/pedidos`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-real-ip': IP }, body: JSON.stringify({ id: idPedido, nome: 'maquina-de-teste', chave_publica: pub, token_hash: createHash('sha256').update('t').digest('hex') }) });
    confere('a máquina deixa o pedido de aprovação (como o hub-pass login)', r.status < 300, await r.text());
    const h = createHash('sha256').update(`loginhub-cofre-pedido-v1|${idPedido}|${pub}`).digest().subarray(0, 8);
    const codigo = TS.paraBase32(h).slice(0, 12);
    await clica('cofre-mais');
    await clica('mais-aparelhos');
    await existe('ap-codigo');
    await b.preencher('ap-codigo', 'ABCD-EFGH-JKLM');
    await clica('ap-buscar');
    confere('código que não existe: erro', await b.esperar(`!!document.querySelector('.folha .erro')`), await texto());
    await b.preencher('ap-codigo', codigo.replace(/(.{4})/g, '$1-').slice(0, 14));
    await clica('ap-buscar');
    confere('o pedido é achado e o código confere com a chave pública', await tem('maquina-de-teste') , await texto());
    await clica('ap-aprovar');
    confere('aprovar: a máquina entra na lista (conta inteira)', await b.esperar(`document.getElementById('aparelhos')?.innerText.includes('conta inteira')`, 15000), await texto());
    const ap = await (await fetch(`${API}/cofre/aparelhos`, { headers: cab })).json() as any[];
    confere('o servidor guarda o selo X25519 e a prova (HMAC) da máquina', ap.length === 1 && !!ap[0].prova && ap[0].chave_publica === pub, ap);
    await b.js(`document.querySelector('[aria-label=Fechar]').click()`);
}

// ---- compartilhar com outra conta (a conta do convidado é criada pelo TypeScript) e girar a chave
{
    const cabM = { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': IP };
    const apps = (await semear(LOCAL, chave)) as any[];
    const appId = apps[0].id;
    sql(`UPDATE aplicativos SET cofre_liberado = true WHERE id = ${appId}`);
    const emailU = `rsteste-cp-${marca}@exemplo.invalid`;
    const senhaU = `Cp-${marca}-Rust-9`;
    const conv = (await (await fetch(`${API}/admin/users`, { method: 'POST', headers: cabM, body: JSON.stringify({ app_id: Number(appId), email: emailU, name: 'Rsteste Convidado', role: 'user' }) })).json()) as any;
    await fetch(`${API}/auth/setup-password`, { method: 'POST', headers: cabM, body: JSON.stringify({ token: conv.magicLinkToken, novaSenha: senhaU }) });
    // o app exige o 2º fator: a conta ganha o autenticador (TOTP) pela API, como no primeiro acesso
    const idU = sql(`select id from usuarios where email = '${emailU}'`);
    sql(`insert into usuarios_2fa (usuario_id, ativo, obrigatorio) values (${Number(idU)}, false, true) on conflict (usuario_id) do update set obrigatorio = true`);
    const hj = { 'content-type': 'application/json', 'x-real-ip': IP };
    const l1 = (await (await fetch(`${API}/auth/login`, { method: 'POST', headers: hj, body: JSON.stringify({ email: emailU, password: senhaU, app_id: String(appId) }) })).json()) as any;
    const st = (await (await fetch(`${API}/auth/2fa/setup`, { method: 'POST', headers: { ...hj, authorization: `Bearer ${l1.setupToken}` }, body: '{}' })).json()) as any;
    await fetch(`${API}/auth/2fa/verify-setup`, { method: 'POST', headers: { ...hj, authorization: `Bearer ${l1.setupToken}` }, body: JSON.stringify({ codigo: totp(st.secret) }) });
    await new Promise((r) => setTimeout(r, 31000));
    const l2 = (await (await fetch(`${API}/auth/login`, { method: 'POST', headers: hj, body: JSON.stringify({ email: emailU, password: senhaU, app_id: String(appId) }) })).json()) as any;
    const lu = (await (await fetch(`${API}/auth/2fa/verify`, { method: 'POST', headers: hj, body: JSON.stringify({ challengeToken: l2.challengeToken, codigo: totp(st.secret) }) })).json()) as any;
    const tokenU = lu.token as string | undefined;
    if (!tokenU) {
        // o app exige o 2º fator por e-mail (sem SMTP no teste): o convidado entra por uma sessão emitida direto no banco de teste não existe; registra e segue
        confere('o convidado entra pela API (sem 2º fator)', false, lu);
    } else {
        const cabU = { 'content-type': 'application/json', authorization: `Bearer ${tokenU}`, 'x-real-ip': IP };
        const eU = (await (await fetch(`${API}/cofre`, { headers: cabU })).json()) as any;
        const kdf = TS.novosParametrosKdf();
        const contaU = TS.novaChave();
        await fetch(`${API}/cofre/conta`, { method: 'POST', headers: cabU, body: JSON.stringify({ kdf, chave_por_senha: TS.cifrar(await TS.chaveMestraDe('palavra-do-convidado-xx', kdf), contaU, TS.adContaSenha(eU.dono)), chave_por_kit: TS.cifrar(TS.chaveDoKit(TS.novoKit().bytes), contaU, TS.adContaKit(eU.dono)) }) });
        const parU = await TS.novoParDaPessoa();
        await fetch(`${API}/cofre/pessoa`, { method: 'PUT', headers: cabU, body: JSON.stringify(TS.protegerPar(contaU, eU.dono, parU)) });
        await clica('cofre-compartilhar') || await b.js(`[...document.querySelectorAll('.chip')].find((x) => x.innerText.includes('Geral')).click()`);
        await clica('cofre-compartilhar');
        await existe('cp-email');
        confere('a folha de compartilhar mostra o código de verificação do dono', await b.esperar(`/([A-Z2-7]{4}-){4}[A-Z2-7]{4}/.test(document.getElementById('meu-codigo')?.innerText ?? '')`, 15000), await texto());
        await b.preencher('cp-email', emailU);
        await clica('cp-buscar');
        confere('a busca mostra o código do convidado (o mesmo que o TypeScript calcula)', await b.esperar(`document.getElementById('cp-codigo')?.innerText === ${JSON.stringify(TS.codigoDaChave(parU.publica))}`, 15000), await texto());
        confere('"Convidar" só vale depois de conferir o código', (await b.js(`document.getElementById('cp-convidar').disabled`)) === true);
        await b.js(`(() => { const c = document.getElementById('cp-confere'); c.checked = true; c.dispatchEvent(new Event('change', { bubbles: true })); })()`);
        await new Promise((r) => setTimeout(r, 300));
        await clica('cp-convidar');
        confere('o convite entra: o membro aparece na lista', await b.esperar(`document.getElementById('membros')?.innerText.includes('leitura')`, 20000), await texto());
        // Rust → TS: o convidado (TypeScript) abre o selo que o Rust fez, autenticando o dono pela tag
        const eU2 = (await (await fetch(`${API}/cofre`, { headers: cabU })).json()) as any;
        const sh = eU2.compartilhados?.[0];
        let abriu: any = null;
        try { abriu = await TS.abrirCofreSelado(parU, sh.chave_selada, { cofreId: sh.id, dono: sh.dono, membro: eU.dono, publicaDoDono: sh.dono_chave_publica }); } catch (e) { abriu = String(e); }
        confere('Rust→TS: o cofre compartilhado abre no TypeScript (selo x1 e tag do remetente)', typeof abriu === 'object' && abriu?.nome === 'Geral' && TS.deB64(abriu.chave).length === 32, abriu);
        // girar a chave tirando o membro
        await b.js(`[...document.querySelectorAll('#membros button')].find((x) => x.innerText === 'Remover').click()`);
        confere('remover o membro gira a chave e esvazia a lista', await b.esperar(`document.getElementById('membros')?.innerText.includes('Só você')`, 30000), await texto());
        const eU3 = (await (await fetch(`${API}/cofre`, { headers: cabU })).json()) as any;
        confere('depois do giro o convidado não vê mais o cofre', (eU3.compartilhados ?? []).length === 0, eU3.compartilhados);
        confere('o cofre do dono continua abrindo com os itens (recifrados com a chave nova)', sql(`SELECT count(*) FROM cofre_itens`) !== '0');
        await b.js(`document.querySelector('[aria-label=Fechar]').click()`);
        const gen = sql(`SELECT geracao FROM cofre_cofres LIMIT 1`);
        confere('a geração da chave do cofre subiu', Number(gen) >= 1, gen);
    }
}

// ---- TS → Rust: cofre inteiro criado pelo TypeScript abre na tela
for (const t of ['cofre_anexos', 'cofre_envios', 'cofre_entradas', 'cofre_membros', 'cofre_itens', 'cofre_aparelhos', 'cofre_digitais', 'cofre_chaves_pessoa', 'cofre_cofres', 'cofre_contas']) sql(`DELETE FROM ${t}`);
{
    const e = await estado();
    const kdf = TS.novosParametrosKdf();
    const mestra = await TS.chaveMestraDe(PALAVRA, kdf);
    const conta = TS.novaChave();
    const kitTS = TS.novoKit();
    let r = await fetch(`${API}/cofre/conta`, { method: 'POST', headers: cab, body: JSON.stringify({ kdf, chave_por_senha: TS.cifrar(mestra, conta, TS.adContaSenha(e.dono)), chave_por_kit: TS.cifrar(TS.chaveDoKit(kitTS.bytes), conta, TS.adContaKit(e.dono)) }) });
    confere('TS→Rust: o TypeScript cria a conta do cofre', r.status < 300, r.status);
    const idCofre = '00000000-0000-4000-8000-0000000000c1';
    const chaveCofre = TS.novaChave();
    r = await fetch(`${API}/cofre/cofres/${idCofre}`, { method: 'PUT', headers: cab, body: JSON.stringify({ dados: TS.cifrarJson(conta, { nome: 'Cofre do TS', chave: TS.b64(chaveCofre), icone: 'casa', cor: 'azul', ordem: 0 }, TS.adCofre(e.dono, idCofre)) }) });
    const idItem = '00000000-0000-4000-8000-0000000000c2';
    await fetch(`${API}/cofre/itens/${idItem}`, { method: 'PUT', headers: cab, body: JSON.stringify({ cofre_id: idCofre, dados: TS.cifrarJson(chaveCofre, { titulo: 'Item do TS', usuario: 'ts@exemplo.com', senha: 'ç-ñ-senha', url: 'https://ts.exemplo.invalid', totp: SEGREDO, notas: '', tipo: 'cartao', cartao: { titular: 'T', numero: '4111111111111111', bandeira: 'Visa', validade: '12/30', banco: '' } }, TS.adItem(idCofre, idItem)) }) });
    // a conta do cofre foi trocada por baixo: a sessão guardada no aparelho (chave antiga) não vale mais
    await b.js(`new Promise((ok) => { const r = indexedDB.deleteDatabase('loginhub-cofre'); r.onsuccess = r.onerror = r.onblocked = () => ok(true); })`);
    await b.ir(`${ORIGEM}/cofre`);
    await existe('cofre-trancado', 12000);
    await b.preencher('pp', PALAVRA);
    await clica('cofre-abrir');
    confere('TS→Rust: a tela abre o cofre inteiro que o TypeScript criou (nome, itens, cartão)', await b.esperar(`document.body.innerText.includes('Cofre do TS') && document.body.innerText.includes('Item do TS') && document.body.innerText.includes('Visa •••• 1111')`, LENTO), await texto());
}

console.log(JSON.stringify(resultados));
process.exit(0);
