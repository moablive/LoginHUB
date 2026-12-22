/**
 * Roteiro de paridade do login por código (fase 4c): código de login por e-mail (primeiro fator e segundo fator) e código de artista.
 * A MESMA sequência contra uma API (Node ou Rust), com apps e contas descartáveis criados e apagados aqui. O código real só existe
 * no e-mail: o roteiro troca o HMAC gravado por um conhecido (as chaves derivam do JWT_SECRET, que o contêiner tem). Nenhum e-mail
 * chega a ninguém (os destinos são @exemplo.invalid; a Node tenta enviar e o SMTP recusa). Imprime `[passo, status, corpo]` e o estado do banco.
 *
 *   login-codigo.ts <base> <prefixo-de-ip> <marca>
 */
import { createHmac } from 'crypto';
// eslint-disable-next-line @typescript-eslint/no-var-requires
const jwt = require('jsonwebtoken');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const bcrypt = require('bcryptjs');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const { Pool } = require('pg');

const [base, ipBase, marca] = process.argv.slice(2) as string[];
const SENHA = `Cod-Teste-${marca}`;
const JWT_SECRET = process.env.JWT_SECRET as string;
const pg = new Pool({ host: process.env.DB_HOST, port: Number(process.env.DB_PORT ?? 5432), database: process.env.DB_NAME, user: process.env.DB_USER, password: process.env.DB_PASSWORD });
const q = async (sql: string, p: unknown[] = []) => (await pg.query(sql, p)).rows as any[];
const pausa = (ms: number) => new Promise((r) => setTimeout(r, ms));

// ---- as chaves derivadas, como as duas APIs as calculam
const hm = (chave: string | Buffer, texto: string) => createHmac('sha256', chave).update(texto).digest();
const chaveEmail = hm(JWT_SECRET, 'login-codigo-email-v1');
const hashEmailCodigo = (id: string, codigo: string) => hm(chaveEmail, `codigo:${id}:${codigo}`).toString('hex');
const chaveArtista = hm(JWT_SECRET, 'codigo-artista-hmac-v1');
const hashArtista = (corpo: string) => hm(chaveArtista, `codigo:${corpo}`).toString('hex');
const CODIGO = '123456';
let inicio = '';

const emails: Record<string, string> = {};
const usuarios: Record<string, number> = {};
const apps: Record<string, number> = {};
async function criarApp(nome: string, flags: string) {
    const [a] = await q(`insert into aplicativos (nome, status, usa_login_hub, ordem, painel_do_hub, cofre_liberado, aparelho_confiavel, biometria_obrigatoria, liberacao_aparelho, computador_so_app, login_por_codigo, webauthn_rp_id, platform_url)
        values ($1, 'ativo', true, 0, false, false, ${flags}, 'exemplo.invalid', $2) returning id`, [`rsteste-${nome}-${marca}`, `https://${nome}.exemplo.invalid`]);
    apps[nome] = a.id;
}
async function criarUsuario(papel: string, app: string, email: string, nivel = 3) {
    const [u] = await q(`insert into usuarios (app_id, nome, email, senha_hash, nivel_acesso_id, status) values ($1, 'rsteste', $2, $3, $4, 'ativo') returning id`, [apps[app], email, bcrypt.hashSync(SENHA, 4), nivel]);
    emails[papel] = email; usuarios[papel] = u.id;
}
async function limpar() {
    const ids = Object.values(usuarios);
    if (ids.length) {
        await q('delete from login_codigos_email where usuario_ids && $1::int[]', [ids]);
        for (const t of ['login_aparelhos', 'usuarios_aparelho', 'aparelhos_liberados', 'liberacoes_aparelho', 'codigos_acesso', 'usuarios_passkeys', 'usuarios_2fa_backup_codes', 'usuarios_2fa']) await q(`delete from ${t} where usuario_id = any($1)`, [ids]);
        await q('delete from usuarios where id = any($1)', [ids]);
    }
    await q(`delete from login_bloqueios where alvo like '10.250.%' or alvo like '10.251.%' or (alvo like 'codigo:%' and criado_em >= $1::timestamp)`, [inicio || '2000-01-01']);
    if (Object.keys(apps).length) await q('delete from aplicativos where id = any($1)', [Object.values(apps)]);
}

