/**
 * Folha "Admins da organização" da tela em Rust (botões Admins do grupo e do app no painel), no Chrome (DevTools), contra o ambiente de TESTE:
 * contagem por grupo, convite (validação, envio ou link manual, conta repetida), reset de senha (link manual quando o SMTP não existe) e "tirar da organização".
 *
 *   node --experimental-strip-types ui-rs-admins.ts <porta DevTools> <endereço da tela> <chave master> <marca>
 */
import { execFileSync } from 'node:child_process';
import { abrir } from './cdp.ts';
import { BANCO, semear } from './semente.ts';

const [portaCdp, tela, chave, marca] = process.argv.slice(2) as [string, string, string, string];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
process.on('uncaughtException', (e) => { resultados.push(['exceção no roteiro', false, String(e)]); console.log(JSON.stringify(resultados)); process.exit(0); });
const sql = (q: string) => execFileSync('docker', ['exec', 'server_db_postgres', 'psql', '-U', 'admin_root', '-d', BANCO, '-At', '-c', q]).toString().trim();

const apps = await semear(tela, chave);
const comOrg = apps.find((a) => a.categoria_id) ?? apps[0];
const CAT = comOrg.categoria_id as number;
const nomeOrg = sql(`SELECT nome FROM categorias WHERE id = ${CAT}`);
// O ambiente de teste nasce só com o esquema: o app do painel (onde moram as contas dos admins) é criado aqui e apagado no fim.
let painelCriado = false;
if (sql(`SELECT count(*) FROM aplicativos WHERE painel_do_hub = true`) === '0') {
    await fetch(`${tela}/api/admin/apps`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': '10.251.0.2' }, body: JSON.stringify({ nome: `Painel Teste ${marca}`, documento: '12345678000190', email: 'painel@exemplo.invalid', telefone: '(51) 99999-0000' }) });
    sql(`UPDATE aplicativos SET painel_do_hub = true WHERE nome = 'Painel Teste ${marca}'`);
    painelCriado = true;
}
const emailAdm = `rsteste-adm-${marca}@exemplo.invalid`, nomeAdm = `Rsteste Admin ${marca}`;

const b = await abrir(portaCdp);
const clicaId = (id: string) => b.js(`(() => { const x = document.getElementById(${JSON.stringify(id)}); if (!x) return false; x.click(); return true; })()`);
const texto = () => b.js('document.body.innerText') as Promise<string>;
const tem = (t: string) => b.esperar(`document.body.innerText.includes(${JSON.stringify(t)})`);
const aguardar = async (f: () => boolean | Promise<boolean>, ms = 6000) => { const fim = Date.now() + ms; while (Date.now() < fim) { if (await f()) return true; await new Promise((r) => setTimeout(r, 200)); } return false; };
const inner = (sel: string) => b.js(`document.querySelector(${JSON.stringify(sel)})?.innerText ?? ''`) as Promise<string>;
const contagem = () => b.js(`document.querySelector('.admins-grupo[data-cat="${CAT}"] .selo')?.innerText ?? ''`) as Promise<string>;
const fechar = () => b.js(`document.querySelector('.folha [aria-label=Fechar]')?.click()`);

await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`);
await b.js(`localStorage.clear()`);
await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`);
await b.preencher('email', 'master@infra.local');
await b.preencher('senha', chave);
await b.js(`document.querySelector('button[type=submit]').click()`);
await b.esperar(`location.pathname === '/dashboard' && !!document.querySelector('.admins-grupo')`, 12000);

confere('o cabeçalho do grupo tem o botão Admins com a contagem (0)', (await contagem()) === '0', await texto());
confere('cada app da organização tem o botão Admins', await b.js(`document.querySelectorAll('.admins-app').length > 0`));

await b.js(`document.querySelector('.admins-grupo[data-cat="${CAT}"]').click()`);
confere('a folha abre presa à organização do grupo', await tem(`Admins de ${nomeOrg}`) && await b.js(`!document.getElementById('admins-org')`), await texto());
confere('sem admins: "Ninguém ainda"', await b.esperar(`!!document.getElementById('admins-vazio')`), await texto());
confere('Enviar convite fica desligado com os campos vazios', (await b.js(`document.getElementById('enviar-convite-admin').disabled`)) === true);

