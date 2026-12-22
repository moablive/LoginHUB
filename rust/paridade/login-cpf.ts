/**
 * Roteiro de paridade do login da conta de CPF (fase 4b): vagas de aparelho, aparelho confiável, liberação pelo admin, Telegram do bot,
 * biometria e aprovação por QR. A MESMA sequência contra uma API (Node ou Rust), com apps e contas descartáveis criados e apagados aqui
 * (nenhum app real é tocado). A decisão do admin (liberar, recusar, aprovar o QR) é simulada por SQL. Imprime
 * `[passo, status, corpo normalizado]` e, no fim, o estado que ficou no banco. Roda dentro do contêiner Node (`ts-node --transpile-only`).
 *
 *   login-cpf.ts <base> <prefixo-de-ip> <marca>
 */
import { createCipheriv, createHmac, randomBytes } from 'crypto';
// eslint-disable-next-line @typescript-eslint/no-var-requires
const jwt = require('jsonwebtoken');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const bcrypt = require('bcryptjs');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const { Pool } = require('pg');

const [base, ipBase, marca] = process.argv.slice(2) as string[];
const SENHA = `Cpf-Teste-${marca}`;
const pg = new Pool({ host: process.env.DB_HOST, port: Number(process.env.DB_PORT ?? 5432), database: process.env.DB_NAME, user: process.env.DB_USER, password: process.env.DB_PASSWORD });
const q = async (sql: string, p: unknown[] = []) => (await pg.query(sql, p)).rows as any[];
const chaveTelegram = process.env.HUB_TELEGRAM_KEY as string;

// ---- TOTP e cifra do segredo, como a API grava
const bruta = process.env.TWOFA_ENC_KEY as string;
const chave2fa = /^[0-9a-fA-F]{64}$/.test(bruta) ? Buffer.from(bruta, 'hex') : Buffer.from(bruta, 'base64');
const B32 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
const SEGREDO = Array.from(randomBytes(20), (b) => B32[b % 32]).join('').slice(0, 32);
const cifrar = (t: string) => { const iv = randomBytes(12); const c = createCipheriv('aes-256-gcm', chave2fa, iv); const ct = Buffer.concat([c.update(t, 'utf8'), c.final()]); return `v1:${iv.toString('base64')}:${c.getAuthTag().toString('base64')}:${ct.toString('base64')}`; };
const hotp = (contador: number): string => {
    let bits = 0, valor = 0; const bytes: number[] = [];
    for (const c of SEGREDO) { valor = (valor << 5) | B32.indexOf(c); bits += 5; if (bits >= 8) { bytes.push((valor >>> (bits - 8)) & 255); bits -= 8; } }
    const buf = Buffer.alloc(8); buf.writeBigUInt64BE(BigInt(contador));
    const h = createHmac('sha1', Buffer.from(bytes)).update(buf).digest(); const o = h[h.length - 1] & 0x0f;
    return String((((h[o] & 0x7f) << 24) | (h[o + 1] << 16) | (h[o + 2] << 8) | h[o + 3]) % 1_000_000).padStart(6, '0');
};
const codigo = (desloc: number) => hotp(Math.floor(Date.now() / 1000 / 30) + desloc);

