/**
 * Roteiro de paridade da fase 5 (biometria): passkeys da conta, entrada pelo cofre, digital do master, biometria do celular liberado,
 * vincular dispositivo (o link) e aprovação do QR pelo celular. A MESMA sequência contra uma API (Node ou Rust), com apps e contas
 * descartáveis criados e apagados aqui. O aparelho é um autenticador de mentira (P-256 do `crypto`) que monta o atestado e a assinatura
 * como um navegador; o convite do admin e a linha do master são criados por SQL (as rotas de admin são da fase 6). Imprime
 * `[passo, status, corpo normalizado]` e, no fim, o estado que ficou no banco. Roda dentro do contêiner Node.
 *
 *   biometria.ts <base> <prefixo-de-ip> <marca>
 */
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, randomBytes, randomUUID, sign as assinar } from 'crypto';
// eslint-disable-next-line @typescript-eslint/no-var-requires
const jwt = require('jsonwebtoken');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const bcrypt = require('bcryptjs');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const { Pool } = require('pg');

const [base, ipBase, marca] = process.argv.slice(2) as string[];
const SENHA = `Bio-Teste-${marca}`;
const SEGREDO_JWT = process.env.JWT_SECRET as string;
const CHAVE_MASTER = (process.env.MASTER_API_KEY || process.env.MASTER_KEY) as string;
const painelUrl = new URL(process.env.UI_PUBLIC_URL || 'https://loginhub.astralwavelabel.com');
const pg = new Pool({ host: process.env.DB_HOST, port: Number(process.env.DB_PORT ?? 5432), database: process.env.DB_NAME, user: process.env.DB_USER, password: process.env.DB_PASSWORD });
const q = async (sql: string, p: unknown[] = []) => (await pg.query(sql, p)).rows as any[];
const b64 = (b: Buffer) => b.toString('base64url');
const sha = (b: Buffer | string) => createHash('sha256').update(b).digest();

// ---------------------------------------------------------------- CBOR e autenticador de mentira
const cabeca = (maior: number, n: number): Buffer => {
    if (n < 24) return Buffer.from([(maior << 5) | n]);
    if (n < 256) return Buffer.from([(maior << 5) | 24, n]);
    return Buffer.from([(maior << 5) | 25, n >> 8, n & 255]);
};
const cbor = (v: unknown): Buffer => {
    if (typeof v === 'number') return v >= 0 ? cabeca(0, v) : cabeca(1, -1 - v);
    if (Buffer.isBuffer(v)) return Buffer.concat([cabeca(2, v.length), v]);
    if (typeof v === 'string') { const t = Buffer.from(v); return Buffer.concat([cabeca(3, t.length), t]); }
    if (v instanceof Map) return Buffer.concat([cabeca(5, v.size), ...[...v].flatMap(([k, x]) => [cbor(k), cbor(x)])]);
    throw new Error('cbor');
};

class Aparelho {
    private priv = generateKeyPairSync('ec', { namedCurve: 'P-256' });
    readonly id = randomBytes(24);
    contador = 0;
    get credencial() { return b64(this.id); }
    cose(): Buffer {
        const j = this.priv.publicKey.export({ format: 'jwk' }) as { x: string; y: string };
        return cbor(new Map<number, unknown>([[1, 2], [3, -7], [-1, 1], [-2, Buffer.from(j.x, 'base64url')], [-3, Buffer.from(j.y, 'base64url')]]));
    }
    private dados(rp: string, flags: number, contador: number, anexo?: Buffer) {
        return Buffer.concat([sha(rp), Buffer.from([flags]), Buffer.from([contador >>> 24, (contador >>> 16) & 255, (contador >>> 8) & 255, contador & 255]), anexo ?? Buffer.alloc(0)]);
    }
    cadastro(desafio: string, origem: string, rp: string, o: { flags?: number; tipo?: string } = {}) {
        const flags = (o.flags ?? 0x05) | 0x40;
        const anexo = Buffer.concat([Buffer.alloc(16), Buffer.from([this.id.length >> 8, this.id.length & 255]), this.id, this.cose()]);
        const obj = cbor(new Map<string, unknown>([['fmt', 'none'], ['attStmt', new Map()], ['authData', this.dados(rp, flags, 0, anexo)]]));
        const cliente = JSON.stringify({ type: o.tipo ?? 'webauthn.create', challenge: desafio, origin: origem });
        return { id: this.credencial, rawId: this.credencial, type: 'public-key', response: { clientDataJSON: b64(Buffer.from(cliente)), attestationObject: b64(obj), transports: ['internal'] } };
    }
    login(desafio: string, origem: string, rp: string, o: { flags?: number; contador?: number; chaveErrada?: boolean } = {}) {
        const contador = o.contador ?? ++this.contador;
        const auth = this.dados(rp, o.flags ?? 0x05, contador);
        const cliente = Buffer.from(JSON.stringify({ type: 'webauthn.get', challenge: desafio, origin: origem }));
        const chave = o.chaveErrada ? generateKeyPairSync('ec', { namedCurve: 'P-256' }).privateKey : this.priv.privateKey;
        const assinatura = assinar('sha256', Buffer.concat([auth, sha(cliente)]), chave);
        return { id: this.credencial, rawId: this.credencial, type: 'public-key', response: { clientDataJSON: b64(cliente), authenticatorData: b64(auth), signature: b64(assinatura) } };
    }
}
const aparelhos: Record<string, Aparelho> = {};
const aparelho = (n: string) => (aparelhos[n] ??= new Aparelho());

