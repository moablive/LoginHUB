import { semear } from './semente.ts';
/**
 * Teste da tela do LoginHUB em Rust num Chrome de verdade (o do Mac, sem janela), dirigido pelo protocolo DevTools.
 * Cobre: a tela monta, senha errada mostra a mensagem da API, a chave master entra, o painel lista os apps e "Sair" volta à entrada.
 *
 *   node --experimental-strip-types ui-rs.ts <porta do DevTools> <endereço da tela> <chave master>
 */
const [portaCdp, tela, chave] = process.argv.slice(2) as [string, string, string];

type Resp = { id: number; result?: any; error?: any };
const alvo = (await (await fetch(`http://127.0.0.1:${portaCdp}/json/new?about:blank`, { method: 'PUT' })).json()) as { webSocketDebuggerUrl: string };
const ws = new WebSocket(alvo.webSocketDebuggerUrl);
await new Promise<void>((ok, falha) => { ws.onopen = () => ok(); ws.onerror = () => falha(new Error('sem DevTools')); });
let n = 0;
const pend = new Map<number, (r: Resp) => void>();
ws.onmessage = (m) => { const r = JSON.parse(String(m.data)) as Resp; pend.get(r.id)?.(r); };
const cmd = (method: string, params: object = {}) => new Promise<any>((ok) => { const id = ++n; pend.set(id, (r) => ok(r.result ?? r.error)); ws.send(JSON.stringify({ id, method, params })); });
const js = async (expr: string) => (await cmd('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true })).result?.value;
const esperar = async (expr: string, ms = 8000) => { const fim = Date.now() + ms; while (Date.now() < fim) { if (await js(expr)) return true; await new Promise((r) => setTimeout(r, 150)); } return false; };

await semear(tela, chave);
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
const preencher = (id: string, valor: string) => js(`(() => { const e = document.getElementById(${JSON.stringify(id)}); e.value = ${JSON.stringify(valor)}; e.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);

await cmd('Page.enable');
await cmd('Page.navigate', { url: `${tela}/login` });
confere('a tela monta (WebAssembly) e mostra o formulário', await esperar(`!!document.getElementById('email') && !!document.getElementById('senha')`), await js('document.body.innerText'));
confere('o logo carrega', await esperar(`(() => { const i = document.querySelector('img.logo'); return !!i && i.complete && i.naturalWidth > 0; })()`), await js(`document.querySelector('img.logo')?.src`));

await preencher('email', 'ninguem@exemplo.invalid');
await preencher('senha', 'senha-errada-qualquer');
await js(`document.querySelector('button[type=submit]').click()`);
confere('senha errada mostra a mensagem da API', await esperar(`document.querySelector('.erro')?.innerText?.includes('incorretos')`), await js(`document.querySelector('.erro')?.innerText`));

await preencher('email', 'master@infra.local');
await preencher('senha', chave);
await js(`document.querySelector('button[type=submit]').click()`);
confere('a chave master entra e vai ao painel', await esperar(`location.pathname === '/dashboard'`), await js('location.href'));
confere('o painel lista os apps do hub', await esperar(`document.querySelectorAll('.linha-app').length > 3`), await js(`document.querySelectorAll('.linha-app').length`));
// Painel: resumo, busca, status e exclusão (com um app descartável criado pela API, no ambiente de teste).
const total = (await js(`document.querySelectorAll('.linha-app').length`)) as number;
confere('o resumo conta os cadastrados', (await js(`Number(document.getElementById('n-cadastrados').innerText)`)) === total, await js(`document.getElementById('n-cadastrados').innerText`));
await preencher('busca', 'sul alimentos teste');
confere('a busca filtra por nome', await esperar(`document.querySelectorAll('.linha-app').length === 1`), await js(`document.querySelectorAll('.linha-app').length`));
await preencher('busca', 'zzzz-nada');
confere('a busca sem resultado avisa', await esperar(`document.body.innerText.includes('Nenhum resultado')`), await js('document.body.innerText'));
await preencher('busca', '');
const nomeApp = `Rsteste Painel ${Date.now()}`;
const novo = await fetch(`${tela}/api/admin/apps`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': '10.250.3.3' }, body: JSON.stringify({ nome: nomeApp, documento: '12345678000190', email: 'rsteste-painel@exemplo.invalid', telefone: '(51) 99702-2905' }) });
confere('(preparo) app descartável criado', novo.status < 300, novo.status);
await js(`location.reload()`);
await esperar(`document.querySelectorAll('.linha-app').length > 3`);
await preencher('busca', nomeApp);
await esperar(`document.querySelectorAll('.linha-app').length === 1`);
const linha = `document.querySelector('.linha-app')`;
confere('mostra a linha do app novo com 0 usuários', (await js(`${linha}.innerText.includes('0 usuários')`)) === true, await js(`${linha}?.innerText`));
await js(`${linha}.querySelector('button.mini.ok-bt').click()`);
confere('alternar status: ativo → inativo', await esperar(`${linha}.innerText.includes('inativo')`), await js(`${linha}.innerText`));
// Editar: a folha abre com os dados, o nome novo é salvo e a lista mostra.
await js(`[...${linha}.querySelectorAll('button')].find((x) => x.innerText === 'Editar').click()`);
confere('editar abre a folha com os dados do app', await esperar(`document.getElementById('ed-nome')?.value === ${JSON.stringify(nomeApp)} && document.getElementById('ed-documento').value === '12.345.678/0001-90'`), await js(`document.getElementById('ed-nome')?.value`));
const nomeNovo = nomeApp + ' (editado)';
await preencher('ed-nome', nomeNovo);
await js(`document.getElementById('salvar-app').click()`);
await preencher('busca', nomeNovo);
confere('salvar atualiza o app na lista', await esperar(`document.querySelectorAll('.linha-app').length === 1 && !document.getElementById('ed-nome')`), await js(`document.body.innerText.slice(0, 300)`));
// Categorias: criar, renomear, apagar.
await js(`document.getElementById('abrir-categorias').click()`);
await esperar(`!!document.getElementById('nova-categoria')`);
await preencher('nova-categoria', 'Cat Rsteste');
await js(`document.querySelector('.linha-form button[type=submit]').click()`);
confere('categoria nova aparece na folha', await esperar(`[...document.querySelectorAll('.cat')].some((c) => c.innerText.includes('Cat Rsteste'))`), await js(`document.querySelector('.folha')?.innerText`));
await js(`[...document.querySelectorAll('.cat')].find((c) => c.innerText.includes('Cat Rsteste')).querySelector('button.perigo').click()`);
await js(`document.getElementById('confirmar-apagar-categoria').click()`);
confere('apagar categoria a tira da folha', await esperar(`![...document.querySelectorAll('.cat')].some((c) => c.innerText.includes('Cat Rsteste'))`), await js(`document.querySelector('.folha')?.innerText`));
await js(`document.querySelector('.folha-topo button').click()`);
await preencher('busca', nomeNovo);
await esperar(`document.querySelectorAll('.linha-app').length === 1`);
await js(`${linha}.querySelector('button.perigo').click()`);
confere('excluir pede confirmação', await esperar(`!!document.getElementById('confirmar-exclusao')`), await js('document.body.innerText'));
await js(`document.getElementById('confirmar-exclusao').click()`);
confere('confirmar apaga o app da lista', await esperar(`document.querySelectorAll('.linha-app').length === 0`), await js('document.body.innerText'));
const restou = ((await (await fetch(`${tela}/api/admin/apps`, { headers: { 'x-api-key': chave, 'x-real-ip': '10.250.3.4' } })).json()) as any[]).some((a) => a.nome === nomeApp || a.nome === nomeNovo);
confere('e a API não tem mais o app', !restou, restou);
const restou2 = ((await (await fetch(`${tela}/api/admin/apps`, { headers: { 'x-api-key': chave, 'x-real-ip': '10.250.3.5' } })).json()) as any[]).some((a) => a.nome === nomeNovo);
confere('(nem o editado)', !restou2, restou2);
await preencher('busca', '');
const guardou = await js(`!!localStorage.getItem('loginhub.rs.token')`);
confere('a sessão fica guardada no navegador', guardou === true, guardou);
await js(`[...document.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Sair').click()`);
confere('Sair limpa a sessão e volta à entrada', await esperar(`location.pathname === '/login' && !localStorage.getItem('loginhub.rs.token')`), await js('location.href'));

await cmd('Page.navigate', { url: `${tela}/dashboard` });
confere('sem sessão, o painel manda para a entrada', await esperar(`location.pathname === '/login'`), await js('location.href'));
ws.close();
console.log(JSON.stringify(resultados));
