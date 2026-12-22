/**
 * Roteiro de paridade do login e do 2FA: a MESMA sequência de chamadas contra uma API (Node ou Rust) com contas descartáveis.
 * Imprime `[passo, status, corpo normalizado]` em JSON; quem chama compara as duas listas e o estado que ficou no banco.
 * Roda dentro do contêiner Node (`ts-node --transpile-only`), que tem o JWT_SECRET, a chave master e as chaves do 2FA.
 *
 *   login.ts <base> <prefixo-de-ip> <senha-de-teste>      (contas e segredos de teste chegam em FIX_USUARIOS e FIX_DADOS)
 *
 * Contas (a letra é o papel): a = 2FA ativo; b = 2FA exigido e não configurado; c = desativada; d = sem 2FA (gestão do 2FA);
 * e = sem 2FA (link de senha); f = 2FA ativo (link de senha); g = 2FA exigido (link de senha); h = 2FA ativo (verificação sem código).
 */
import { createHash, createHmac } from 'crypto';
// eslint-disable-next-line @typescript-eslint/no-var-requires
const jwt = require('jsonwebtoken');

const [base, ipBase, senhaTeste] = process.argv.slice(2) as string[];
const U = JSON.parse(process.env.FIX_USUARIOS as string) as Record<string, { id: string; email: string; hash: string }>;
const D = JSON.parse(process.env.FIX_DADOS as string) as { secret: string; backups: { codigo: string }[] };
const segredo = process.env.JWT_SECRET as string;
const masterKey = (process.env.MASTER_API_KEY || process.env.MASTER_KEY) as string;
const chaveServico = process.env.HUB_DELEGATION_KEY as string;
const APP = '28';

const agora = () => Math.floor(Date.now() / 1000);
const impMaster = createHash('sha256').update(masterKey).digest('hex').slice(0, 16);
const sessao = (u: string, extra: Record<string, unknown> = {}, iat = agora() - 60, ttl = 600) =>
    jwt.sign({ sub: U[u].id, email: U[u].email, app_id: APP, role: 'user', iat, exp: iat + ttl, ...extra }, segredo);
const assinar = (claims: Record<string, unknown>, expiresIn: number | string = 600) => jwt.sign(claims, segredo, { expiresIn });

// TOTP (RFC 6238) calculado aqui, de forma independente das duas APIs.
const hotp = (segredoB32: string, contador: number): string => {
    const B32 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
    let bits = 0, valor = 0;
    const bytes: number[] = [];
    for (const c of segredoB32) { valor = (valor << 5) | B32.indexOf(c); bits += 5; if (bits >= 8) { bytes.push((valor >>> (bits - 8)) & 255); bits -= 8; } }
    const buf = Buffer.alloc(8); buf.writeBigUInt64BE(BigInt(contador));
    const h = createHmac('sha1', Buffer.from(bytes)).update(buf).digest();
    const o = h[h.length - 1] & 0x0f;
    return String((((h[o] & 0x7f) << 24) | (h[o + 1] << 16) | (h[o + 2] << 8) | h[o + 3]) % 1_000_000).padStart(6, '0');
};
const codigoNoPasso = (b32: string, deslocamento = 0) => hotp(b32, Math.floor(Date.now() / 1000 / 30) + deslocamento);
const pausa = (ms: number) => new Promise((r) => setTimeout(r, ms));