await b.preencher('admin-nome', nomeAdm);
await b.preencher('admin-email', emailAdm);
await b.js(`document.getElementById('form-convidar-admin').requestSubmit()`);
confere('convite: aviso de envio ou link manual quando o e-mail não sai', await b.esperar(`!!document.getElementById('admins-aviso')`), await texto());
const aviso = await inner('#admins-aviso');
confere('o aviso diz "Convite enviado" ou entrega o link de /setup-password', aviso.includes(`Convite enviado para ${emailAdm}`) || (aviso.includes('e-mail não saiu') && (await inner('#admins-link')).includes('/setup-password?token=')), aviso);
confere('o banco ligou o admin à organização', sql(`SELECT count(*) FROM admins_organizacao a JOIN usuarios u ON u.id = a.usuario_id WHERE a.categoria_id = ${CAT} AND u.email = '${emailAdm}'`) === '1');
confere('a lista mostra o admin com "convite pendente" e quem convidou', await b.esperar(`!!document.querySelector('.linha[data-admin]') && document.querySelector('.linha[data-admin]').innerText.includes('convite pendente') && document.querySelector('.linha[data-admin]').innerText.includes('convidado por master')`), await texto());
confere('os campos do convite foram limpos', (await b.js(`document.getElementById('admin-nome').value`)) === '' && (await b.js(`document.getElementById('admin-email').value`)) === '');

await b.preencher('admin-nome', nomeAdm);
await b.preencher('admin-email', emailAdm);
await b.js(`document.getElementById('form-convidar-admin').requestSubmit()`);
confere('convidar de novo a mesma pessoa mostra o erro da API', await b.esperar(`!!document.getElementById('admins-erro')`) && (await inner('#admins-erro')).includes('já é admin'), await inner('#admins-erro'));
await b.preencher('admin-email', 'sem-arroba');
await b.preencher('admin-nome', 'X');
await b.js(`document.getElementById('form-convidar-admin').requestSubmit()`);
confere('e-mail inválido: o navegador barra ou a API recusa, sem criar conta', sql(`SELECT count(*) FROM usuarios WHERE email = 'sem-arroba'`) === '0');

// Reset de senha.
await b.js(`document.querySelector('.resetar-admin').click()`);
confere('Resetar senha pede confirmação com nome e e-mail', await tem('Resetar a senha?') && await tem(nomeAdm) && await tem(emailAdm), await texto());
await clicaId('dialogo-ok');
confere('reset: aviso de envio ou link manual', await aguardar(async () => { const a = await inner('#admins-aviso'); return a.includes(`Link para a senha nova enviado para ${emailAdm}`) || (a.includes('senha foi zerada') && (await inner('#admins-link')).includes('/setup-password?token=')); }), await inner('#admins-aviso') + ' | ' + await inner('#admins-erro'));

// Fechar e conferir a contagem no painel.
await fechar();
confere('ao fechar, o painel mostra 1 admin no grupo', await aguardar(async () => (await contagem()) === '1'), await contagem());

// Abrir pelo botão do app.
await b.js(`document.querySelector('.admins-app').click()`);
confere('o botão Admins do app abre a mesma folha com o admin', await b.esperar(`document.body.innerText.includes('Admins de ') && !!document.querySelector('.linha[data-admin]')`), await texto());
await b.js(`document.querySelector('.remover-admin').click()`);
confere('Tirar pede confirmação', await tem('Tirar da organização?') && await tem('A pessoa perde na hora o acesso'), await texto());
await clicaId('dialogo-cancelar');
confere('desistir mantém o admin', sql(`SELECT count(*) FROM admins_organizacao WHERE categoria_id = ${CAT}`) === '1');
await b.js(`document.querySelector('.remover-admin').click()`);
await b.esperar(`!!document.getElementById('dialogo-ok')`);
await clicaId('dialogo-ok');
confere('tirar: a lista volta a "Ninguém ainda" e o banco desliga', await b.esperar(`!!document.getElementById('admins-vazio')`) && sql(`SELECT count(*) FROM admins_organizacao WHERE categoria_id = ${CAT}`) === '0', await texto());
confere('a conta do admin continua existindo', sql(`SELECT count(*) FROM usuarios WHERE email = '${emailAdm}'`) === '1');
await fechar();
confere('o painel volta a 0 admins', await aguardar(async () => (await contagem()) === '0'), await contagem());

// Limpeza.
sql(`DELETE FROM usuarios WHERE email = '${emailAdm}'`);
if (painelCriado) sql(`DELETE FROM aplicativos WHERE nome = 'Painel Teste ${marca}'`);
console.log(JSON.stringify(resultados));
process.exit(0);