// ---------------------------------------------------------------- fixtures
const SENHA_HASH = bcrypt.hashSync(SENHA, 4);
const usuarios: Record<string, number> = {};
const contas: Record<string, string> = {};
const apps: Record<string, number> = {};
let contadorCpf = 0;
const novoCpf = () => `8${marca.slice(-6)}${String(Date.now() % 1000).padStart(3, '0')}${contadorCpf++}`.slice(0, 11).padEnd(11, '0');
async function criarApp(nome: string, flags: string) {
    const [a] = await q(`insert into aplicativos (nome, status, usa_login_hub, ordem, painel_do_hub, cofre_liberado, aparelho_confiavel, biometria_obrigatoria, liberacao_aparelho, computador_so_app, login_por_codigo, webauthn_rp_id, platform_url)
        values ($1, 'ativo', true, 0, false, false, ${flags}, 'exemplo.invalid', $2) returning id`, [`rsteste-${nome}-${marca}`, `https://${nome}.exemplo.invalid`]);
    apps[nome] = a.id;
}
async function criarUsuario(papel: string, app: string, cpf: boolean) {
    const email = cpf ? novoCpf() : `rsteste-${papel}-${marca}@exemplo.invalid`;
    const [u] = await q(`insert into usuarios (app_id, nome, email, senha_hash, nivel_acesso_id, status) values ($1, $2, $3, $4, 3, 'ativo') returning id`, [apps[app], `Pessoa ${papel}`, email, SENHA_HASH]);
    contas[papel] = email; usuarios[papel] = u.id;
}
const sessao = (papel: string, apa?: string) => jwt.sign({ sub: String(usuarios[papel]), email: contas[papel], app_id: String(apps[appDe[papel]]), role: 'user', ...(apa ? { apa } : {}) }, SEGREDO_JWT, { expiresIn: 3600 });
const appDe: Record<string, string> = {};
let masterId = 0;
async function limpar() {
    const ids = Object.values(usuarios);
    if (ids.length) {
        for (const t of ['login_aparelhos', 'usuarios_aparelho', 'aparelhos_liberados', 'aprovacoes_qr', 'convites_aparelho', 'cofre_entradas', 'usuarios_passkeys']) await q(`delete from ${t} where usuario_id = any($1)`, [ids]);
        await q('delete from usuarios where id = any($1)', [ids]);
    }
    if (masterId) await q(`delete from master_passkeys where id = $1 and nome = 'rsteste'`, [masterId]);
    await q(`delete from login_bloqueios where alvo like '10.250.%' or alvo like '10.251.%'`);
    if (Object.keys(apps).length) await q('delete from aplicativos where id = any($1)', [Object.values(apps)]);
}