// ---- normalização: ids, e-mails, tokens (viram as claims sem iat/exp) e segredos aleatórios
const ids = new Map<string, string>(Object.entries(U).map(([k, v]) => [v.id, `<id_${k}>`]));
const emails = Object.entries(U).map(([k, v]) => [v.email, `<email_${k}>`] as [string, string]);
const ehJwt = (s: string) => /^[\w-]+\.[\w-]+\.[\w-]+$/.test(s);
const ordenado = (v: unknown): unknown => (Array.isArray(v) ? v.map(ordenado) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v as object).sort().map((k) => [k, ordenado((v as any)[k])])) : v);
const TOKENS = new Set(['token', 'challengeToken', 'setupToken']);
const DATAS = new Set(['piso', 'confirmadoEm']);
function normalizar(v: unknown, chave = ''): unknown {
    if (Array.isArray(v)) return v.map((x) => (chave === 'backupCodes' && typeof x === 'string' ? (/^[A-Z2-9]{5}-[A-Z2-9]{5}$/.test(x) ? '<codigo de recuperação>' : x) : normalizar(x, chave)));
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v as object).map(([k, x]) => [k, normalizar(x, k)]));
    if (typeof v === 'number' && chave === 'id') return ids.get(String(v)) ?? v;
    if (typeof v !== 'string') return v;
    if (TOKENS.has(chave) && ehJwt(v)) {
        const c = jwt.decode(v) as Record<string, unknown>;
        const { iat, exp, ...resto } = c;
        return normalizar({ ...resto, ttl: Number(exp) - Number(iat), mk: resto.mk === impMaster ? '<mk>' : resto.mk }, 'claims');
    }
    if (DATAS.has(chave) && /^\d{4}-\d\d-\d\dT/.test(v)) return '<data>';
    if (chave === 'secret') return v.replace(/^[A-Z2-7]{32}$/, '<secret>');
    if (chave === 'otpauthUri') return trocarEmails(decodeURIComponent(v).replace(/secret=[A-Z2-7]+/, 'secret=<secret>'));
    if (chave === 'mk') return v === impMaster ? '<mk>' : v;
    if (ids.has(v) && ['sub', 'id'].includes(chave)) return ids.get(v);
    return trocarEmails(v);
}
function trocarEmails(v: string): string {
    let s = v;
    for (const [de, para] of emails) s = s.split(de).join(para);
    return s;
}

const saida: [string, number, unknown][] = [];
type Cab = Record<string, string>;
let seq = 0;
async function passo(nome: string, metodo: string, caminho: string, corpo?: unknown, cab: Cab = {}, token?: string | null) {
    seq += 1;
    const r = await fetch(`${base}${caminho}`, {
        method: metodo,
        headers: { 'content-type': 'application/json', 'x-real-ip': `${ipBase}.${seq}`, ...(token ? { authorization: `Bearer ${token}` } : {}), ...cab },
        body: corpo === undefined ? undefined : JSON.stringify(corpo),
    });
    const texto = await r.text();
    let resp: unknown = texto;
    try { resp = JSON.parse(texto); } catch { /* texto puro */ }
    const extra = r.status === 429 ? { retryAfter: r.headers.get('retry-after') ? '<retry-after>' : null } : {};
    saida.push([nome, r.status, ordenado(normalizar(typeof resp === 'object' && resp ? { ...(resp as object), ...extra } : resp))]);
    return resp as any;
}
const login = (nome: string, u: string, senha = senhaTeste, cab: Cab = {}) => passo(nome, 'POST', '/auth/login', { email: U[u].email, password: senha, app_id: APP }, cab);