// ---- contas e apps descartáveis
const cpfs: Record<string, string> = {};
const usuarios: Record<string, number> = {};
const apps: Record<string, number> = {};
let contadorCpf = 0;
const novoCpf = () => `9${marca.slice(-6)}${String(Date.now() % 1000).padStart(3, '0')}${contadorCpf++}`.slice(0, 11).padEnd(11, '0');
async function criarApp(nome: string, flags: string) {
    const [a] = await q(`insert into aplicativos (nome, status, usa_login_hub, ordem, painel_do_hub, cofre_liberado, aparelho_confiavel, biometria_obrigatoria, liberacao_aparelho, computador_so_app, login_por_codigo, webauthn_rp_id, platform_url)
        values ($1, 'ativo', true, 0, false, false, ${flags}, 'exemplo.invalid', $2) returning id`, [`rsteste-${nome}-${marca}`, `https://${nome}.exemplo.invalid`]);
    apps[nome] = a.id;
}
async function criarUsuario(papel: string, app: string, nivel = 3, doisFatores = false) {
    const cpf = novoCpf();
    const [u] = await q(`insert into usuarios (app_id, nome, email, senha_hash, nivel_acesso_id, status) values ($1, 'rsteste', $2, $3, $4, 'ativo') returning id`, [apps[app], cpf, bcrypt.hashSync(SENHA, 4), nivel]);
    if (doisFatores) await q(`insert into usuarios_2fa (usuario_id, secret_cifrado, ativo, obrigatorio, confirmado_em) values ($1, $2, true, false, now() at time zone 'utc')`, [u.id, cifrar(SEGREDO)]);
    cpfs[papel] = cpf; usuarios[papel] = u.id;
}
async function limpar() {
    const ids = Object.values(usuarios);
    if (ids.length) {
        for (const t of ['login_aparelhos', 'usuarios_aparelho', 'aparelhos_liberados', 'liberacoes_aparelho', 'aprovacoes_qr', 'usuarios_passkeys', 'usuarios_2fa_backup_codes', 'usuarios_2fa']) await q(`delete from ${t} where usuario_id = any($1)`, [ids]);
        await q('delete from usuarios where id = any($1)', [ids]);
    }
    await q(`delete from login_bloqueios where alvo like '10.250.%' or alvo like '10.251.%'`);
    if (Object.keys(apps).length) await q('delete from aplicativos where id = any($1)', [Object.values(apps)]);
}

// ---- normalização
const ordenado = (v: unknown): unknown => (Array.isArray(v) ? v.map(ordenado) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v as object).sort().map((k) => [k, ordenado((v as any)[k])])) : v);
const ehJwt = (s: string) => /^[\w-]+\.[\w-]+\.[\w-]+$/.test(s);
const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
function texto(v: string): string {
    let s = v.replace(UUID, '<uuid>').split(marca).join('<M>');
    for (const [p, c] of Object.entries(cpfs)) s = s.split(c).join(`<cpf_${p}>`);
    return s;
}
function normalizar(v: unknown, chave = ''): unknown {
    if (Array.isArray(v)) return v.map((x) => normalizar(x, chave));
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v as object).map(([k, x]) => [k, normalizar(x, k)]));
    if (typeof v === 'number') {
        if (chave === 'numero') return '<n>';
        if (chave === 'expiresIn' && v > 1800) return '<~24h>';
        if (chave === 'id') { const p = Object.entries(usuarios).find(([, i]) => i === v); return p ? `<id_${p[0]}>` : v; }
        return v;
    }
    if (typeof v !== 'string') return v;
    if (['token', 'challengeToken'].includes(chave) && ehJwt(v)) {
        const { iat, exp, ...resto } = jwt.decode(v) as Record<string, unknown>;
        const sub = Object.entries(usuarios).find(([, i]) => String(i) === String(resto.sub));
        const appn = Object.entries(apps).find(([, i]) => String(i) === String(resto.app_id));
        return normalizar({ ...resto, sub: sub ? `<id_${sub[0]}>` : resto.sub, app_id: appn ? `<app_${appn[0]}>` : resto.app_id, ttl: Number(exp) - Number(iat) }, 'claims');
    }
    if (chave === 'aparelho_confianca') return '<chave do aparelho>';
    if (['piso', 'confirmadoEm'].includes(chave) && /^\d{4}-\d\d-\d\dT/.test(v)) return '<data>';
    if (chave === 'id') {
        const u = Object.entries(usuarios).find(([, i]) => String(i) === v);
        if (u) return `<id_${u[0]}>`;
        const a = Object.entries(apps).find(([, i]) => String(i) === v);
        if (a) return `<app_${a[0]}>`;
    }
    if (chave === 'sub') { const p = Object.entries(usuarios).find(([, i]) => String(i) === v); if (p) return `<id_${p[0]}>`; }
    return texto(v);
}