// ---------------------------------------------------------------- normalização
const ordenado = (v: unknown): unknown => (Array.isArray(v) ? v.map(ordenado) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v as object).sort().map((k) => [k, ordenado((v as any)[k])])) : v);
const ehJwt = (s: string) => /^[\w-]+\.[\w-]+\.[\w-]+$/.test(s);
const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
let numeroDoQr = -1;
function texto(v: string): string {
    let s = v.replace(UUID, '<uuid>').split(marca).join('<M>').replace(/passe=[\w.-]+/g, 'passe=<passe>');
    for (const [p, c] of Object.entries(contas)) s = s.split(c).join(`<conta_${p}>`);
    for (const [p, i] of Object.entries(usuarios)) s = s.split(b64(Buffer.from(String(i)))).join(`<uid_${p}>`);
    for (const [p, a] of Object.entries(aparelhos)) s = s.split(a.credencial).join(`<cred_${p}>`);
    return s;
}
function claims(t: string) {
    const { iat, exp, jti, ...resto } = jwt.decode(t) as Record<string, any>;
    const sub = Object.entries(usuarios).find(([, i]) => String(i) === String(resto.sub));
    const app = Object.entries(apps).find(([, i]) => String(i) === String(resto.app_id));
    return normalizar({ ...resto, ch: resto.ch ? '<ch>' : undefined, sub: sub ? `<id_${sub[0]}>` : resto.sub, app_id: app ? `<app_${app[0]}>` : resto.app_id, ttl: Number(exp) - Number(iat) }, 'claims');
}
function normalizar(v: unknown, chave = ''): unknown {
    if (Array.isArray(v)) {
        if (chave === 'numeros') return { n: v.length, unicos: new Set(v).size, contem: v.includes(numeroDoQr) };
        return v.map((x) => normalizar(x, chave));
    }
    if (v && typeof v === 'object') {
        // O id de uma passkey (sequência do banco) não é de usuário nem de app, mesmo quando o número coincide.
        const ehPasskey = 'criado_em' in (v as object) && 'ultimo_uso' in (v as object);
        return Object.fromEntries(Object.entries(v as object).filter(([, x]) => x !== undefined).map(([k, x]) => [k, ehPasskey && k === 'id' ? '<n>' : normalizar(x, k)]));
    }
    if (typeof v === 'number') {
        if (chave === 'numero') return '<n>';
        if (chave === 'expiresIn' && v > 1800) return '<~24h>';
        if (chave === 'id') {
            const p = Object.entries(usuarios).find(([, i]) => i === v);
            if (p) return `<id_${p[0]}>`;
            const a = Object.entries(apps).find(([, i]) => i === v);
            return a ? `<app_${a[0]}>` : '<n>';
        }
        return v;
    }
    if (typeof v !== 'string') return v;
    if (['token', 'challengeToken', 'passe'].includes(chave) && ehJwt(v)) return claims(v);
    if (chave === 'challenge') return '<ch>';
    if (chave === 'aparelho_confianca') return '<chave do aparelho>';
    if (/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/.test(v)) return '<data>';
    if (chave === 'sub') { const p = Object.entries(usuarios).find(([, i]) => String(i) === v); if (p) return `<id_${p[0]}>`; }
    if (chave === 'id' || chave === 'rawId') {
        const u = Object.entries(usuarios).find(([, i]) => String(i) === v);
        if (u) return `<id_${u[0]}>`;
        const a = Object.entries(apps).find(([, i]) => String(i) === v);
        if (a) return `<app_${a[0]}>`;
    }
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
const origem = (app: string) => `https://${app}.exemplo.invalid`;
const RP = 'exemplo.invalid';
const MESTRE = { 'x-api-key': CHAVE_MASTER };
const msgEntrada = (acao: string, app: number, usuario: number, ch: string) => `loginhub-cofre-entrada-v1|${acao}|${app}|${usuario}|${ch}`;
const chDoPasse = (t: string) => (jwt.decode(t) as any).ch as string;

async function main() {
    await criarApp('e', 'false, false, false, false, false');
    await criarApp('c', 'false, true, false, false, false');
    await criarApp('l', 'false, false, true, false, false');
    for (const [p, a, cpf] of [['pk', 'e', false], ['pk2', 'e', false], ['pk3', 'e', false], ['en', 'e', false], ['en2', 'e', false], ['vc', 'c', true], ['vc2', 'c', true], ['lc', 'l', true], ['lc2', 'l', true]] as const) {
        await criarUsuario(p, a, cpf); appDe[p] = a;
    }

    // ---------- passkey da conta (app e)
    const e = String(apps.e);
    await passo('disponível', 'GET', `/auth/passkey/disponivel?app_id=${e}`);
    await passo('disponível: app inexistente', 'GET', '/auth/passkey/disponivel?app_id=999999');
    await passo('disponível: sem app', 'GET', '/auth/passkey/disponivel');
    await passo('registro: sem sessão', 'POST', '/auth/passkey/registro/opcoes');
    const tpk = sessao('pk');
    const ro = await passo('registro: opções', 'POST', '/auth/passkey/registro/opcoes', {}, {}, tpk);
    const A = aparelho('a');
    await passo('registro: origem errada', 'POST', '/auth/passkey/registro/verificar', { challengeToken: ro.challengeToken, resposta: A.cadastro(ro.opcoes.challenge, 'https://mau.invalid', RP), nome: 'x' }, {}, tpk);
    await passo('registro: desafio já queimado', 'POST', '/auth/passkey/registro/verificar', { challengeToken: ro.challengeToken, resposta: A.cadastro(ro.opcoes.challenge, origem('e'), RP), nome: 'x' }, {}, tpk);
    const ro2 = await passo('registro: opções 2', 'POST', '/auth/passkey/registro/opcoes', {}, {}, tpk);
    await passo('registro: sem verificação do usuário', 'POST', '/auth/passkey/registro/verificar', { challengeToken: ro2.challengeToken, resposta: A.cadastro(ro2.opcoes.challenge, origem('e'), RP, { flags: 0x01 }), nome: 'x' }, {}, tpk);
    const ro3 = await passo('registro: opções 3', 'POST', '/auth/passkey/registro/opcoes', {}, {}, tpk);
    await passo('registro: passe de outra conta', 'POST', '/auth/passkey/registro/verificar', { challengeToken: ro3.challengeToken, resposta: A.cadastro(ro3.opcoes.challenge, origem('e'), RP), nome: 'x' }, {}, sessao('pk3'));
    await passo('registro: certo', 'POST', '/auth/passkey/registro/verificar', { challengeToken: ro3.challengeToken, resposta: A.cadastro(ro3.opcoes.challenge, origem('e'), RP), nome: '  Meu iPhone  ' }, {}, tpk);
    const ro4 = await passo('registro: opções 4 (exclui o já cadastrado)', 'POST', '/auth/passkey/registro/opcoes', {}, {}, tpk);
    await passo('registro: o mesmo aparelho de novo', 'POST', '/auth/passkey/registro/verificar', { challengeToken: ro4.challengeToken, resposta: A.cadastro(ro4.opcoes.challenge, origem('e'), RP), nome: 'dup' }, {}, tpk);
    const lista = await passo('lista', 'GET', '/auth/passkey', undefined, {}, tpk);

    await passo('login: opções sem app', 'POST', '/auth/passkey/login/opcoes', {});
    await passo('login: opções de app inexistente', 'POST', '/auth/passkey/login/opcoes', { app_id: 999999 });
    const lo = await passo('login: opções', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.e });
    await passo('login: assinatura de outra chave', 'POST', '/auth/passkey/login/verificar', { app_id: apps.e, challengeToken: lo.challengeToken, resposta: A.login(lo.opcoes.challenge, origem('e'), RP, { chaveErrada: true }) });
    const lo2 = await passo('login: opções 2', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.e });
    await passo('login: aparelho desconhecido', 'POST', '/auth/passkey/login/verificar', { app_id: apps.e, challengeToken: lo2.challengeToken, resposta: aparelho('x').login(lo2.opcoes.challenge, origem('e'), RP) });
    const lo3 = await passo('login: opções 3', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.e });
    await passo('login: app diferente do desafio', 'POST', '/auth/passkey/login/verificar', { app_id: apps.c, challengeToken: lo3.challengeToken, resposta: A.login(lo3.opcoes.challenge, origem('e'), RP) });
    const lo4 = await passo('login: opções 4', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.e });
    const sessaoPk = await passo('login: certo', 'POST', '/auth/passkey/login/verificar', { app_id: apps.e, challengeToken: lo4.challengeToken, resposta: A.login(lo4.opcoes.challenge, origem('e'), RP) });
    const lo5 = await passo('login: opções 5', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.e });
    await passo('login: contador repetido', 'POST', '/auth/passkey/login/verificar', { app_id: apps.e, challengeToken: lo5.challengeToken, resposta: A.login(lo5.opcoes.challenge, origem('e'), RP, { contador: 1 }) });
    const lo6 = await passo('login: opções 6', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.e });
    await passo('login: sem verificação do usuário', 'POST', '/auth/passkey/login/verificar', { app_id: apps.e, challengeToken: lo6.challengeToken, resposta: A.login(lo6.opcoes.challenge, origem('e'), RP, { flags: 0x01 }) });
    await passo('sessão da passkey vale', 'GET', '/auth/2fa/status', undefined, {}, sessaoPk.token);
    await passo('login: sem corpo', 'POST', '/auth/passkey/login/verificar', {});
    // O limite de gestão (10 por conta em 15 min) já foi gasto por `pk`: o resto roda numa conta nova, com as passkeys postas por SQL.
    await q(`insert into usuarios_passkeys (usuario_id, rp_id, credential_id, public_key, counter, nome) select $1, 'exemplo.invalid', 'rsteste-${marca}-' || g, 'x', 0, 'lote' from generate_series(1, 10) g`, [usuarios.pk2]);
    const tpk2 = sessao('pk2');
    await passo('registro: limite de aparelhos', 'POST', '/auth/passkey/registro/opcoes', {}, {}, tpk2);
    const lista2 = await passo('lista da conta cheia', 'GET', '/auth/passkey', undefined, {}, tpk2);
    await passo('remover: id inexistente', 'DELETE', '/auth/passkey/999999', undefined, {}, tpk2);
    await passo('remover: id ilegível', 'DELETE', '/auth/passkey/abc', undefined, {}, tpk2);
    await passo('remover: de outra conta', 'DELETE', `/auth/passkey/${lista2[0].id}`, undefined, {}, tpk);
    await passo('remover', 'DELETE', `/auth/passkey/${lista2[0].id}`, undefined, {}, tpk2);
    await passo('lista depois de remover', 'GET', '/auth/passkey', undefined, {}, tpk2);
    const ro9 = await passo('registro: conta de CPF fica de fora', 'POST', '/auth/passkey/registro/opcoes', {}, {}, sessao('vc'));
    void ro9;

    // ---------- digital do master
    const M = aparelho('m');
    const [{ id: mid }] = await q(`insert into master_passkeys (credential_id, public_key, counter, nome) values ($1, $2, 0, 'rsteste') returning id`, [M.credencial, b64(M.cose())]);
    masterId = mid;
    const painel = painelUrl.origin;
    await passo('master: disponível', 'GET', '/auth/master-passkey/disponivel');
    const mo = await passo('master: opções', 'POST', '/auth/master-passkey/login/opcoes', {});
    await passo('master: assinatura errada', 'POST', '/auth/master-passkey/login/verificar', { challengeToken: mo.challengeToken, resposta: M.login(mo.opcoes.challenge, painel, painelUrl.hostname, { chaveErrada: true }) });
    const mo2 = await passo('master: opções 2', 'POST', '/auth/master-passkey/login/opcoes', {});
    await passo('master: certo', 'POST', '/auth/master-passkey/login/verificar', { challengeToken: mo2.challengeToken, resposta: M.login(mo2.opcoes.challenge, painel, painelUrl.hostname) });
    await passo('master: desafio já usado', 'POST', '/auth/master-passkey/login/verificar', { challengeToken: mo2.challengeToken, resposta: M.login(mo2.opcoes.challenge, painel, painelUrl.hostname) });
    const mo3 = await passo('master: opções 3', 'POST', '/auth/master-passkey/login/opcoes', {});
    await passo('master: origem de outro endereço', 'POST', '/auth/master-passkey/login/verificar', { challengeToken: mo3.challengeToken, resposta: M.login(mo3.opcoes.challenge, 'https://mau.invalid', painelUrl.hostname) });
    await passo('master: desafio de outra ação', 'POST', '/auth/master-passkey/login/verificar', { challengeToken: lo.challengeToken, resposta: M.login(lo.opcoes.challenge, painel, painelUrl.hostname) });

    // ---------- entrada pelo cofre (app e)
    const ten = sessao('en');
    const chaveEntrada = generateKeyPairSync('ed25519');
    const pubEntrada = (chaveEntrada.publicKey.export({ format: 'jwk' }) as any).x as string;
    const assinarEntrada = (m: string) => b64(assinar(null, Buffer.from(m), chaveEntrada.privateKey));
    await passo('entrada: opções de registro sem sessão', 'POST', '/auth/cofre-entrada/registro/opcoes');
    const eo = await passo('entrada: opções de registro', 'POST', '/auth/cofre-entrada/registro/opcoes', {}, {}, ten);
    await passo('entrada: pedido sem credencial do cofre', 'POST', '/cofre/entradas/pedido', { passe: eo.passe });
    await passo('entrada: pedido (cadastro)', 'POST', '/cofre/entradas/pedido', { passe: eo.passe }, MESTRE);
    await passo('entrada: pedido com passe lixo', 'POST', '/cofre/entradas/pedido', { passe: 'lixo' }, MESTRE);
    const idEntrada = randomUUID();
    const base0 = { id: idEntrada, passe: eo.passe, nome: 'Cofre do Mac', chave_publica: pubEntrada };
    await passo('entrada: assinatura errada', 'POST', '/cofre/entradas', { ...base0, assinatura: assinarEntrada('outra coisa') }, MESTRE);
    await passo('entrada: chave pública inválida', 'POST', '/cofre/entradas', { ...base0, chave_publica: 'curta', assinatura: 'x' }, MESTRE);
    await passo('entrada: guardar', 'POST', '/cofre/entradas', { ...base0, assinatura: assinarEntrada(msgEntrada('cadastro', apps.e, usuarios.en, chDoPasse(eo.passe))) }, MESTRE);
    await passo('entrada: passe já queimado', 'POST', '/cofre/entradas', { ...base0, id: randomUUID(), assinatura: assinarEntrada(msgEntrada('cadastro', apps.e, usuarios.en, chDoPasse(eo.passe))) }, MESTRE);
    await passo('entrada: lista', 'GET', '/auth/cofre-entrada', undefined, {}, ten);
    await passo('entrada: login opções sem app', 'POST', '/auth/cofre-entrada/login/opcoes', {});
    const el = await passo('entrada: login opções', 'POST', '/auth/cofre-entrada/login/opcoes', { app_id: apps.e });
    await passo('entrada: login com assinatura errada', 'POST', '/auth/cofre-entrada/login/verificar', { app_id: apps.e, passe: el.passe, entrada_id: idEntrada, assinatura: assinarEntrada('outra') });
    const el2 = await passo('entrada: login opções 2', 'POST', '/auth/cofre-entrada/login/opcoes', { app_id: apps.e });
    const sessaoEntrada = await passo('entrada: login certo', 'POST', '/auth/cofre-entrada/login/verificar', { app_id: apps.e, passe: el2.passe, entrada_id: idEntrada, assinatura: assinarEntrada(msgEntrada('entrar', apps.e, usuarios.en, chDoPasse(el2.passe))) });
    await passo('entrada: login com passe já usado', 'POST', '/auth/cofre-entrada/login/verificar', { app_id: apps.e, passe: el2.passe, entrada_id: idEntrada, assinatura: assinarEntrada(msgEntrada('entrar', apps.e, usuarios.en, chDoPasse(el2.passe))) });
    await passo('entrada: sessão vale', 'GET', '/auth/2fa/status', undefined, {}, sessaoEntrada.token);
    await passo('entrada: revogar pela conta de outro', 'DELETE', `/auth/cofre-entrada/${idEntrada}`, undefined, {}, sessao('en2'));
    await passo('entrada: revogar pelo cofre de outro dono', 'DELETE', `/cofre/entradas/${idEntrada}`, undefined, { 'x-cofre-aparelho': 'lixo' });
    await passo('entrada: revogar pelo cofre do master (dono diferente)', 'DELETE', `/cofre/entradas/${idEntrada}`, undefined, MESTRE);
    await passo('entrada: revogar pela conta', 'DELETE', `/auth/cofre-entrada/${idEntrada}`, undefined, {}, ten);
    await passo('entrada: lista depois', 'GET', '/auth/cofre-entrada', undefined, {}, ten);

    // ---------- vincular dispositivo e QR (app c, conta de CPF)
    const novoConvite = async (papel: string, vaga = 'celular', horas = 1) => {
        const token = randomBytes(24).toString('base64url');
        await q(`insert into convites_aparelho (id, usuario_id, app_id, vaga, token_hash, criado_por, expira_em) values ($1, $2, $3, $4, $5, 'rsteste', (now() at time zone 'utc') + make_interval(hours => $6))`,
            [randomUUID(), usuarios[papel], apps[appDe[papel]], vaga, createHash('sha256').update(token).digest('hex'), horas]);
        return token;
    };
    const C = aparelho('c');
    const t1 = await novoConvite('vc');
    await passo('vínculo: link lixo', 'POST', '/auth/vinculo/descrever', { c: 'lixo' });
    await passo('vínculo: descrever', 'POST', '/auth/vinculo/descrever', { c: t1 });
    await passo('vínculo: opções com CPF errado', 'POST', '/auth/vinculo/opcoes', { c: t1, login: '00000000000', aparelho_id: dev('cel1'), aparelho_nome: 'Celular da Maria' });
    await passo('vínculo: opções sem id de aparelho', 'POST', '/auth/vinculo/opcoes', { c: t1, login: contas.vc });
    const vo = await passo('vínculo: opções', 'POST', '/auth/vinculo/opcoes', { c: t1, login: contas.vc, aparelho_id: dev('cel1'), aparelho_nome: 'Celular da Maria' });
    await passo('vínculo: concluir com origem errada', 'POST', '/auth/vinculo/concluir', { challengeToken: vo.challengeToken, resposta: C.cadastro(vo.opcoes.challenge, 'https://mau.invalid', RP) });
    const vo2 = await passo('vínculo: opções 2', 'POST', '/auth/vinculo/opcoes', { c: t1, login: contas.vc, aparelho_id: dev('cel1'), aparelho_nome: 'Celular da Maria' });
    const vinc = await passo('vínculo: concluir', 'POST', '/auth/vinculo/concluir', { challengeToken: vo2.challengeToken, resposta: C.cadastro(vo2.opcoes.challenge, origem('c'), RP) });
    await passo('vínculo: link já usado', 'POST', '/auth/vinculo/descrever', { c: t1 });
    await passo('vínculo: sessão do celular vale', 'GET', '/auth/session-floor', undefined, {}, vinc.token);
    await passo('vínculo: passkey lista do celular', 'GET', '/auth/passkey', undefined, {}, vinc.token);
    const t2 = await novoConvite('vc2');
    await passo('vínculo: convite vencido', 'POST', '/auth/vinculo/descrever', { c: await novoConvite('vc2', 'celular', -1) });
    const queimado = await novoConvite('vc2');
    await q(`update convites_aparelho set tentativas = 5 where usuario_id = $1 and token_hash = $2`, [usuarios.vc2, createHash('sha256').update(queimado).digest('hex')]);
    await passo('vínculo: convite sem tentativas', 'POST', '/auth/vinculo/opcoes', { c: queimado, login: contas.vc2, aparelho_id: dev('x'), aparelho_nome: 'x' });
    void t2;

    const lc = await passo('celular vinculado: login por passkey (opções)', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.c });
    const sc = await passo('celular vinculado: login por passkey', 'POST', '/auth/passkey/login/verificar', { app_id: apps.c, challengeToken: lc.challengeToken, resposta: C.login(lc.opcoes.challenge, origem('c'), RP) });
    await passo('celular vinculado: sessão vale', 'GET', '/auth/session-floor', undefined, {}, sc.token);

    const PC = { 'user-agent': UA_PC };
    const pedir = () => passo('QR: login do computador', 'POST', '/auth/login', { email: contas.vc, password: SENHA, app_id: String(apps.c), aparelho_id: dev('pc1'), aparelho_nome: 'Computador da Maria' }, PC);
    const qr1 = await pedir();
    numeroDoQr = qr1.qr.numero;
    const qid1 = new URL(qr1.qr.url).searchParams.get('q') as string;
    await passo('QR: descrever', 'POST', '/auth/qr/descrever', { q: qid1 });
    await passo('QR: descrever lixo', 'POST', '/auth/qr/descrever', { q: 'lixo' });
    await passo('QR: estado pendente', 'POST', '/auth/qr/estado', { challengeToken: qr1.challengeToken });
    await passo('QR: opções de pedido lixo', 'POST', '/auth/qr/opcoes', { q: 'lixo' });
    const qo = await passo('QR: opções', 'POST', '/auth/qr/opcoes', { q: qid1 });
    await passo('QR: aprovar com número errado', 'POST', '/auth/qr/aprovar', { challengeToken: qo.challengeToken, resposta: C.login(qo.opcoes.challenge, origem('c'), RP), numero: (qr1.qr.numero % 89) + 11 });
    await passo('QR: estado recusado', 'POST', '/auth/qr/estado', { challengeToken: qr1.challengeToken });
    await passo('QR: descrever recusado', 'POST', '/auth/qr/descrever', { q: qid1 });
    const qr2 = await pedir();
    numeroDoQr = qr2.qr.numero;
    const qid2 = new URL(qr2.qr.url).searchParams.get('q') as string;
    const qo2 = await passo('QR: opções 2', 'POST', '/auth/qr/opcoes', { q: qid2 });
    await passo('QR: aprovar com assinatura errada', 'POST', '/auth/qr/aprovar', { challengeToken: qo2.challengeToken, resposta: C.login(qo2.opcoes.challenge, origem('c'), RP, { chaveErrada: true }), numero: qr2.qr.numero });
    const qo3 = await passo('QR: opções 3', 'POST', '/auth/qr/opcoes', { q: qid2 });
    await passo('QR: aprovar', 'POST', '/auth/qr/aprovar', { challengeToken: qo3.challengeToken, resposta: C.login(qo3.opcoes.challenge, origem('c'), RP), numero: String(qr2.qr.numero) });
    await passo('QR: aprovar de novo', 'POST', '/auth/qr/aprovar', { challengeToken: qo3.challengeToken, resposta: C.login(qo3.opcoes.challenge, origem('c'), RP), numero: qr2.qr.numero });
    await passo('QR: descrever aprovado', 'POST', '/auth/qr/descrever', { q: qid2 });
    await passo('QR: estado aprovado vira sessão', 'POST', '/auth/qr/estado', { challengeToken: qr2.challengeToken });
    await passo('QR: estado já usado', 'POST', '/auth/qr/estado', { challengeToken: qr2.challengeToken });
    const qr3 = await pedir();
    numeroDoQr = qr3.qr.numero;
    const qid3 = new URL(qr3.qr.url).searchParams.get('q') as string;
    await passo('QR: recusar (não fui eu)', 'POST', '/auth/qr/recusar', { q: qid3 });
    await passo('QR: recusar de novo', 'POST', '/auth/qr/recusar', { q: qid3 });
    await passo('QR: recusar lixo', 'POST', '/auth/qr/recusar', { q: 'lixo' });
    await passo('QR: estado do recusado', 'POST', '/auth/qr/estado', { challengeToken: qr3.challengeToken });
    const qr4 = await pedir();
    const qid4 = new URL(qr4.qr.url).searchParams.get('q') as string;
    await q(`update aprovacoes_qr set expira_em = (now() at time zone 'utc') - interval '1 minute' where id = $1::uuid`, [qid4]);
    await passo('QR: opções de pedido vencido', 'POST', '/auth/qr/opcoes', { q: qid4 });
    await passo('QR: descrever vencido', 'POST', '/auth/qr/descrever', { q: qid4 });

    // ---------- biometria do celular liberado (app l)
    const chaveLib = randomBytes(32).toString('base64url');
    const livre = async (papel: string, aparelhoId: string, tipo = 'celular') =>
        q(`insert into aparelhos_liberados (usuario_id, app_id, aparelho_id, aparelho_nome, tipo, confianca_hash, liberado_em, liberado_por) values ($1, $2, $3, 'Celular liberado', $4, $5, now() at time zone 'utc', 'rsteste')`,
            [usuarios[papel], apps.l, aparelhoId, tipo, createHash('sha256').update(chaveLib).digest('hex')]);
    await livre('lc', dev('lib1'));
    await livre('lc2', dev('pc'), 'computador');
    const tlc = sessao('lc', dev('lib1'));
    const L = aparelho('l');
    await passo('liberado: opções sem aparelho na sessão', 'POST', '/auth/aparelho/biometria/opcoes', {}, {}, sessao('lc'));
    await passo('liberado: opções de computador', 'POST', '/auth/aparelho/biometria/opcoes', {}, {}, sessao('lc2', dev('pc')));
    const bo = await passo('liberado: opções', 'POST', '/auth/aparelho/biometria/opcoes', {}, {}, tlc);
    await passo('liberado: concluir com passe lixo', 'POST', '/auth/aparelho/biometria/concluir', { challengeToken: 'lixo', resposta: {} }, {}, tlc);
    await passo('liberado: concluir', 'POST', '/auth/aparelho/biometria/concluir', { challengeToken: bo.challengeToken, resposta: L.cadastro(bo.opcoes.challenge, origem('l'), RP) }, {}, tlc);
    const lo7 = await passo('liberado: login (opções)', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.l });
    await passo('liberado: login sem a chave do aparelho', 'POST', '/auth/passkey/login/verificar', { app_id: apps.l, challengeToken: lo7.challengeToken, resposta: L.login(lo7.opcoes.challenge, origem('l'), RP), aparelho_id: dev('lib1'), aparelho_nome: 'Celular liberado' });
    const lo8 = await passo('liberado: login (opções 2)', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.l });
    await passo('liberado: login com a chave', 'POST', '/auth/passkey/login/verificar', { app_id: apps.l, challengeToken: lo8.challengeToken, resposta: L.login(lo8.opcoes.challenge, origem('l'), RP), aparelho_id: dev('lib1'), aparelho_nome: 'Celular liberado', aparelho_confianca: chaveLib });
    const lo9 = await passo('liberado: login (opções 3)', 'POST', '/auth/passkey/login/opcoes', { app_id: apps.l });
    await passo('liberado: login em outro aparelho', 'POST', '/auth/passkey/login/verificar', { app_id: apps.l, challengeToken: lo9.challengeToken, resposta: L.login(lo9.opcoes.challenge, origem('l'), RP), aparelho_id: dev('outro'), aparelho_nome: 'Outro', aparelho_confianca: chaveLib });
    await q(`update aparelhos_liberados set removido_em = now() at time zone 'utc' where usuario_id = $1`, [usuarios.lc]);
    await passo('liberado: opções depois de remover', 'POST', '/auth/aparelho/biometria/opcoes', {}, {}, tlc);

    // ---------- o que ficou no banco
    const ids = Object.values(usuarios);
    const nome = (id: number) => Object.entries(usuarios).find(([, i]) => i === id)?.[0] ?? String(id);
    const linhas = async (rotulo: string, sql: string, params: unknown[] = [ids]) => {
        const r = (await q(sql, params)).map((x) => `${nome(x.u)}|${Object.entries(x).filter(([k]) => k !== 'u').map(([, v]) => texto(String(v))).join('|')}`).sort();
        saida.push([`banco: ${rotulo}`, 0, r]);
    };
    await linhas('passkeys', `select usuario_id u, coalesce(vaga,'-') vaga, coalesce(aparelho_id,'-') ap, nome, counter, coalesce(transports,'-') tr, (ultimo_uso is not null) usou, (revogada_em is not null) revogada from usuarios_passkeys where usuario_id = any($1) and credential_id not like 'rsteste-%'`);
    await linhas('vagas', `select usuario_id u, tipo, aparelho_id, aparelho_nome, (confianca_hash is not null) confia from usuarios_aparelho where usuario_id = any($1)`);
    await linhas('convites', `select usuario_id u, vaga, tentativas, (usado_em is not null) usado, (cancelado_em is not null) cancelado from convites_aparelho where usuario_id = any($1)`);
    await linhas('qr', `select usuario_id u, tipo, aparelho_nome, (aprovado_em is not null) aprovado, (recusado_em is not null) recusado, (consumido_em is not null) consumido from aprovacoes_qr where usuario_id = any($1)`);
    await linhas('entradas', `select usuario_id u, nome, dono, (ultimo_uso is not null) usou, (revogada_em is not null) revogada from cofre_entradas where usuario_id = any($1)`);
    await linhas('registro', `select usuario_id u, evento, coalesce(tipo,'') tipo, coalesce(detalhe,'') detalhe, (aparelho_id is not null) tem_id from login_aparelhos where usuario_id = any($1)`);
    await linhas('liberados', `select usuario_id u, tipo, (ultimo_acesso is not null) acessou, (removido_em is not null) removido from aparelhos_liberados where usuario_id = any($1)`);
    const [mp] = await q(`select counter, (ultimo_uso is not null) usou from master_passkeys where id = $1`, [masterId]);
    saida.push(['banco: digital do master', 0, ordenado(mp)]);
}

main()
    .then(async () => { await limpar(); await pg.end(); console.log(JSON.stringify(saida)); })
    .catch(async (e) => { console.error(e); await limpar().catch(() => undefined); await pg.end().catch(() => undefined); process.exit(1); });