// ---- normalização
const ordenado = (v: unknown): unknown => (Array.isArray(v) ? v.map(ordenado) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v as object).sort().map((k) => [k, ordenado((v as any)[k])])) : v);
const ehJwt = (s: string) => /^[\w-]+\.[\w-]+\.[\w-]+$/.test(s);
const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
const idDe = (v: string) => Object.entries(usuarios).find(([, i]) => String(i) === v)?.[0];
const appDe = (v: string) => Object.entries(apps).find(([, i]) => String(i) === v)?.[0];
function texto(v: string): string {
    let s = v.replace(UUID, '<uuid>').split(marca).join('<M>');
    for (const [p, c] of Object.entries(emails)) s = s.split(c).join(`<email_${p}>`);
    return s;
}
function normalizar(v: unknown, chave = ''): unknown {
    if (Array.isArray(v)) return v.map((x) => normalizar(x, chave));
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v as object).map(([k, x]) => [k, normalizar(x, k)]));
    if (typeof v === 'number') return chave === 'expiresIn' && v > 1800 ? '<~24h>' : v;
    if (typeof v !== 'string') return v;
    if (['token', 'challengeToken', 'setupToken'].includes(chave) && ehJwt(v)) {
        const { iat, exp, ...resto } = jwt.decode(v) as Record<string, unknown>;
        return normalizar({ ...resto, sub: idDe(String(resto.sub)) ? `<id_${idDe(String(resto.sub))}>` : resto.sub, app_id: appDe(String(resto.app_id)) ? `<app_${appDe(String(resto.app_id))}>` : resto.app_id, ttl: Number(exp) - Number(iat) }, 'claims');
    }
    if (chave === 'aparelho_confianca') return '<chave do aparelho>';
    if (chave === 'sub' && idDe(v)) return `<id_${idDe(v)}>`;
    if (chave === 'id' && idDe(v)) return `<id_${idDe(v)}>`;
    if (chave === 'id' && appDe(v)) return `<app_${appDe(v)}>`;
    if (chave === 'secret') return v.replace(/^[A-Z2-7]{32}$/, '<secret>');
    if (chave === 'otpauthUri') return texto(decodeURIComponent(v).replace(/secret=[A-Z2-7]+/, 'secret=<secret>'));
    return texto(v);
}

const saida: [string, number, unknown][] = [];
let seq = 0;
type Cab = Record<string, string>;
async function passo(nome: string, metodo: string, caminho: string, corpo?: unknown, cab: Cab = {}, token?: string | null) {
    seq += 1;
    const r = await fetch(`${base}${caminho}`, {
        method: metodo,
        headers: { 'content-type': 'application/json', 'x-real-ip': `${ipBase}.${seq}`, 'user-agent': 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0)', ...(token ? { authorization: `Bearer ${token}` } : {}), ...cab },
        body: corpo === undefined ? undefined : JSON.stringify(corpo),
    });
    const t = await r.text();
    let resp: unknown = t;
    try { resp = JSON.parse(t); } catch { /* texto puro */ }
    saida.push([nome, r.status, ordenado(normalizar(resp))]);
    return resp as any;
}
const dev = (n: string) => `aparelho-${n}-${marca}-0123456789`;

/** O desafio mais novo do e-mail: espera o envio em segundo plano e troca o HMAC por um conhecido. */
async function conhecer(papel: string): Promise<string> {
    for (let i = 0; i < 20; i++) {
        const [l] = await q(`select id::text from login_codigos_email where usuario_ids && $1::int[] and consumido_em is null order by criado_em desc limit 1`, [[usuarios[papel]]]);
        if (l) { await q('update login_codigos_email set codigo_hash = $2 where id = $1::uuid', [l.id, hashEmailCodigo(l.id, CODIGO)]); return l.id; }
        await pausa(250);
    }
    throw new Error(`sem desafio para ${papel}`);
}
async function conhecerId(id: string) { await q('update login_codigos_email set codigo_hash = $2 where id = $1::uuid', [id, hashEmailCodigo(id, CODIGO)]); }
const idDoDesafio = (token: string) => (jwt.decode(token) as any).cid as string;
async function codigoDeArtista(papel: string, corpo: string, extra = '') {
    await q(`insert into codigos_acesso (id, usuario_id, app_id, codigo_hash, codigo_cifrado, final, expira_em ${extra ? ', ' + extra.split('=')[0] : ''})
             values (gen_random_uuid(), $1, (select app_id from usuarios where id = $1), $2, 'x', $3, now() at time zone 'utc' + interval '7 days' ${extra ? ', ' + extra.split('=')[1] : ''})`, [usuarios[papel], hashArtista(corpo), corpo.slice(-4)]);
}

