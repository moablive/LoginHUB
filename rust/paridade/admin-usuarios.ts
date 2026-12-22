/**
 * Roteiro de paridade do admin, parte 2 (fase 6b): convite de usuário (link mágico e código de artista), operador por CPF, reset de
 * senha e o código de acesso do artista. A MESMA sequência contra uma API (Node ou Rust), com apps e contas descartáveis (`rsteste-*`)
 * criados e apagados aqui. Os e-mails saem pelo SMTP de cada API (para `@exemplo.invalid`); o roteiro compara se o envio deu certo nos dois.
 *
 *   admin-usuarios.ts <base> <prefixo-de-ip> <marca>
 */
import { createHash } from 'crypto';
import fs from 'fs';
// eslint-disable-next-line @typescript-eslint/no-var-requires
const jwt = require('jsonwebtoken');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const bcrypt = require('bcryptjs');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const { Pool } = require('pg');

const [base, ipBase, marca] = process.argv.slice(2) as string[];
const CHAVE = (process.env.MASTER_API_KEY || process.env.MASTER_KEY) as string;
const SEGREDO = process.env.JWT_SECRET as string;
const PASTA_2FA = '/app/2fa-operador';
const pg = new Pool({ host: process.env.DB_HOST, port: Number(process.env.DB_PORT ?? 5432), database: process.env.DB_NAME, user: process.env.DB_USER, password: process.env.DB_PASSWORD });
const q = async (sql: string, p: unknown[] = []) => (await pg.query(sql, p)).rows as any[];

const senhaDe = (n: string): string => createHash('sha256').update(`${marca}-${n}`).digest('hex').slice(0, 20);
const apps: Record<string, number> = {};
const users: Record<string, number> = {};
const cpfs: string[] = [];
let painelId = 0;

/** CPF válido a partir de 9 dígitos. */
const cpfDe = (nove: string): string => {
    const d = nove.split('').map(Number);
    const dv = (n: number) => { const r = (d.slice(0, n).reduce((s, x, i) => s + x * (n + 1 - i), 0) * 10) % 11; return r === 10 ? 0 : r; };
    d.push(dv(9)); d.push(dv(10));
    return d.join('');
};

async function limpar() {
    const filtro = `(select id from usuarios where email like 'rsteste-%' or email = any($1) or app_id in (select id from aplicativos where nome like 'rsteste-%'))`;
    for (const t of ['login_aparelhos', 'usuarios_aparelho', 'usuarios_passkeys', 'codigos_acesso', 'usuarios_2fa_backup_codes', 'usuarios_2fa']) await q(`delete from ${t} where usuario_id in ${filtro}`, [cpfs]);
    await q(`delete from aplicativos where nome like 'rsteste-%'`);
    await q(`delete from usuarios where email like 'rsteste-%' or email = any($1)`, [cpfs]);
    await q(`delete from categorias where nome like 'rsteste-%'`);
    for (const c of cpfs) try { fs.unlinkSync(`${PASTA_2FA}/${c}.txt`); } catch { /* não existe */ }
}

