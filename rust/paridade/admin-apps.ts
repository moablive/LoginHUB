/**
 * Roteiro de paridade do admin, parte 1 (fase 6a): a credencial de /admin (chave, sessão master, admin de organização), apps,
 * categorias, lista e edição de usuários e o reset de 2FA. A MESMA sequência contra uma API (Node ou Rust), com categorias, apps e
 * contas descartáveis (`rsteste-*`) criados e apagados aqui. Imprime `[passo, status, corpo normalizado]` e o estado do banco.
 *
 *   admin-apps.ts <base> <prefixo-de-ip> <marca>
 */
import { createHash } from 'crypto';
// eslint-disable-next-line @typescript-eslint/no-var-requires
const jwt = require('jsonwebtoken');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const bcrypt = require('bcryptjs');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const { Pool } = require('pg');

const [base, ipBase, marca] = process.argv.slice(2) as string[];
const CHAVE = (process.env.MASTER_API_KEY || process.env.MASTER_KEY) as string;
const SEGREDO = process.env.JWT_SECRET as string;
const pg = new Pool({ host: process.env.DB_HOST, port: Number(process.env.DB_PORT ?? 5432), database: process.env.DB_NAME, user: process.env.DB_USER, password: process.env.DB_PASSWORD });
const q = async (sql: string, p: unknown[] = []) => (await pg.query(sql, p)).rows as any[];

const cats: Record<string, number> = {};
const apps: Record<string, number> = {};
const users: Record<string, number> = {};
let painelId = 0;

async function limpar() {
    await q(`delete from aplicativos where nome like 'rsteste-%'`);
    await q(`delete from usuarios where email like 'rsteste-%'`);
    await q(`delete from categorias where nome like 'rsteste-%'`);
    await q(`delete from login_bloqueios where alvo like '10.250.%' or alvo like '10.251.%'`);
}

// ---- normalização
const ordenado = (v: unknown): unknown => (Array.isArray(v) ? v.map(ordenado) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v as object).sort().map((k) => [k, ordenado((v as any)[k])])) : v);
const rotulo = (reg: Record<string, number>, p: string, v: unknown) => {
    const e = Object.entries(reg).find(([, i]) => i === v || String(i) === v);
    return e ? `<${p}_${e[0]}>` : v;
};
const tipoDe = (o: Record<string, unknown>): 'cat' | 'app' | 'user' | null => {
    if ('total_apps' in o || ('ordem' in o && 'criadoEm' in o) || ('ordem' in o && 'criado_em' in o)) return 'cat';
    if ('documento' in o || 'total_usuarios' in o || 'botUrl' in o) return 'app';
    if (Object.keys(o).sort().join() === 'id,nome') return 'cat';
    if ('email' in o && ('role' in o || 'appId' in o || 'nivelAcessoId' in o)) return 'user';
    return null;
};
function normalizar(v: unknown, chave = '', pai: Record<string, unknown> | null = null): unknown {
    if (Array.isArray(v)) return v.map((x) => normalizar(x, chave, pai));
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v as object).filter(([k]) => k !== 'senhaHash').map(([k, x]) => [k, normalizar(x, k, v as Record<string, unknown>)]));
    if (typeof v === 'number' || (typeof v === 'string' && /^\d+$/.test(v))) {
        if (['categoria_id', 'categoriaId'].includes(chave)) return rotulo(cats, 'cat', v);
        if (['app_id', 'appId'].includes(chave)) return rotulo(apps, 'app', v);
        if (chave === 'id' && pai) {
            const t = tipoDe(pai);
            if (t === 'cat') return rotulo(cats, 'cat', v);
            if (t === 'app') return rotulo(apps, 'app', v);
            if (t === 'user') return rotulo(users, 'user', v);
        }
        return v;
    }
    if (typeof v !== 'string') return v;
    if (/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/.test(v)) return '<data>';
    return v.split(marca).join('<M>');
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
const doToken = (t: string): Cab => ({ authorization: `Bearer ${t}` });

