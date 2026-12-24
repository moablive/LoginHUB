/**
 * Página /apps/:id/users da tela em Rust, no Chrome (DevTools), contra o ambiente de TESTE: lista, busca, ordem, status, edição, convite (com prévia e
 * duplicado), reset de senha (link manual), reset do 2FA, remoção, operador por CPF, aparelhos e vagas, liberados, link de vínculo, pedidos de liberação,
 * lista negra, código de artista e o aviso de app que não usa o login do hub. Os dados nascem pela API (prefixo rsteste-) e a conferência vai ao banco de teste.
 *
 *   node --experimental-strip-types ui-rs-usuarios.ts <porta DevTools> <endereço da tela> <chave master> <marca>
 */
import { execFileSync } from 'node:child_process';
import { abrir } from './cdp.ts';
import { BANCO, semear } from './semente.ts';

const [portaCdp, tela, chave, marca] = process.argv.slice(2) as [string, string, string, string];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
process.on('uncaughtException', (e) => { resultados.push(['exceção no roteiro', false, String(e)]); console.log(JSON.stringify(resultados)); process.exit(0); });
const sql = (q: string) => execFileSync('docker', ['exec', 'server_db_postgres', 'psql', '-U', 'admin_root', '-d', BANCO, '-At', '-c', q]).toString().trim();
let ipn = 10;
const api = async (metodo: string, caminho: string, corpo?: unknown) => {
    const r = await fetch(`${tela}/api${caminho}`, { method: metodo, headers: { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': `10.250.8.${ipn++ % 250}` }, body: corpo === undefined ? undefined : JSON.stringify(corpo) });
    const t = await r.text();
    let j: any = null; try { j = JSON.parse(t); } catch { /* sem corpo */ }
    return { status: r.status, corpo: j };
};
const cpfDe = (nove: string) => { const d = nove.split('').map(Number); const dv = (n: number) => { let s = 0; for (let i = 0; i < n; i++) s += d[i]! * (n + 1 - i); const r = (s * 10) % 11; return r === 10 ? 0 : r; }; d.push(dv(9)); d.push(dv(10)); return d.join(''); };

const apps = await semear(tela, chave);
const geral = apps.find((a) => a.id === 3) ?? apps[2];
const comCpf = apps.find((a) => a.id === 2) ?? apps[1];
const semHub = apps.find((a) => a.id === 4) ?? apps[3];
const G = geral.id, C = comCpf.id;
const alfa = `Rsteste Alfa ${marca}`, beta = `Rsteste Beta ${marca}`;
const emailAlfa = `rsteste-alfa-${marca}@exemplo.invalid`, emailBeta = `rsteste-beta-${marca}@exemplo.invalid`;
const criar = (app: number, nome: string, email: string, role = 'user') => api('POST', '/admin/users', { app_id: String(app), nome, email, role });
const usuariosDe = async (app: number) => (await api('GET', `/admin/apps/${app}/users`)).corpo as any[];
confere('semente: dois usuários de teste no app geral', (await criar(G, alfa, emailAlfa)).status < 300 && (await criar(G, beta, emailBeta)).status < 300);
const uAlfa = (await usuariosDe(G)).find((u) => u.email === emailAlfa);
const uBeta = (await usuariosDe(G)).find((u) => u.email === emailBeta);

const b = await abrir(portaCdp);
const linha = (nome: string) => `[...document.querySelectorAll('.linha-user')].find((r) => r.innerText.includes(${JSON.stringify(nome)}))`;
const clica = (nome: string, sel: string) => b.js(`(() => { const x = (${linha(nome)})?.querySelector(${JSON.stringify(sel)}); if (!x) return false; x.click(); return true; })()`);
const clicaId = (id: string) => b.js(`(() => { const x = document.getElementById(${JSON.stringify(id)}); if (!x) return false; x.click(); return true; })()`);
const selecionar = (id: string, v: string) => b.js(`(() => { const e = document.getElementById(${JSON.stringify(id)}); e.value = ${JSON.stringify(v)}; e.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
const texto = () => b.js('document.body.innerText') as Promise<string>;
const tem = (t: string) => b.esperar(`document.body.innerText.includes(${JSON.stringify(t)})`);
const pagina = async (app: number) => { await b.ir(`${tela}/apps/${app}/users`); await b.esperar(`!!document.getElementById('convidar') && !document.body.innerText.includes('Sincronizando')`, 12000); };
const aguardar = async (f: () => boolean | Promise<boolean>, ms = 6000) => { const fim = Date.now() + ms; while (Date.now() < fim) { if (await f()) return true; await new Promise((r) => setTimeout(r, 200)); } return false; };
const okDialogo = async (esperado: string) => { const v = await tem(esperado); await clicaId('dialogo-ok'); return v; };
const fecharFolha = () => b.js(`document.querySelector('.folha [aria-label=Fechar]')?.click()`);

// Entrada como master.
await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`);
await b.js(`localStorage.clear()`);
await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`);
await b.preencher('email', 'master@infra.local');
await b.preencher('senha', chave);
await b.js(`document.querySelector('button[type=submit]').click()`);
await b.esperar(`location.pathname === '/dashboard'`);

// Sem sessão a rota manda à entrada.
const tokenSalvo = await b.js(`localStorage.getItem('loginhub.rs.token')`);
await b.js(`localStorage.removeItem('loginhub.rs.token')`);
await b.ir(`${tela}/apps/${G}/users`);
confere('sem sessão, /apps/:id/users manda à entrada', await b.esperar(`location.pathname === '/login'`), await b.js('location.href'));
await b.js(`localStorage.setItem('loginhub.rs.token', ${JSON.stringify(tokenSalvo)})`);

// ---- Lista, cabeçalho, busca e ordem
await pagina(G);
confere('o título mostra o nome do app e a contagem', (await b.js(`document.getElementById('titulo-app').innerText`)) === geral.nome && /\d+ usuários?/.test(await b.js(`document.getElementById('contagem').innerText`)), await b.js(`document.getElementById('titulo-app').innerText + '|' + document.getElementById('contagem').innerText`));
confere('os dois usuários de teste estão na lista, com 2FA pendente', (await b.js(`!!(${linha(alfa)}) && !!(${linha(beta)}) && !!(${linha(alfa)}).querySelector('[data-2fa]')`)) === true, await texto());
await b.preencher('busca', 'alfa');
confere('busca por nome: só o Alfa', await aguardar(async () => (await b.js(`!!(${linha(alfa)}) && !(${linha(beta)})`)) === true), await texto());
await b.preencher('busca', 'rsteste-beta-');
confere('busca por e-mail: só o Beta', await aguardar(async () => (await b.js(`!(${linha(alfa)}) && !!(${linha(beta)})`)) === true), await texto());
await b.preencher('busca', 'zzz-nada-aqui');
confere('busca sem resultado: "Nada encontrado"', await b.esperar(`!!document.getElementById('nada-encontrado')`), await texto());
await b.preencher('busca', 'rsteste');
const posicao = (nome: string) => b.js(`[...document.querySelectorAll('.linha-user')].findIndex((r) => r.innerText.includes(${JSON.stringify(nome)}))`);
await aguardar(async () => (await posicao(alfa)) >= 0 && (await posicao(beta)) >= 0);
confere('ordem por nome crescente: Alfa antes de Beta', (await posicao(alfa)) < (await posicao(beta)));
await clicaId('inverter');
confere('inverter a ordem: Beta antes de Alfa', await aguardar(async () => (await posicao(beta)) < (await posicao(alfa))));
await clicaId('inverter');
await selecionar('ordenar', 'status');
confere('ordenar por outra coluna não quebra a lista', await aguardar(async () => (await posicao(alfa)) >= 0));
await selecionar('ordenar', 'nome');

// ---- Bloquear e reativar (botão da linha e folha de ações)
confere('o botão da linha bloqueia na hora', (await clica(alfa, '.alternar-status')) === true && await okDialogo('Status atualizado'), await texto());
confere('a API ficou com o usuário bloqueado', await aguardar(async () => (await usuariosDe(G)).find((u) => u.email === emailAlfa)?.status === 'bloqueado'));
confere('a linha mostra "bloqueado"', await aguardar(async () => (await b.js(`(${linha(alfa)})?.querySelector('.alternar-status')?.innerText`)) === 'bloqueado'));
await clica(alfa, '.nome-btn');
confere('tocar no nome abre a folha de ações com Desbloquear', await b.esperar(`!!document.getElementById('folha-acoes') && document.body.innerText.includes('Desbloquear usuário')`), await texto());
await clicaId('acao-status');
confere('a folha pede confirmação antes de reativar', await b.esperar(`document.body.innerText.includes('Reativar acesso?')`), await texto());
await clicaId('dialogo-ok');
confere('reativado pela folha', await okDialogo('Status atualizado') && await aguardar(async () => (await usuariosDe(G)).find((u) => u.email === emailAlfa)?.status === 'ativo'));

// ---- Editar
await clica(alfa, '.editar-usuario');
confere('abre a folha Editar usuário com os dados', await b.esperar(`!!document.getElementById('ed-user-nome')`) && (await b.js(`document.getElementById('ed-user-email').value`)) === emailAlfa);
const alfaEditado = `Rsteste Alfa Editado ${marca}`;
await b.preencher('ed-user-nome', alfaEditado);
await b.preencher('ed-user-telefone', '51997022905');
confere('a máscara de telefone', (await b.js(`document.getElementById('ed-user-telefone').value`)) === '(51) 99702-2905');
await selecionar('ed-user-papel', 'suporte');
await clicaId('salvar-usuario');
confere('salvar: aviso de sucesso', await okDialogo('Dados do usuário atualizados'), await texto());
const depoisEdicao = (await usuariosDe(G)).find((u) => u.email === emailAlfa);
confere('a API guardou nome, papel e telefone', depoisEdicao?.nome === alfaEditado && depoisEdicao?.role === 'suporte' && String(depoisEdicao?.telefone).replace(/\D/g, '') === '51997022905', depoisEdicao);
confere('a lista mostra o nome novo e o selo de papel', await aguardar(async () => (await b.js(`!!(${linha(alfaEditado)})`)) === true));

// ---- Convidar (validação, prévia, envio, duplicado)
await clicaId('convidar');
confere('abre a folha de convite', await b.esperar(`!!document.getElementById('convite-papel')`));
await clicaId('convite-avancar');
confere('convite vazio: pede nome e e-mail', await b.esperar(`document.body.innerText.includes('Preencha nome e e-mail.')`), await texto());
const emailConv = `rsteste-conv-${marca}@exemplo.invalid`;
await selecionar('convite-papel', 'operador');
await b.preencher('convite-nome', `Rsteste Convidado ${marca}`);
await b.preencher('convite-email', emailConv);
await b.js(`document.getElementById('form-convidar').requestSubmit()`);
confere('a prévia do e-mail mostra o convite e o botão de definir a senha', await b.esperar(`!!document.getElementById('convite-previa')`) && (await b.js(`document.getElementById('convite-previa').srcdoc.includes('Definir minha senha') && document.getElementById('convite-previa').srcdoc.includes(${JSON.stringify(emailConv)})`)) === true, await b.js(`document.getElementById('convite-previa')?.srcdoc?.slice(0, 300)`));
await clicaId('convite-enviar');
const saiu = await b.esperar(`!!document.getElementById('link-manual') || document.body.innerText.includes('Convite enviado')`, 10000);
confere('o convite é enviado (e-mail ou link manual quando o envio falha)', saiu, await texto());
if (await b.js(`!!document.getElementById('link-manual')`)) {
    confere('o link manual traz o passe de definir a senha', ((await b.js(`document.getElementById('link-manual').value`)) as string).includes('/setup-password?token='));
    await clicaId('link-manual-ok');
} else await clicaId('dialogo-ok');
const convidado = (await usuariosDe(G)).find((u) => u.email === emailConv);
confere('a API criou o convidado com o papel escolhido', convidado?.role === 'operador', convidado);
confere('a lista recarrega com o convidado', await aguardar(async () => (await b.js(`!!(${linha(`Rsteste Convidado ${marca}`)})`)) === true));
await clicaId('convidar');
await b.esperar(`!!document.getElementById('convite-nome')`);
await b.preencher('convite-nome', 'Outro Nome');
await b.preencher('convite-email', emailConv);
await b.js(`document.getElementById('form-convidar').requestSubmit()`);
await b.esperar(`!!document.getElementById('convite-enviar')`);
await clicaId('convite-enviar');
confere('e-mail repetido: mensagem de erro e volta ao formulário', await b.esperar(`document.body.innerText.includes('já está cadastrado') && !!document.getElementById('convite-nome')`, 8000), await texto());
await fecharFolha();

// ---- Resetar senha (link manual) e reiniciar o 2FA
await clica(beta, '.resetar-senha');
confere('resetar senha pede confirmação', await b.esperar(`document.body.innerText.includes('Resetar senha do usuário')`));
await clicaId('dialogo-ok');
const reset = await b.esperar(`!!document.getElementById('link-manual') || document.body.innerText.includes('Um link para definição de senha')`, 10000);
confere('o reset gera o link (ou envia o e-mail)', reset, await texto());
if (await b.js(`!!document.getElementById('link-manual')`)) {
    confere('o link do reset traz o passe', ((await b.js(`document.getElementById('link-manual').value`)) as string).includes('/setup-password?token='));
    await clicaId('copiar-link-manual');
    await clicaId('link-manual-ok');
} else await clicaId('dialogo-ok');
sql(`insert into usuarios_2fa (usuario_id, ativo, obrigatorio, secret_cifrado) values (${uBeta.id}, true, true, 'x') on conflict (usuario_id) do update set ativo = true`);
await pagina(G);
confere('com 2FA ativo, a linha mostra o selo e o botão de reiniciar', (await b.js(`!!(${linha(beta)})?.querySelector('[data-2fa=ativo]') && !!(${linha(beta)})?.querySelector('.reiniciar-2fa')`)) === true);
await clica(beta, '.reiniciar-2fa');
confere('reiniciar o 2FA pede confirmação', await b.esperar(`document.body.innerText.includes('Reiniciar o 2FA?')`));
await clicaId('dialogo-ok');
confere('aviso de 2FA reiniciado', await okDialogo('2FA reiniciado'), await texto());
confere('no banco o autenticador foi descartado', await aguardar(() => sql(`select count(*) from usuarios_2fa where usuario_id = ${uBeta.id} and ativo`) === '0'));

// ---- Remover
await clica(beta, '.remover-usuario');
confere('remover pede confirmação', await b.esperar(`document.body.innerText.includes('Remover usuário?') && document.body.innerText.includes('irreversível')`));
await clicaId('dialogo-ok');
confere('aviso de usuário removido', await okDialogo('Usuário removido com sucesso'));
confere('a API não tem mais o usuário e a linha sumiu', await aguardar(async () => !(await usuariosDe(G)).some((u) => u.email === emailBeta) && (await b.js(`!(${linha(beta)})`)) === true));

// ---- Operador por CPF (app 2) e a ficha de acesso
const cpf = cpfDe(String(marca).replace(/\D/g, '').padStart(9, '3').slice(-9).replace(/^(\d)\1{8}$/, '123456789'));
sql(`update aplicativos set aparelho_confiavel = true, webauthn_rp_id = 'exemplo.invalid', platform_url = 'https://app.exemplo.invalid' where id = ${C}`);
await pagina(C);
await clicaId('convidar');
confere('app com operador por CPF abre já em "Operador (só o CPF)"', await b.esperar(`!!document.getElementById('convite-cpf')`));
await b.preencher('convite-cpf', '11111111111');
confere('a máscara de CPF', (await b.js(`document.getElementById('convite-cpf').value`)) === '111.111.111-11');
await b.js(`document.getElementById('form-convidar').requestSubmit()`);
confere('CPF inválido é recusado', await b.esperar(`document.body.innerText.includes('CPF inválido')`), await texto());
await b.preencher('convite-cpf', cpf);
await b.js(`document.getElementById('form-convidar').requestSubmit()`);
confere('CPF válido cria o operador', await okDialogo('criado. Entra com CPF + CPF'), await texto());
const operador = (await usuariosDe(C)).find((u) => u.email === cpf);
confere('a API tem a conta do operador com o CPF e o papel operador', operador?.role === 'operador', operador);
const ap = (tipo: string, nome: string) => sql(`insert into usuarios_aparelho (usuario_id, app_id, aparelho_id, aparelho_nome, ip, tipo) values (${operador.id}, ${C}, 'rsteste-${tipo}-${marca}', '${nome}', '10.9.9.9', '${tipo}') on conflict do nothing`);
sql(`insert into login_aparelhos (app_id, usuario_id, conta, evento, aparelho_nome, ip, tipo) values (${C}, ${operador.id}, '${cpf}', 'entrou', 'Chrome Teste ${marca}', '10.9.9.9', 'computador')`);
ap('celular', `iPhone Teste ${marca}`);
await pagina(C);
confere('a linha mostra o aparelho preso', await aguardar(async () => ((await b.js(`(${linha(cpf.slice(0, 3))})?.querySelector('.onde')?.innerText`)) ?? '').includes(`iPhone Teste ${marca}`)), await texto());
await clica(cpf.slice(0, 3), '.nome-btn');
confere('a folha de ações lista o dispositivo', await b.esperar(`!!document.querySelector('.dispositivo')`), await texto());
await clicaId('acao-acesso');
confere('abre a ficha de acesso com as vagas do CPF', await b.esperar(`!!document.getElementById('ficha-acesso') && !!document.querySelector('[data-vaga=celular]') && !!document.querySelector('[data-vaga=computador]')`), await texto());
confere('o celular aparece conectado e o computador com a vaga livre', await b.esperar(`document.querySelector('[data-vaga=celular]').innerText.includes('Conectado') && document.querySelector('[data-vaga=computador]').innerText.includes('vaga livre')`), await texto());
confere('o histórico traz o login de teste', await b.esperar(`document.getElementById('secao-historico').innerText.includes('Entrou') && document.getElementById('secao-historico').innerText.includes('Chrome Teste')`), await texto());
await b.js(`document.querySelector('.liberar-vaga').click()`);
confere('liberar a vaga pede confirmação', await b.esperar(`document.body.innerText.includes('Liberar o celular de')`));
await clicaId('dialogo-ok');
confere('a vaga é liberada no banco e na ficha', await aguardar(() => sql(`select count(*) from usuarios_aparelho where usuario_id = ${operador.id}`) === '0') && await b.esperar(`document.querySelector('[data-vaga=celular]').innerText.includes('vaga livre')`), await texto());
sql(`insert into aparelhos_liberados (usuario_id, app_id, aparelho_id, aparelho_nome, tipo, liberado_por) values (${operador.id}, ${C}, 'rsteste-lib-${marca}', 'Celular Liberado ${marca}', 'celular', 'teste')`);
await fecharFolha();
await clica(cpf.slice(0, 3), '.nome-btn');
await clicaId('acao-acesso');
confere('aparelho liberado por admin aparece na ficha', await b.esperar(`!!document.getElementById('secao-liberados') && document.getElementById('secao-liberados').innerText.includes('Celular Liberado')`), await texto());
await b.js(`document.querySelector('.remover-liberado').click()`);
await b.esperar(`document.body.innerText.includes('Remover “Celular Liberado')`);
await clicaId('dialogo-ok');
confere('remover o liberado marca a remoção no banco', await aguardar(() => sql(`select count(*) from aparelhos_liberados where usuario_id = ${operador.id} and removido_em is not null`) === '1'));
confere('a ficha oferece vincular o celular (biometria)', await b.esperar(`!!document.getElementById('vincular-dispositivo')`), await texto());
await clicaId('vincular-dispositivo');
confere('gera o link de ativação, mostrado uma vez', await b.esperar(`!!document.getElementById('link-ativacao') && document.getElementById('link-ativacao').innerText.startsWith('http')`), await texto());
confere('o convite do vínculo existe no banco', sql(`select count(*) from convites_aparelho where usuario_id = ${operador.id} and cancelado_em is null and usado_em is null`) === '1');
await clicaId('cancelar-link');
confere('cancelar o link cancela no banco', await aguardar(() => sql(`select count(*) from convites_aparelho where usuario_id = ${operador.id} and cancelado_em is null and usado_em is null`) === '0'));
await fecharFolha();
await b.js(`document.querySelector('.folha [aria-label=Fechar]')?.click()`);

// ---- Pedidos de liberação e lista negra (app 2, que usa o login do hub)
sql(`insert into liberacoes_aparelho (id, usuario_id, app_id, aparelho_id, aparelho_nome, tipo, ip, expira_em) values (gen_random_uuid(), ${operador.id}, ${C}, 'rsteste-ped-${marca}', 'Pedido Teste ${marca}', 'celular', '10.8.8.8', now() + interval '1 hour')`);
sql(`insert into login_bloqueios (app_id, tipo, alvo, origem, tentativas, bloqueado_em) values (${C}, 'ip', '203.0.113.${(Number(marca) % 200) + 20}', 'senha', 3, now())`);
await pagina(C);
confere('o pedido de liberação aparece no painel', await b.esperar(`!!document.getElementById('painel-liberacoes') && document.getElementById('painel-liberacoes').innerText.includes('Pedido Teste')`, 8000), await texto());
await b.js(`document.querySelector('.liberar-pedido').click()`);
await clicaId('dialogo-ok');
confere('liberar o pedido grava a aprovação', await aguardar(() => sql(`select count(*) from liberacoes_aparelho where usuario_id = ${operador.id} and aprovado_em is not null`) === '1'));
confere('o bloqueio aparece na lista negra', await b.esperar(`document.getElementById('painel-bloqueios').innerText.includes('203.0.113.') && document.getElementById('n-bloqueados').innerText.startsWith('1')`, 8000), await texto());
await b.js(`document.querySelector('.liberar-bloqueio').click()`);
confere('liberar o bloqueio pede confirmação', await b.esperar(`document.body.innerText.includes('A pessoa volta a poder tentar entrar')`));
await clicaId('dialogo-ok');
confere('o bloqueio é liberado no banco', await aguardar(() => sql(`select count(*) from login_bloqueios where app_id = ${C} and liberado_em is not null`) === '1'));
confere('o liberado ganha o botão Excluir', await b.esperar(`!!document.querySelector('.excluir-bloqueio')`));
await b.js(`document.querySelector('.excluir-bloqueio').click()`);
await clicaId('dialogo-ok');
confere('excluir apaga a linha do banco', await aguardar(() => sql(`select count(*) from login_bloqueios where app_id = ${C}`) === '0'));

// ---- Código de artista (app com login por código)
sql(`update aplicativos set login_por_codigo = true where id = ${G}`);
const gama = `Rsteste Gama ${marca}`;
await criar(G, gama, `rsteste-gama-${marca}@exemplo.invalid`);
await pagina(G);
confere('app com código: a linha mostra o código AW-', await aguardar(async () => ((await b.js(`(${linha(gama)})?.querySelector('.codigo-linha')?.innerText`)) ?? '').startsWith('AW-')), await texto());
// Desenho da linha: nome, e-mail, último login e código um embaixo do outro (em 23/12/2026 o botão base virou flex e os punha lado a lado), selos na mesma altura.
for (const [w, h] of [[1440, 900], [1000, 900], [390, 844]] as const) {
    await b.cmd('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: w < 900 });
    const d = (await b.js(`(() => { const r = ${linha(gama)}; const t = [...r.querySelectorAll('.nome-btn > *')].map((e) => e.getBoundingClientRect()); const s = [...r.querySelectorAll('.selos > .selo')].map((e) => e.getBoundingClientRect().top); return { empilhado: t.length >= 4 && t.every((x, i) => i === 0 || x.top >= t[i - 1].bottom - 2), selos: Math.max(...s) - Math.min(...s), altura: r.offsetHeight, sobra: document.documentElement.scrollWidth - innerWidth }; })()`)) as any;
    confere(`linha do usuário em ${w} px: textos empilhados, selos alinhados, sem rolagem lateral`, d?.empilhado === true && d.selos < 2 && d.altura < 300 && d.sobra <= 0, d);
}
await b.cmd('Emulation.clearDeviceMetricsOverride');
await clica(gama, '.nome-btn');
await clicaId('acao-acesso');
confere('a ficha mostra o código de artista', await b.esperar(`(document.getElementById('codigo-artista')?.innerText ?? '').startsWith('AW-')`), await texto());
await clicaId('codigo-revogar');
confere('revogar o código', await b.esperar(`document.getElementById('codigo-msg')?.innerText === 'Código revogado.' && !!document.getElementById('codigo-gerar')`) && sql(`select count(*) from codigos_acesso where usuario_id = (select id from usuarios where email = 'rsteste-gama-${marca}@exemplo.invalid') and revogado_em is null`) === '0', await texto());
await clicaId('codigo-gerar');
confere('gerar um código novo', await b.esperar(`(document.getElementById('codigo-artista')?.innerText ?? '').startsWith('AW-')`) && sql(`select count(*) from codigos_acesso where usuario_id = (select id from usuarios where email = 'rsteste-gama-${marca}@exemplo.invalid') and revogado_em is null`) === '1', await texto());
sql(`update aplicativos set login_por_codigo = false where id = ${G}`);

// ---- App que só recebe convite (não usa o login do hub)
sql(`update aplicativos set usa_login_hub = false where id = ${semHub.id}`);
await pagina(semHub.id);
confere('app sem login do hub: aviso e sem lista negra', await b.esperar(`!!document.getElementById('aviso-sem-hub')`) && (await b.js(`!document.getElementById('painel-bloqueios')`)) === true, await texto());
sql(`update aplicativos set usa_login_hub = true where id = ${semHub.id}`);

// ---- Limpeza
for (const u of await usuariosDe(G)) if (String(u.email).startsWith('rsteste-')) await api('DELETE', `/admin/users/${u.id}`);
for (const u of await usuariosDe(C)) if (u.email === cpf) await api('DELETE', `/admin/users/${u.id}`);
confere('os usuários de teste foram apagados', !(await usuariosDe(G)).some((u) => String(u.email).startsWith('rsteste-')));
b.fechar();
console.log(JSON.stringify(resultados));