async function main() {
    // ---------- validação e lista negra
    await passo('login sem corpo', 'POST', '/auth/login', {});
    await passo('login sem senha', 'POST', '/auth/login', { email: U.a.email });
    await passo('login conta inexistente', 'POST', '/auth/login', { email: `nao-existe-${U.a.email}`, password: 'x', app_id: APP });
    const mesmoIp = { 'x-real-ip': `${ipBase}.200` };
    await login('login senha errada 1', 'a', 'senha-errada', mesmoIp);
    await login('login senha errada 2', 'a', 'senha-errada', mesmoIp);
    await login('login senha errada 3 bloqueia o ip', 'a', 'senha-errada', mesmoIp);
    await login('login senha certa com ip bloqueado', 'a', senhaTeste, mesmoIp);
    await passo('2fa verify com ip bloqueado sem desafio', 'POST', '/auth/2fa/verify', { codigo: '123456' }, mesmoIp);
    await login('login conta desativada', 'c');
    await login('login 2FA exigido e não configurado', 'b');
    await passo('login app inexistente', 'POST', '/auth/login', { email: U.a.email, password: senhaTeste, app_id: '999999' });
    await passo('login app ilegível', 'POST', '/auth/login', { email: U.a.email, password: senhaTeste, app_id: 'abc' });
    await passo('login painel', 'POST', '/auth/login', { email: U.a.email, password: senhaTeste, painel: true });
    await passo('login master chave errada', 'POST', '/auth/login', { email: 'master@infra.local', password: masterKey + 'x' });
    await passo('login master', 'POST', '/auth/login', { email: 'master@infra.local', password: masterKey });
    await passo('login chave do telegram errada', 'POST', '/auth/login', { email: U.a.email, password: senhaTeste, app_id: APP }, { 'x-telegram-key': 'errada' });

    // ---------- desafio de 2FA → sessão
    const desafioA = (await login('login 2FA ativo', 'a')).challengeToken as string;
    const desafioH = (await login('login 2FA ativo (h)', 'h')).challengeToken as string;
    await passo('verify sem desafio', 'POST', '/auth/2fa/verify', { codigo: '123456' });
    await passo('verify sem código', 'POST', '/auth/2fa/verify', { challengeToken: desafioH });
    await passo('verify desafio ilegível', 'POST', '/auth/2fa/verify', { challengeToken: 'lixo', codigo: '123456' });
    await passo('verify desafio vencido', 'POST', '/auth/2fa/verify', { challengeToken: assinar({ sub: U.h.id, app_id: APP, action: '2fa-challenge' }, -30), codigo: '123456' });
    await passo('verify com sessão no lugar do desafio', 'POST', '/auth/2fa/verify', { challengeToken: sessao('h'), codigo: '123456' });
    await passo('verify código errado', 'POST', '/auth/2fa/verify', { challengeToken: desafioA, codigo: '000000' });
    const codigoCerto = codigoNoPasso(D.secret);
    const sessaoA = (await passo('verify código certo', 'POST', '/auth/2fa/verify', { challengeToken: desafioA, codigo: codigoCerto })).token as string;
    await passo('verify código reutilizado', 'POST', '/auth/2fa/verify', { challengeToken: desafioA, codigo: codigoCerto });
    await passo('verify-backup certo', 'POST', '/auth/2fa/verify-backup', { challengeToken: desafioA, backupCode: D.backups[0].codigo.toLowerCase() });
    await passo('verify-backup reutilizado', 'POST', '/auth/2fa/verify-backup', { challengeToken: desafioA, backupCode: D.backups[0].codigo });
    await passo('verify além do limite', 'POST', '/auth/2fa/verify-backup', { challengeToken: desafioA, backupCode: D.backups[1].codigo });
    await passo('verify-backup sem código', 'POST', '/auth/2fa/verify-backup', { challengeToken: desafioH });

    // ---------- gestão do 2FA (conta d, sem 2FA; a sessão e o passe de enrolamento são assinados aqui)
    const sd = sessao('d');
    const passe = () => assinar({ sub: U.d.id, email: U.d.email, app_id: APP, role: 'user', action: '2fa-setup' });
    await passo('status sem cabeçalho', 'GET', '/auth/2fa/status');
    await passo('status formato inválido', 'GET', '/auth/2fa/status', undefined, { authorization: 'Basic' });
    await passo('status token inválido', 'GET', '/auth/2fa/status', undefined, {}, 'lixo');
    await passo('status com desafio', 'GET', '/auth/2fa/status', undefined, {}, desafioA);
    await passo('status de d', 'GET', '/auth/2fa/status', undefined, {}, sd);
    await passo('status com app suspenso', 'GET', '/auth/2fa/status', undefined, {}, assinar({ sub: U.d.id, email: U.d.email, app_id: '999999', role: 'user' }));
    await passo('status de a (ativo)', 'GET', '/auth/2fa/status', undefined, {}, sessaoA);
    await passo('setup sem código de e-mail', 'POST', '/auth/2fa/setup', {}, {}, sd);
    const setup = await passo('setup com o passe de enrolamento', 'POST', '/auth/2fa/setup', {}, {}, passe());
    await passo('verify-setup código errado', 'POST', '/auth/2fa/verify-setup', { codigo: '000000' }, {}, passe());
    const confirmado = await passo('verify-setup', 'POST', '/auth/2fa/verify-setup', { codigo: codigoNoPasso(setup.secret) }, {}, passe());
    await pausa(1200);
    await passo('sessão anterior ao piso', 'GET', '/auth/2fa/status', undefined, {}, sd);
    await passo('status depois de ativar', 'GET', '/auth/2fa/status', undefined, {}, confirmado.token);
    await passo('setup com 2FA já ativo', 'POST', '/auth/2fa/setup', {}, {}, passe());
    await passo('backup-codes código errado', 'POST', '/auth/2fa/backup-codes', { codigo: '000000' }, {}, confirmado.token);
    const novos = await passo('backup-codes', 'POST', '/auth/2fa/backup-codes', { codigo: codigoNoPasso(setup.secret, 1) }, {}, confirmado.token);
    await passo('backup-codes de a sem código', 'POST', '/auth/2fa/backup-codes', {}, {}, sessaoA);
    await passo('backup-codes de a pelo GET', 'GET', '/auth/2fa/backup-codes?code=000000', undefined, {}, sessaoA);
    await passo('disable sem código', 'POST', '/auth/2fa/disable', {}, {}, confirmado.token);
    await passo('disable com o passe', 'POST', '/auth/2fa/disable', { codigo: '123456' }, {}, passe());
    await passo('disable com código de recuperação', 'POST', '/auth/2fa/disable', { backupCode: (novos.backupCodes as string[])[0] }, {}, confirmado.token);
    await passo('disable sem 2FA ativo', 'POST', '/auth/2fa/disable', { backupCode: (novos.backupCodes as string[])[1] }, {}, confirmado.token);
    await passo('gestão além do limite', 'POST', '/auth/2fa/backup-codes', { codigo: '123456' }, {}, confirmado.token);

    // ---------- renovar, piso de sessão e sair
    await passo('refresh sem cabeçalho', 'POST', '/auth/refresh');
    await passo('refresh formato inválido', 'POST', '/auth/refresh', undefined, { authorization: 'Bearer' });
    await passo('refresh token ilegível', 'POST', '/auth/refresh', undefined, {}, 'lixo');
    await passo('refresh com desafio', 'POST', '/auth/refresh', undefined, {}, desafioA);
    await passo('refresh de sessão', 'POST', '/auth/refresh', undefined, {}, sessaoA);
    await passo('refresh vencido há 1 h', 'POST', '/auth/refresh', undefined, {}, sessao('a', {}, agora() - 7200, 3600));
    await passo('refresh vencido há 8 dias', 'POST', '/auth/refresh', undefined, {}, sessao('a', {}, agora() - 9 * 86400, 3600));
    await passo('refresh de conta desativada', 'POST', '/auth/refresh', undefined, {}, sessao('c'));
    await passo('refresh de usuário inexistente', 'POST', '/auth/refresh', undefined, {}, assinar({ sub: '99999999', email: 'x@exemplo.invalid', app_id: APP, role: 'user' }));
    await passo('refresh anterior ao piso', 'POST', '/auth/refresh', undefined, {}, sd);
    await passo('refresh com aparelho sem vaga', 'POST', '/auth/refresh', undefined, {}, sessao('a', { apa: 'aparelho-que-nao-existe-1234' }));
    await passo('refresh do master', 'POST', '/auth/refresh', undefined, {}, assinar({ sub: '0', email: 'master@infra.local', app_id: '0', role: 'admin', mk: impMaster }, 3600));
    await passo('refresh do master com chave trocada', 'POST', '/auth/refresh', undefined, {}, assinar({ sub: '0', email: 'master@infra.local', app_id: '0', role: 'admin', mk: 'chave-antiga-xx' }, 3600));
    await passo('piso sem cabeçalho', 'GET', '/auth/session-floor');
    await passo('piso token ilegível', 'GET', '/auth/session-floor', undefined, {}, 'lixo');
    await passo('piso de a', 'GET', '/auth/session-floor', undefined, {}, sessaoA);
    await passo('piso de d (carimbado)', 'GET', '/auth/session-floor', undefined, {}, sd);
    await passo('piso de token vencido', 'GET', '/auth/session-floor', undefined, {}, sessao('a', {}, agora() - 9 * 86400, 3600));
    await passo('piso de aparelho sem vaga', 'GET', '/auth/session-floor', undefined, {}, sessao('a', { apa: 'aparelho-que-nao-existe-1234' }));
    await passo('logout sem token', 'POST', '/auth/logout');
    await passo('logout com token', 'POST', '/auth/logout', undefined, {}, sessaoA);
    await passo('logout com token ilegível', 'POST', '/auth/logout', undefined, {}, 'lixo');

    // ---------- link de senha
    const pwf = (u: string) => createHash('sha256').update(U[u].hash).digest('hex').slice(0, 16);
    const link = (u: string, extra: Record<string, unknown> = {}) => assinar({ sub: U[u].id, action: 'setup-password', pwf: pwf(u), ...extra }, 86400);
    await passo('senha sem corpo', 'POST', '/auth/setup-password', {});
    await passo('senha com link ilegível', 'POST', '/auth/setup-password', { token: 'lixo', novaSenha: 'Nova-Senha-1' });
    await passo('senha com outro tipo de token', 'POST', '/auth/setup-password', { token: desafioA, novaSenha: 'Nova-Senha-1' });
    await passo('senha de usuário inexistente', 'POST', '/auth/setup-password', { token: assinar({ sub: '99999999', action: 'setup-password', pwf: 'x' }), novaSenha: 'Nova-Senha-1' });
    await passo('senha com link sem impressão', 'POST', '/auth/setup-password', { token: assinar({ sub: U.e.id, action: 'setup-password' }), novaSenha: 'Nova-Senha-1' });
    await passo('senha com impressão errada', 'POST', '/auth/setup-password', { token: link('e', { pwf: 'errada' }), novaSenha: 'Nova-Senha-1' });
    const tokenE = link('e');
    await passo('senha da conta sem 2FA', 'POST', '/auth/setup-password', { token: tokenE, novaSenha: 'Nova-Senha-1' });
    await passo('senha com o link já usado', 'POST', '/auth/setup-password', { token: tokenE, novaSenha: 'Nova-Senha-2' });
    await passo('senha da conta com 2FA ativo', 'POST', '/auth/setup-password', { token: link('f'), novaSenha: 'Nova-Senha-1' });
    await passo('senha da conta com 2FA exigido', 'POST', '/auth/setup-password', { token: link('g'), novaSenha: 'Nova-Senha-1' });

    // ---------- delegação ao bot
    await passo('delegar sem chave', 'POST', '/auth/service/delegate', { userId: U.a.id });
    await passo('delegar chave errada', 'POST', '/auth/service/delegate', { userId: U.a.id }, { 'x-service-key': 'errada' });
    await passo('delegar pela borda pública', 'POST', '/auth/service/delegate', { userId: U.a.id }, { 'x-service-key': chaveServico, 'cf-ray': 'abc' });
    await passo('delegar sem usuário', 'POST', '/auth/service/delegate', {}, { 'x-service-key': chaveServico });
    await passo('delegar usuário ilegível', 'POST', '/auth/service/delegate', { userId: 'abc' }, { 'x-service-key': chaveServico });
    await passo('delegar usuário inexistente', 'POST', '/auth/service/delegate', { userId: '99999999' }, { 'x-service-key': chaveServico });
    await passo('delegar conta desativada', 'POST', '/auth/service/delegate', { user_id: U.c.id }, { 'x-service-key': chaveServico });
    await passo('delegar app fora da lista', 'POST', '/auth/service/delegate', { userId: U.a.id }, { 'x-service-key': chaveServico });

    // ---------- conta do app no "Meu cofre"
    await passo('conta-do-app sem sessão', 'GET', '/cofre/conta-do-app');
    await passo('conta-do-app', 'GET', '/cofre/conta-do-app', undefined, {}, sessao('a'));
}

main().then(() => console.log(JSON.stringify(saida))).catch((e) => { console.error(e); process.exit(1); });