// ---- normalização
const ordenado = (v: unknown): unknown => (Array.isArray(v) ? v.map(ordenado) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v as object).sort().map((k) => [k, ordenado((v as any)[k])])) : v);
const ehJwt = (s: string) => /^[\w-]+\.[\w-]+\.[\w-]+$/.test(s);
const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
const rotulo = (reg: Record<string, number>, p: string, v: unknown) => {
    const e = Object.entries(reg).find(([, i]) => i === v || String(i) === v);
    return e ? `<${p}_${e[0]}>` : v;
};
function texto(v: string): string {
    let s = v.replace(UUID, '<uuid>').split(marca).join('<M>');
    for (const c of cpfs) s = s.split(c).join('<cpf>').split(c.replace(/^(\d{3})(\d{3})(\d{3})(\d{2})$/, '$1.$2.$3-$4')).join('<cpf>');
    return s;
}
function claims(t: string) {
    const { iat, exp, ...resto } = jwt.decode(t) as Record<string, any>;
    const sub = Object.entries(users).find(([, i]) => String(i) === String(resto.sub));
    return normalizar({ ...resto, sub: sub ? `<id_${sub[0]}:${typeof resto.sub}>` : resto.sub, app_id: rotulo(apps, 'app', resto.app_id), pwf: resto.pwf ? '<pwf>' : undefined, ttl: Number(exp) - Number(iat) }, 'claims');
}
function normalizar(v: unknown, chave = '', pai: Record<string, unknown> | null = null): unknown {
    if (Array.isArray(v)) return v.map((x) => normalizar(x, chave, pai));
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v as object).filter(([, x]) => x !== undefined).map(([k, x]) => [k, normalizar(x, k, v as Record<string, unknown>)]));
    if (typeof v === 'number' || (typeof v === 'string' && /^\d+$/.test(v) && v.length < 9)) {
        if (['app_id', 'appId'].includes(chave)) return rotulo(apps, 'app', v);
        if (chave === 'id' && pai && ('email' in pai || 'role' in pai || 'cpf' in pai)) return rotulo(users, 'user', v);
        if (['usuarioId'].includes(chave)) return rotulo(users, 'user', v);
        return v;
    }
    if (typeof v !== 'string') return v;
    if (['magicLinkToken'].includes(chave) && ehJwt(v)) return claims(v);
    if (/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/.test(v)) return '<data>';
    if (/^AW-[0-9A-Z]{4}-[0-9A-Z]{4}-[0-9A-Z]{4}$/.test(v)) return '<codigo>';
    if (chave === 'final') return '<final>';
    return texto(v);
}

const saida: [string, number, unknown][] = [];
let seq = 0;
type Cab = Record<string, string>;
const MESTRE: Cab = { 'x-api-key': CHAVE };
async function passo(nome: string, metodo: string, caminho: string, corpo?: unknown, cab: Cab = MESTRE) {
    seq += 1;
    const r = await fetch(`${base}${caminho}`, {
        method: metodo,
        headers: { 'content-type': 'application/json', 'x-real-ip': `${ipBase}.${seq}`, ...cab },
        body: corpo === undefined ? undefined : JSON.stringify(corpo),
    });
    const t = await r.text();
    let resp: unknown = t;
    try { resp = JSON.parse(t); } catch { /* texto puro */ }
    saida.push([nome, r.status, resp]);
    return resp as any;
}
const registrar = (papel: string, r: any) => { if (r?.user?.id) users[papel] = Number(r.user.id); };

