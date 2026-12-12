/**
 * Teste da liberação do aparelho pelo hub (db/031, 12/12/2026), contra a API NO AR, com uma conta de CPF de
 * teste no app 2 criada aqui e apagada no fim (não mexe em conta de ninguém).
 *
 *   npx tsx scripts/teste-liberacao-aparelho.ts        (na raiz do repositório, no awlsrv)
 *
 * Confere: CPF + CPF num celular novo abrem um pedido (sem código); o celular espera (202); logar de novo no
 * mesmo celular cai no MESMO pedido; o admin libera; o celular troca o pedido por sessão + chave do aparelho
 * UMA vez; com a chave, CPF + CPF entram direto; pedido liberado e não usado entra direto no próximo login;
 * recusado cai em LIBERACAO_RECUSADA; o computador continua pedindo o código; app sem a opção não muda nada.
 */
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import bcrypt from 'bcryptjs';

const API = 'http://localhost:3005/api';
const CPF = '99999999902';
const APP = 2;
const NIVEL_USER = 3;
const UA_CEL = 'Mozilla/5.0 (Linux; Android 14; SM-A146M) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Mobile Safari/537.36 teste-liberacao';
const UA_PC = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Safari/537.36 teste-liberacao';
const CEL_A = 'teste-liberacao-A-' + randomBytes(8).toString('hex');
const CEL_B = 'teste-liberacao-B-' + randomBytes(8).toString('hex');
const PC = 'teste-liberacao-PC-' + randomBytes(8).toString('hex');

