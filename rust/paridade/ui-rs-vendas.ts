/**
 * Página /apps/:id/vendas da tela em Rust, no Chrome (DevTools), contra o ambiente de TESTE: resumo, preço, afiliados (criar, editar, desativar, apagar,
 * apagar com indicação, pagar comissão), assinantes (filtro, reenviar, cancelar) e a conferência. O Mercado Pago NÃO existe no ambiente de teste (sem token):
 * cancelar e conferir provam o pedido e a mensagem de erro da API, não o cancelamento no Mercado Pago (isso está em venda-mp.ts, contra o Mercado Pago de mentira).
 *
 *   node --experimental-strip-types ui-rs-vendas.ts <porta DevTools> <endereço da tela> <chave master> <marca>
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
    const r = await fetch(`${tela}/api${caminho}`, { method: metodo, headers: { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': `10.250.9.${ipn++ % 250}` }, body: corpo === undefined ? undefined : JSON.stringify(corpo) });
    const t = await r.text();
    let j: any = null; try { j = JSON.parse(t); } catch { /* sem corpo */ }
    return { status: r.status, corpo: j };
};

const apps = await semear(tela, chave);
const venda = apps.find((a) => a.id === 4) ?? apps[3];
const V = venda.id;
sql(`UPDATE aplicativos SET platform_url = 'https://vendas-${marca}.exemplo.invalid/' WHERE id = ${V}`);
// Começa sem preço, afiliado nem assinatura (o roteiro pode rodar de novo no mesmo ambiente).
sql(`DELETE FROM assinaturas WHERE app_id = ${V}`);
sql(`DELETE FROM afiliados WHERE app_id = ${V}`);
sql(`DELETE FROM planos_app WHERE app_id = ${V}`);
const base = `https://vendas-${marca}.exemplo.invalid`;

