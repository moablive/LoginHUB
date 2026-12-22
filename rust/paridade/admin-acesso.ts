/**
 * Roteiro de paridade do admin, parte 3 (fase 6c): lista negra, aparelhos presos e liberados, pedidos de liberação, foto da conta,
 * vincular dispositivo (lado do admin), admins de organização e digital do master. A MESMA sequência contra uma API (Node ou Rust), com
 * apps, contas e linhas descartáveis (`rsteste-*`) criadas e apagadas aqui. O celular que cadastra a digital é um autenticador de mentira.
 *
 *   admin-acesso.ts <base> <prefixo-de-ip> <marca>
 */
import { createHash, generateKeyPairSync, randomBytes, sign as assinar } from 'crypto';
// eslint-disable-next-line @typescript-eslint/no-var-requires
const jwt = require('jsonwebtoken');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const bcrypt = require('bcryptjs');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const { Pool } = require('pg');

const [base, ipBase, marca] = process.argv.slice(2) as string[];
const CHAVE = (process.env.MASTER_API_KEY || process.env.MASTER_KEY) as string;
const SEGREDO = process.env.JWT_SECRET as string;
const painelUrl = new URL(process.env.UI_PUBLIC_URL || 'https://loginhub.astralwavelabel.com');
const pg = new Pool({ host: process.env.DB_HOST, port: Number(process.env.DB_PORT ?? 5432), database: process.env.DB_NAME, user: process.env.DB_USER, password: process.env.DB_PASSWORD });
const q = async (sql: string, p: unknown[] = []) => (await pg.query(sql, p)).rows as any[];
const b64 = (b: Buffer) => b.toString('base64url');
const sha = (b: Buffer | string) => createHash('sha256').update(b).digest();

// ---- autenticador de mentira (só o cadastro da digital do master)
const cabeca = (maior: number, n: number): Buffer => (n < 24 ? Buffer.from([(maior << 5) | n]) : n < 256 ? Buffer.from([(maior << 5) | 24, n]) : Buffer.from([(maior << 5) | 25, n >> 8, n & 255]));
const cbor = (v: unknown): Buffer => {
    if (typeof v === 'number') return v >= 0 ? cabeca(0, v) : cabeca(1, -1 - v);
    if (Buffer.isBuffer(v)) return Buffer.concat([cabeca(2, v.length), v]);
    if (typeof v === 'string') { const t = Buffer.from(v); return Buffer.concat([cabeca(3, t.length), t]); }
    if (v instanceof Map) return Buffer.concat([cabeca(5, v.size), ...[...v].flatMap(([k, x]) => [cbor(k), cbor(x)])]);
    throw new Error('cbor');
};
const par = generateKeyPairSync('ec', { namedCurve: 'P-256' });
const credencial = randomBytes(24);
const cadastroDoMaster = (desafio: string) => {
    const j = par.publicKey.export({ format: 'jwk' }) as { x: string; y: string };
    const cose = cbor(new Map<number, unknown>([[1, 2], [3, -7], [-1, 1], [-2, Buffer.from(j.x, 'base64url')], [-3, Buffer.from(j.y, 'base64url')]]));
    const anexo = Buffer.concat([Buffer.alloc(16), Buffer.from([credencial.length >> 8, credencial.length & 255]), credencial, cose]);
    const auth = Buffer.concat([sha(painelUrl.hostname), Buffer.from([0x45]), Buffer.alloc(4), anexo]);
    const obj = cbor(new Map<string, unknown>([['fmt', 'none'], ['attStmt', new Map()], ['authData', auth]]));
    const cliente = JSON.stringify({ type: 'webauthn.create', challenge: desafio, origin: painelUrl.origin });
    const id = b64(credencial);
    return { id, rawId: id, type: 'public-key', response: { clientDataJSON: b64(Buffer.from(cliente)), attestationObject: b64(obj), transports: ['internal'] } };
};
void assinar;

const apps: Record<string, number> = {};
const users: Record<string, number> = {};
const cats: Record<string, number> = {};
const bloqs: Record<string, number> = {};
const libs: Record<string, number> = {};
let painelId = 0;