async function main() {
    inicio = (await q("select (now() at time zone 'utc')::text as t"))[0].t;
    await criarApp('e', 'false, false, false, false, false');
    await criarApp('f', 'false, false, false, false, false');
    await criarApp('a', 'false, false, true, false, true');
    await criarApp('s', 'false, false, false, false, true');
    await criarUsuario('e1', 'e', `rsteste-e1-${marca}@exemplo.invalid`);
    await criarUsuario('e2', 'e', `rsteste-e2-${marca}@exemplo.invalid`);
    await criarUsuario('e3', 'e', `rsteste-e3-${marca}@exemplo.invalid`);
    const compartilhado = `rsteste-dup-${marca}@exemplo.invalid`;
    await criarUsuario('d1', 'e', compartilhado);
    await criarUsuario('d2', 'f', compartilhado);
    await criarUsuario('a1', 'a', `rsteste-a1-${marca}@exemplo.invalid`);
    await criarUsuario('a2', 'a', `rsteste-a2-${marca}@exemplo.invalid`);
    await criarUsuario('a3', 'a', `rsteste-a3-${marca}@exemplo.invalid`);
    await criarUsuario('s1', 's', `rsteste-s1-${marca}@exemplo.invalid`);
    await criarUsuario('x1', 'e', `rsteste-x1-${marca}@exemplo.invalid`);

    // ---------- código de login por e-mail (primeiro fator)
    await passo('start sem e-mail', 'POST', '/auth/email/start', {});
    await passo('start e-mail inválido', 'POST', '/auth/email/start', { email: 'sem-arroba' });
    await passo('start de conta existente', 'POST', '/auth/email/start', { email: emails.e1, app_id: String(apps.e) });
    const c1 = await conhecer('e1');
    await passo('start de novo logo em seguida (sem novo código)', 'POST', '/auth/email/start', { email: emails.e1, app_id: String(apps.e) });
    await passo('start de e-mail sem conta', 'POST', '/auth/email/start', { email: `ninguem-${marca}@exemplo.invalid` });
    await passo('start de conta de CPF', 'POST', '/auth/email/start', { email: '12345678901' });
    await passo('start de app só-código', 'POST', '/auth/email/start', { email: emails.s1 });
    await passo('verify sem campos', 'POST', '/auth/email/verify', {});
    await passo('verify desafio ilegível', 'POST', '/auth/email/verify', { challengeId: 'lixo', code: CODIGO });
    await passo('verify código errado', 'POST', '/auth/email/verify', { challengeId: c1, code: '000000', app_id: String(apps.e) });
    const sessaoE1 = await passo('verify código certo', 'POST', '/auth/email/verify', { challengeId: c1, code: ` ${CODIGO.slice(0, 3)} ${CODIGO.slice(3)} `, app_id: String(apps.e), aparelho_id: dev('cel1'), aparelho_nome: 'Aparelho 1' });
    await passo('verify código já usado', 'POST', '/auth/email/verify', { challengeId: c1, code: CODIGO, app_id: String(apps.e) });
    // tentativas esgotadas: o código certo depois de 5 erros não vale
    await passo('start e3', 'POST', '/auth/email/start', { email: emails.e3, app_id: String(apps.e) });
    const c3 = await conhecer('e3');
    for (let i = 1; i <= 5; i++) await passo(`verify e3 errado ${i}`, 'POST', '/auth/email/verify', { challengeId: c3, code: '000000', app_id: String(apps.e) });
    await passo('verify e3 certo depois de 5 erros', 'POST', '/auth/email/verify', { challengeId: c3, code: CODIGO, app_id: String(apps.e) });
    // o mesmo e-mail em dois apps
    await passo('start de e-mail em dois apps', 'POST', '/auth/email/start', { email: compartilhado });
    const cd = await conhecer('d1');
    await passo('verify sem escolher o app', 'POST', '/auth/email/verify', { challengeId: cd, code: CODIGO });
    await passo('verify escolhendo o app', 'POST', '/auth/email/verify', { challengeId: cd, code: CODIGO, app_id: String(apps.f) });

    // ---------- código de e-mail como segundo fator (login por senha de conta sem autenticador)
    const lg = await passo('login por senha de conta sem 2FA: desafio por e-mail', 'POST', '/auth/login', { email: emails.e2, password: SENHA, app_id: String(apps.e), aparelho_id: dev('cel2'), aparelho_nome: 'Aparelho 2' });
    await conhecerId(idDoDesafio(lg.challengeToken));
    await passo('2fa verify sem código', 'POST', '/auth/2fa/verify', { challengeToken: lg.challengeToken });
    await passo('2fa verify código errado', 'POST', '/auth/2fa/verify', { challengeToken: lg.challengeToken, codigo: '000000' });
    const sessaoE2 = await passo('2fa verify código de e-mail', 'POST', '/auth/2fa/verify', { challengeToken: lg.challengeToken, codigo: CODIGO });
    await passo('2fa verify código já usado', 'POST', '/auth/2fa/verify', { challengeToken: lg.challengeToken, codigo: CODIGO });
    // gestão do 2FA com o código do e-mail
    const ec = await passo('2fa email-code', 'POST', '/auth/2fa/email-code', {}, {}, sessaoE2.token);
    await conhecerId(ec.challengeId);
    await passo('2fa setup com código de outro desafio', 'POST', '/auth/2fa/setup', { challengeId: ec.challengeId, codigoEmail: '000000' }, {}, sessaoE2.token);
    await passo('2fa setup com código de e-mail', 'POST', '/auth/2fa/setup', { challengeId: ec.challengeId, codigoEmail: CODIGO }, {}, sessaoE2.token);
    await passo('2fa status de e1 (sessão do código)', 'GET', '/auth/2fa/status', undefined, {}, sessaoE1.token);

    // ---------- código de artista
    await codigoDeArtista('a1', 'ABCDEFGH2345');
    await codigoDeArtista('a2', 'BCDEFGHJ3456');
    await codigoDeArtista('a3', 'CDEFGHJK4567');
    await codigoDeArtista('s1', 'DEFGHJKM5678');
    await codigoDeArtista('x1', 'EFGHJKMN6789');
    const art = (nome: string, codigo: unknown, extra: Record<string, unknown> = {}, cab: Cab = {}) =>
        passo(nome, 'POST', '/auth/codigo-artista', { codigo, app_id: String(apps.a), ...extra }, cab);
    await art('artista sem código', undefined);
    await art('artista código malformado', 'curto');
    await art('artista código inexistente', 'AW-ZZZZ-ZZZZ-ZZZZ');
    await art('artista código de app sem código', 'EFGH-JKMN-6789');
    await art('artista sem id de aparelho', 'aw-abcd-efgh-2345');
    const pedido = await art('artista celular novo: pedido de liberação', 'AW-ABCD-EFGH-2345', { aparelho_id: dev('art1'), aparelho_nome: 'Aparelho art1' });
    await passo('login por senha no app só-código', 'POST', '/auth/login', { email: emails.a1, password: SENHA, app_id: String(apps.a) });
    await passo('start no app só-código', 'POST', '/auth/email/start', { email: emails.a1, app_id: String(apps.a) });
    await passo('artista pedido pendente', 'POST', '/auth/qr/estado', { challengeToken: pedido.challengeToken });
    await q(`update liberacoes_aparelho set aprovado_em = now() at time zone 'utc', aprovado_por = 'rsteste' where usuario_id = $1`, [usuarios.a1]);
    const sessaoArt = await passo('artista pedido liberado vira sessão', 'POST', '/auth/qr/estado', { challengeToken: pedido.challengeToken });
    await passo('artista refresh', 'POST', '/auth/refresh', undefined, {}, sessaoArt.token);
    await passo('artista piso', 'GET', '/auth/session-floor', undefined, {}, sessaoArt.token);
    await art('artista de novo com a chave do aparelho', 'AW-ABCD-EFGH-2345', { aparelho_id: dev('art1'), aparelho_nome: 'Aparelho art1', aparelho_confianca: sessaoArt.aparelho_confianca });
    await art('artista computador fora do app', 'AW-BCDE-FGHJ-3456', { aparelho_id: dev('art2'), aparelho_nome: 'PC' }, { 'user-agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)' });
    await q(`update codigos_acesso set revogado_em = now() at time zone 'utc' where usuario_id = $1`, [usuarios.a2]);
    await art('artista código revogado', 'AW-BCDE-FGHJ-3456', { aparelho_id: dev('art2'), aparelho_nome: 'Aparelho art2' });
    await q(`update codigos_acesso set expira_em = now() at time zone 'utc' - interval '1 hour' where usuario_id = $1`, [usuarios.a3]);
    await art('artista nunca usado e vencido', 'AW-CDEF-GHJK-4567', { aparelho_id: dev('art3'), aparelho_nome: 'Aparelho art3' });
    await art('artista de app que não usa código', 'AW-EFGH-JKMN-6789', { app_id: String(apps.e), aparelho_id: dev('art4'), aparelho_nome: 'Aparelho art4' });
    for (let i = 1; i <= 3; i++) await passo(`artista código errado ${i} (lista negra)`, 'POST', '/auth/codigo-artista', { codigo: `AW-ZZZZ-ZZZZ-ZZ${i}Z`, app_id: String(apps.a) }, { 'x-real-ip': `${ipBase}.250` });
    await passo('artista com o ip bloqueado', 'POST', '/auth/codigo-artista', { codigo: 'AW-ABCD-EFGH-2345', app_id: String(apps.a), aparelho_id: dev('art1') }, { 'x-real-ip': `${ipBase}.250` });

    // ---------- o que ficou no banco
    const ids = Object.values(usuarios);
    const nome = (id: number) => Object.entries(usuarios).find(([, i]) => i === id)?.[0] ?? String(id);
    const linhas = async (rotulo: string, sql: string) => {
        const r = (await q(sql, [ids])).map((x) => `${x.u ? nome(x.u) : '-'}|${Object.entries(x).filter(([k]) => k !== 'u').map(([, v]) => texto(String(v))).join('|')}`).sort();
        saida.push([`banco: ${rotulo}`, 0, r]);
    };
    await q('select 1');
    saida.push(['banco: desafios por e-mail', 0, (await q(`select usuario_ids, tentativas, max_tentativas, (consumido_em is not null) c, (ip_hash is not null) ip from login_codigos_email where usuario_ids && $1::int[]`, [ids]))
        .map((x) => `${(x.usuario_ids as number[]).map(nome).join(',')}|${x.tentativas}/${x.max_tentativas}|consumido=${x.c}|ip=${x.ip}`).sort()]);
    await linhas('códigos de artista', `select usuario_id u, (primeiro_uso_em is not null) usado, (revogado_em is not null) revogado, final from codigos_acesso where usuario_id = any($1)`);
    await linhas('pedidos de liberação', `select usuario_id u, tipo, aparelho_id, (aprovado_em is not null) aprovado, (consumido_em is not null) consumido from liberacoes_aparelho where usuario_id = any($1)`);
    await linhas('liberados', `select usuario_id u, tipo, aparelho_id, (confianca_hash is not null) confia from aparelhos_liberados where usuario_id = any($1)`);
    await linhas('2fa', `select usuario_id u, ativo, (secret_cifrado is not null) segredo from usuarios_2fa where usuario_id = any($1)`);
    await linhas('registro', `select usuario_id u, evento, coalesce(tipo,'') tipo, coalesce(detalhe,'') detalhe from login_aparelhos where usuario_id = any($1)`);
    saida.push(['banco: bloqueios', 0, (await q(`select tipo, alvo, tentativas, (bloqueado_em is not null) b from login_bloqueios where alvo like '10.250.%' or alvo like '10.251.%' or (alvo like 'codigo:%' and criado_em >= $1::timestamp)`, [inicio])).map((x) => `${x.tipo}|${String(x.alvo).replace(/^10\.\d+\.\d+\./, 'IP.')}|${x.tentativas}|${x.b}`).sort()]);
}

main()
    .then(async () => { await limpar(); await pg.end(); console.log(JSON.stringify(saida)); })
    .catch(async (e) => { console.error(e); await limpar().catch(() => undefined); await pg.end().catch(() => undefined); process.exit(1); });
