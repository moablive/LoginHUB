/**
 * Teste da biometria do celular liberado, do computador só pelo app e da liberação do Telegram (db/033, 15/12/2026).
 *
 *   npx tsx scripts/teste-biometria-app-telegram.ts     (na raiz do repositório, no awlsrv)
 *
 * Usa contas de CPF de teste no app 2, criadas aqui e apagadas no fim (não mexe em conta de ninguém nem muda opção do
 * app: com `computador_so_app` desligado no app, os casos do computador são pulados). A biometria é um autenticador de
 * software: par P-256 gerado aqui, com as respostas WebAuthn montadas à mão.
 */
import { execFileSync } from 'node:child_process';
import { createHash, createSign, generateKeyPairSync, randomBytes, type KeyObject } from 'node:crypto';
import { readFileSync } from 'node:fs';
import bcrypt from 'bcryptjs';

const API = process.env.TESTE_API || 'http://localhost:3005/api';
const DB = process.env.TESTE_DB || 'server_db_postgres';
const CPF = '99999999904';
const CPF_B = '99999999905';
const APP = 2;
const UA_CEL = 'Mozilla/5.0 (Linux; Android 14; SM-A146M) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Mobile Safari/537.36 teste-biometria';
const UA_PC = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Safari/537.36 teste-biometria';
const CEL = 'teste-biometria-A-' + randomBytes(8).toString('hex');
const CEL2 = 'teste-biometria-B-' + randomBytes(8).toString('hex');
const PC = 'teste-biometria-PC-' + randomBytes(8).toString('hex');
const TG = 'telegram-chat-999000' + String(Date.now()).slice(-6);

