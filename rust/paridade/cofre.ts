/**
 * Roteiro de paridade do cofre (conta, membros, giro de chave, máquinas, digitais): a MESMA sequência de chamadas contra
 * uma API (Node ou Rust) com donos descartáveis. Imprime `[passo, status, corpo normalizado]` em JSON, uma lista por
 * execução; quem chama compara as duas listas. Roda dentro do contêiner Node (`ts-node --transpile-only`).
 *
 *   cofre.ts <base> <marca> <usuarioA> <usuarioB> <appId> <emailA> <emailB>
 */
import { createHash } from 'crypto';
// eslint-disable-next-line @typescript-eslint/no-var-requires
const jwt = require('jsonwebtoken');

const [base, marca, uA, uB, appId, emailA, emailB] = process.argv.slice(2) as string[];
const segredo = process.env.JWT_SECRET as string;
const donoDe = (e: string) => `p:${createHash('sha256').update(e.trim().toLowerCase()).digest('base64url')}`;
const sessao = (id: string, email: string) => jwt.sign({ sub: id, email, app_id: appId, role: 'user' }, segredo, { expiresIn: 600 });
const tA = sessao(uA, emailA);
const tB = sessao(uB, emailB);

const id = (n: number) => `${marca}0000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const ENV = `v1.${'A'.repeat(32)}.${'B'.repeat(32)}`;
const ENV2 = `v1.${'C'.repeat(32)}.${'D'.repeat(32)}`;
const SELO = (c: string) => `x1.${'A'.repeat(43)}=.${c.repeat(32)}.${c.repeat(24)}`;
const PUB_A = `${'a'.repeat(43)}=`;
const PUB_B = `${'b'.repeat(43)}=`;
const PROVA = `${'P'.repeat(43)}=`;
const KDF = { alg: 'argon2id', t: 3, m: 65536, p: 1, salt: 'S'.repeat(24) };

const trocas: [string, string][] = [
    [donoDe(emailA), '<donoA>'],
    [donoDe(emailB), '<donoB>'],
    [emailA, '<emailA>'],
    [emailB, '<emailB>'],
    [id(0).slice(1), 'ID0'],
];
for (let n = 1; n <= 99; n++) trocas.push([id(n), `ID${n}`]);

const estavel = (v: unknown): unknown => (Array.isArray(v) ? v.map(estavel) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v as object).sort().map((k) => [k, estavel((v as any)[k])])) : v);
const DATAS = new Set(['criado_em', 'atualizado_em', 'expira_em', 'ultimo_uso']);
function normalizar(v: unknown, chave = ''): unknown {
    if (Array.isArray(v)) {
        const lista = v.map((x) => normalizar(x));
        // Nenhuma das duas APIs ordena estas listas: compara como conjunto.
        return ['cofres', 'itens', 'compartilhados'].includes(chave) ? lista.sort((x: any, y: any) => String(x?.id).localeCompare(String(y?.id))) : lista;
    }
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v as object).filter(([k]) => k !== 'versao').map(([k, x]) => [k, normalizar(x, k)]));
    if (typeof v === 'string') {
        if (DATAS.has(chave) && /^\d{4}-\d\d-\d\dT/.test(v)) return '<data>';
        if (chave === 'token' || chave === 'codigo') return `<${chave}>`;
        if (chave === 'ip') return '<ip>';
        let s = v;
        for (const [de, para] of trocas) s = s.split(de).join(para);
        return s;
    }
    return v;
}

const saida: [string, number, unknown][] = [];
const blob = (n: number, b0 = 1) => Buffer.concat([Buffer.from([b0]), Buffer.alloc(n - 1, 7)]);
const sha = (b: Buffer) => createHash('sha256').update(b).digest('hex');
async function passoBin(nome: string, metodo: string, caminho: string, token: string, corpo?: Buffer, tipo = 'application/octet-stream') {
    const r = await fetch(`${base}${caminho}`, { method: metodo, headers: { authorization: `Bearer ${token}`, ...(corpo ? { 'content-type': tipo } : {}) }, body: corpo });
    const bytes = Buffer.from(await r.arrayBuffer());
    let resp: unknown;
    if ((r.headers.get('content-type') ?? '').includes('octet-stream')) resp = { bytes: bytes.length, sha256: sha(bytes), cabecalho_sha: r.headers.get('x-anexo-sha256'), cache: r.headers.get('cache-control'), nosniff: r.headers.get('x-content-type-options'), disp: r.headers.get('content-disposition') };
    else { try { resp = JSON.parse(bytes.toString()); } catch { resp = bytes.toString(); } }
    saida.push([nome, r.status, estavel(normalizar(resp))]);
}
async function passo(nome: string, metodo: string, caminho: string, token: string | null, corpo?: unknown, extra: Record<string, string> = {}) {
    const r = await fetch(`${base}${caminho}`, {
        method: metodo,
        headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}), ...extra },
        body: corpo === undefined ? undefined : JSON.stringify(corpo),
    });
    const texto = await r.text();
    let corpoResp: unknown = texto;
    try { corpoResp = JSON.parse(texto); } catch { /* texto puro */ }
    saida.push([nome, r.status, estavel(normalizar(corpoResp))]);
    return corpoResp as any;
}

async function main() {
    await passo('estado vazio', 'GET', '/cofre', tA);
    await passo('conta kdf inválido', 'POST', '/cofre/conta', tA, { kdf: { ...KDF, t: 1 }, chave_por_senha: ENV, chave_por_kit: ENV });
    await passo('conta sem envelope', 'POST', '/cofre/conta', tA, { kdf: KDF, chave_por_senha: 'x', chave_por_kit: ENV });
    await passo('criar conta A', 'POST', '/cofre/conta', tA, { kdf: KDF, chave_por_senha: ENV, chave_por_kit: ENV });
    await passo('criar conta A de novo', 'POST', '/cofre/conta', tA, { kdf: KDF, chave_por_senha: ENV, chave_por_kit: ENV });
    await passo('criar conta B', 'POST', '/cofre/conta', tB, { kdf: KDF, chave_por_senha: ENV, chave_por_kit: ENV });
    await passo('trocar senha', 'PUT', '/cofre/conta', tA, { kdf: { ...KDF, t: 4 }, chave_por_senha: ENV2 });
    await passo('trocar senha inválida', 'PUT', '/cofre/conta', tA, { kdf: KDF, chave_por_senha: 'x' });
    await passo('pessoa A', 'PUT', '/cofre/pessoa', tA, { chave_publica: PUB_A, chave_privada: ENV });
    await passo('pessoa A mesma chave', 'PUT', '/cofre/pessoa', tA, { chave_publica: PUB_A, chave_privada: ENV2 });
    await passo('pessoa A outra chave', 'PUT', '/cofre/pessoa', tA, { chave_publica: PUB_B, chave_privada: ENV });
    await passo('pessoa inválida', 'PUT', '/cofre/pessoa', tA, { chave_publica: 'curta', chave_privada: ENV });
    await passo('pessoa B', 'PUT', '/cofre/pessoa', tB, { chave_publica: PUB_B, chave_privada: ENV });
    await passo('cofre id inválido', 'PUT', '/cofre/cofres/nao-e-uuid', tA, { dados: ENV });
    await passo('criar cofre 1', 'PUT', `/cofre/cofres/${id(1)}`, tA, { dados: ENV });
    await passo('criar cofre 2', 'PUT', `/cofre/cofres/${id(2)}`, tA, { dados: ENV });
    await passo('item 1 no cofre 1', 'PUT', `/cofre/itens/${id(11)}`, tA, { cofre_id: id(1), dados: ENV });
    await passo('item 2 no cofre 1', 'PUT', `/cofre/itens/${id(12)}`, tA, { cofre_id: id(1), dados: ENV });
    await passo('item em cofre alheio', 'PUT', `/cofre/itens/${id(13)}`, tB, { cofre_id: id(1), dados: ENV });
    // anexos cifrados
    const A1 = blob(64), A2 = blob(80);
    const q = (aid: number, cofre: number, item: number, h?: string) => `/cofre/anexos/${id(aid)}?cofre_id=${id(cofre)}&item_id=${id(item)}${h ? `&sha256=${h}` : ''}`;
    await passoBin('anexo sem octet-stream', 'PUT', q(41, 1, 11), tA, Buffer.from('{}'), 'application/json');
    await passoBin('anexo pequeno', 'PUT', q(41, 1, 11), tA, blob(10));
    await passoBin('anexo versão errada', 'PUT', q(41, 1, 11), tA, blob(64, 9));
    await passoBin('anexo sha errada', 'PUT', q(41, 1, 11, 'f'.repeat(64)), tA, A1);
    await passoBin('anexo cofre alheio', 'PUT', q(41, 1, 11), tB, A1);
    await passoBin('anexo item de outro cofre', 'PUT', q(41, 2, 11), tA, A1);
    await passoBin('anexo ok', 'PUT', q(41, 1, 11, sha(A1)), tA, A1);
    await passoBin('anexo repetido', 'PUT', q(41, 1, 11, sha(A1)), tA, A1);
    await passoBin('anexo mesmo id outro conteúdo', 'PUT', q(41, 1, 11), tA, A2);
    await passoBin('anexo 2', 'PUT', q(42, 1, 11), tA, A2);
    await passoBin('baixar anexo', 'GET', `/cofre/anexos/${id(41)}`, tA);
    await passoBin('baixar anexo sem acesso', 'GET', `/cofre/anexos/${id(41)}`, tB);
    await passoBin('baixar anexo inexistente', 'GET', `/cofre/anexos/${id(49)}`, tA);
    await passo('item cita anexo inexistente', 'PUT', `/cofre/itens/${id(11)}`, tA, { cofre_id: id(1), dados: ENV, anexos: [id(49)] });
    await passo('item cita anexo', 'PUT', `/cofre/itens/${id(11)}`, tA, { cofre_id: id(1), dados: ENV, anexos: [id(41), id(42)] });
    await passoBin('apagar anexo ligado', 'DELETE', `/cofre/anexos/${id(41)}`, tA);
    await passoBin('baixar anexo ligado', 'GET', `/cofre/anexos/${id(41)}`, tA);
    await passo('item solta um anexo', 'PUT', `/cofre/itens/${id(11)}`, tA, { cofre_id: id(1), dados: ENV, anexos: [id(41)] });
    await passoBin('baixar anexo solto', 'GET', `/cofre/anexos/${id(42)}`, tA);
    await passoBin('anexo órfão', 'PUT', q(43, 1, 12), tA, A1);
    await passoBin('apagar anexo órfão por B', 'DELETE', `/cofre/anexos/${id(43)}`, tB);
    await passoBin('apagar anexo órfão', 'DELETE', `/cofre/anexos/${id(43)}`, tA);
    await passoBin('baixar anexo órfão apagado', 'GET', `/cofre/anexos/${id(43)}`, tA);

    // envio de senha por link
    const CIFRA = `v1.${'E'.repeat(30)}.${'F'.repeat(40)}`;
    await passo('envio validade inválida', 'POST', '/cofre/envios', tA, { id: id(51), cofre_id: id(1), item_id: id(11), cifra: CIFRA, duracao: '1h' });
    await passo('envio cifra inválida', 'POST', '/cofre/envios', tA, { id: id(51), cofre_id: id(1), item_id: id(11), cifra: 'texto', duracao: 'unico' });
    await passo('envio cofre alheio', 'POST', '/cofre/envios', tB, { id: id(51), cofre_id: id(1), item_id: id(11), cifra: CIFRA, duracao: 'unico' });
    await passo('envio item de outro cofre', 'POST', '/cofre/envios', tA, { id: id(51), cofre_id: id(2), item_id: id(11), cifra: CIFRA, duracao: 'unico' });
    await passo('envio único', 'POST', '/cofre/envios', tA, { id: id(51), cofre_id: id(1), item_id: id(11), cifra: CIFRA, duracao: 'unico' });
    await passo('envio repetido', 'POST', '/cofre/envios', tA, { id: id(51), cofre_id: id(1), item_id: id(11), cifra: CIFRA, duracao: 'unico' });
    await passo('envio 24h', 'POST', '/cofre/envios', tA, { id: id(52), cofre_id: id(1), item_id: id(11), cifra: CIFRA, duracao: '24h' });
    await passo('envios do item', 'GET', `/cofre/envios?item=${id(11)}`, tA);
    await passo('envios do item sem acesso', 'GET', `/cofre/envios?item=${id(11)}`, tB);
    await passo('envios sem item', 'GET', '/cofre/envios', tA);
    await passo('abrir link único', 'POST', `/cofre/envios/${id(51)}/abrir`, null);
    await passo('abrir link único de novo', 'POST', `/cofre/envios/${id(51)}/abrir`, null);
    await passo('abrir link 24h', 'POST', `/cofre/envios/${id(52)}/abrir`, null);
    await passo('abrir link 24h de novo', 'POST', `/cofre/envios/${id(52)}/abrir`, null);
    await passo('abrir id ruim', 'POST', '/cofre/envios/nao-e-uuid/abrir', null);
    await passo('envios depois de abrir', 'GET', `/cofre/envios?item=${id(11)}`, tA);
    await passo('revogar envio por B', 'DELETE', `/cofre/envios/${id(52)}`, tB);
    await passo('revogar envio', 'DELETE', `/cofre/envios/${id(52)}`, tA);
    await passo('abrir link revogado', 'POST', `/cofre/envios/${id(52)}/abrir`, null);
    await passo('revogar envio de novo', 'DELETE', `/cofre/envios/${id(52)}`, tA);
    await passo('revogar envio inexistente', 'DELETE', `/cofre/envios/${id(59)}`, tA);
    await passo('envios no fim', 'GET', `/cofre/envios?item=${id(11)}`, tA);

    await passo('B vê o cofre de A?', 'GET', '/cofre', tB);
    await passo('buscar pessoa B', 'GET', `/cofre/pessoas?email=${encodeURIComponent(emailB)}`, tA);
    await passo('buscar pessoa e-mail ruim', 'GET', '/cofre/pessoas?email=ruim', tA);
    await passo('buscar pessoa inexistente', 'GET', '/cofre/pessoas?email=ninguem-rsteste@exemplo.invalid', tA);
    await passo('convidar a si mesmo', 'POST', `/cofre/cofres/${id(1)}/membros`, tA, { membro: donoDe(emailA), chave_publica: PUB_A, chave_selada: SELO('s'), papel: 'escrita', prova: PROVA });
    await passo('convidar chave velha', 'POST', `/cofre/cofres/${id(1)}/membros`, tA, { membro: donoDe(emailB), chave_publica: PUB_A, chave_selada: SELO('s'), papel: 'escrita', prova: PROVA });
    await passo('convidar papel inválido', 'POST', `/cofre/cofres/${id(1)}/membros`, tA, { membro: donoDe(emailB), chave_publica: PUB_B, chave_selada: SELO('s'), papel: 'chefe', prova: PROVA });
    await passo('convidar cofre alheio', 'POST', `/cofre/cofres/${id(1)}/membros`, tB, { membro: donoDe(emailA), chave_publica: PUB_A, chave_selada: SELO('s'), papel: 'leitura', prova: PROVA });
    await passo('convidar B escrita', 'POST', `/cofre/cofres/${id(1)}/membros`, tA, { membro: donoDe(emailB), chave_publica: PUB_B, chave_selada: SELO('s'), papel: 'escrita', prova: PROVA });
    await passo('convidar B de novo', 'POST', `/cofre/cofres/${id(1)}/membros`, tA, { membro: donoDe(emailB), chave_publica: PUB_B, chave_selada: SELO('s'), papel: 'escrita', prova: PROVA });
    const a = await passo('estado de A com membro', 'GET', '/cofre', tA);
    const b = await passo('estado de B com compartilhado', 'GET', '/cofre', tB);
    const geracao = (b?.compartilhados?.[0]?.geracao ?? a?.cofres?.[0]?.geracao) as number | undefined;
    await passo('B grava sem selo', 'PUT', `/cofre/itens/${id(14)}`, tB, { cofre_id: id(1), dados: ENV, geracao });
    await passo('B grava com selo', 'PUT', `/cofre/itens/${id(14)}`, tB, { cofre_id: id(1), dados: ENV, selo: SELO('s'), geracao });
    await passo('B grava geração errada', 'PUT', `/cofre/itens/${id(15)}`, tB, { cofre_id: id(1), dados: ENV, selo: SELO('s'), geracao: 99 });
    await passo('B vira leitura', 'PUT', `/cofre/cofres/${id(1)}/membros/${donoDe(emailB)}`, tA, { papel: 'leitura' });
    await passo('B leitura grava', 'PUT', `/cofre/itens/${id(14)}`, tB, { cofre_id: id(1), dados: ENV2, selo: SELO('s'), geracao });
    await passo('B leitura apaga', 'DELETE', `/cofre/itens/${id(14)}`, tB);
    await passo('B renomeia cofre de A', 'PUT', `/cofre/cofres/${id(1)}`, tB, { dados: ENV2 });
    await passo('B apaga cofre de A', 'DELETE', `/cofre/cofres/${id(1)}`, tB);
    await passo('ajustar membro inexistente', 'PUT', `/cofre/cofres/${id(1)}/membros/${donoDe('nada@x.y')}`, tA, { papel: 'leitura' });
    await passo('ajustar com selo e chave velha', 'PUT', `/cofre/cofres/${id(1)}/membros/${donoDe(emailB)}`, tA, { papel: 'escrita', chave_selada: SELO('t'), chave_publica: PUB_A, prova: PROVA });
    await passo('ajustar com selo', 'PUT', `/cofre/cofres/${id(1)}/membros/${donoDe(emailB)}`, tA, { papel: 'escrita', chave_selada: SELO('t'), chave_publica: PUB_B, prova: PROVA });
    const estadoA = await passo('estado antes do giro', 'GET', '/cofre', tA);
    const itens = (estadoA?.itens ?? []).filter((i: any) => i.cofre_id === id(1));
    const giro = (over: Record<string, unknown> = {}) => ({
        dados: ENV2,
        itens: itens.map((i: any) => ({ id: i.id, dados: ENV2, atualizado_em: i.atualizado_em })),
        membros: [{ membro: donoDe(emailB), chave_selada: SELO('u'), chave_publica: PUB_B, prova: PROVA }],
        ...over,
    });
    await passo('girar sem item', 'POST', `/cofre/cofres/${id(1)}/girar-chave`, tA, giro({ itens: [] }));
    await passo('girar sem membro', 'POST', `/cofre/cofres/${id(1)}/girar-chave`, tA, giro({ membros: [] }));
    await passo('girar item velho', 'POST', `/cofre/cofres/${id(1)}/girar-chave`, tA, giro({ itens: itens.map((i: any) => ({ id: i.id, dados: ENV2, atualizado_em: '2020-01-01T00:00:00.000Z' })) }));
    await passo('girar cofre alheio', 'POST', `/cofre/cofres/${id(1)}/girar-chave`, tB, giro());
    await passo('girar chave', 'POST', `/cofre/cofres/${id(1)}/girar-chave`, tA, giro());
    await passo('B grava com geração velha', 'PUT', `/cofre/itens/${id(14)}`, tB, { cofre_id: id(1), dados: ENV2, selo: SELO('s'), geracao });
    await passo('B grava com selo velho', 'PUT', `/cofre/itens/${id(14)}`, tB, { cofre_id: id(1), dados: ENV2, selo: SELO('s'), geracao: (geracao ?? 0) + 1 });
    await passo('B grava com selo novo', 'PUT', `/cofre/itens/${id(14)}`, tB, { cofre_id: id(1), dados: ENV2, selo: SELO('u'), geracao: (geracao ?? 0) + 1 });
    await passo('dono grava sem geração (tem membros)', 'PUT', `/cofre/itens/${id(12)}`, tA, { cofre_id: id(1), dados: ENV2 });
    await passo('dono grava com geração', 'PUT', `/cofre/itens/${id(12)}`, tA, { cofre_id: id(1), dados: ENV2, geracao: (geracao ?? 0) + 1 });
    await passo('mover item sem prova da origem', 'PUT', `/cofre/itens/${id(14)}`, tB, { cofre_id: id(2), dados: ENV2, selo: SELO('u'), geracao: (geracao ?? 0) + 1 });
    await passo('girar e remover B', 'POST', `/cofre/cofres/${id(1)}/girar-chave`, tA, { ...giro({ membros: [], remover: donoDe(emailB) }), itens: ((await passo('estado p/ giro 2', 'GET', '/cofre', tA))?.itens ?? []).filter((i: any) => i.cofre_id === id(1)).map((i: any) => ({ id: i.id, dados: ENV, atualizado_em: i.atualizado_em })) });
    await passo('remover B de novo', 'DELETE', `/cofre/cofres/${id(1)}/membros/${donoDe(emailB)}`, tA);
    await passo('B sai de cofre que não é dele', 'DELETE', `/cofre/cofres/${id(1)}/membros/eu`, tB);
    await passo('convidar B leitura', 'POST', `/cofre/cofres/${id(1)}/membros`, tA, { membro: donoDe(emailB), chave_publica: PUB_B, chave_selada: SELO('v'), papel: 'leitura', prova: PROVA });
    await passo('B sai sozinho', 'DELETE', `/cofre/cofres/${id(1)}/membros/eu`, tB);
    await passo('B tira item que era de A', 'DELETE', `/cofre/itens/${id(11)}`, tB);

    // máquinas aprovadas
    await passo('registrar máquina antiga', 'POST', '/cofre/aparelhos', tA, { id: id(21), nome: 'Máquina antiga', chave_por_aparelho: ENV });
    await passo('registrar máquina repetida', 'POST', '/cofre/aparelhos', tA, { id: id(21), nome: 'Outra', chave_por_aparelho: ENV });
    await passo('pedido sem chave', 'POST', '/cofre/aparelhos/pedidos', null, { id: id(22), nome: 'Nova', chave_publica: 'x', token_hash: 'a'.repeat(64) });
    const ped = await passo('pedido', 'POST', '/cofre/aparelhos/pedidos', null, { id: id(22), nome: 'Máquina nova', chave_publica: PUB_B, token_hash: 'a'.repeat(64) });
    await passo('pedido repetido', 'POST', '/cofre/aparelhos/pedidos', null, { id: id(22), nome: 'Máquina nova', chave_publica: PUB_B, token_hash: 'a'.repeat(64) });
    await passo('pedido por código curto', 'GET', '/cofre/aparelhos/pedidos/ABC', tA);
    await passo('pedido por código', 'GET', `/cofre/aparelhos/pedidos/${String(ped?.codigo ?? '').toLowerCase().replace(/(.{4})/g, '$1-')}`, tA);
    await passo('aprovar sem prova', 'POST', `/cofre/aparelhos/pedidos/${id(22)}/aprovar`, tA, { selo: SELO('m'), cofres: [id(1)] });
    await passo('aprovar cofre alheio', 'POST', `/cofre/aparelhos/pedidos/${id(22)}/aprovar`, tA, { selo: SELO('m'), cofres: [id(30)], prova: PROVA });
    await passo('aprovar cofres vazio', 'POST', `/cofre/aparelhos/pedidos/${id(22)}/aprovar`, tA, { selo: SELO('m'), cofres: [], prova: PROVA });
    await passo('aprovar', 'POST', `/cofre/aparelhos/pedidos/${id(22)}/aprovar`, tA, { selo: SELO('m'), cofres: [id(1)], prova: PROVA });
    await passo('aprovar de novo', 'POST', `/cofre/aparelhos/pedidos/${id(22)}/aprovar`, tA, { selo: SELO('m'), cofres: [id(1)], prova: PROVA });
    await passo('alterar acesso', 'PUT', `/cofre/aparelhos/${id(22)}/acesso`, tA, { selo: SELO('n'), cofres: [id(1), id(2)] });
    await passo('alterar acesso conta inteira', 'PUT', `/cofre/aparelhos/${id(22)}/acesso`, tA, { selo: SELO('n'), cofres: null });
    await passo('alterar acesso máquina antiga', 'PUT', `/cofre/aparelhos/${id(21)}/acesso`, tA, { selo: SELO('n'), cofres: null });
    await passo('listar máquinas', 'GET', '/cofre/aparelhos', tA);
    await passo('revogar máquina', 'DELETE', `/cofre/aparelhos/${id(21)}`, tA);
    await passo('revogar máquina de novo', 'DELETE', `/cofre/aparelhos/${id(21)}`, tA);

    // digitais
    const CRED = 'c'.repeat(40);
    await passo('digital inválida', 'POST', '/cofre/digitais', tA, { id: id(31), nome: 'Mac', credencial_id: 'x', prf_sal: PUB_A, chave_por_digital: ENV });
    await passo('digital', 'POST', '/cofre/digitais', tA, { id: id(31), nome: 'Mac', credencial_id: CRED, prf_sal: PUB_A, chave_por_digital: ENV });
    await passo('digital repetida', 'POST', '/cofre/digitais', tA, { id: id(32), nome: 'Mac', credencial_id: CRED, prf_sal: PUB_A, chave_por_digital: ENV });
    await passo('listar digitais', 'GET', '/cofre/digitais', tA);
    await passo('uso da digital', 'POST', `/cofre/digitais/${id(31)}/uso`, tA);
    await passo('estado com digital', 'GET', '/cofre', tA);
    await passo('tirar digital', 'DELETE', `/cofre/digitais/${id(31)}`, tA);
    await passo('tirar digital de novo', 'DELETE', `/cofre/digitais/${id(31)}`, tA);

    // apagar
    await passo('B apaga cofre de A', 'DELETE', `/cofre/cofres/${id(1)}`, tB);
    await passo('A apaga cofre 1', 'DELETE', `/cofre/cofres/${id(1)}`, tA);
    await passo('A apaga cofre 1 de novo', 'DELETE', `/cofre/cofres/${id(1)}`, tA);
    await passo('estado final de A', 'GET', '/cofre', tA);
}

main().then(() => { process.stdout.write(JSON.stringify(saida)); }).catch((e) => { console.error(e); process.exit(1); });
