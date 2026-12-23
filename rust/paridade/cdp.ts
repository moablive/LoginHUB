/** Cliente mínimo do protocolo DevTools para dirigir o Chrome (o do Mac, sem janela) nos testes da tela em Rust. */
type Resp = { id: number; result?: any; error?: any };

export async function abrir(portaCdp: string) {
    const alvo = (await (await fetch(`http://127.0.0.1:${portaCdp}/json/new?about:blank`, { method: 'PUT' })).json()) as { webSocketDebuggerUrl: string };
    const ws = new WebSocket(alvo.webSocketDebuggerUrl);
    await new Promise<void>((ok, falha) => { ws.onopen = () => ok(); ws.onerror = () => falha(new Error('sem DevTools')); });
    let n = 0;
    const pend = new Map<number, (r: Resp) => void>();
    const ouvintes: Array<(evento: { method: string; params: any }) => void> = [];
    ws.onmessage = (m) => { const r = JSON.parse(String(m.data)) as Resp & { method?: string; params?: any }; if (r.method) ouvintes.forEach((f) => f({ method: r.method!, params: r.params })); else pend.get(r.id)?.(r); };
    const cmd = (method: string, params: object = {}) => new Promise<any>((ok) => { const id = ++n; pend.set(id, (r) => ok(r.result ?? r.error)); ws.send(JSON.stringify({ id, method, params })); });
    const js = async (expr: string) => (await cmd('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true })).result?.value;
    const esperar = async (expr: string, ms = 8000) => { const fim = Date.now() + ms; while (Date.now() < fim) { if (await js(expr)) return true; await new Promise((r) => setTimeout(r, 150)); } return false; };
    const preencher = (id: string, valor: string) => js(`(() => { const e = document.getElementById(${JSON.stringify(id)}); e.value = ${JSON.stringify(valor)}; e.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
    const ir = (url: string) => cmd('Page.navigate', { url });
    return { js, esperar, preencher, ir, fechar: () => ws.close(), cmd, aoEvento: (f: (evento: { method: string; params: any }) => void) => ouvintes.push(f) };
}
