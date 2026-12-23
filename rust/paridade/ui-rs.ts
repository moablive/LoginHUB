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
confere('a chave master entra e vai ao painel', await esperar(`location.pathname === '/'`), await js('location.href'));
confere('o painel lista os apps do hub', await esperar(`document.querySelectorAll('.grade .app').length > 3`), await js(`document.querySelectorAll('.grade .app').length`));
const guardou = await js(`!!localStorage.getItem('loginhub.rs.token')`);
confere('a sessão fica guardada no navegador', guardou === true, guardou);
await js(`[...document.querySelectorAll('button')].find((b) => b.innerText.trim() === 'Sair').click()`);
confere('Sair limpa a sessão e volta à entrada', await esperar(`location.pathname === '/login' && !localStorage.getItem('loginhub.rs.token')`), await js('location.href'));

await cmd('Page.navigate', { url: `${tela}/` });
confere('sem sessão, o painel manda para a entrada', await esperar(`location.pathname === '/login'`), await js('location.href'));
ws.close();
console.log(JSON.stringify(resultados));
