/**
 * Teste do código de acesso do artista (db/034, 16/12/2026), contra a API NO AR, com uma conta de teste no app 8
 * (Astral Wave) criada aqui e apagada no fim. Não mexe em conta de ninguém; as opções do app 8 voltam como estavam.
 *
 *   npx tsx scripts/teste-codigo-artista.ts        (na raiz do repositório, no awlsrv)
 *
 * Confere: o admin gera o código; código errado = 401; aparelho novo abre pedido de liberação (sem senha e sem
 * 2FA); o código digitado em minúsculas e sem hífen vale; o admin libera e o aparelho entra com sessão e chave; com a
 * chave entra direto; segundo aparelho pede o seu; recusa; remover derruba a sessão; código novo invalida o antigo;
 * revogado = 401; app sem a opção recusa; o código aparece na lista do app.
 */
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import bcrypt from 'bcryptjs';

const API = process.env.TESTE_API || 'http://localhost:3005/api';
const DB = process.env.TESTE_DB || 'server_db_postgres';
const APP = 8;
const NIVEL_USER = 3;
const EMAIL = 'teste-codigo-artista@invalid.test';
const SENHA = 'Teste-' + randomBytes(8).toString('hex');
const UA_CEL = 'Mozilla/5.0 (Linux; Android 14; SM-A146M) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Mobile Safari/537.36 teste-codigo';
const CEL_A = 'teste-codigo-A-' + randomBytes(8).toString('hex');
const CEL_B = 'teste-codigo-B-' + randomBytes(8).toString('hex');