async function main() {
    const [p] = await q(`select id from aplicativos where painel_do_hub = true limit 1`);
    painelId = p.id;
    const sessaoMaster = (exp = 3600, mk = createHash('sha256').update(CHAVE).digest('hex').slice(0, 16)) => jwt.sign({ sub: '0', email: 'master@infra.local', app_id: '0', role: 'admin', mk }, SEGREDO, { expiresIn: exp });

    // ---------- credencial
    await passo('sem credencial', 'GET', '/admin/apps', undefined, {});
    await passo('chave errada', 'GET', '/admin/apps', undefined, { 'x-api-key': 'errada' });
    await passo('sessão master', 'GET', '/admin/eu', undefined, doToken(sessaoMaster()));
    await passo('sessão master vencida', 'GET', '/admin/eu', undefined, doToken(sessaoMaster(-10)));
    await passo('sessão master de outra chave', 'GET', '/admin/eu', undefined, doToken(sessaoMaster(3600, 'x'.repeat(16))));
    await passo('token lixo', 'GET', '/admin/eu', undefined, doToken('lixo'));
    await passo('chave: eu', 'GET', '/admin/eu');

    // ---------- categorias
    await passo('categoria: sem nome', 'POST', '/admin/categorias', {});
    await passo('categoria: nome longo', 'POST', '/admin/categorias', { nome: 'x'.repeat(101) });
    const ca = await passo('categoria: criar A', 'POST', '/admin/categorias', { nome: `rsteste-cat-A-${marca}` });
    cats.a = ca.id;
    await passo('categoria: duplicada', 'POST', '/admin/categorias', { nome: `rsteste-cat-A-${marca}` });
    const cb = await passo('categoria: criar B', 'POST', '/admin/categorias', { nome: `  rsteste-cat-B-${marca}  ` });
    cats.b = cb.id;
    await passo('categoria: renomear', 'PUT', `/admin/categorias/${cats.b}`, { nome: `rsteste-cat-B2-${marca}` });
    await passo('categoria: renomear para nome em uso', 'PUT', `/admin/categorias/${cats.b}`, { nome: `rsteste-cat-A-${marca}` });
    await passo('categoria: renomear inexistente', 'PUT', '/admin/categorias/999999', { nome: `rsteste-x-${marca}` });
    await passo('categoria: mover sem direção', 'PATCH', `/admin/categorias/${cats.b}/mover`, {});
    await passo('categoria: mover B para cima', 'PATCH', `/admin/categorias/${cats.b}/mover`, { direcao: 'cima' });
    await passo('categoria: mover B para baixo', 'PATCH', `/admin/categorias/${cats.b}/mover`, { direcao: 'baixo' });
    await passo('categoria: mover B para baixo (ponta)', 'PATCH', `/admin/categorias/${cats.b}/mover`, { direcao: 'baixo' });
    await passo('categoria: mover inexistente', 'PATCH', '/admin/categorias/999999/mover', { direcao: 'cima' });

    // ---------- apps
    const a1 = await passo('app: criar com admin', 'POST', '/admin/apps', { nome: `rsteste-app-1-${marca}`, documento: `rs1${marca}`.slice(0, 20), email: `rsteste-a1-${marca}@exemplo.invalid`, telefone: '11999990000', platform_url: 'https://app1.exemplo.invalid///', categoria_id: cats.a, admin_email: `rsteste-adm1-${marca}@exemplo.invalid`, password: 'Senha-Teste-1', admin_nome: 'Admin Um' });
    apps.a1 = a1.appId;
    if (a1.appId) users.adm1 = (await q(`select id from usuarios where app_id = $1 and email like 'rsteste-adm1-%'`, [a1.appId]))[0]?.id;
    await passo('app: documento repetido', 'POST', '/admin/apps', { nome: `rsteste-app-x-${marca}`, documento: `rs1${marca}`.slice(0, 20), email: `rsteste-ax-${marca}@exemplo.invalid` });
    await passo('app: sem nome', 'POST', '/admin/apps', { documento: `rsn${marca}`.slice(0, 20), email: `rsteste-an-${marca}@exemplo.invalid` });
    const a2 = await passo('app: criar sem categoria', 'POST', '/admin/apps', { nome: `rsteste-app-2-${marca}`, documento: `rs2${marca}`.slice(0, 20), email: `rsteste-a2-${marca}@exemplo.invalid`, categoria_id: '' });
    apps.a2 = a2.appId;
    const a3 = await passo('app: criar na categoria A', 'POST', '/admin/apps', { nome: `rsteste-app-3-${marca}`, documento: `rs3${marca}`.slice(0, 20), email: `rsteste-a3-${marca}@exemplo.invalid`, categoria_id: String(cats.a), bot_url: 'https://bot.exemplo.invalid/' });
    apps.a3 = a3.appId;
    const a4 = await passo('app: criar na categoria B', 'POST', '/admin/apps', { nome: `rsteste-app-4-${marca}`, documento: `rs4${marca}`.slice(0, 20), email: `rsteste-a4-${marca}@exemplo.invalid`, categoria_id: cats.b });
    apps.a4 = a4.appId;
    await passo('app: ver', 'GET', `/admin/apps/${apps.a1}`);
    await passo('app: ver inexistente', 'GET', '/admin/apps/999999');
    await passo('app: ver id ilegível', 'GET', '/admin/apps/abc');
    await passo('app: atualizar nome e barra', 'PUT', `/admin/apps/${apps.a1}`, { nome: `rsteste-app-1b-${marca}`, platform_url: 'https://app1.exemplo.invalid/', logo: '', telefone: '', cofre_liberado: true });
    await passo('app: atualizar nada', 'PUT', `/admin/apps/${apps.a1}`, {});
    await passo('app: atualizar para documento em uso', 'PUT', `/admin/apps/${apps.a1}`, { documento: `rs2${marca}`.slice(0, 20) });
    await passo('app: trocar de categoria', 'PUT', `/admin/apps/${apps.a3}`, { categoria_id: cats.b });
    await passo('app: categoria inexistente', 'PUT', `/admin/apps/${apps.a3}`, { categoria_id: 999999 });
    await passo('app: tirar da categoria', 'PUT', `/admin/apps/${apps.a3}`, { categoria_id: null });
    await passo('app: atualizar inexistente', 'PUT', '/admin/apps/999999', { nome: 'x' });
    await passo('app: status inválido', 'PATCH', `/admin/apps/${apps.a2}/status`, { status: 'x' });
    await passo('app: inativar', 'PATCH', `/admin/apps/${apps.a2}/status`, { status: 'inativo' });
    await passo('app: status de inexistente', 'PATCH', '/admin/apps/999999/status', { status: 'ativo' });
    await passo('app: mover sem direção', 'PATCH', `/admin/apps/${apps.a2}/mover`, {});
    await passo('app: mover para cima', 'PATCH', `/admin/apps/${apps.a2}/mover`, { direcao: 'cima' });
    await passo('app: mover para cima (ponta)', 'PATCH', `/admin/apps/${apps.a2}/mover`, { direcao: 'cima' });
    await passo('app: mover inexistente', 'PATCH', '/admin/apps/999999/mover', { direcao: 'cima' });
    await passo('categoria: listar', 'GET', '/admin/categorias');

    // ---------- usuários (criados por SQL nos apps de teste)
    const hash = bcrypt.hashSync('Senha-Teste-1', 4);
    const novo = async (papel: string, app: string, nivel: number, f?: { ativo: boolean; obrig: boolean }) => {
        const [u] = await q(`insert into usuarios (app_id, nome, email, senha_hash, nivel_acesso_id, status) values ($1, $2, $3, $4, $5, 'ativo') returning id`, [apps[app], `Pessoa ${papel}`, `rsteste-${papel}-${marca}@exemplo.invalid`, hash, nivel]);
        users[papel] = u.id;
        if (f) await q(`insert into usuarios_2fa (usuario_id, secret_cifrado, ativo, obrigatorio, confirmado_em) values ($1, 'v1:x:y:z', $2, $3, now() at time zone 'utc')`, [u.id, f.ativo, f.obrig]);
    };
    await novo('u1', 'a1', 3, { ativo: true, obrig: false });
    await novo('u2', 'a1', 6);
    await novo('u3', 'a3', 3, { ativo: false, obrig: true });
    await q(`insert into usuarios_2fa_backup_codes (usuario_id, codigo_hmac) values ($1, 'abc')`, [users.u1]);
    await q(`insert into usuarios_aparelho (usuario_id, tipo, app_id, aparelho_id, confianca_hash) values ($1, 'computador', $2, 'aparelho-x-0123456789', 'h')`, [users.u1, apps.a1]);
    await q(`insert into usuarios_passkeys (usuario_id, rp_id, credential_id, public_key, counter) values ($1, 'exemplo.invalid', $2, 'x', 0)`, [users.u1, `rsteste-cred-${marca}`]);
    await passo('usuários do app', 'GET', `/admin/apps/${apps.a1}/users`);
    await passo('usuários do app inexistente', 'GET', '/admin/apps/999999/users');
    await passo('usuário: atualizar nome e telefone', 'PUT', `/admin/users/${users.u2}`, { nome: 'Novo Nome', telefone: '11988887777' });
    await passo('usuário: e-mail em uso no app', 'PUT', `/admin/users/${users.u2}`, { email: `rsteste-u1-${marca}@exemplo.invalid` });
    await passo('usuário: trocar e-mail', 'PUT', `/admin/users/${users.u2}`, { email: `rsteste-u2b-${marca}@exemplo.invalid` });
    await passo('usuário: papel inválido', 'PUT', `/admin/users/${users.u2}`, { role: 'inexistente' });
    await passo('usuário: papel admin', 'PUT', `/admin/users/${users.u2}`, { role: 'admin' });
    await passo('usuário: nada a atualizar', 'PUT', `/admin/users/${users.u2}`, {});
    await passo('usuário: atualizar inexistente', 'PUT', '/admin/users/999999', { nome: 'x' });
    await passo('usuário: status inválido', 'PATCH', `/admin/users/${users.u2}/status`, { status: 'x' });
    await passo('usuário: bloquear', 'PATCH', `/admin/users/${users.u2}/status`, { status: 'bloqueado' });
    await passo('usuário: status de inexistente', 'PATCH', '/admin/users/999999/status', { status: 'ativo' });
    await passo('usuário: reiniciar o 2FA', 'POST', `/admin/users/${users.u1}/reset-2fa`);
    await passo('usuário: reiniciar o 2FA sem linha', 'POST', `/admin/users/${users.u2}/reset-2fa`);
    await passo('usuário: reiniciar o 2FA de inexistente', 'POST', '/admin/users/999999/reset-2fa');
    await passo('usuário: remover', 'DELETE', `/admin/users/${users.u2}`);
    await passo('usuário: remover de novo', 'DELETE', `/admin/users/${users.u2}`);

    // ---------- admin de organização (conta do app do painel, com a categoria A)
    const [oa] = await q(`insert into usuarios (app_id, nome, email, senha_hash, nivel_acesso_id, status) values ($1, 'Admin Org', $2, $3, 6, 'ativo') returning id`, [painelId, `rsteste-oa-${marca}@exemplo.invalid`, hash]);
    users.oa = oa.id;
    await q(`insert into admins_organizacao (usuario_id, categoria_id, convidado_por) values ($1, $2, 'rsteste')`, [oa.id, cats.a]);
    const org = doToken(jwt.sign({ sub: String(oa.id), email: `rsteste-oa-${marca}@exemplo.invalid`, app_id: String(painelId), role: 'admin' }, SEGREDO, { expiresIn: 3600 }));
    await passo('org: eu', 'GET', '/admin/eu', undefined, org);
    await passo('org: apps (só os dela)', 'GET', '/admin/apps', undefined, org);
    await passo('org: categorias (só a dela)', 'GET', '/admin/categorias', undefined, org);
    await passo('org: ver app dela', 'GET', `/admin/apps/${apps.a1}`, undefined, org);
    await passo('org: ver app de outra organização', 'GET', `/admin/apps/${apps.a4}`, undefined, org);
    await passo('org: ver app sem categoria', 'GET', `/admin/apps/${apps.a2}`, undefined, org);
    await passo('org: usuários do app dela', 'GET', `/admin/apps/${apps.a1}/users`, undefined, org);
    await passo('org: usuários do app de outra', 'GET', `/admin/apps/${apps.a4}/users`, undefined, org);
    await passo('org: atualizar usuário dela', 'PUT', `/admin/users/${users.u1}`, { nome: 'Pela Org' }, org);
    await passo('org: atualizar usuário de outra organização', 'PUT', `/admin/users/${users.u3}`, { nome: 'x' }, org);
    await passo('org: criar app (só master)', 'POST', '/admin/apps', { nome: 'x' }, org);
    await passo('org: todos os usuários (só master)', 'GET', '/admin/users', undefined, org);
    await passo('org: criar categoria (só master)', 'POST', '/admin/categorias', { nome: 'x' }, org);
    await q(`update usuarios set status = 'bloqueado' where id = $1`, [oa.id]);
    await passo('org: conta bloqueada perde o poder', 'GET', '/admin/eu', undefined, org);
    await q(`update usuarios set status = 'ativo' where id = $1`, [oa.id]);
    await q(`update usuarios_2fa set sessoes_validas_desde = now() at time zone 'utc' + interval '1 hour' where usuario_id = $1`, [oa.id]).catch(() => undefined);
    await q(`insert into usuarios_2fa (usuario_id, ativo, obrigatorio, sessoes_validas_desde) values ($1, false, false, (now() at time zone 'utc') + interval '1 hour') on conflict (usuario_id) do update set sessoes_validas_desde = excluded.sessoes_validas_desde`, [oa.id]);
    await passo('org: sessão anterior ao piso', 'GET', '/admin/eu', undefined, org);

    // ---------- apagar
    await passo('app: apagar', 'DELETE', `/admin/apps/${apps.a3}`);
    await passo('app: apagar de novo', 'DELETE', `/admin/apps/${apps.a3}`);
    await passo('categoria: apagar com apps', 'DELETE', `/admin/categorias/${cats.b}`);
    await passo('app: ver o que voltou sem categoria', 'GET', `/admin/apps/${apps.a4}`);
    await passo('categoria: apagar de novo', 'DELETE', `/admin/categorias/${cats.b}`);
    await passo('categoria: apagar inexistente', 'DELETE', '/admin/categorias/999999');

    // ---------- o que ficou no banco
    const linhas = async (rotuloDoBanco: string, sql: string, params: unknown[] = []) => {
        const r = (await q(sql, params)).map((x) => Object.values(x).map((v) => String(normalizar(typeof v === 'string' ? v : v))).join('|')).sort();
        saida.push([`banco: ${rotuloDoBanco}`, 0, r]);
    };
    const nomeDoApp = (n: unknown) => String(n).split(marca).join('<M>');
    const apps2 = await q(`select nome, coalesce(documento,'-') d, coalesce(telefone,'-') t, coalesce(logo,'-') l, coalesce(bot_url,'-') b, coalesce(platform_url,'-') p, status, cofre_liberado c, categoria_id cat, ordem from aplicativos where nome like 'rsteste-%' order by nome`);
    saida.push(['banco: apps', 0, apps2.map((a) => [nomeDoApp(a.nome), a.d.split(marca).join('<M>'), a.t, a.l, a.b, a.p, a.status, a.c, normalizar(a.cat, 'categoria_id'), a.ordem])]);
    const cats2 = await q(`select nome, ordem from categorias order by ordem, id`);
    saida.push(['banco: categorias (nomes e ordem)', 0, cats2.map((c) => [nomeDoApp(c.nome), c.ordem])]);
    await linhas('usuários', `select nome, status, (senha_hash is not null) tem_hash, (select nome from niveis_acesso n where n.id = nivel_acesso_id) papel, coalesce(telefone,'-') t from usuarios where email like 'rsteste-%' order by 1`);
    await linhas('2FA', `select u.nome, f.ativo, f.obrigatorio, (f.secret_cifrado is not null) segredo, (f.sessoes_validas_desde is not null) piso, (select count(*) from usuarios_2fa_backup_codes b where b.usuario_id = u.id) backup from usuarios u join usuarios_2fa f on f.usuario_id = u.id where u.email like 'rsteste-%' order by 1`);
    await linhas('aparelhos e passkeys', `select u.nome, (select count(*) from usuarios_aparelho a where a.usuario_id = u.id and a.confianca_hash is not null) confia, (select count(*) from usuarios_passkeys k where k.usuario_id = u.id and k.revogada_em is null) pk_ativas from usuarios u where u.email like 'rsteste-%' order by 1`);
}

main()
    .then(async () => { await limpar(); await pg.end(); console.log(JSON.stringify(saida.map(([n, st, r]) => [n, st, Array.isArray(r) && r.length && (r[0] as any)?.email ? ordenado(normalizar([...(r as any[])].sort((x, y) => String(x.email).localeCompare(String(y.email))))) : (st === 0 ? r : ordenado(normalizar(r)))]))); })
    .catch(async (e) => { console.error(e); await limpar().catch(() => undefined); await pg.end().catch(() => undefined); process.exit(1); });
