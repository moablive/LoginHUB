/**
 * Teste da liberação do aparelho pelo hub (db/031, 12/12/2026), contra a API NO AR, com uma conta de CPF de
 * teste no app 2 criada aqui e apagada no fim (não mexe em conta de ninguém).
 *
 *   npx tsx scripts/teste-liberacao-aparelho.ts        (na raiz do repositório, no awlsrv)
 *
 * Confere (db/031 + db/032): CPF + CPF num celular ou computador novo abrem um pedido (sem código); o aparelho
 * espera (202) e logar de novo cai no MESMO pedido; o admin libera; o pedido vira sessão + chave UMA vez e o
 * aparelho entra na lista de liberados (sem vaga); vários aparelhos ao mesmo tempo; logout não remove; Remover
 * um tira só ele e derruba a sessão dele; recusa; senha errada; app sem a opção volta ao código.
 */
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import bcrypt from 'bcryptjs';

// Padrão: a API no ar. TESTE_API/TESTE_DB apontam para um hub isolado (Postgres e API temporários).
const API = process.env.TESTE_API || 'http://localhost:3005/api';
const DB = process.env.TESTE_DB || 'server_db_postgres';
const CPF = '99999999902';
// Segunda conta de teste: o login tem limite de 10 tentativas em 15 min por conta (rateLimitLogin), e a primeira
// já usa as 10. Recusa, senha errada e app sem a opção rodam nesta.
const CPF2 = '99999999903';
const APP = 2;
const NIVEL_USER = 3;
const UA_CEL = 'Mozilla/5.0 (Linux; Android 14; SM-A146M) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Mobile Safari/537.36 teste-liberacao';
const UA_PC = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Safari/537.36 teste-liberacao';
const CEL_A = 'teste-liberacao-A-' + randomBytes(8).toString('hex');
const CEL_B = 'teste-liberacao-B-' + randomBytes(8).toString('hex');
const PC = 'teste-liberacao-PC-' + randomBytes(8).toString('hex');