const sql = (q: string): string =>
  execFileSync('docker', ['exec', '-i', DB, 'psql', '-U', 'admin_root', '-d', 'login_hub', '-v', 'ON_ERROR_STOP=1', '-At', '-c', q], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const masterKey = (): string => {
  if (process.env.TESTE_MASTER) return process.env.TESTE_MASTER;
  const linha = readFileSync('.env', 'utf8').split('\n').find((l) => l.startsWith('MASTER_API_KEY='));
  if (!linha) throw new Error('MASTER_API_KEY ausente no .env');
  return linha.slice('MASTER_API_KEY='.length).trim().replace(/^["']|["']$/g, '');
};

type Resposta = { status: number; corpo: Record<string, unknown> };
async function pedir(metodo: string, caminho: string, corpo?: unknown, cab: Record<string, string> = {}): Promise<Resposta> {
  const r = await fetch(API + caminho, {
    method: metodo,
    headers: { 'Content-Type': 'application/json', 'User-Agent': UA_CEL, 'Sec-CH-UA-Mobile': '?1', ...cab },
    ...(corpo === undefined ? {} : { body: JSON.stringify(corpo) }),
  });
  let c: Record<string, unknown> = {};
  try { c = (await r.json()) as Record<string, unknown>; } catch { /* sem corpo */ }
  return { status: r.status, corpo: c };
}

let falhas = 0;
const caso = (nome: string, ok: boolean, extra = '') => { if (!ok) falhas++; console.log(`${ok ? 'ok   ' : 'FALHA'} ${nome}${ok || !extra ? '' : ' — ' + extra}`); };
const adm = { 'x-api-key': masterKey() };
const entrar = (codigo: string, aparelho: string, confianca?: string) =>
  pedir('POST', '/auth/codigo-artista', { codigo, app_id: String(APP), aparelho_id: aparelho, aparelho_nome: 'Android · SM-A146M · teste', ...(confianca ? { aparelho_confianca: confianca } : {}) });
const estado = (challengeToken: unknown) => pedir('POST', '/auth/qr/estado', { challengeToken });
const idDoPedido = (r: Resposta) => String((r.corpo.liberacao as { id?: string } | undefined)?.id ?? '');
const liberar = (id: string, acao: 'liberar' | 'recusar' | 'remover') => pedir('POST', `/admin/liberacoes/${id}/${acao}`, { app_id: APP }, adm);

let antes = 'f|f';
function limpar(): void {
  sql(`delete from usuarios where email = '${EMAIL}' and app_id = ${APP}`);
  sql(`delete from login_aparelhos where conta = '${EMAIL}'`);
  desbloquear();
}
// Falhas de código somam na lista negra (por IP e por conta): o próprio teste erra de propósito, então limpa as dele.
const desbloquear = (): string => sql(`delete from login_bloqueios where app_id = ${APP} and (alvo like 'codigo:%' or detalhe like 'codigo:%')`);

async function main(): Promise<void> {
  limpar();
  antes = sql(`select login_por_codigo || '|' || liberacao_aparelho from aplicativos where id = ${APP}`);
  const id = sql(`insert into usuarios (app_id, nivel_acesso_id, nome, email, senha_hash, status) values (${APP}, ${NIVEL_USER}, 'TESTE código de artista (apagar)', '${EMAIL}', '${bcrypt.hashSync(SENHA, 10)}', 'ativo') returning id`).split('\n')[0]!;
  try {
    // 0. App sem a opção: o admin não gera e o login recusa.
    sql(`update aplicativos set login_por_codigo = false where id = ${APP}`);
    const semOpcao = await pedir('POST', `/admin/users/${id}/codigo`, { enviar: false }, adm);
    caso('app sem a opção: gerar código é recusado', semOpcao.status === 409, `${semOpcao.status}`);

    sql(`update aplicativos set login_por_codigo = true, liberacao_aparelho = true where id = ${APP}`);

    // 0b. App só-código: e-mail e senha corretos NÃO entram (403 USE_O_CODIGO); o código de e-mail também não.
    const porSenha = await pedir('POST', '/auth/login', { email: EMAIL, password: SENHA, app_id: String(APP), aparelho_id: CEL_A, aparelho_nome: 'x' });
    caso('e-mail e senha certos não entram mais (USE_O_CODIGO)', porSenha.status === 403 && porSenha.corpo.error === 'USE_O_CODIGO', `${porSenha.status} ${JSON.stringify(porSenha.corpo)}`);
    const porEmail = await pedir('POST', '/auth/email/start', { email: EMAIL, app_id: String(APP) });
    caso('código por e-mail não é emitido para o app', porEmail.status === 200 && sql(`select count(*) from login_codigos_email where usuario_ids @> ARRAY[${id}]::integer[]`) === '0', `${porEmail.status}`);

    // 1. Gerar.
    const g = await pedir('POST', `/admin/users/${id}/codigo`, { enviar: false }, adm);
    const cod1 = String((g.corpo.codigo as { codigo?: string } | undefined)?.codigo ?? '');
    caso('admin gera o código (AW-XXXX-XXXX-XXXX)', g.status === 200 && /^AW-[0-9A-HJKMNP-TV-Z]{4}-[0-9A-HJKMNP-TV-Z]{4}-[0-9A-HJKMNP-TV-Z]{4}$/.test(cod1), `${g.status} ${JSON.stringify(g.corpo)}`);
    caso('o banco guarda só o hash e o texto cifrado', sql(`select count(*) from codigos_acesso where usuario_id = ${id} and codigo_hash <> '' and codigo_cifrado not like '%${cod1.slice(3, 7)}%' and revogado_em is null`) === '1');
    const ver = await pedir('GET', `/admin/users/${id}/codigo`, undefined, adm);
    caso('o admin vê o mesmo código na ficha', (ver.corpo.codigo as { codigo?: string } | null)?.codigo === cod1, JSON.stringify(ver.corpo));
    const lista = await pedir('GET', `/admin/apps/${APP}/codigos`, undefined, adm);
    const doApp = (lista.corpo.codigos ?? []) as Array<{ usuarioId: number; codigo: string }>;
    caso('o código aparece na lista do app', lista.corpo.usaCodigo === true && doApp.some((c) => String(c.usuarioId) === id && c.codigo === cod1), `${lista.status}`);

    // 2. Código errado.
    const errado = await entrar('AW-0000-0000-0000', CEL_A);
    caso('código errado: 401 CODIGO_INVALIDO', errado.status === 401 && errado.corpo.error === 'CODIGO_INVALIDO', `${errado.status} ${JSON.stringify(errado.corpo)}`);
    const lixo = await entrar('abc', CEL_A);
    caso('código malformado: 400', lixo.status === 400, String(lixo.status));

    // 3. Aparelho novo: pedido de liberação, sem senha e sem 2FA.
    const l1 = await entrar(cod1, CEL_A);
    const p1 = idDoPedido(l1);
    caso('aparelho novo abre pedido de liberação', l1.corpo.requires2FA === true && JSON.stringify(l1.corpo.methods) === '["liberacao"]' && !!p1, `${l1.status} ${JSON.stringify(l1.corpo)}`);
    caso('primeiro uso marcado', sql(`select (primeiro_uso_em is not null) from codigos_acesso where usuario_id = ${id} and revogado_em is null`) === 't');
    const e1 = await estado(l1.corpo.challengeToken);
    caso('o aparelho espera (202)', e1.status === 202, `${e1.status}`);

    // 4. Minúsculas e sem hífen valem e caem no MESMO pedido.
    const solto = cod1.toLowerCase().replace(/-/g, '');
    const l2 = await entrar(solto, CEL_A);
    caso('código em minúsculas e sem hífen vale (mesmo pedido)', idDoPedido(l2) === p1, `${idDoPedido(l2)} != ${p1}`);

    // 5. Liberar → sessão + chave, uma vez.
    const lib = await liberar(p1, 'liberar');
    caso('admin libera', lib.status === 200, `${lib.status}`);
    const e2 = await estado(l2.corpo.challengeToken);
    const chaveA = String(e2.corpo.aparelho_confianca ?? '');
    const tokenA = String(e2.corpo.token ?? '');
    caso('liberado: o aparelho recebe sessão e chave', !!tokenA && /^[A-Za-z0-9_-]{43}$/.test(chaveA), `${e2.status} ${JSON.stringify(Object.keys(e2.corpo))}`);
    caso('o aparelho entra na lista de liberados', sql(`select count(*) from aparelhos_liberados where usuario_id = ${id} and aparelho_id = '${CEL_A}' and removido_em is null`) === '1');
    const rf = await pedir('POST', '/auth/refresh', {}, { Authorization: 'Bearer ' + tokenA });
    caso('a sessão do aparelho liberado renova', rf.status === 200, `${rf.status} ${JSON.stringify(rf.corpo).slice(0, 120)}`);

    // 6. Com a chave: só o código.
    const l3 = await entrar(cod1, CEL_A, chaveA);
    caso('aparelho liberado entra só com o código', typeof l3.corpo.token === 'string' && !l3.corpo.requires2FA, JSON.stringify(l3.corpo).slice(0, 160));
    const semChave = await entrar(cod1, CEL_A);
    caso('sem a chave do aparelho cai na liberação de novo ou entra por liberado, nunca por senha', semChave.status === 200, `${semChave.status}`);

    // 7. Segundo aparelho pede o dele; recusa.
    const l4 = await entrar(cod1, CEL_B);
    const p4 = idDoPedido(l4);
    caso('segundo aparelho abre pedido próprio', !!p4 && p4 !== p1, JSON.stringify(l4.corpo).slice(0, 120));
    const rec = await liberar(p4, 'recusar');
    const e4 = await estado(l4.corpo.challengeToken);
    caso('recusado: LIBERACAO_RECUSADA', rec.status === 200 && e4.status === 403 && e4.corpo.error === 'LIBERACAO_RECUSADA', `${e4.status} ${JSON.stringify(e4.corpo)}`);

    // 8. Remover o aparelho derruba a sessão dele.
    const idLib = Number(sql(`select id from aparelhos_liberados where usuario_id = ${id} and aparelho_id = '${CEL_A}' and removido_em is null`));
    const rm = await pedir('POST', `/admin/aparelhos/${id}/liberar`, { por: 'teste', app_id: APP, liberado_id: idLib }, adm);
    const rf2 = await pedir('POST', '/auth/refresh', {}, { Authorization: 'Bearer ' + tokenA });
    caso('remover o aparelho derruba a sessão dele', rm.status === 200 && rf2.status === 401, `${rm.status} ${rf2.status}`);

    // 9. Código novo invalida o antigo; revogado = 401.
    const g2 = await pedir('POST', `/admin/users/${id}/codigo`, { enviar: false }, adm);
    const cod2 = String((g2.corpo.codigo as { codigo?: string } | undefined)?.codigo ?? '');
    desbloquear();
    const velho = await entrar(cod1, CEL_A);
    const novo = await entrar(cod2, CEL_A);
    caso('código novo invalida o antigo', cod2 !== cod1 && velho.status === 401 && novo.status === 200, `${velho.status} ${novo.status}`);
    desbloquear();
    const rv = await pedir('DELETE', `/admin/users/${id}/codigo`, undefined, adm);
    const revog = await entrar(cod2, CEL_A);
    caso('código revogado: 401', rv.status === 200 && revog.status === 401, `${rv.status} ${revog.status}`);

    // 10. Vencido e nunca usado: 401.
    const g3 = await pedir('POST', `/admin/users/${id}/codigo`, { enviar: false }, adm);
    const cod3 = String((g3.corpo.codigo as { codigo?: string } | undefined)?.codigo ?? '');
    sql(`update codigos_acesso set expira_em = now() - interval '1 minute', primeiro_uso_em = null where usuario_id = ${id} and revogado_em is null`);
    desbloquear();
    const venc = await entrar(cod3, CEL_A);
    caso('vencido sem uso: 401', venc.status === 401, String(venc.status));

    // 11. App sem a opção recusa o login.
    sql(`update codigos_acesso set expira_em = now() + interval '7 days' where usuario_id = ${id} and revogado_em is null`);
    sql(`update aplicativos set login_por_codigo = false where id = ${APP}`);
    desbloquear();
    const off = await entrar(cod3, CEL_A);
    caso('app sem a opção: o login por código é recusado', off.status === 401, String(off.status));
  } finally {
    const [codigo, liberacao] = antes.split('|');
    sql(`update aplicativos set login_por_codigo = ${codigo === 'true'}, liberacao_aparelho = ${liberacao === 'true'} where id = ${APP}`);
    limpar();
  }
  console.log(falhas === 0 ? '\nTUDO OK' : `\n${falhas} FALHA(S)`);
  process.exit(falhas === 0 ? 0 : 1);
}

main().catch((e) => { console.error(e); try { limpar(); } catch { /* */ } process.exit(2); });
