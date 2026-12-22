/**
 * Mercado Pago de mentira para testar o checkout e a conferência da venda SEM tocar na conta de verdade. Também faz o papel do app
 * vendido (`PUT /api/bot/modulos/:id`). Guarda o que recebeu em `GET /_visto` e deixa o teste mudar o estado em `POST /_estado`.
 *
 *   mp-falso.ts <porta>
 */
import http from 'http';

const porta = Number(process.argv[2] ?? 4999);
const preaprovacoes = new Map<string, { id: string; status: string; external_reference?: string; init_point: string; next_payment_date: string }>();
const visto: Array<{ metodo: string; caminho: string; corpo: unknown; chave?: string }> = [];
let faturas: unknown[] = [];
let pagamentos: unknown[] = [];

const ler = (req: http.IncomingMessage): Promise<string> => new Promise((ok) => { let t = ''; req.on('data', (c) => (t += c)); req.on('end', () => ok(t)); });

http
    .createServer(async (req, res) => {
        const url = new URL(req.url ?? '/', 'http://x');
        const texto = await ler(req);
        const corpo = texto ? JSON.parse(texto) : undefined;
        const responder = (status: number, v: unknown) => { res.writeHead(status, { 'content-type': 'application/json' }); res.end(JSON.stringify(v)); };
        if (!url.pathname.startsWith('/_')) visto.push({ metodo: req.method ?? '', caminho: url.pathname + url.search, corpo, chave: String(req.headers['x-api-key'] ?? '') || undefined });
        if (url.pathname === '/_visto') return responder(200, visto);
        if (url.pathname === '/_estado' && req.method === 'POST') {
            for (const [id, mudanca] of Object.entries(corpo.preaprovacoes ?? {})) { const p = preaprovacoes.get(id); if (p) Object.assign(p, mudanca); }
            if (corpo.faturas) faturas = corpo.faturas;
            if (corpo.pagamentos) pagamentos = corpo.pagamentos;
            return responder(200, { ok: true });
        }
        if (url.pathname === '/preapproval' && req.method === 'POST') {
            const id = `PRE${preaprovacoes.size + 1}`;
            const p = { id, status: 'pending', external_reference: corpo.external_reference, init_point: `https://mp.invalid/checkout/${id}`, next_payment_date: '2027-01-20T10:00:00.000-04:00' };
            preaprovacoes.set(id, p);
            return responder(201, p);
        }
        const m = url.pathname.match(/^\/preapproval\/([^/]+)$/);
        if (m) {
            const p = preaprovacoes.get(decodeURIComponent(m[1]));
            if (!p) return responder(404, { message: 'não achei' });
            if (req.method === 'PUT') { Object.assign(p, { status: corpo.status }); return responder(200, p); }
            return responder(200, p);
        }
        if (url.pathname === '/authorized_payments/search') return responder(200, { results: faturas });
        if (url.pathname === '/v1/payments/search') return responder(200, { results: pagamentos });
        if (url.pathname.startsWith('/api/bot/modulos/') && req.method === 'PUT') return responder(200, { ok: true });
        return responder(404, { message: 'rota do mock não existe' });
    })
    .listen(porta, () => console.log(`mp-falso na porta ${porta}`));
