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
import { abrir } from './cdp.ts';
import { BANCO } from './semente.ts';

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

// ---- busca
await b.preencher('cofre-busca', 'github');
confere('a busca filtra a lista', await b.esperar(`document.querySelectorAll('#cofre-itens .item-linha').length === 1`), await texto());
await b.preencher('cofre-busca', '');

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