const b = await abrir(portaCdp);
const clicaId = (id: string) => b.js(`(() => { const x = document.getElementById(${JSON.stringify(id)}); if (!x) return false; x.click(); return true; })()`);
const texto = () => b.js('document.body.innerText') as Promise<string>;
const tem = (t: string) => b.esperar(`document.body.innerText.includes(${JSON.stringify(t)})`);
const aguardar = async (f: () => boolean | Promise<boolean>, ms = 6000) => { const fim = Date.now() + ms; while (Date.now() < fim) { if (await f()) return true; await new Promise((r) => setTimeout(r, 200)); } return false; };
const selecionar = (id: string, v: string) => b.js(`(() => { const e = document.getElementById(${JSON.stringify(id)}); e.value = ${JSON.stringify(v)}; e.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
const marcar = (id: string, v: boolean) => b.js(`(() => { const e = document.getElementById(${JSON.stringify(id)}); if (e.checked !== ${v}) e.click(); return true; })()`);
const pagina = async () => { await b.ir(`${tela}/apps/${V}/vendas`); await b.esperar(`!!document.getElementById('salvar-plano')`, 12000); };
const aviso = () => b.js(`document.getElementById('vendas-aviso')?.innerText ?? ''`) as Promise<string>;
const erro = () => b.js(`document.getElementById('vendas-erro')?.innerText ?? ''`) as Promise<string>;
const inner = (sel: string) => b.js(`document.querySelector(${JSON.stringify(sel)})?.innerText ?? ''`) as Promise<string>;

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

// O painel liga à página de vendas do app 4.
confere('o painel mostra o botão Vendas do app 4', await b.esperar(`!!document.querySelector('a[href="/apps/${V}/vendas"]')`), await texto());
await b.js(`document.querySelector('a[href="/apps/${V}/vendas"]').click()`);
confere('o botão Vendas abre /apps/:id/vendas', await b.esperar(`location.pathname === '/apps/${V}/vendas' && !!document.getElementById('salvar-plano')`, 12000), await b.js('location.href'));

// Sem sessão volta à entrada.
const tokenSalvo = await b.js(`localStorage.getItem('loginhub.rs.token')`);
await b.js(`localStorage.removeItem('loginhub.rs.token')`);
await b.ir(`${tela}/apps/${V}/vendas`);
confere('sem sessão, /apps/:id/vendas manda à entrada', await b.esperar(`location.pathname === '/login'`), await b.js('location.href'));
await b.js(`localStorage.setItem('loginhub.rs.token', ${JSON.stringify(tokenSalvo)})`);

// ---- Sem preço
await pagina();
confere('o título mostra o nome do app', (await inner('#titulo-vendas')) === venda.nome, await inner('#titulo-vendas'));
confere('sem plano: aviso "Sem preço salvo" e resumo zerado', (await inner('#sem-preco')).includes('Sem preço salvo') && (await inner('#res-assinantes')) === '0' && (await inner('#res-receita')) === 'R$ 0,00', await texto());
confere('sem afiliados nem assinantes: os dois vazios aparecem', (await inner('#sem-afiliados')).includes('Nenhum afiliado') && (await inner('#sem-assinantes')).includes('Nenhum assinante ativo'));
confere('o link da página de venda não tem barra dupla', (await inner('#link-pagina')) === `${base}/assine`, await inner('#link-pagina'));
confere('o botão Salvar fica desligado sem preço', (await b.js(`document.getElementById('salvar-plano').disabled`)) === true);

// ---- Preço
await b.preencher('preco', '49,90');
await b.preencher('comissao-padrao', '7,5');
await clicaId('salvar-plano');
confere('salvar o preço: aviso de sucesso', await tem('Preço salvo.'), await texto());
const plano = sql(`SELECT valor::text || '|' || comissao_padrao_pct::text || '|' || ativo::text FROM planos_app WHERE app_id = ${V}`);
confere('o banco guardou 49,90 / 7,50 / à venda', plano === '49.90|7.50|true', plano);
confere('o formulário recarrega o preço salvo', await aguardar(async () => (await b.js(`document.getElementById('preco').value`)) === '49,90' && (await b.js(`document.getElementById('comissao-padrao').value`)) === '7,5'), await b.js(`document.getElementById('preco').value`));
confere('o aviso de "sem preço" some', !(await b.js(`!!document.getElementById('sem-preco')`)));
await marcar('a-venda', false);
await clicaId('salvar-plano');
confere('tirar da venda grava ativo=false', await aguardar(() => sql(`SELECT ativo::text FROM planos_app WHERE app_id = ${V}`) === 'false'));
await marcar('a-venda', true);
await clicaId('salvar-plano');
confere('voltar à venda grava ativo=true', await aguardar(() => sql(`SELECT ativo::text FROM planos_app WHERE app_id = ${V}`) === 'true'));
await b.preencher('preco', '1234,5');
await clicaId('salvar-plano');
confere('preço com milhar volta formatado (1.234,50)', await aguardar(async () => (await b.js(`document.getElementById('preco').value`)) === '1.234,50'), await b.js(`document.getElementById('preco').value`));
await b.preencher('preco', '49,90');
await clicaId('salvar-plano');
await aguardar(() => sql(`SELECT valor::text FROM planos_app WHERE app_id = ${V}`) === '49.90');

// ---- Afiliados
await clicaId('novo-afiliado');
confere('abre a folha Novo afiliado', await b.esperar(`!!document.getElementById('af-nome')`) && (await tem('Novo afiliado')));
confere('a dica do link usa a platform_url e o código padrão', (await inner('#af-dica')).startsWith(`${base}/assine?ref=codigo`), await inner('#af-dica'));
confere('sem nome o botão Salvar fica desligado', (await b.js(`document.getElementById('salvar-afiliado').disabled`)) === true);
const nomeAf = `Rsteste Afiliado ${marca}`, codAf = `rs${marca}`.slice(0, 20);
await b.preencher('af-nome', nomeAf);
await b.preencher('af-email', `rsteste-af-${marca}@exemplo.invalid`);
await b.preencher('af-pix', 'pix-chave-teste');
await b.preencher('af-codigo', codAf);
confere('a dica acompanha o código', (await inner('#af-dica')).includes(`ref=${codAf}`), await inner('#af-dica'));
confere('o campo de comissão sugere a padrão', (await b.js(`document.getElementById('af-comissao').placeholder`)) === 'padrão: 7,5');
await clicaId('salvar-afiliado');
const linhaAf = `[...document.querySelectorAll('.afiliado')].find((r) => r.innerText.includes(${JSON.stringify(nomeAf)}))`;
confere('o afiliado aparece na lista e a folha fecha', await b.esperar(`!!(${linhaAf}) && !document.getElementById('af-nome')`), await texto());
const afiliado = (await api('GET', `/admin/apps/${V}/vendas`)).corpo.afiliados.find((a: any) => a.nome === nomeAf);
confere('a API tem o afiliado com a comissão em branco (padrão)', afiliado && afiliado.comissao_pct === null && afiliado.codigo === codAf && afiliado.chave_pix === 'pix-chave-teste', afiliado);
confere('a linha mostra Ativo, 7,5% (padrão), e-mail e Pix', await b.js(`(() => { const t = (${linhaAf}).innerText; return t.includes('Ativo') && t.includes('7,5% (padrão)') && t.includes('Pix: pix-chave-teste') && t.includes('rsteste-af-'); })()`), await texto());
confere('o link do afiliado é mostrado', await b.js(`(${linhaAf}).querySelector('.link-afiliado').innerText.includes(${JSON.stringify(`/assine?ref=${codAf}`)})`));
await b.js(`(${linhaAf}).querySelector('.copiar-link').click()`);
confere('copiar o link do afiliado não quebra a tela', await aguardar(async () => (await b.js(`!!(${linhaAf})`)) === true));

// Editar: comissão própria e desativar.
await b.js(`(${linhaAf}).querySelector('.editar-afiliado').click()`);
confere('Editar abre a folha com os dados', await b.esperar(`!!document.getElementById('af-nome')`) && (await b.js(`document.getElementById('af-nome').value`)) === nomeAf && (await b.js(`document.getElementById('af-codigo').value`)) === codAf && (await tem('Editar afiliado')));
await b.preencher('af-comissao', '10');
await marcar('af-ativo', false);
await clicaId('salvar-afiliado');
await b.esperar(`!document.getElementById('af-nome')`);
const editado = (await api('GET', `/admin/apps/${V}/vendas`)).corpo.afiliados.find((a: any) => a.nome === nomeAf);
confere('a API guardou comissão 10 e desativado', Number(editado?.comissao_pct) === 10 && editado?.ativo === false, editado);
confere('a linha mostra Desativado e 10%', await aguardar(async () => (await b.js(`(() => { const t = (${linhaAf}).innerText; return t.includes('Desativado') && t.includes('10%') && !t.includes('(padrão)'); })()`)) === true), await texto());

// Pagar comissão: dois pagamentos com comissão em aberto.
const idAf = afiliado.id;
const idsAss: number[] = [];
const novaAss = (nome: string, email: string, status: string, extra = '') => Number(sql(`INSERT INTO assinaturas (app_id, nome, email, valor, status, ref, ativada_em, proxima_cobranca, afiliado_id ${extra ? ', ' + extra.split('=')[0] : ''}) VALUES (${V}, '${nome}', '${email}', 49.90, '${status}', 'rs-${marca}-' || gen_random_uuid(), now() - interval '40 days', now() + interval '10 days', ${idAf} ${extra ? ', ' + extra.split('=')[1] : ''}) RETURNING id`).split('\n')[0]);
const assA = novaAss(`Rsteste Assinante A ${marca}`, `rsteste-a-${marca}@exemplo.invalid`, 'ativa');
idsAss.push(assA);
sql(`INSERT INTO assinatura_pagamentos (assinatura_id, mp_payment_id, valor, status, pago_em, afiliado_id, comissao_pct, comissao_valor) VALUES (${assA}, 'rs-${marca}-1', 49.90, 'approved', now(), ${idAf}, 7.5, 3.50), (${assA}, 'rs-${marca}-2', 49.90, 'approved', now(), ${idAf}, 7.5, 3.50)`);
await pagina();
confere('o botão Pagar mostra o total em aberto (R$ 7,00)', await b.esperar(`!![...document.querySelectorAll('.pagar-afiliado')].find((x) => x.innerText === 'Pagar R$ 7,00')`), await texto());
confere('o resumo mostra comissão a pagar R$ 7,00 e total recebido R$ 99,80', (await inner('#res-comissao')) === 'R$ 7,00' && (await inner('#res-total')) === 'R$ 99,80', `${await inner('#res-comissao')} | ${await inner('#res-total')}`);
await b.js(`document.querySelector('.pagar-afiliado').click()`);
confere('Pagar pede confirmação com nome e valor', await tem('Registrar pagamento da comissão') && await tem(`${nomeAf} · R$ 7,00`), await texto());
await clicaId('dialogo-cancelar');
confere('cancelar a confirmação não paga nada', sql(`SELECT count(*) FROM assinatura_pagamentos WHERE afiliado_id = ${idAf} AND comissao_paga_em IS NOT NULL`) === '0');
await b.js(`document.querySelector('.pagar-afiliado').click()`);
await b.esperar(`!!document.getElementById('dialogo-ok')`);
await clicaId('dialogo-ok');
confere('confirmar: aviso com o total pago', await tem(`R$ 7,00 de comissão de ${nomeAf} marcados como pagos.`), await texto());
confere('o banco marcou as duas comissões como pagas', sql(`SELECT count(*) FROM assinatura_pagamentos WHERE afiliado_id = ${idAf} AND comissao_paga_em IS NOT NULL`) === '2');
confere('o botão Pagar some e a comissão a pagar zera', await aguardar(async () => (await b.js(`!document.querySelector('.pagar-afiliado')`)) === true && (await inner('#res-comissao')) === 'R$ 0,00'), await texto());

// ---- Apagar afiliado com indicação (a API recusa) e sem indicação.
await b.js(`(${linhaAf}).querySelector('.apagar-afiliado').click()`);
confere('Apagar pede confirmação', await tem('Só é possível apagar afiliado sem nenhuma indicação'), await texto());
await clicaId('dialogo-ok');
confere('com indicação a API recusa e a tela mostra o motivo', await aguardar(async () => (await erro()).length > 0), await erro());
confere('o afiliado continua no banco', sql(`SELECT count(*) FROM afiliados WHERE id = ${idAf}`) === '1');
const sem = (await api('POST', `/admin/apps/${V}/afiliados`, { nome: `Rsteste Sem Venda ${marca}`, codigo: `sv${marca}`.slice(0, 20) }));
confere('semente: afiliado sem indicação criado pela API', sem.status < 300, sem);
await pagina();
const linhaSem = `[...document.querySelectorAll('.afiliado')].find((r) => r.innerText.includes('Sem Venda'))`;
await b.js(`(${linhaSem}).querySelector('.apagar-afiliado').click()`);
await b.esperar(`!!document.getElementById('dialogo-ok')`);
await clicaId('dialogo-ok');
confere('sem indicação: apaga e some da lista', await b.esperar(`!(${linhaSem})`), await texto());
confere('o banco não tem mais o afiliado', sql(`SELECT count(*) FROM afiliados WHERE nome LIKE 'Rsteste Sem Venda ${marca}'`) === '0');

// ---- Assinantes
const emailUsr = `rsteste-b-${marca}@exemplo.invalid`;
const uid = (await api('POST', '/admin/users', { app_id: String(V), nome: `Rsteste Assinante B ${marca}`, email: emailUsr, role: 'user' })).corpo;
const uB = (await api('GET', `/admin/apps/${V}/users`)).corpo.find((u: any) => u.email === emailUsr);
const assB = Number(sql(`INSERT INTO assinaturas (app_id, usuario_id, nome, email, valor, status, ref, mp_preapproval_id, ativada_em, proxima_cobranca) VALUES (${V}, ${uB?.id ?? 'NULL'}, 'Rsteste Assinante B ${marca}', '${emailUsr}', 25.00, 'ativa', 'rs-${marca}-' || gen_random_uuid(), 'PRE-RS-${marca}', now() - interval '5 days', now() + interval '25 days') RETURNING id`).split('\n')[0]);
const assC = Number(sql(`INSERT INTO assinaturas (app_id, nome, email, valor, status, ref, ativada_em, cancelada_em) VALUES (${V}, 'Rsteste Assinante C ${marca}', 'rsteste-c-${marca}@exemplo.invalid', 49.90, 'cancelada', 'rs-${marca}-' || gen_random_uuid(), now() - interval '90 days', now() - interval '20 days') RETURNING id`).split('\n')[0]);
void uid; void idsAss;
await pagina();
const linhaAss = (n: string) => `[...document.querySelectorAll('.assinatura')].find((r) => r.innerText.includes(${JSON.stringify(`Assinante ${n} ${marca}`)}))`;
confere('filtro Ativos: A e B aparecem, C (cancelada) não', await b.esperar(`!!(${linhaAss('A')}) && !!(${linhaAss('B')}) && !(${linhaAss('C')})`), await texto());
await selecionar('filtro-assinantes', 'todas');
confere('filtro Todos: C aparece com "cancelada em"', await b.esperar(`!!(${linhaAss('C')}) && (${linhaAss('C')}).innerText.includes('Cancelada') && (${linhaAss('C')}).innerText.includes('cancelada em')`), await texto());
confere('a assinatura cancelada não tem Reenviar nem Cancelar', await b.js(`!(${linhaAss('C')}).querySelector('.reenviar') && !(${linhaAss('C')}).querySelector('.cancelar-assinatura')`));
await selecionar('filtro-assinantes', 'ativas');
confere('a linha do assinante A mostra valor, "via afiliado" e próxima cobrança', await b.js(`(() => { const t = (${linhaAss('A')}).innerText; return t.includes('R$ 49,90/mês') && t.includes('via ${nomeAf}') && t.includes('próxima cobrança') && t.includes('Ativa'); })()`), await b.js(`(${linhaAss('A')}).innerText`));
confere('a linha do assinante A conta as 2 mensalidades pagas (R$ 99,80)', await b.js(`(${linhaAss('A')}).innerText.includes('2 mensalidades pagas (R$ 99,80)')`), await b.js(`(${linhaAss('A')}).innerText`));
const resumoApi = (await api('GET', `/admin/apps/${V}/vendas`)).corpo.resumo;
confere('o resumo bate com o da API (2 ativos, R$ 74,90 por mês)', Number(resumoApi.assinantes_ativos) === 2 && (await inner('#res-assinantes')) === '2' && (await inner('#res-receita')) === 'R$ 74,90', `${JSON.stringify(resumoApi)} | ${await inner('#res-assinantes')} | ${await inner('#res-receita')}`);

// Reenviar acesso: sai o e-mail (aviso) ou o hub explica que não saiu.
await b.js(`(${linhaAss('B')}).querySelector('.reenviar').click()`);
confere('Reenviar acesso mostra aviso de envio ou o erro do SMTP', await aguardar(async () => (await aviso()).includes(`E-mail de acesso reenviado para ${emailUsr}`) || (await erro()).length > 0), `${await aviso()} | ${await erro()}`);
// Cancelar: pede confirmação; o Mercado Pago não existe no teste, então a API responde com erro e a assinatura segue ativa.
await b.js(`(${linhaAss('B')}).querySelector('.cancelar-assinatura').click()`);
confere('Cancelar assinatura pede confirmação com o nome', await tem('Cancelar assinatura') && await tem(`Rsteste Assinante B ${marca}`) && await tem('O Mercado Pago para de cobrar'), await texto());
await clicaId('dialogo-cancelar');
confere('desistir não altera a assinatura', sql(`SELECT status FROM assinaturas WHERE id = ${assB}`) === 'ativa');
await b.js(`(${linhaAss('B')}).querySelector('.cancelar-assinatura').click()`);
await b.esperar(`!!document.getElementById('dialogo-ok')`);
await clicaId('dialogo-ok');
confere('sem Mercado Pago a API recusa e a tela mostra o erro, sem cancelar', await aguardar(async () => (await erro()).length > 0) && sql(`SELECT status FROM assinaturas WHERE id = ${assB}`) === 'ativa', await erro());
const pedido = await api('POST', `/admin/assinaturas/${assB}/cancelar`);
confere('(controle) a API de teste responde erro de Mercado Pago indisponível', pedido.status >= 400, pedido);
void assC;

// ---- Conferir
await clicaId('conferir');
confere('Conferir no Mercado Pago responde com aviso ou erro da API', await aguardar(async () => (await aviso()).includes('Assinaturas conferidas') || (await erro()).length > 0), `${await aviso()} | ${await erro()}`);

// ---- Limpeza dos dados de teste desta execução
sql(`DELETE FROM assinaturas WHERE app_id = ${V} AND ref LIKE 'rs-${marca}-%'`);
sql(`DELETE FROM afiliados WHERE app_id = ${V} AND nome LIKE 'Rsteste%${marca}'`);
await api('DELETE', `/admin/users/${uB?.id}`);
sql(`DELETE FROM planos_app WHERE app_id = ${V}`);

console.log(JSON.stringify(resultados));
process.exit(0);