const saida: [string, number, unknown][] = [];
let seq = 0;
type Cab = Record<string, string>;
const UA_CEL = 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0)';
const UA_PC = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)';
async function passo(nome: string, metodo: string, caminho: string, corpo?: unknown, cab: Cab = {}, token?: string | null) {
    seq += 1;
    const r = await fetch(`${base}${caminho}`, {
        method: metodo,
        headers: { 'content-type': 'application/json', 'x-real-ip': `${ipBase}.${seq}`, 'user-agent': UA_CEL, ...(token ? { authorization: `Bearer ${token}` } : {}), ...cab },
        body: corpo === undefined ? undefined : JSON.stringify(corpo),
    });
    const t = await r.text();
    let resp: unknown = t;
    try { resp = JSON.parse(t); } catch { /* texto puro */ }
    saida.push([nome, r.status, ordenado(normalizar(resp))]);
    return resp as any;
}
const dev = (n: string) => `aparelho-${n}-${marca}-0123456789`;
const entrar = (nome: string, papel: string, app: string, aparelho: string | null, extra: Record<string, unknown> = {}, cab: Cab = {}) =>
    passo(nome, 'POST', '/auth/login', { email: cpfs[papel], password: SENHA, app_id: String(apps[app]), ...(aparelho ? { aparelho_id: dev(aparelho), aparelho_nome: `Aparelho ${aparelho}` } : {}), ...extra }, cab);
const verificar = (nome: string, desafio: string, desloc: number) => passo(nome, 'POST', '/auth/2fa/verify', { challengeToken: desafio, codigo: codigo(desloc) });
const estado = (nome: string, desafio: string) => passo(nome, 'POST', '/auth/qr/estado', { challengeToken: desafio });