async function main() {
    const [p] = await q(`select id from aplicativos where painel_do_hub = true limit 1`);
    painelId = p.id;
    const [cat] = await q(`insert into categorias (nome, ordem) values ($1, 9999) returning id`, [`rsteste-cat-${marca}`]);
    const novoApp = async (n: string, usaHub: boolean, confiavel: boolean, porCodigo: boolean, url: string | null, categoria: number | null = null) => {
        const [a] = await q(`insert into aplicativos (nome, status, usa_login_hub, aparelho_confiavel, login_por_codigo, platform_url, categoria_id, email, documento, ordem) values ($1, 'ativo', $2, $3, $4, $5, $6, $7, $8, 0) returning id`,
            [`rsteste-${n}-${marca}`, usaHub, confiavel, porCodigo, url, categoria, `rsteste-${n}-${marca}@exemplo.invalid`, `rs${n}${marca}`.slice(0, 20)]);
        apps[n] = a.id;
    };
    await novoApp('g', true, false, false, 'https://ug.exemplo.invalid/', cat.id);
    await novoApp('k', true, false, true, 'https://uk.exemplo.invalid', cat.id);
    await novoApp('c', true, true, false, 'https://uc.exemplo.invalid');
    await novoApp('x', false, false, false, 'https://ux.exemplo.invalid');

    // ---------- convite
    await passo('convite: sem app', 'POST', '/admin/users', { email: `rsteste-a-${marca}@exemplo.invalid` });
    await passo('convite: sem e-mail', 'POST', '/admin/users', { app_id: apps.g });
    await passo('convite: papel inválido', 'POST', '/admin/users', { app_id: apps.g, email: `rsteste-a-${marca}@exemplo.invalid`, role: 'inexistente' });
    await passo('convite: app inexistente', 'POST', '/admin/users', { app_id: 999999, email: `rsteste-a-${marca}@exemplo.invalid` });
    await passo('convite: app ilegível', 'POST', '/admin/users', { app_id: 'abc', email: `rsteste-a-${marca}@exemplo.invalid` });
    registrar('i1', await passo('convite: link mágico', 'POST', '/admin/users', { app_id: apps.g, email: `rsteste-i1-${marca}@exemplo.invalid`, nome: 'Pessoa Um', telefone: '11911112222' }));
    registrar('i2', await passo('convite: com senha', 'POST', '/admin/users', { app_id: String(apps.g), email: `rsteste-i2-${marca}@exemplo.invalid`, nome: 'Pessoa Dois', password: senhaDe('2'), role: 'admin' }));
    registrar('i3', await passo('convite: e-mail do app em HTML próprio', 'POST', '/admin/users', { app_id: apps.g, email: `rsteste-i3-${marca}@exemplo.invalid`, emailHtml: '<p><a href="https://ug.exemplo.invalid//setup-password?token=__MAGIC_LINK__">Abrir</a></p>' }));
    await passo('convite: e-mail repetido', 'POST', '/admin/users', { app_id: apps.g, email: `rsteste-i1-${marca}@exemplo.invalid` });
    const cpfG = cpfDe(`7${marca.slice(-6)}01`);
    const cpfX = cpfDe(`7${marca.slice(-6)}02`);
    cpfs.push(cpfG, cpfX);
    registrar('cg', await passo('convite: conta de CPF (2FA obrigatório)', 'POST', '/admin/users', { app_id: apps.g, email: cpfG, nome: 'Cpf G', password: cpfG }));
    registrar('cx', await passo('convite: conta de CPF em app sem login no hub', 'POST', '/admin/users', { app_id: apps.x, email: cpfX, nome: 'Cpf X', password: cpfX }));
    registrar('k1', await passo('convite: app de código de artista', 'POST', '/admin/users', { app_id: apps.k, email: `rsteste-k1-${marca}@exemplo.invalid`, nome: 'Artista Um' }));
    registrar('k2', await passo('convite: app de código com senha', 'POST', '/admin/users', { app_id: apps.k, email: `rsteste-k2-${marca}@exemplo.invalid`, password: senhaDe('3') }));

    // ---------- operador por CPF
    const cpfOp = cpfDe(`7${marca.slice(-6)}03`);
    cpfs.push(cpfOp);
    await passo('operador: sem CPF', 'POST', '/admin/users/operador', { app_id: apps.c });
    await passo('operador: CPF inválido', 'POST', '/admin/users/operador', { app_id: apps.c, cpf: '111.111.111-11' });
    await passo('operador: app inexistente', 'POST', '/admin/users/operador', { app_id: 999999, cpf: cpfOp });
    await passo('operador: app sem login por CPF', 'POST', '/admin/users/operador', { app_id: apps.g, cpf: cpfOp });
    const op = await passo('operador: criar', 'POST', '/admin/users/operador', { app_id: apps.c, cpf: cpfOp.replace(/^(\d{3})(\d{3})(\d{3})(\d{2})$/, '$1.$2.$3-$4') });
    if (op.user?.id) users.op = Number(op.user.id);
    await passo('operador: repetido', 'POST', '/admin/users/operador', { app_id: apps.c, cpf: cpfOp });
    let arquivo = '(sem arquivo)';
    try { arquivo = fs.readFileSync(`${PASTA_2FA}/${cpfOp}.txt`, 'utf8').split('\n').map((l) => l.replace(/[A-Z2-7]{32}/g, '<segredo>').replace(/secret=[A-Z2-7]+/g, 'secret=<s>').replace(/^ {2}[A-Z2-9]{5}-[A-Z2-9]{5}$/, '  <codigo>').replace(/Criado em .*/, 'Criado em <data>')).join('\n').split(cpfOp).join('<cpf>'); } catch { /* ver abaixo */ }
    saida.push(['arquivo do operador', 0, texto(arquivo)]);
    saida.push(['modo do arquivo do operador', 0, (() => { try { return (fs.statSync(`${PASTA_2FA}/${cpfOp}.txt`).mode & 0o777).toString(8); } catch { return 'sem arquivo'; } })()]);

    // ---------- reset de senha
    const hashAntes = async (papel: string) => (await q(`select senha_hash h from usuarios where id = $1`, [users[papel]]))[0]?.h as string;
    const h0 = await hashAntes('i2');
    await passo('reset: sem HTML (devolve o link)', 'POST', `/admin/users/${users.i2}/reset-password`);
    saida.push(['reset: a senha mudou', 0, (await hashAntes('i2')) !== h0]);
    await passo('reset: com HTML próprio', 'POST', `/admin/users/${users.i1}/reset-password`, { emailHtml: '<a href="https://ug.exemplo.invalid/setup-password?token=__MAGIC_LINK__">x</a>' });
    await passo('reset: conta de CPF (2FA obrigatório)', 'POST', `/admin/users/${users.cg}/reset-password`);
    await passo('reset: conta de CPF em app sem login no hub', 'POST', `/admin/users/${users.cx}/reset-password`);
    await passo('reset: inexistente', 'POST', '/admin/users/999999/reset-password');
    await passo('reset: id ilegível', 'POST', '/admin/users/abc/reset-password');

    // ---------- código de acesso do artista
    await passo('código: ver do usuário do app de código', 'GET', `/admin/users/${users.k1}/codigo`);
    await passo('código: ver de usuário sem código', 'GET', `/admin/users/${users.k2}/codigo`);
    await passo('código: lista do app', 'GET', `/admin/apps/${apps.k}/codigos`);
    await passo('código: lista de app sem código', 'GET', `/admin/apps/${apps.g}/codigos`);
    await passo('código: gerar em app sem código', 'POST', `/admin/users/${users.i1}/codigo`, {});
    await passo('código: gerar de usuário inexistente', 'POST', '/admin/users/999999/codigo', {});
    await passo('código: gerar', 'POST', `/admin/users/${users.k2}/codigo`, {});
    await passo('código: gerar e enviar', 'POST', `/admin/users/${users.k2}/codigo`, { enviar: true });
    await passo('código: reenviar', 'POST', `/admin/users/${users.k2}/codigo/enviar`);
    await passo('código: reenviar sem código (gera)', 'POST', `/admin/users/${users.k1}/codigo/enviar`);
    await passo('código: ver depois', 'GET', `/admin/users/${users.k1}/codigo`);
    await passo('código: reenviar de inexistente', 'POST', '/admin/users/999999/codigo/enviar');
    await passo('código: revogar', 'DELETE', `/admin/users/${users.k1}/codigo`);
    await passo('código: revogar de novo', 'DELETE', `/admin/users/${users.k1}/codigo`);
    await passo('código: id ilegível', 'GET', '/admin/users/abc/codigo');

    // ---------- admin de organização
    const hash = bcrypt.hashSync('Senha-Teste-1', 4);
    const [oa] = await q(`insert into usuarios (app_id, nome, email, senha_hash, nivel_acesso_id, status) values ($1, 'Admin Org', $2, $3, 6, 'ativo') returning id`, [painelId, `rsteste-oa-${marca}@exemplo.invalid`, hash]);
    users.oa = oa.id;
    await q(`insert into admins_organizacao (usuario_id, categoria_id, convidado_por) values ($1, $2, 'rsteste')`, [oa.id, cat.id]);
    const org = { authorization: `Bearer ${jwt.sign({ sub: String(oa.id), email: `rsteste-oa-${marca}@exemplo.invalid`, app_id: String(painelId), role: 'admin' }, SEGREDO, { expiresIn: 3600 })}` };
    registrar('o1', await passo('org: convidar no app dela (ignora senha e HTML)', 'POST', '/admin/users', { app_id: apps.g, email: `rsteste-o1-${marca}@exemplo.invalid`, password: 'x', emailHtml: '<p>__MAGIC_LINK__</p>' }, org));
    await passo('org: convidar em app de outra organização', 'POST', '/admin/users', { app_id: apps.c, email: `rsteste-o2-${marca}@exemplo.invalid` }, org);
    await passo('org: reset de senha de usuário dela', 'POST', `/admin/users/${users.i1}/reset-password`, { emailHtml: '<p>não vale</p>' }, org);
    await passo('org: reset de senha de usuário de outra', 'POST', `/admin/users/${users.cx}/reset-password`, undefined, org);
    await passo('org: código do usuário dela', 'GET', `/admin/users/${users.k1}/codigo`, undefined, org);
    await passo('org: código de usuário de outra', 'GET', `/admin/users/${users.cg}/codigo`, undefined, org);
    await passo('org: lista de códigos do app dela', 'GET', `/admin/apps/${apps.k}/codigos`, undefined, org);
    await passo('org: operador em app de outra', 'POST', '/admin/users/operador', { app_id: apps.c, cpf: cpfDe(`7${marca.slice(-6)}09`) }, org);

    // ---------- o que ficou no banco
    const nome = (id: number) => Object.entries(users).find(([, i]) => i === id)?.[0] ?? String(id);
    const linhas = async (rotuloDoBanco: string, sql: string) => {
        const r = (await q(sql)).map((x) => `${nome(x.u)}|${Object.entries(x).filter(([k]) => k !== 'u').map(([, v]) => texto(String(v))).join('|')}`).sort();
        saida.push([`banco: ${rotuloDoBanco}`, 0, r]);
    };
    const ids = Object.values(users).join(',') || '0';
    await linhas('usuários', `select id u, coalesce(email_ok, '-') e, nome, coalesce(telefone,'-') t, papel, status, (length(senha_hash) = 60) hash from (select id, case when email ~ '^[0-9]{11}$' then 'cpf' else 'email' end email_ok, nome, telefone, (select nome from niveis_acesso n where n.id = nivel_acesso_id) papel, status, senha_hash from usuarios where id in (${ids})) x`);
    await linhas('2FA', `select f.usuario_id u, f.ativo, f.obrigatorio, (f.secret_cifrado is not null) segredo, (f.confirmado_em is not null) confirmado, (f.sessoes_validas_desde is not null) piso, (select count(*) from usuarios_2fa_backup_codes b where b.usuario_id = f.usuario_id) backup from usuarios_2fa f where f.usuario_id in (${ids})`);
    await linhas('códigos de acesso', `select usuario_id u, length(final) f, (revogado_em is not null) revogado, coalesce(revogado_por,'-') por, (enviado_em is not null) enviado, (primeiro_uso_em is not null) usado, (expira_em > (now() at time zone 'utc') + interval '6 days') validade from codigos_acesso where usuario_id in (${ids})`);
}

main()
    .then(async () => { await limpar(); await pg.end(); console.log(JSON.stringify(saida.map(([n, st, r]) => [n, st, st === 0 ? r : ordenado(normalizar(r))]))); })
    .catch(async (e) => { console.error(e); await limpar().catch(() => undefined); await pg.end().catch(() => undefined); process.exit(1); });