async function limpar() {
    const meus = `(select id from usuarios where email like 'rsteste-%' or app_id in (select id from aplicativos where nome like 'rsteste-%'))`;
    for (const t of ['login_aparelhos', 'usuarios_aparelho', 'aparelhos_liberados', 'liberacoes_aparelho', 'aprovacoes_qr', 'convites_aparelho', 'usuarios_passkeys', 'codigos_acesso', 'usuarios_2fa_backup_codes', 'usuarios_2fa']) await q(`delete from ${t} where usuario_id in ${meus}`);
    await q(`delete from login_bloqueios where app_id in (select id from aplicativos where nome like 'rsteste-%')`);
    await q(`delete from aplicativos where nome like 'rsteste-%'`);
    await q(`delete from usuarios where email like 'rsteste-%'`);
    await q(`delete from categorias where nome like 'rsteste-%'`);
    await q(`delete from master_passkeys where nome like 'rsteste%'`);
}

// ---- normalização
const ordenado = (v: unknown): unknown => (Array.isArray(v) ? v.map(ordenado) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v as object).sort().map((k) => [k, ordenado((v as any)[k])])) : v);
const ehJwt = (s: string) => /^[\w-]+\.[\w-]+\.[\w-]+$/.test(s);
const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
const rotulo = (reg: Record<string, number>, p: string, v: unknown) => {
    const e = Object.entries(reg).find(([, i]) => i === v || String(i) === v);
    return e ? `<${p}_${e[0]}>` : v;
};
const contas: Record<string, string> = {};
const texto = (v: string): string => Object.entries(contas).reduce((a, [p, c]) => a.split(c).join(`<conta_${p}>`), v).replace(b64(credencial), '<cred_master>').replace(UUID, '<uuid>').split(marca).join('<M>').replace(/passe=[\w.-]+/g, 'passe=<passe>').replace(/\/ativar\?c=[\w-]+/g, '/ativar?c=<token>');
function claims(t: string) {
    const { iat, exp, jti, ...resto } = jwt.decode(t) as Record<string, any>;
    return normalizar({ ...resto, ch: resto.ch ? '<ch>' : undefined, sub: rotulo(users, 'user', String(resto.sub)), app_id: rotulo(apps, 'app', resto.app_id), pwf: resto.pwf ? '<pwf>' : undefined, ttl: Number(exp) - Number(iat) }, 'claims');
}
function normalizar(v: unknown, chave = '', pai: Record<string, unknown> | null = null): unknown {
    if (Array.isArray(v)) return v.map((x) => normalizar(x, chave, pai));
    if (v && typeof v === 'object') {
        const o = v as Record<string, unknown>;
        // Linhas do registro, de passkeys e de liberados têm id sequencial do banco, que difere entre as duas execuções.
        if (chave === 'user' && 'displayName' in o) return { ...o, id: '<uid>' };
        const semId = 'evento' in o || ('vaga' in o && 'ultimo_uso' in o) || ('criado_em' in o && 'ultimo_uso' in o);
        return Object.fromEntries(Object.entries(o).filter(([, x]) => x !== undefined).map(([k, x]) => [k, semId && k === 'id' ? '<n>' : normalizar(x, k, o)]));
    }
    if (typeof v === 'number' || (typeof v === 'string' && /^\d+$/.test(v) && v.length < 9)) {
        if (['app_id', 'appId'].includes(chave)) return rotulo(apps, 'app', v);
        if (['usuario_id', 'usuarioId'].includes(chave)) return rotulo(users, 'user', v);
        if (['categoria_id', 'categoriaId'].includes(chave)) return rotulo(cats, 'cat', v);
        if (chave === 'liberadoId') return rotulo(libs, 'lib', v);
        if (chave === 'id' && pai && 'tentativas' in pai) return rotulo(bloqs, 'bq', v);
        if (chave === 'id' && pai && ('email' in pai || 'role' in pai)) return rotulo(users, 'user', v);
        return v;
    }
    if (typeof v !== 'string') return v;
    if (['magicLinkToken', 'challengeToken'].includes(chave) && ehJwt(v)) return claims(v);
    if (/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/.test(v)) return '<data>';
    if (chave === 'challenge') return '<ch>';
    if (chave === 'url') return texto(v);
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

async function main() {
    const hash = bcrypt.hashSync(`x-${marca}`, 4);
    painelId = (await q(`select id from aplicativos where painel_do_hub = true limit 1`))[0].id;
    const [cat] = await q(`insert into categorias (nome, ordem) values ($1, 9998) returning id`, [`rsteste-cat-${marca}`]);
    cats.a = cat.id;
    const [cat2] = await q(`insert into categorias (nome, ordem) values ($1, 9999) returning id`, [`rsteste-cat2-${marca}`]);
    cats.b = cat2.id;
    const novoApp = async (n: string, categoria: number | null) => {
        const [a] = await q(`insert into aplicativos (nome, status, usa_login_hub, aparelho_confiavel, liberacao_aparelho, platform_url, webauthn_rp_id, categoria_id, email, documento, ordem) values ($1, 'ativo', true, true, true, $2, 'exemplo.invalid', $3, $4, $5, 0) returning id`,
            [`rsteste-${n}-${marca}`, `https://${n}.exemplo.invalid`, categoria, `rsteste-${n}-${marca}@exemplo.invalid`, `rs${n}${marca}`.slice(0, 20)]);
        apps[n] = a.id;
    };
    await novoApp('a', cats.a);
    await novoApp('b', cats.b);
    const cpf = (n: number) => `6${marca.slice(-6)}${String(n).padStart(4, '0')}`.slice(0, 11).padEnd(11, '0');
    const novoUsuario = async (papel: string, app: string, nivel: string, email: string) => {
        const [n] = await q(`select id from niveis_acesso where nome = $1`, [nivel]);
        const [u] = await q(`insert into usuarios (app_id, nome, email, senha_hash, nivel_acesso_id, status) values ($1, $2, $3, $4, $5, 'ativo') returning id`, [apps[app], `Pessoa ${papel}`, email, hash, n.id]);
        users[papel] = u.id;
        contas[papel] = email;
    };
    await novoUsuario('m1', 'a', 'motorista', cpf(1));
    await novoUsuario('u2', 'a', 'user', cpf(2));
    await novoUsuario('u3', 'b', 'user', cpf(3));
    await novoUsuario('bloq', 'a', 'user', `rsteste-bloq-${marca}@exemplo.invalid`);
    await q(`update usuarios set status = 'bloqueado' where id = $1`, [users.bloq]);
    const mestre = (escopoDoApp: string) => escopoDoApp;
    void mestre;

    // ---------- lista negra
    const bq = async (nome: string, tipo: string, alvo: string, extra: { bloqueado?: boolean; liberadoDias?: number | null } = {}) => {
        const [r] = await q(`insert into login_bloqueios (app_id, tipo, alvo, detalhe, origem, tentativas, janela_inicio, ultima_tentativa, bloqueado_em, liberado_em, liberado_por)
            values ($1, $2, $3, 'teste', 'senha', 3, (now() at time zone 'utc') - interval '2 hours', (now() at time zone 'utc') - interval '1 hour', ${extra.bloqueado ? "(now() at time zone 'utc') - interval '1 hour'" : 'null'},
                    ${extra.liberadoDias != null ? "(now() at time zone 'utc') - make_interval(days => $4::int)" : 'null'}, ${extra.liberadoDias != null ? "'rsteste'" : 'null'}) returning id`,
            extra.liberadoDias != null ? [apps.a, tipo, alvo, extra.liberadoDias] : [apps.a, tipo, alvo]);
        bloqs[nome] = r.id;
    };
    await bq('aberta', 'ip', '10.249.0.1');
    await bq('barrada', 'ip', '10.249.0.2', { bloqueado: true });
    await bq('conta', 'conta', `rsteste-x-${marca}`, { bloqueado: true });
    await bq('liberada', 'ip', '10.249.0.3', { bloqueado: true, liberadoDias: 2 });
    await bq('velha', 'ip', '10.249.0.4', { bloqueado: true, liberadoDias: 45 });
    await passo('bloqueios: lista', 'GET', `/admin/apps/${apps.a}/bloqueios`);
    await passo('bloqueios: app ilegível', 'GET', '/admin/apps/abc/bloqueios');
    await passo('bloqueios: liberar', 'POST', `/admin/bloqueios/${bloqs.barrada}/liberar`, { por: '  Maria  ', app_id: apps.a });
    await passo('bloqueios: liberar de novo', 'POST', `/admin/bloqueios/${bloqs.barrada}/liberar`, { app_id: apps.a });
    await passo('bloqueios: liberar de outro app', 'POST', `/admin/bloqueios/${bloqs.conta}/liberar`, { app_id: apps.b });
    await passo('bloqueios: liberar sem app (master)', 'POST', `/admin/bloqueios/${bloqs.conta}/liberar`, {});
    await passo('bloqueios: id ilegível', 'POST', '/admin/bloqueios/abc/liberar', {});
    await passo('bloqueios: excluir sem app', 'DELETE', `/admin/bloqueios/${bloqs.liberada}`);
    await passo('bloqueios: excluir sem por', 'DELETE', `/admin/bloqueios/${bloqs.liberada}?app_id=${apps.a}`);
    await passo('bloqueios: excluir o que não foi liberado', 'DELETE', `/admin/bloqueios/${bloqs.aberta}?app_id=${apps.a}&por=ana`);
    await passo('bloqueios: excluir', 'DELETE', `/admin/bloqueios/${bloqs.liberada}?app_id=${apps.a}&por=ana`);
    await passo('bloqueios: lista depois', 'GET', `/admin/apps/${apps.a}/bloqueios`);

    // ---------- aparelhos presos e liberados
    await q(`insert into usuarios_aparelho (usuario_id, tipo, app_id, aparelho_id, aparelho_nome, ip, desde, ultimo_acesso, confianca_hash) values
        ($1, 'celular', $2, 'aparelho-cel-0123456789', 'Celular A', '1.1.1.1', (now() at time zone 'utc') - interval '3 days', now() at time zone 'utc', 'h'),
        ($1, 'computador', $2, 'aparelho-pc-0123456789', 'PC A', '1.1.1.2', (now() at time zone 'utc') - interval '3 days', (now() at time zone 'utc') - interval '20 hours', null),
        ($3, 'celular', $2, 'aparelho-cel2-0123456789', 'Celular B', '1.1.1.3', (now() at time zone 'utc') - interval '1 days', now() at time zone 'utc', null)`, [users.m1, apps.a, users.u2]);
    const lib = async (nome: string, usuario: string, aparelho: string, tipo: string) => {
        const [r] = await q(`insert into aparelhos_liberados (usuario_id, app_id, aparelho_id, aparelho_nome, tipo, ip, confianca_hash, liberado_em, liberado_por, ultimo_acesso) values ($1, $2, $3, $4, $5, '2.2.2.2', 'h', (now() at time zone 'utc') - interval '2 days', 'rsteste', (now() at time zone 'utc') - interval '1 hour') returning id`, [users[usuario], apps.a, aparelho, `Liberado ${nome}`, tipo]);
        libs[nome] = r.id;
    };
    await lib('cel', 'm1', 'aparelho-cel-0123456789', 'celular');
    await lib('tg', 'm1', 'telegram-chat-1234567890', 'telegram');
    await lib('cel2', 'u2', 'aparelho-lib2-0123456789', 'celular');
    await q(`insert into usuarios_passkeys (usuario_id, rp_id, credential_id, public_key, counter, aparelho_id) values ($1, 'exemplo.invalid', $2, 'x', 0, 'aparelho-lib2-0123456789')`, [users.u2, `rsteste-pk-${marca}`]);
    await q(`insert into usuarios_passkeys (usuario_id, rp_id, credential_id, public_key, counter, vaga, aparelho_id) values ($1, 'exemplo.invalid', $2, 'x', 0, 'celular', 'aparelho-cel-0123456789')`, [users.m1, `rsteste-pkv-${marca}`]);
    await q(`insert into login_aparelhos (app_id, usuario_id, evento, aparelho_id, aparelho_nome, tipo, ip, detalhe) values ($1, $2, 'entrou', 'aparelho-cel-0123456789', 'Celular A', 'celular', '1.1.1.1', 'teste')`, [apps.a, users.m1]);
    await passo('aparelhos: lista do app', 'GET', `/admin/apps/${apps.a}/aparelhos`);
    await passo('aparelhos: lista de uma conta', 'GET', `/admin/apps/${apps.a}/aparelhos?usuario=${users.m1}`);
    await passo('aparelhos: usuário inválido', 'GET', `/admin/apps/${apps.a}/aparelhos?usuario=abc`);
    await passo('aparelhos: app ilegível', 'GET', '/admin/apps/abc/aparelhos');
    await passo('aparelhos: liberar sem app', 'POST', `/admin/aparelhos/${users.m1}/liberar`, { por: 'x' });
    await passo('aparelhos: tipo inválido', 'POST', `/admin/aparelhos/${users.m1}/liberar`, { app_id: apps.a, tipo: 'tv' });
    await passo('aparelhos: usuário ilegível', 'POST', '/admin/aparelhos/abc/liberar', { app_id: apps.a });
    await passo('aparelhos: solta só a vaga do computador', 'POST', `/admin/aparelhos/${users.m1}/liberar`, { app_id: apps.a, por: 'ana', tipo: 'computador' });
    await passo('aparelhos: de novo (nada preso)', 'POST', `/admin/aparelhos/${users.m1}/liberar`, { app_id: apps.a, por: 'ana', tipo: 'computador' });
    await passo('aparelhos: remover o liberado do Telegram', 'POST', `/admin/aparelhos/${users.m1}/liberar`, { app_id: apps.a, por: 'ana', liberado_id: libs.tg });
    await passo('aparelhos: liberado inexistente', 'POST', `/admin/aparelhos/${users.m1}/liberar`, { app_id: apps.a, liberado_id: 999999 });
    await passo('aparelhos: só a vaga do celular (leva o liberado do mesmo aparelho)', 'POST', `/admin/aparelhos/${users.m1}/liberar`, { app_id: apps.a, por: 'ana', tipo: 'celular', so_vaga: true });
    await passo('aparelhos: tudo de outra conta (celular liberado)', 'POST', `/admin/aparelhos/${users.u2}/liberar`, { app_id: apps.a, por: 'ana' });
    await passo('aparelhos: lista depois', 'GET', `/admin/apps/${apps.a}/aparelhos`);

    // ---------- pedidos de liberação
    const pedido = async (usuario: string, aparelho: string, estado: 'pendente' | 'liberado' | 'recusado' | 'vencido' | 'sem_uso') => {
        const set = estado === 'liberado' || estado === 'sem_uso' ? `, aprovado_em = now() at time zone 'utc', aprovado_por = 'rsteste'` : estado === 'recusado' ? `, recusado_em = now() at time zone 'utc', recusado_por = 'rsteste'` : '';
        const exp = estado === 'vencido' ? `(now() at time zone 'utc') - interval '1 hour'` : `(now() at time zone 'utc') + interval '20 hours'`;
        const [r] = await q(`insert into liberacoes_aparelho (id, usuario_id, app_id, aparelho_id, aparelho_nome, tipo, ip, expira_em) values (gen_random_uuid(), $1, $2, $3, $4, 'celular', '3.3.3.3', ${exp}) returning id`, [users[usuario], apps.a, aparelho, `Pedido ${aparelho.slice(9, 14)}`]);
        if (set) await q(`update liberacoes_aparelho set id = id ${set} where id = $1`, [r.id]);
        return r.id as string;
    };
    const p1 = await pedido('u2', 'aparelho-pd1-0123456789', 'pendente');
    const p2 = await pedido('u2', 'aparelho-pd2-0123456789', 'pendente');
    const p3 = await pedido('u2', 'aparelho-pd3-0123456789', 'recusado');
    const p4 = await pedido('u2', 'aparelho-pd4-0123456789', 'vencido');
    const p5 = await pedido('m1', 'aparelho-pd5-0123456789', 'liberado');
    const p6 = await pedido('m1', 'aparelho-cel-0123456789', 'liberado');
    void p3; void p4; void p6;
    await passo('liberações: lista', 'GET', `/admin/apps/${apps.a}/liberacoes`);
    await passo('liberações: lista de uma conta', 'GET', `/admin/apps/${apps.a}/liberacoes?usuario=${users.m1}`);
    await passo('liberações: app inválido', 'GET', '/admin/apps/abc/liberacoes');
    await passo('liberações: liberar', 'POST', `/admin/liberacoes/${p1}/liberar`, { app_id: apps.a, por: 'bot do Telegram' });
    await passo('liberações: liberar de novo', 'POST', `/admin/liberacoes/${p1}/liberar`, { app_id: apps.a });
    await passo('liberações: de outro app', 'POST', `/admin/liberacoes/${p2}/liberar`, { app_id: apps.b });
    await passo('liberações: id lixo', 'POST', '/admin/liberacoes/lixo/liberar', { app_id: apps.a });
    await passo('liberações: recusar', 'POST', `/admin/liberacoes/${p2}/recusar`, { app_id: apps.a });
    await passo('liberações: recusar o já recusado', 'POST', `/admin/liberacoes/${p2}/recusar`, { app_id: apps.a });
    await passo('liberações: remover o que não foi liberado', 'POST', `/admin/liberacoes/${p2}/remover`, { app_id: apps.a });
    await passo('liberações: remover o liberado sem uso', 'POST', `/admin/liberacoes/${p5}/remover`, { app_id: apps.a });
    await passo('liberações: lista depois', 'GET', `/admin/apps/${apps.a}/liberacoes`);

    // ---------- foto da conta (sem o app de fotos configurado)
    await passo('fotos: lista', 'GET', `/admin/apps/${apps.a}/fotos`);
    await passo('fotos: app inválido', 'GET', '/admin/apps/abc/fotos');
    await passo('fotos: trocar', 'PUT', `/admin/apps/${apps.a}/usuarios/${users.m1}/foto`, { foto: null });
    await passo('fotos: parâmetro inválido', 'PUT', `/admin/apps/${apps.a}/usuarios/abc/foto`, { foto: null });

    // ---------- vincular dispositivo (lado do admin)
    await passo('vínculo: ficha sem nada', 'GET', `/admin/users/${users.m1}/vinculo`);
    await passo('vínculo: segundo celular para quem não tem', 'POST', `/admin/users/${users.u2}/vinculo`, { vaga: 'celular2' });
    await passo('vínculo: conta bloqueada', 'POST', `/admin/users/${users.bloq}/vinculo`, {});
    await passo('vínculo: usuário inexistente', 'POST', '/admin/users/999999/vinculo', {});
    await passo('vínculo: id inválido', 'POST', '/admin/users/abc/vinculo', {});
    await passo('vínculo: gerar o link', 'POST', `/admin/users/${users.m1}/vinculo`, {});
    await passo('vínculo: gerar o link do segundo celular', 'POST', `/admin/users/${users.m1}/vinculo`, { vaga: 'celular2' });
    await passo('vínculo: ficha com convite', 'GET', `/admin/users/${users.m1}/vinculo`);
    await passo('vínculo: cancelar o link', 'DELETE', `/admin/users/${users.m1}/vinculo/convite`);
    await passo('vínculo: ficha depois', 'GET', `/admin/users/${users.m1}/vinculo`);
    await passo('vínculo: desvincular a vaga do celular', 'DELETE', `/admin/users/${users.m1}/vinculo?vaga=celular`);
    await passo('vínculo: desvincular tudo', 'DELETE', `/admin/users/${users.m1}/vinculo`);

    // ---------- admins de organização
    await passo('org: lista vazia', 'GET', `/admin/organizacoes/${cats.a}/admins`);
    await passo('org: convidar sem nome', 'POST', `/admin/organizacoes/${cats.a}/admins`, { email: `rsteste-ad1-${marca}@exemplo.invalid` });
    await passo('org: convidar com e-mail ruim', 'POST', `/admin/organizacoes/${cats.a}/admins`, { nome: 'Fulano', email: 'ruim' });
    await passo('org: convidar em organização inexistente', 'POST', '/admin/organizacoes/999999/admins', { nome: 'Fulano', email: `rsteste-ad1-${marca}@exemplo.invalid` });
    const conv = await passo('org: convidar', 'POST', `/admin/organizacoes/${cats.a}/admins`, { nome: '  Fulano de Tal  ', email: `  RSTESTE-ad1-${marca}@Exemplo.invalid ` });
    if (conv.admin?.usuario_id) users.ad1 = conv.admin.usuario_id;
    await passo('org: convidar o mesmo de novo', 'POST', `/admin/organizacoes/${cats.a}/admins`, { nome: 'Fulano', email: `rsteste-ad1-${marca}@exemplo.invalid` });
    await passo('org: acrescentar à outra organização (conta já existe)', 'POST', `/admin/organizacoes/${cats.b}/admins`, { nome: 'Fulano', email: `rsteste-ad1-${marca}@exemplo.invalid` });
    await passo('org: lista', 'GET', `/admin/organizacoes/${cats.a}/admins`);
    await passo('org: reset de senha', 'POST', `/admin/organizacoes/${cats.a}/admins/${users.ad1}/reset-senha`);
    await passo('org: reset de quem não é admin', 'POST', `/admin/organizacoes/${cats.a}/admins/${users.u2}/reset-senha`);
    await passo('org: reset com id inválido', 'POST', `/admin/organizacoes/${cats.a}/admins/abc/reset-senha`);
    const orgTk = { authorization: `Bearer ${jwt.sign({ sub: String(users.ad1), email: `rsteste-ad1-${marca}@exemplo.invalid`, app_id: String(painelId), role: 'admin' }, SEGREDO, { expiresIn: 3600 })}` };
    await passo('org: o próprio admin vê a lista da dele', 'GET', `/admin/organizacoes/${cats.a}/admins`, undefined, orgTk);
    await passo('org: o próprio admin não vê a de outra', 'GET', `/admin/organizacoes/${cats.b}/admins`, undefined, { authorization: `Bearer ${jwt.sign({ sub: String(users.ad1), email: `rsteste-ad1-${marca}@exemplo.invalid`, app_id: String(painelId), role: 'admin' }, SEGREDO, { expiresIn: 3600 })}` });
    await passo('org: tirar a si mesmo', 'DELETE', `/admin/organizacoes/${cats.a}/admins/${users.ad1}`, undefined, orgTk);
    await passo('org: tirar (master)', 'DELETE', `/admin/organizacoes/${cats.a}/admins/${users.ad1}`);
    await passo('org: tirar de novo', 'DELETE', `/admin/organizacoes/${cats.a}/admins/${users.ad1}`);
    await passo('org: master passkeys sem poder de master', 'GET', '/admin/master-passkeys', undefined, orgTk);

    // ---------- digital do master
    await passo('master-passkey: opções de cadastro', 'POST', '/admin/master-passkeys/registro/opcoes').then(async (o) => {
        await passo('master-passkey: cadastrar com origem errada', 'POST', '/admin/master-passkeys/registro/verificar', { challengeToken: o.challengeToken, resposta: { ...cadastroDoMaster('outro'), id: 'x' }, nome: 'rsteste' });
        const o2 = await passo('master-passkey: opções de cadastro 2', 'POST', '/admin/master-passkeys/registro/opcoes');
        await passo('master-passkey: cadastrar', 'POST', '/admin/master-passkeys/registro/verificar', { challengeToken: o2.challengeToken, resposta: cadastroDoMaster(o2.opcoes.challenge), nome: 'rsteste aparelho' });
        const o3 = await passo('master-passkey: opções de cadastro 3 (exclui a cadastrada)', 'POST', '/admin/master-passkeys/registro/opcoes');
        await passo('master-passkey: cadastrar de novo o mesmo', 'POST', '/admin/master-passkeys/registro/verificar', { challengeToken: o3.challengeToken, resposta: cadastroDoMaster(o3.opcoes.challenge), nome: 'rsteste dup' });
    });
    const lista = await passo('master-passkey: lista', 'GET', '/admin/master-passkeys');
    const minha = (lista as any[]).find((p) => p.nome === 'rsteste aparelho');
    await passo('master-passkey: tirar id ilegível', 'DELETE', '/admin/master-passkeys/abc');
    await passo('master-passkey: tirar', 'DELETE', `/admin/master-passkeys/${minha?.id}`);
    await passo('master-passkey: tirar de novo', 'DELETE', `/admin/master-passkeys/${minha?.id}`);

    // ---------- o que ficou no banco
    const nome = (id: number) => Object.entries(users).find(([, i]) => i === id)?.[0] ?? String(id);
    const linhas = async (rotuloDoBanco: string, sql: string) => {
        const r = (await q(sql)).map((x) => `${nome(x.u)}|${Object.entries(x).filter(([k]) => k !== 'u').map(([, v]) => texto(String(v))).join('|')}`).sort();
        saida.push([`banco: ${rotuloDoBanco}`, 0, r]);
    };
    const ids = Object.values(users).join(',') || '0';
    await linhas('bloqueios', `select 0 u, tipo, alvo, (bloqueado_em is not null) bloq, (liberado_em is not null) lib, coalesce(liberado_por,'-') por from login_bloqueios where app_id = ${apps.a}`);
    await linhas('vagas', `select usuario_id u, tipo, aparelho_id, (confianca_hash is not null) confia from usuarios_aparelho where usuario_id in (${ids})`);
    await linhas('liberados', `select usuario_id u, tipo, aparelho_id, (removido_em is not null) removido, coalesce(removido_por,'-') por from aparelhos_liberados where usuario_id in (${ids})`);
    await linhas('pedidos', `select usuario_id u, aparelho_id, (aprovado_em is not null) aprovado, (recusado_em is not null) recusado, coalesce(aprovado_por,'-') ap, coalesce(recusado_por,'-') rp from liberacoes_aparelho where usuario_id in (${ids})`);
    await linhas('passkeys', `select usuario_id u, credential_id, coalesce(vaga,'-') vaga, (revogada_em is not null) revogada from usuarios_passkeys where usuario_id in (${ids})`);
    await linhas('convites', `select usuario_id u, vaga, (cancelado_em is not null) cancelado, (usado_em is not null) usado, coalesce(criado_por,'-') por, (expira_em > (now() at time zone 'utc') + interval '23 hours') validade from convites_aparelho where usuario_id in (${ids})`);
    await linhas('registro', `select usuario_id u, evento, coalesce(tipo,'') tipo, coalesce(detalhe,'') detalhe from login_aparelhos where usuario_id in (${ids})`);
    await linhas('admins de organização', `select usuario_id u, case when categoria_id = ${cats.a} then 'cat_a' when categoria_id = ${cats.b} then 'cat_b' else categoria_id::text end cat, convidado_por from admins_organizacao where usuario_id in (${ids})`);
    await linhas('piso das sessões', `select usuario_id u, (sessoes_validas_desde is not null) piso from usuarios_2fa where usuario_id in (${ids})`);
    saida.push(['banco: digitais do master (as do teste)', 0, (await q(`select count(*)::int n from master_passkeys where nome like 'rsteste%'`))[0].n]);
}

main()
    .then(async () => { await limpar(); await pg.end(); console.log(JSON.stringify(saida.map(([n, st, r]) => [n, st, st === 0 ? r : ordenado(normalizar(r))]))); })
    .catch(async (e) => { console.error(e); await limpar().catch(() => undefined); await pg.end().catch(() => undefined); process.exit(1); });