async function main() {
    await criarApp('v', 'true, false, false, false, false');
    await criarApp('l', 'false, false, true, true, false');
    await criarApp('b', 'false, true, false, false, false');
    await criarUsuario('v1', 'v', 3, true);
    await criarUsuario('v2', 'v', 6, true);
    await criarUsuario('l1', 'l'); await criarUsuario('l2', 'l'); await criarUsuario('l3', 'l'); await criarUsuario('l4', 'l'); await criarUsuario('l5', 'l');
    await criarUsuario('b1', 'b'); await criarUsuario('b2', 'b');
    const PC = { 'user-agent': UA_PC };

    // ---------- vagas, aparelho confiável (app v)
    await entrar('v1 sem id de aparelho', 'v1', 'v', null);
    const d1 = (await entrar('v1 celular 1: desafio', 'v1', 'v', 'cel1')).challengeToken;
    const s1 = await verificar('v1 celular 1: sessão e chave', d1, -1);
    await entrar('v1 outro celular: vaga ocupada', 'v1', 'v', 'cel2');
    const d3 = (await entrar('v1 computador: desafio', 'v1', 'v', 'pc1', {}, PC)).challengeToken;
    const s3 = await verificar('v1 computador: sessão', d3, 0);
    await passo('v1 refresh do celular', 'POST', '/auth/refresh', undefined, {}, s1.token);
    await passo('v1 piso do celular', 'GET', '/auth/session-floor', undefined, {}, s1.token);
    await entrar('v1 celular 1 com a chave: entra direto', 'v1', 'v', 'cel1', { aparelho_confianca: s1.aparelho_confianca });
    await entrar('v1 celular 1 com chave errada: desafio', 'v1', 'v', 'cel1', { aparelho_confianca: 'x'.repeat(43) });
    await passo('v1 sair do celular', 'POST', '/auth/logout', undefined, {}, s1.token);
    await passo('v1 refresh depois de sair', 'POST', '/auth/refresh', undefined, {}, s1.token);
    await passo('v1 piso depois de sair', 'GET', '/auth/session-floor', undefined, {}, s1.token);
    await passo('v1 status com a vaga solta', 'GET', '/auth/2fa/status', undefined, {}, s1.token);
    await entrar('v1 outro celular na vaga solta', 'v1', 'v', 'cel2');
    await passo('v1 status do computador', 'GET', '/auth/2fa/status', undefined, {}, s3.token);
    const m1 = (await entrar('v2 motorista celular 1', 'v2', 'v', 'celA')).challengeToken;
    await verificar('v2 motorista celular 1: sessão', m1, -1);
    const m2 = (await entrar('v2 motorista celular 2', 'v2', 'v', 'celB')).challengeToken;
    await verificar('v2 motorista celular 2: sessão', m2, 0);
    await entrar('v2 motorista terceiro celular', 'v2', 'v', 'celC');

    // ---------- liberação pelo admin (app l)
    const l1 = (await entrar('l1 celular novo: pedido', 'l1', 'l', 'cel1')).challengeToken;
    await estado('l1 pedido pendente', l1);
    await entrar('l1 o mesmo celular reaproveita o pedido', 'l1', 'l', 'cel1');
    await q(`update liberacoes_aparelho set aprovado_em = now() at time zone 'utc', aprovado_por = 'rsteste' where usuario_id = $1`, [usuarios.l1]);
    const sl = await estado('l1 pedido liberado vira sessão', l1);
    await estado('l1 pedido já usado', l1);
    await entrar('l1 celular liberado com a chave', 'l1', 'l', 'cel1', { aparelho_confianca: sl.aparelho_confianca });
    const l1b = (await entrar('l1 celular com chave errada: novo pedido', 'l1', 'l', 'cel1', { aparelho_confianca: 'y'.repeat(43) })).challengeToken;
    await q(`update liberacoes_aparelho set recusado_em = now() at time zone 'utc', recusado_por = 'rsteste' where usuario_id = $1 and consumido_em is null`, [usuarios.l1]);
    await estado('l1 pedido recusado', l1b);
    await passo('l1 piso do aparelho liberado', 'GET', '/auth/session-floor', undefined, {}, sl.token);
    await passo('l1 refresh do aparelho liberado', 'POST', '/auth/refresh', undefined, {}, sl.token);
    await passo('l1 status do aparelho liberado', 'GET', '/auth/2fa/status', undefined, {}, sl.token);
    await q(`insert into usuarios_passkeys (usuario_id, rp_id, credential_id, public_key, counter, aparelho_id) values ($1, 'exemplo.invalid', $2, 'x', 0, $3)`, [usuarios.l1, `cred-${marca}`, dev('cel1')]);
    await entrar('l1 celular com biometria: use a biometria', 'l1', 'l', 'cel1', { aparelho_confianca: sl.aparelho_confianca });
    await entrar('l1 refazer a biometria: novo pedido', 'l1', 'l', 'cel1', { aparelho_confianca: sl.aparelho_confianca, refazer_biometria: true });
    await entrar('l2 computador fora do app instalado', 'l2', 'l', 'pc1', {}, PC);
    await entrar('l2 computador pelo app instalado', 'l2', 'l', 'pc1', { aparelho_app: 'desktop' }, PC);
    await entrar('l2 sem id de aparelho', 'l2', 'l', null);
    await passo('l2 chave do telegram errada', 'POST', '/auth/login', { email: cpfs.l2, password: SENHA, app_id: String(apps.l) }, { 'x-telegram-key': 'errada' });
    const tg = (await passo('l3 telegram: pedido', 'POST', '/auth/login', { email: cpfs.l3, password: SENHA, app_id: String(apps.l), aparelho_id: `telegram-chat-${marca}-12345`, aparelho_nome: 'Telegram' }, { 'x-telegram-key': chaveTelegram })).challengeToken;
    await q(`update liberacoes_aparelho set aprovado_em = now() at time zone 'utc', aprovado_por = 'rsteste' where usuario_id = $1`, [usuarios.l3]);
    await estado('l3 telegram liberado vira sessão', tg);
    await passo('l3 telegram liberado entra direto', 'POST', '/auth/login', { email: cpfs.l3, password: SENHA, app_id: String(apps.l), aparelho_id: `telegram-chat-${marca}-12345`, aparelho_nome: 'Telegram' }, { 'x-telegram-key': chaveTelegram });
    for (let i = 1; i <= 6; i++) await entrar(`l4 pedido ${i} de 6`, 'l4', 'l', `lote${i}`);
    await estado('estado sem desafio', '');
    await estado('estado com desafio ilegível', 'lixo');
    const venc = jwt.sign({ sub: String(usuarios.l5), app_id: String(apps.l), action: '2fa-challenge', apa: dev('x'), apt: 'celular', met: 'liberacao', lid: '00000000-0000-4000-8000-000000000000' }, process.env.JWT_SECRET, { expiresIn: 300 });
    await estado('estado de pedido inexistente', venc);

    // ---------- biometria obrigatória e aprovação por QR (app b)
    await entrar('b1 celular sem vínculo', 'b1', 'b', 'cel1');
    await entrar('b1 computador sem vínculo', 'b1', 'b', 'pc1', {}, PC);
    await q(`insert into usuarios_passkeys (usuario_id, rp_id, credential_id, public_key, counter, vaga) values ($1, 'exemplo.invalid', $2, 'x', 0, 'celular')`, [usuarios.b2, `cred2-${marca}`]);
    await entrar('b2 celular vinculado: use a biometria', 'b2', 'b', 'cel1');
    const qr = await entrar('b2 computador: QR', 'b2', 'b', 'pc1', {}, PC);
    await estado('b2 QR pendente', qr.challengeToken);
    await q(`update aprovacoes_qr set aprovado_em = now() at time zone 'utc' where usuario_id = $1`, [usuarios.b2]);
    await estado('b2 QR aprovado vira sessão', qr.challengeToken);
    await estado('b2 QR já usado', qr.challengeToken);
    const qr2 = await entrar('b2 computador: outro QR', 'b2', 'b', 'pc1', {}, PC);
    await q(`update aprovacoes_qr set recusado_em = now() at time zone 'utc' where usuario_id = $1 and consumido_em is null`, [usuarios.b2]);
    await estado('b2 QR recusado', qr2.challengeToken);
    const qr3 = await entrar('b2 computador: QR que vence', 'b2', 'b', 'pc1', {}, PC);
    await q(`update aprovacoes_qr set expira_em = now() at time zone 'utc' - interval '1 minute' where usuario_id = $1 and consumido_em is null and recusado_em is null`, [usuarios.b2]);
    await estado('b2 QR vencido', qr3.challengeToken);

    // ---------- o que ficou no banco
    const ids = Object.values(usuarios);
    const nome = (id: number) => Object.entries(usuarios).find(([, i]) => i === id)?.[0] ?? String(id);
    const linhas = async (rotulo: string, sql: string) => {
        const r = (await q(sql, [ids])).map((x) => `${nome(x.u)}|${Object.entries(x).filter(([k]) => k !== 'u').map(([, v]) => texto(String(v))).join('|')}`).sort();
        saida.push([`banco: ${rotulo}`, 0, r]);
    };
    await linhas('vagas', `select usuario_id u, tipo, aparelho_id, (aparelho_nome is not null) nome, (confianca_hash is not null) confia from usuarios_aparelho where usuario_id = any($1)`);
    await linhas('liberados', `select usuario_id u, tipo, aparelho_id, (confianca_hash is not null) confia, (removido_em is not null) removido, liberado_por from aparelhos_liberados where usuario_id = any($1)`);
    await linhas('pedidos', `select usuario_id u, tipo, aparelho_id, (aprovado_em is not null) aprovado, (recusado_em is not null) recusado, (consumido_em is not null) consumido, aprovado_por from liberacoes_aparelho where usuario_id = any($1)`);
    await linhas('qr', `select usuario_id u, tipo, (aprovado_em is not null) aprovado, (recusado_em is not null) recusado, (consumido_em is not null) consumido from aprovacoes_qr where usuario_id = any($1)`);
    await linhas('passkeys', `select usuario_id u, coalesce(vaga,'-') vaga, coalesce(aparelho_id,'-') ap, (revogada_em is not null) revogada from usuarios_passkeys where usuario_id = any($1)`);
    await linhas('registro', `select usuario_id u, evento, coalesce(tipo,'') tipo, coalesce(detalhe,'') detalhe, (aparelho_id is not null) tem_id from login_aparelhos where usuario_id = any($1)`);
}

main()
    .then(async () => { await limpar(); await pg.end(); console.log(JSON.stringify(saida)); })
    .catch(async (e) => { console.error(e); await limpar().catch(() => undefined); await pg.end().catch(() => undefined); process.exit(1); });