const sql = (q: string): string =>
  execFileSync('docker', ['exec', '-i', DB, 'psql', '-U', 'admin_root', '-d', 'login_hub', '-v', 'ON_ERROR_STOP=1', '-At', '-c', q], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const masterKey = (): string => {
  if (process.env.TESTE_MASTER) return process.env.TESTE_MASTER;
  const linha = readFileSync('.env', 'utf8').split('\n').find((l) => l.startsWith('MASTER_API_KEY='));
  if (!linha) throw new Error('MASTER_API_KEY ausente no .env');
  return linha.slice('MASTER_API_KEY='.length).trim().replace(/^["']|["']$/g, '');
};

type Resposta = { status: number; corpo: Record<string, unknown> };
async function pedir(metodo: string, caminho: string, corpo?: unknown, cab: Record<string, string> = {}, celular = true): Promise<Resposta> {
  const r = await fetch(API + caminho, {
    method: metodo,
    headers: { 'Content-Type': 'application/json', 'User-Agent': celular ? UA_CEL : UA_PC, 'Sec-CH-UA-Mobile': celular ? '?1' : '?0', ...cab },
    ...(corpo === undefined ? {} : { body: JSON.stringify(corpo) }),
  });
  let c: Record<string, unknown> = {};
  try { c = (await r.json()) as Record<string, unknown>; } catch { /* sem corpo */ }
  return { status: r.status, corpo: c };
}

let falhas = 0;
const caso = (nome: string, ok: boolean, extra = '') => { if (!ok) falhas++; console.log(`${ok ? 'ok   ' : 'FALHA'} ${nome}${ok || !extra ? '' : ' — ' + extra}`); };
const login = (aparelho: string, confianca?: string, celular = true, cpf = CPF) =>
  pedir('POST', '/auth/login', { email: cpf, password: cpf, app_id: String(APP), aparelho_id: aparelho, aparelho_nome: celular ? 'Android · SM-A146M · teste' : 'Windows · Chrome · teste', ...(confianca ? { aparelho_confianca: confianca } : {}), ...(celular ? {} : { aparelho_app: 'desktop' }) }, {}, celular);
const estado = (challengeToken: unknown) => pedir('POST', '/auth/qr/estado', { challengeToken });
const admin = (acao: 'liberar' | 'recusar' | 'remover', id: unknown) => pedir('POST', `/admin/liberacoes/${String(id)}/${acao}`, { app_id: APP }, { 'x-api-key': masterKey() });
const idDoPedido = (r: Resposta) => String((r.corpo.liberacao as { id?: string } | undefined)?.id ?? '');

let opcaoAntes = 'f';
function limpar(): void {
  for (const c of [CPF, CPF2]) {
    sql(`delete from usuarios where email = '${c}' and app_id = ${APP}`);
    sql(`delete from login_aparelhos where conta = '${c}'`);
    sql(`delete from login_bloqueios where alvo = '${c}' or detalhe = '${c}'`);
  }
}
const criarConta = (cpf: string): string => {
  const novo = sql(`insert into usuarios (app_id, nivel_acesso_id, nome, email, senha_hash, status) values (${APP}, ${NIVEL_USER}, 'TESTE liberação de aparelho (apagar)', '${cpf}', '${bcrypt.hashSync(cpf, 10)}', 'ativo') returning id`).split('\n')[0]!;
  // 2FA ativo como as contas reais (o segredo não importa: no aparelho com liberação ele não é pedido).
  sql(`insert into usuarios_2fa (usuario_id, ativo, obrigatorio) values (${novo}, true, true)`);
  return novo;
};

async function main(): Promise<void> {
  limpar();
  opcaoAntes = sql(`select liberacao_aparelho from aplicativos where id = ${APP}`);
  const id = criarConta(CPF);
  const id2 = criarConta(CPF2);
  try {
    sql(`update aplicativos set liberacao_aparelho = true where id = ${APP}`);

    // 1. Celular novo: pedido, sem código.
    const l1 = await login(CEL_A);
    const p1 = idDoPedido(l1);
    caso('celular novo abre pedido de liberação (sem código)', l1.corpo.requires2FA === true && JSON.stringify(l1.corpo.methods) === '["liberacao"]' && !!p1, JSON.stringify(l1.corpo));
    caso('pedido gravado no hub', sql(`select count(*) from liberacoes_aparelho where id = '${p1}' and aparelho_id = '${CEL_A}'`) === '1');

    // 2. Esperando.
    const e1 = await estado(l1.corpo.challengeToken);
    caso('celular espera (202) enquanto ninguém libera', e1.status === 202, `${e1.status} ${JSON.stringify(e1.corpo)}`);

    // 3. Mesmo celular de novo: o MESMO pedido.
    const l2 = await login(CEL_A);
    caso('logar de novo no mesmo celular reaproveita o pedido', idDoPedido(l2) === p1, `${idDoPedido(l2)} != ${p1}`);

    // 4. Painel lista o pedido.
    const lista = await pedir('GET', `/admin/apps/${APP}/liberacoes?usuario=${id}`, undefined, { 'x-api-key': masterKey() });
    const itens = Array.isArray(lista.corpo) ? lista.corpo as unknown as Array<{ id: string; estado: string }> : [];
    caso('painel lista o pedido pendente', itens.some((i) => i.id === p1 && i.estado === 'pendente'), `${lista.status} ${JSON.stringify(lista.corpo).slice(0, 160)}`);

    // 5. Pedido de outro app não é liberado por este caminho.
    const errado = await pedir('POST', `/admin/liberacoes/${p1}/liberar`, { app_id: APP + 1 }, { 'x-api-key': masterKey() });
    caso('liberar com app errado é recusado', errado.status === 404, String(errado.status));

    // 6. Admin libera; o celular entra e recebe a chave, uma vez.
    const lib = await admin('liberar', p1);
    caso('admin libera', lib.status === 200, `${lib.status} ${JSON.stringify(lib.corpo)}`);
    const e2 = await estado(l2.corpo.challengeToken);
    const chaveA = String(e2.corpo.aparelho_confianca ?? '');
    const tokenA = String(e2.corpo.token ?? '');
    caso('liberado: celular recebe sessão e chave do aparelho', !!tokenA && /^[A-Za-z0-9_-]{43}$/.test(chaveA), `${e2.status} ${JSON.stringify(Object.keys(e2.corpo))}`);
    caso('aparelho entra na lista de liberados (sem vaga)', sql(`select count(*) from aparelhos_liberados where usuario_id = ${id} and aparelho_id = '${CEL_A}' and removido_em is null`) === '1' && sql(`select count(*) from usuarios_aparelho where usuario_id = ${id}`) === '0');
    const e3 = await estado(l2.corpo.challengeToken);
    caso('o pedido vira sessão uma vez só', e3.status === 401, String(e3.status));
    const dupla = await admin('liberar', p1);
    caso('liberar de novo o mesmo pedido é recusado', dupla.status === 409, String(dupla.status));

    // 7. Com a chave, CPF + CPF entram direto; a sessão renova.
    const l3 = await login(CEL_A, chaveA);
    caso('celular liberado entra só com CPF + CPF (não pede de novo)', typeof l3.corpo.token === 'string' && !l3.corpo.requires2FA, JSON.stringify(l3.corpo).slice(0, 160));
    const rf = await pedir('POST', '/auth/refresh', {}, { Authorization: 'Bearer ' + tokenA });
    caso('sessão do aparelho liberado renova', rf.status === 200, `${rf.status} ${JSON.stringify(rf.corpo).slice(0, 120)}`);

    // 8. Segundo celular, de qualquer nível: também pede liberação (não é recusado por vaga ocupada).
    const l4 = await login(CEL_B);
    const p4 = idDoPedido(l4);
    caso('segundo celular pede liberação (sem "vaga ocupada")', !!p4 && p4 !== p1, `${l4.status} ${JSON.stringify(l4.corpo)}`);
    await admin('liberar', p4);
    // 9. Liberado e não usado (a pessoa fechou a tela): o próximo login entra direto, com a chave.
    const l5 = await login(CEL_B);
    const chaveB = String(l5.corpo.aparelho_confianca ?? '');
    const tokenB = String(l5.corpo.token ?? '');
    caso('pedido liberado entra direto no próximo login, com a chave', !!tokenB && !!chaveB, JSON.stringify(l5.corpo).slice(0, 160));
    const l6 = await login(CEL_A, chaveA);
    caso('os dois celulares ficam liberados ao mesmo tempo', typeof l6.corpo.token === 'string', JSON.stringify(l6.corpo).slice(0, 160));

    // 10. Computador também passa pela liberação.
    const lpc = await login(PC, undefined, false);
    caso('computador novo também pede liberação (sem código)', JSON.stringify(lpc.corpo.methods) === '["liberacao"]', JSON.stringify(lpc.corpo));

    // 11. A ficha mostra cada aparelho liberado.
    const ficha = await pedir('GET', `/admin/apps/${APP}/aparelhos?usuario=${id}`, undefined, { 'x-api-key': masterKey() });
    const presos = ((ficha.corpo.presos ?? []) as Array<{ liberadoId?: number; aparelhoNome?: string }>).filter((x) => x.liberadoId);
    caso('ficha do hub lista os 2 aparelhos liberados', presos.length === 2, `${ficha.status} ${JSON.stringify(ficha.corpo).slice(0, 160)}`);

    // 12. Logout não tira o aparelho da lista.
    await pedir('POST', '/auth/logout', {}, { Authorization: 'Bearer ' + tokenA });
    const l7 = await login(CEL_A, chaveA);
    caso('depois do logout o celular continua liberado', typeof l7.corpo.token === 'string', JSON.stringify(l7.corpo).slice(0, 160));

    // 13. Remover um aparelho só (pelo id): ele volta a pedir liberação; o outro não muda; a sessão dele cai.
    const idA = Number(sql(`select id from aparelhos_liberados where usuario_id = ${id} and aparelho_id = '${CEL_A}' and removido_em is null`));
    const rem = await pedir('POST', `/admin/aparelhos/${id}/liberar`, { por: 'teste', app_id: APP, liberado_id: idA }, { 'x-api-key': masterKey() });
    caso('admin remove um aparelho liberado', rem.status === 200, `${rem.status} ${JSON.stringify(rem.corpo)}`);
    const l8 = await login(CEL_A, chaveA);
    caso('aparelho removido volta a pedir liberação', JSON.stringify(l8.corpo.methods) === '["liberacao"]', JSON.stringify(l8.corpo));
    const piso = await pedir('GET', '/auth/session-floor', undefined, { Authorization: 'Bearer ' + tokenA });
    caso('sessão do aparelho removido é derrubada', !!piso.corpo.piso, JSON.stringify(piso.corpo));
    const rfA = await pedir('POST', '/auth/refresh', {}, { Authorization: 'Bearer ' + tokenA });
    caso('sessão do aparelho removido não renova', rfA.status === 401, String(rfA.status));
    const l9 = await login(CEL_B, chaveB);
    caso('o outro celular continua entrando', typeof l9.corpo.token === 'string', JSON.stringify(l9.corpo).slice(0, 160));

    // 13b. Remover pela lista dos decididos do painel (15/12/2026): pelo pedido, aparelho em uso e liberação sem uso.
    type Item = { id: string; situacao?: string; estado?: string };
    const doPainel = async (lid: string | undefined): Promise<Item | undefined> => {
      const r = await fetch(`${API}/admin/apps/${APP}/liberacoes?usuario=${id}`, { headers: { 'x-api-key': masterKey() } });
      return ((await r.json()) as Item[]).find((x) => x.id === lid);
    };
    caso('lista: aparelho removido pela ficha aparece como removido', (await doPainel(p1))?.situacao === 'removido', JSON.stringify(await doPainel(p1)));
    caso('lista: aparelho em uso aparece como ativo', (await doPainel(p4))?.situacao === 'ativo', JSON.stringify(await doPainel(p4)));
    const rm1 = await admin('remover', p4);
    caso('remover pela lista', rm1.status === 200 && (await doPainel(p4))?.situacao === 'removido', `${rm1.status} ${JSON.stringify(rm1.corpo)}`);
    const rfB = await pedir('POST', '/auth/refresh', {}, { Authorization: 'Bearer ' + tokenB });
    caso('removido pela lista: a sessão não renova', rfB.status === 401, String(rfB.status));
    const rm2 = await admin('remover', p4);
    caso('remover de novo é recusado', rm2.status === 409, `${rm2.status} ${JSON.stringify(rm2.corpo)}`);
    const pSemUso = idDoPedido(l8);
    await admin('liberar', pSemUso);
    caso('lista: liberado que ainda não entrou', (await doPainel(pSemUso))?.situacao === 'sem_uso', JSON.stringify(await doPainel(pSemUso)));
    const rm3 = await admin('remover', pSemUso);
    const s2 = sql(`select (recusado_em is not null and consumido_em is null) from liberacoes_aparelho where id = '${pSemUso}'`);
    caso('remover cancela a liberação sem uso', rm3.status === 200 && s2 === 't', `${rm3.status} ${JSON.stringify(rm3.corpo)}`);
    const semUso = await doPainel(pSemUso);
    caso('lista: o cancelado aparece como removido, e não como recusado', semUso?.situacao === 'removido' && semUso.estado === 'liberado', JSON.stringify(semUso));
    const es = await estado(l8.corpo.challengeToken);
    caso('e o aparelho que esperava não entra', es.status === 403, `${es.status} ${JSON.stringify(es.corpo)}`);

    // 13c. Dois registros do mesmo aparelho (vaga antiga + liberado, 15/12/2026): aparece uma vez e sai inteiro.
    // Reativados direto no banco: o teste já está perto do limite de tentativas de login.
    sql(`update aparelhos_liberados set removido_em = null, removido_por = null where usuario_id = ${id} and aparelho_id in ('${CEL_A}', '${CEL_B}')`);
    const porVaga = (cel: string) => sql(`insert into usuarios_aparelho (usuario_id, tipo, app_id, aparelho_id, aparelho_nome) values (${id}, 'celular', ${APP}, '${cel}', 'vaga antiga')`);
    const daFicha = async () => ((await pedir('GET', `/admin/apps/${APP}/aparelhos?usuario=${id}`, undefined, { 'x-api-key': masterKey() })).corpo.presos ?? []) as Array<{ liberadoId?: number; tipo?: string }>;
    const renova = async (token: string) => (await pedir('POST', '/auth/refresh', {}, { Authorization: 'Bearer ' + token })).status;
    porVaga(CEL_A);
    const l13 = await daFicha();
    caso('vaga e liberado do mesmo aparelho aparecem uma vez só', l13.length === 2 && l13.every((x) => x.liberadoId), JSON.stringify(l13));
    const libA = Number(sql(`select id from aparelhos_liberados where usuario_id = ${id} and aparelho_id = '${CEL_A}' and removido_em is null`));
    await pedir('POST', `/admin/aparelhos/${id}/liberar`, { por: 'teste', app_id: APP, liberado_id: libA }, { 'x-api-key': masterKey() });
    caso('remover o liberado leva a vaga antiga junto', sql(`select count(*) from usuarios_aparelho where usuario_id = ${id}`) === '0');
    caso('e a sessão dele não renova mais', (await renova(tokenA)) === 401);
    caso('a sessão do outro celular continua', (await renova(tokenB)) === 200);
    porVaga('aparelho-antigo-sem-liberacao-1');
    caso('vaga sem liberação aparece na lista', (await daFicha()).filter((x) => !x.liberadoId).length === 1);
    const sv = await pedir('POST', `/admin/aparelhos/${id}/liberar`, { por: 'teste', app_id: APP, tipo: 'celular', so_vaga: true }, { 'x-api-key': masterKey() });
    const restam = await daFicha();
    caso('so_vaga remove só o aparelho antigo', sv.status === 200 && restam.length === 1 && !!restam[0]?.liberadoId && (await renova(tokenB)) === 200, `${sv.status} ${JSON.stringify(restam)}`);
    const sv2 = await pedir('POST', `/admin/aparelhos/${id}/liberar`, { por: 'teste', app_id: APP, tipo: 'celular', so_vaga: true }, { 'x-api-key': masterKey() });
    caso('so_vaga sem vaga não mexe no liberado', sv2.status === 404 && (await daFicha()).length === 1, String(sv2.status));

    // 14. Recusa (segunda conta).
    const r1 = await login(CEL_A, undefined, true, CPF2);
    const p8 = idDoPedido(r1);
    const rec = await admin('recusar', p8);
    caso('admin recusa', rec.status === 200, `${rec.status} ${JSON.stringify(rec.corpo)}`);
    const e4 = await estado(r1.corpo.challengeToken);
    caso('recusado: aparelho recebe LIBERACAO_RECUSADA', e4.status === 403 && e4.corpo.error === 'LIBERACAO_RECUSADA', `${e4.status} ${JSON.stringify(e4.corpo)}`);
    const l10 = await login(CEL_A, undefined, true, CPF2);
    caso('depois da recusa o próximo login abre outro pedido', !!idDoPedido(l10) && idDoPedido(l10) !== p8, JSON.stringify(l10.corpo));

    // 15. Senha errada não abre pedido.
    const antes = sql(`select count(*) from liberacoes_aparelho where usuario_id = ${id2}`);
    const errada = await pedir('POST', '/auth/login', { email: CPF2, password: [...CPF2].reverse().join(''), app_id: String(APP), aparelho_id: CEL_B, aparelho_nome: 'x' });
    caso('senha errada não abre pedido', errada.status === 401 && sql(`select count(*) from liberacoes_aparelho where usuario_id = ${id2}`) === antes, String(errada.status));
    sql(`delete from login_bloqueios where alvo = '${CPF2}' or detalhe = '${CPF2}'`);

    // 16. App sem a opção: volta a regra antiga (código).
    sql(`update aplicativos set liberacao_aparelho = false where id = ${APP}`);
    const l11 = await login(CEL_A, undefined, true, CPF2);
    caso('sem a opção no app, o celular pede o código como antes', JSON.stringify(l11.corpo.methods) === '["totp","backup"]', JSON.stringify(l11.corpo));
  } finally {
    sql(`update aplicativos set liberacao_aparelho = ${opcaoAntes === 't' ? 'true' : 'false'} where id = ${APP}`);
    limpar();
    caso('contas de teste apagadas (pedidos saem junto)', sql(`select count(*) from usuarios where email in ('${CPF}', '${CPF2}')`) === '0' && sql(`select count(*) from liberacoes_aparelho l left join usuarios u on u.id = l.usuario_id where u.id is null`) === '0');
  }
  console.log(falhas ? `\n${falhas} FALHA(S)` : '\ntudo certo');
  process.exit(falhas ? 1 : 0);
}

main().catch((e) => { console.error(e); try { limpar(); } catch { /* nada */ } process.exit(1); });