const sql = (q: string): string =>
  execFileSync('docker', ['exec', '-i', DB, 'psql', '-U', 'admin_root', '-d', 'login_hub', '-v', 'ON_ERROR_STOP=1', '-At', '-c', q], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const doEnv = (nome: string, alternativa: string | undefined): string => {
  if (alternativa) return alternativa;
  const linha = readFileSync('.env', 'utf8').split('\n').find((l) => l.startsWith(nome + '='));
  if (!linha) throw new Error(`${nome} ausente no .env`);
  return linha.slice(nome.length + 1).trim().replace(/^["']|["']$/g, '');
};
const master = doEnv('MASTER_API_KEY', process.env.TESTE_MASTER);
const telegram = doEnv('HUB_TELEGRAM_KEY', process.env.TESTE_TELEGRAM);

type Corpo = Record<string, unknown>;
type Resposta = { status: number; corpo: Corpo };
async function pedir(metodo: string, caminho: string, corpo?: unknown, cab: Record<string, string> = {}, celular = true): Promise<Resposta> {
  const r = await fetch(API + caminho, {
    method: metodo,
    headers: { 'Content-Type': 'application/json', 'User-Agent': celular ? UA_CEL : UA_PC, 'Sec-CH-UA-Mobile': celular ? '?1' : '?0', ...cab },
    ...(corpo === undefined ? {} : { body: JSON.stringify(corpo) }),
  });
  return { status: r.status, corpo: (await r.json().catch(() => ({}))) as Corpo };
}
let falhas = 0;
const caso = (nome: string, ok: boolean, r?: Resposta) => { if (!ok) falhas++; console.log(`${ok ? 'ok   ' : 'FALHA'} ${nome}${ok || !r ? '' : ` — ${r.status} ${JSON.stringify(r.corpo).slice(0, 200)}`}`); };
const erro = (r: Resposta, status: number, codigo: string) => r.status === status && r.corpo.error === codigo;

const login = (cpf: string, aparelho: string, extra: Corpo = {}, celular = true, cab: Record<string, string> = {}) =>
  pedir('POST', '/auth/login', { email: cpf, password: cpf, app_id: String(APP), aparelho_id: aparelho, aparelho_nome: 'teste', ...extra }, cab, celular);
const estado = (r: Resposta) => pedir('POST', '/auth/qr/estado', { challengeToken: r.corpo.challengeToken });
const pedido = (r: Resposta) => String((r.corpo.liberacao as { id?: string } | undefined)?.id ?? '');
const liberar = (id: string, por?: string) => pedir('POST', `/admin/liberacoes/${id}/liberar`, { app_id: APP, ...(por ? { por } : {}) }, { 'x-api-key': master });

// --- Autenticador de software (WebAuthn, ES256, attestation "none") ---
const b64u = (b: Buffer) => b.toString('base64url');
const sha = (b: Buffer | string) => createHash('sha256').update(b).digest();
interface Chave { id: Buffer; privada: KeyObject; x: Buffer; y: Buffer }
function novaChave(): Chave {
  const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const j = publicKey.export({ format: 'jwk' });
  return { id: randomBytes(32), privada: privateKey, x: Buffer.from(j.x!, 'base64url'), y: Buffer.from(j.y!, 'base64url') };
}
const dadosDoCliente = (tipo: string, desafio: string, rp: string) =>
  Buffer.from(JSON.stringify({ type: tipo, challenge: desafio, origin: `https://${rp}`, crossOrigin: false }));
function registrar(c: Chave, opcoes: any): Corpo {
  const rp = String(opcoes.rp.id);
  const cose = Buffer.concat([Buffer.from([0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20]), c.x, Buffer.from([0x22, 0x58, 0x20]), c.y]);
  const auth = Buffer.concat([sha(rp), Buffer.from([0x45]), Buffer.alloc(4), Buffer.alloc(16), Buffer.from([0, 32]), c.id, cose]);
  const txt = (s: string) => Buffer.concat([Buffer.from([0x60 + s.length]), Buffer.from(s)]);
  const objeto = Buffer.concat([Buffer.from([0xa3]), txt('fmt'), txt('none'), txt('attStmt'), Buffer.from([0xa0]), txt('authData'), Buffer.from([0x58, auth.length]), auth]);
  return { id: b64u(c.id), rawId: b64u(c.id), type: 'public-key', clientExtensionResults: {}, response: { clientDataJSON: b64u(dadosDoCliente('webauthn.create', opcoes.challenge, rp)), attestationObject: b64u(objeto), transports: ['internal'] } };
}
function assinar(c: Chave, opcoes: any, usuarioId: string): Corpo {
  const rp = String(opcoes.rpId);
  const cliente = dadosDoCliente('webauthn.get', opcoes.challenge, rp);
  const auth = Buffer.concat([sha(rp), Buffer.from([0x05]), Buffer.alloc(4)]);
  const s = createSign('SHA256'); s.update(Buffer.concat([auth, sha(cliente)]));
  return { id: b64u(c.id), rawId: b64u(c.id), type: 'public-key', clientExtensionResults: {}, response: { clientDataJSON: b64u(cliente), authenticatorData: b64u(auth), signature: b64u(s.sign(c.privada)), userHandle: b64u(Buffer.from(usuarioId)) } };
}
async function cadastrar(token: string, c: Chave): Promise<Resposta> {
  const o = await pedir('POST', '/auth/aparelho/biometria/opcoes', {}, { Authorization: `Bearer ${token}` });
  if (o.status !== 200) return o;
  return pedir('POST', '/auth/aparelho/biometria/concluir', { challengeToken: o.corpo.challengeToken, resposta: registrar(c, o.corpo.opcoes) }, { Authorization: `Bearer ${token}` });
}
async function entrar(c: Chave, usuarioId: string, aparelho: string, confianca?: string): Promise<Resposta> {
  const o = await pedir('POST', '/auth/passkey/login/opcoes', { app_id: APP });
  if (o.status !== 200) return o;
  return pedir('POST', '/auth/passkey/login/verificar', { app_id: APP, challengeToken: o.corpo.challengeToken, resposta: assinar(c, o.corpo.opcoes, usuarioId), aparelho_id: aparelho, aparelho_nome: 'teste', ...(confianca ? { aparelho_confianca: confianca } : {}) });
}

function limpar(): void {
  for (const c of [CPF, CPF_B]) {
    sql(`delete from usuarios where email = '${c}' and app_id = ${APP}`);
    sql(`delete from login_aparelhos where conta = '${c}' or aparelho_id in ('${CEL}', '${CEL2}', '${PC}', '${TG}')`);
    sql(`delete from login_bloqueios where alvo = '${c}' or detalhe = '${c}'`);
  }
}
const criar = (cpf: string, nivel: number) =>
  sql(`insert into usuarios (app_id, nivel_acesso_id, nome, email, senha_hash, status) values (${APP}, ${nivel}, 'TESTE biometria do aparelho (apagar)', '${cpf}', '${bcrypt.hashSync(cpf, 10)}', 'ativo') returning id`).split('\n')[0]!;

async function main(): Promise<void> {
  if (sql(`select liberacao_aparelho from aplicativos where id = ${APP}`) !== 't') throw new Error('app de teste sem liberacao_aparelho');
  limpar();
  const id = criar(CPF, 3);
  const idB = criar(CPF_B, 5);
  try {
    // --- Celular: libera, cadastra a biometria e passa a entrar por ela ---
    const l1 = await login(CPF, CEL);
    const ap = await liberar(pedido(l1), 'Fulano (Telegram)');
    caso('liberação pelo servidor guarda quem foi', ap.status === 200 && sql(`select aprovado_por from liberacoes_aparelho where id = '${pedido(l1)}'`) === 'Fulano (Telegram)', ap);
    const s1 = await estado(l1);
    const token = String(s1.corpo.token ?? ''); const chave = String(s1.corpo.aparelho_confianca ?? '');
    caso('celular liberado entra e é mandado cadastrar a biometria', !!token && s1.corpo.aparelho_biometria === 'cadastrar', s1);

    const anonimo = await pedir('POST', '/auth/aparelho/biometria/opcoes', {});
    caso('sem sessão não cadastra biometria', anonimo.status === 401, anonimo);
    const c1 = novaChave();
    const cad = await cadastrar(token, c1);
    caso('biometria cadastrada no celular liberado', cad.status === 201, cad);
    caso('passkey presa ao aparelho e sem vaga', sql(`select count(*) from usuarios_passkeys where usuario_id = ${id} and aparelho_id = '${CEL}' and vaga is null and revogada_em is null`) === '1');

    const senha = await login(CPF, CEL, { aparelho_confianca: chave });
    caso('com biometria, CPF + CPF não entra mais nesse celular', erro(senha, 403, 'USE_BIOMETRIA'), senha);
    const b1 = await entrar(c1, id, CEL, chave);
    caso('entra pela biometria', typeof b1.corpo.token === 'string', b1);
    const rf = await pedir('POST', '/auth/refresh', {}, { Authorization: `Bearer ${String(b1.corpo.token)}` });
    caso('sessão da biometria renova', rf.status === 200, rf);
    const semChave = await entrar(c1, id, CEL);
    caso('biometria sem a chave do aparelho é recusada', erro(semChave, 403, 'APARELHO_NAO_LIBERADO'), semChave);
    const outro = await entrar(c1, id, CEL2, chave);
    caso('passkey sincronizada em celular não liberado é recusada', erro(outro, 403, 'APARELHO_NAO_LIBERADO'), outro);
    const falsa = await entrar({ ...novaChave(), id: c1.id }, id, CEL, chave);
    caso('assinatura de outra chave é recusada', falsa.status === 401 || falsa.status === 400, falsa);

    // --- Perdeu a biometria: liberação nova derruba a antiga ---
    const ref = await login(CPF, CEL, { aparelho_confianca: chave, refazer_biometria: true });
    caso('refazer a biometria abre pedido de liberação', JSON.stringify(ref.corpo.methods) === '["liberacao"]', ref);
    const aindaVale = await entrar(c1, id, CEL, chave);
    caso('até liberarem, a biometria antiga continua valendo', typeof aindaVale.corpo.token === 'string', aindaVale);
    await liberar(pedido(ref));
    const s2 = await estado(ref);
    const chave2 = String(s2.corpo.aparelho_confianca ?? '');
    caso('liberado de novo: cadastra outra biometria', s2.corpo.aparelho_biometria === 'cadastrar' && chave2.length === 43, s2);
    const velha = await entrar(c1, id, CEL, chave2);
    caso('biometria antiga deixou de valer', velha.status >= 400, velha);
    const c2 = novaChave();
    const cad2 = await cadastrar(String(s2.corpo.token), c2);
    caso('biometria nova cadastrada', cad2.status === 201, cad2);

    // --- Remover o aparelho derruba a biometria e o cadastro ---
    const lib = sql(`select id from aparelhos_liberados where usuario_id = ${id} and aparelho_id = '${CEL}' and removido_em is null`);
    const rem = await pedir('POST', `/admin/aparelhos/${id}/liberar`, { por: 'teste', app_id: APP, liberado_id: Number(lib) }, { 'x-api-key': master });
    const b3 = await entrar(c2, id, CEL, chave2);
    caso('aparelho removido não entra mais pela biometria', rem.status === 200 && b3.status >= 400, b3);
    const cad3 = await cadastrar(String(s2.corpo.token), novaChave());
    caso('sessão de aparelho removido não cadastra biometria', cad3.status === 401 || cad3.status === 403, cad3);

    // --- Telegram: libera uma vez, depois entra com CPF + CPF ---
    const cab = { 'x-telegram-key': telegram };
    const t1 = await login(CPF_B, TG, {}, true, cab);
    caso('Telegram novo pede liberação (sem código)', JSON.stringify(t1.corpo.methods) === '["liberacao"]', t1);
    caso('pedido é do tipo telegram', sql(`select tipo from liberacoes_aparelho where id = '${pedido(t1)}'`) === 'telegram');
    await liberar(pedido(t1));
    const ts = await estado(t1);
    caso('liberado: o bot recebe a sessão, sem pedir biometria', typeof ts.corpo.token === 'string' && !ts.corpo.aparelho_biometria, ts);
    caso('entra na lista como telegram', sql(`select tipo from aparelhos_liberados where usuario_id = ${idB} and aparelho_id = '${TG}' and removido_em is null`) === 'telegram');
    const t2 = await login(CPF_B, TG, {}, true, cab);
    caso('o mesmo Telegram entra direto depois', typeof t2.corpo.token === 'string', t2);
    const forjado = await login(CPF_B, TG);
    caso('id de Telegram sem a chave do bot não entra', typeof forjado.corpo.token !== 'string', forjado);

    // --- Computador só pelo app ---
    if (sql(`select computador_so_app from aplicativos where id = ${APP}`) === 't') {
      const disp = await pedir('GET', `/auth/passkey/disponivel?app_id=${APP}`);
      caso('a tela sabe que o computador é só pelo app', disp.corpo.computador_so_app === true, disp);
      const nav = await login(CPF_B, PC, {}, false);
      caso('computador no navegador é barrado', erro(nav, 403, 'USE_O_APP_DO_COMPUTADOR'), nav);
      caso('e não abre pedido', sql(`select count(*) from liberacoes_aparelho where usuario_id = ${idB} and tipo = 'computador'`) === '0');
      const app = await login(CPF_B, PC, { aparelho_app: 'desktop' }, false);
      caso('pelo app instalado abre o pedido', JSON.stringify(app.corpo.methods) === '["liberacao"]', app);
      await liberar(pedido(app));
      const as = await estado(app);
      caso('liberado: entra pelo app, sem biometria', typeof as.corpo.token === 'string' && !as.corpo.aparelho_biometria, as);
      const nav2 = await login(CPF_B, PC, { aparelho_confianca: as.corpo.aparelho_confianca }, false);
      caso('mesmo liberado, o navegador continua barrado', erro(nav2, 403, 'USE_O_APP_DO_COMPUTADOR'), nav2);
    } else console.log('--    computador_so_app desligado no app: casos do computador pulados');
  } finally {
    limpar();
    caso('contas de teste apagadas', sql(`select count(*) from usuarios where email in ('${CPF}', '${CPF_B}')`) === '0');
  }
  console.log(falhas ? `\n${falhas} FALHA(S)` : '\ntudo certo');
  process.exit(falhas ? 1 : 0);
}

main().catch((e) => { console.error(e); try { limpar(); } catch { /* nada */ } process.exit(1); });
