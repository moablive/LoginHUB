// Service worker do LoginHUB (publicado em /loginhub-sw.js; ver o porquê do nome no nginx.conf.template): deixa o PWA abrir com o awlsrv fora do ar (29/12/2026, pedido do dono: o app tem de funcionar
// mesmo numa queda do servidor). Os DADOS do cofre já ficam no IndexedDB (cofre/local.rs); isto guarda a CASCA do app.
// Sem ele o Android e o iOS não conseguem nem carregar o WebAssembly sem rede, e a cópia local não adianta de nada.
//
// O que guarda, e só isto:
//  - os arquivos do build com HASH no nome (loginhub-ui-<hash>.js/_bg.wasm, estilo-<hash>.css, snippets/…): nome com hash
//    nunca muda de conteúdo, então servir do cache é seguro e não prende ninguém numa versão velha;
//  - o index da tela (qualquer rota do app abre o mesmo index): REDE PRIMEIRO. O cache só entra quando a rede falha, o
//    servidor passa de PRAZO_REDE_MS sem responder ou a Cloudflare devolve erro de túnel fora do ar (5xx/52x).
//    Com rede a versão nova aparece na hora, e a cada index novo os arquivos dele entram no cache e os velhos saem.
//
// Nunca toca em /api (a cópia dos dados é do IndexedDB), em outro host, em método diferente de GET, nem guarda a página de
// venda (`/` exato e /assine/, que o nginx entrega a outro container): offline, o `/` abre o app, que decide a rota.

const CACHE = 'loginhub-shell-v2';
const INDEX = '/index.html';
const ENTRADA = '/login'; // o nginx entrega o index do app (o `/` é da página de venda)
const PRAZO_REDE_MS = 4000;
const FIXOS = ['/manifest.webmanifest', '/pwa-192x192.png', '/pwa-512x512.png', '/pwa-512x512-maskable.png'];

const comHash = (caminho) => /-[0-9a-f]{16}(_bg)?\.(js|wasm|css|svg)$/.test(caminho) || caminho.startsWith('/snippets/');

const comPrazo = (promessa, ms) =>
    new Promise((resolve, reject) => {
        const t = setTimeout(() => reject(new Error('PRAZO')), ms);
        promessa.then(
            (r) => { clearTimeout(t); resolve(r); },
            (e) => { clearTimeout(t); reject(e); },
        );
    });

/** Servidor fora do ar: erro 5xx (inclui os 52x/530 da Cloudflare quando o túnel cai). */
const servidorFora = (r) => r.status >= 500;

/** Guarda o index e os arquivos com hash que ele cita; tira do cache os arquivos com hash que ele não cita mais. */
async function guardarCasca(resposta) {
    const html = await resposta.clone().text();
    const cache = await caches.open(CACHE);
    const citados = new Set([...html.matchAll(/["'](\/[^"'\s]+\.(?:js|wasm|css|svg))["']/g)].map((m) => m[1]).filter(comHash));
    await cache.put(INDEX, resposta);
    await Promise.all(
        [...citados].map(async (caminho) => {
            if (await cache.match(caminho)) return;
            try {
                const r = await fetch(caminho);
                if (r.ok) await cache.put(caminho, r);
            } catch { /* fica para a próxima visita */ }
        }),
    );
    for (const req of await cache.keys()) {
        const caminho = new URL(req.url).pathname;
        if (comHash(caminho) && !citados.has(caminho)) await cache.delete(req);
    }
}

async function guardarFixos() {
    const cache = await caches.open(CACHE);
    await Promise.all(
        FIXOS.map(async (caminho) => {
            try {
                const r = await fetch(caminho, { cache: 'reload' });
                if (r.ok) await cache.put(caminho, r);
            } catch { /* tenta de novo no próximo uso */ }
        }),
    );
}

self.addEventListener('install', (event) => {
    // Já deixa a casca pronta: sem isto o app só abriria offline depois de uma segunda visita.
    event.waitUntil(
        (async () => {
            try {
                const r = await fetch(ENTRADA, { cache: 'reload' });
                if (r.ok && (r.headers.get('content-type') || '').includes('text/html')) await guardarCasca(r);
            } catch { /* instala assim mesmo; a casca entra na próxima navegação com rede */ }
            await guardarFixos();
            await self.skipWaiting();
        })(),
    );
});

self.addEventListener('activate', (event) => {
    // Apaga qualquer cache que não seja o atual (inclusive o loginhub-shell-v1 da tela Vue aposentada).
    event.waitUntil(caches.keys().then((chaves) => Promise.all(chaves.filter((k) => k !== CACHE).map((k) => caches.delete(k)))));
    event.waitUntil(self.clients.claim());
});

async function navegacao(event) {
    const { request } = event;
    const caminho = new URL(request.url).pathname;
    const doApp = caminho !== '/' && !caminho.startsWith('/assine');
    let recebida = null;
    try {
        recebida = await comPrazo(fetch(request), PRAZO_REDE_MS);
        if (!servidorFora(recebida)) {
            if (doApp && recebida.ok && (recebida.headers.get('content-type') || '').includes('text/html')) {
                event.waitUntil(guardarCasca(recebida.clone()).catch(() => undefined));
            }
            return recebida;
        }
    } catch { /* sem rede ou sem resposta no prazo: cai para o cache */ }
    const cache = await caches.open(CACHE);
    const guardado = await cache.match(INDEX);
    if (guardado) return guardado;
    if (recebida) return recebida;
    return Response.error();
}

async function arquivoDoBuild(request) {
    const cache = await caches.open(CACHE);
    const guardado = await cache.match(request, { ignoreVary: true });
    if (guardado) return guardado;
    const resposta = await fetch(request);
    if (resposta.ok) await cache.put(request, resposta.clone());
    return resposta;
}

/** Manifesto e ícones: o do cache na hora, atualizado por baixo para a próxima. */
async function fixo(event) {
    const cache = await caches.open(CACHE);
    const guardado = await cache.match(event.request, { ignoreVary: true });
    const atualizando = fetch(event.request).then(async (r) => { if (r.ok) await cache.put(event.request, r.clone()); return r; });
    if (guardado) { event.waitUntil(atualizando.catch(() => undefined)); return guardado; }
    return atualizando;
}

self.addEventListener('fetch', (event) => {
    const { request } = event;
    if (request.method !== 'GET') return;
    const url = new URL(request.url);
    if (url.origin !== self.location.origin) return;
    if (url.pathname.startsWith('/api')) return;

    if (request.mode === 'navigate') {
        event.respondWith(navegacao(event));
    } else if (comHash(url.pathname)) {
        event.respondWith(arquivoDoBuild(request));
    } else if (FIXOS.includes(url.pathname)) {
        event.respondWith(fixo(event));
    }
});