const sql = (q: string): string =>
  execFileSync('docker', ['exec', '-i', 'server_db_postgres', 'psql', '-U', 'admin_root', '-d', 'login_hub', '-v', 'ON_ERROR_STOP=1', '-At', '-c', q], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const masterKey = (): string => {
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
const login = (aparelho: string, confianca?: string, celular = true) =>
  pedir('POST', '/auth/login', { email: CPF, password: CPF, app_id: String(APP), aparelho_id: aparelho, aparelho_nome: celular ? 'Android · SM-A146M · teste' : 'Windows · Chrome · teste', ...(confianca ? { aparelho_confianca: confianca } : {}) }, {}, celular);
const estado = (challengeToken: unknown) => pedir('POST', '/auth/qr/estado', { challengeToken });
const admin = (acao: 'liberar' | 'recusar', id: unknown) => pedir('POST', `/admin/liberacoes/${String(id)}/${acao}`, { app_id: APP }, { 'x-api-key': masterKey() });
const idDoPedido = (r: Resposta) => String((r.corpo.liberacao as { id?: string } | undefined)?.id ?? '');

let opcaoAntes = 'f';
function limpar(): void {
  sql(`delete from usuarios where email = '${CPF}' and app_id = ${APP}`);
  sql(`delete from login_aparelhos where conta = '${CPF}'`);
  sql(`delete from login_bloqueios where alvo = '${CPF}' or detalhe = '${CPF}'`);
}

async function main(): Promise<void> {
  limpar();
  opcaoAntes = sql(`select liberacao_aparelho from aplicativos where id = ${APP}`);
  const id = sql(`insert into usuarios (app_id, nivel_acesso_id, nome, email, senha_hash, status) values (${APP}, ${NIVEL_USER}, 'TESTE liberação de aparelho (apagar)', '${CPF}', '${bcrypt.hashSync(CPF, 10)}', 'ativo') returning id`).split('\n')[0]!;
  // 2FA ativo como as contas reais (o segredo não importa: no celular ele não é pedido).
  sql(`insert into usuarios_2fa (usuario_id, ativo, obrigatorio) values (${id}, true, true)`);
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
    const chave = String(e2.corpo.aparelho_confianca ?? '');
    caso('liberado: celular recebe sessão e chave do aparelho', typeof e2.corpo.token === 'string' && /^[A-Za-z0-9_-]{43}$/.test(chave), `${e2.status} ${JSON.stringify(Object.keys(e2.corpo))}`);
    const e3 = await estado(l2.corpo.challengeToken);
    caso('o pedido vira sessão uma vez só', e3.status === 401, String(e3.status));
    const dupla = await admin('liberar', p1);
    caso('liberar de novo o mesmo pedido é recusado', dupla.status === 409, String(dupla.status));

    // 7. Com a chave, CPF + CPF entram direto.
    const l3 = await login(CEL_A, chave);
    caso('celular liberado entra só com CPF + CPF (não pede de novo)', typeof l3.corpo.token === 'string' && !l3.corpo.requires2FA, JSON.stringify(l3.corpo).slice(0, 160));

    // 8. Computador continua no código do autenticador.
    sql(`delete from usuarios_aparelho where usuario_id = ${id} and tipo = 'computador'`);
    const lpc = await login(PC, undefined, false);
    caso('computador continua pedindo o código', lpc.corpo.requires2FA === true && JSON.stringify(lpc.corpo.methods) === '["totp","backup"]', JSON.stringify(lpc.corpo));

    // 9. Liberado e não usado (o celular fechou antes de perguntar): o próximo login entra direto.
    sql(`delete from usuarios_aparelho where usuario_id = ${id}`);
    const l4 = await login(CEL_B);
    const p4 = idDoPedido(l4);
    await admin('liberar', p4);
    const l5 = await login(CEL_B);
    caso('pedido liberado entra direto no próximo login, com a chave', typeof l5.corpo.token === 'string' && typeof l5.corpo.aparelho_confianca === 'string', JSON.stringify(l5.corpo).slice(0, 160));

    // 10. Recusa.
    sql(`delete from usuarios_aparelho where usuario_id = ${id}`);
    const l6 = await login(CEL_A);
    const p6 = idDoPedido(l6);
    caso('celular que perdeu a vaga abre pedido novo', !!p6 && p6 !== p1, JSON.stringify(l6.corpo));
    const rec = await admin('recusar', p6);
    caso('admin recusa', rec.status === 200, `${rec.status} ${JSON.stringify(rec.corpo)}`);
    const e4 = await estado(l6.corpo.challengeToken);
    caso('recusado: celular recebe LIBERACAO_RECUSADA', e4.status === 403 && e4.corpo.error === 'LIBERACAO_RECUSADA', `${e4.status} ${JSON.stringify(e4.corpo)}`);
    const l7 = await login(CEL_A);
    caso('depois da recusa o próximo login abre outro pedido', !!idDoPedido(l7) && idDoPedido(l7) !== p6, JSON.stringify(l7.corpo));

    // 11. Senha errada não abre pedido.
    const antes = sql(`select count(*) from liberacoes_aparelho where usuario_id = ${id}`);
    const errada = await pedir('POST', '/auth/login', { email: CPF, password: [...CPF].reverse().join(''), app_id: String(APP), aparelho_id: CEL_B, aparelho_nome: 'x' });
    caso('senha errada não abre pedido', errada.status === 401 && sql(`select count(*) from liberacoes_aparelho where usuario_id = ${id}`) === antes, String(errada.status));
    sql(`delete from login_bloqueios where alvo = '${CPF}' or detalhe = '${CPF}'`);

    // 12. App sem a opção: o celular volta a pedir o código.
    sql(`update aplicativos set liberacao_aparelho = false where id = ${APP}`);
    sql(`delete from usuarios_aparelho where usuario_id = ${id}`);
    const l8 = await login(CEL_A);
    caso('sem a opção no app, o celular pede o código como antes', JSON.stringify(l8.corpo.methods) === '["totp","backup"]', JSON.stringify(l8.corpo));
  } finally {
    sql(`update aplicativos set liberacao_aparelho = ${opcaoAntes === 't' ? 'true' : 'false'} where id = ${APP}`);
    limpar();
    caso('conta de teste apagada (pedidos saem junto)', sql(`select count(*) from usuarios where email = '${CPF}'`) === '0' && sql(`select count(*) from liberacoes_aparelho l left join usuarios u on u.id = l.usuario_id where u.id is null`) === '0');
  }
  console.log(falhas ? `\n${falhas} FALHA(S)` : '\ntudo certo');
  process.exit(falhas ? 1 : 0);
}

main().catch((e) => { console.error(e); try { limpar(); } catch { /* nada */ } process.exit(1); });
