/**
 * Página de venda em Rust (rust/loginhub-lp) no Chrome (DevTools): monta, textos das seções (comparados com o dicionário), troca de idioma e de tema,
 * links, menu de produtos, formulário de assinatura (validação, máscara, erro da API sem token do Mercado Pago, redirecionamento e e-mail já cadastrado)
 * e a volta do Mercado Pago (/assine/obrigado) com pedido inválido. Roda pela tela de teste (3018), que entrega `/` e `/assine/` à página como o hub
 * de produção, e confere também a página direta (3019).
 *
 *   node --experimental-strip-types ui-rs-lp.ts <porta DevTools> <endereço da tela> <chave master> <carimbo> <endereço direto da página>
 */
import { readFileSync } from 'node:fs';
import { abrir } from './cdp.ts';

const [portaCdp, tela, , , direto] = process.argv.slice(2) as [string, string, string, string, string | undefined];
const pt = JSON.parse(readFileSync(new URL('../loginhub-lp/i18n/pt-BR.json', import.meta.url), 'utf8'));
const en = JSON.parse(readFileSync(new URL('../loginhub-lp/i18n/en.json', import.meta.url), 'utf8'));
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
const b = await abrir(portaCdp);
const texto = () => b.js('document.body.innerText') as Promise<string>;
const dormir = (ms: number) => new Promise((r) => setTimeout(r, ms));
const abrirPagina = async (url: string, pronto = `!!document.querySelector('h1') && document.querySelectorAll('section').length >= 11`) => {
    await b.ir('about:blank');
    await b.ir(url);
    return b.esperar(pronto, 20000);
};

// A "/" do domínio é a página de venda: o nginx entrega o index dela e o endereço fica em "/".
await b.ir('about:blank');
await b.js(`localStorage.clear()`);
confere('a "/" entrega a página de venda (nginx do hub)', await abrirPagina(`${tela}/`) && (await b.js('location.pathname')) === '/', await b.js('location.href'));
confere('o título e o <html lang> saem em português', (await b.js('document.title')) === pt.meta.title && (await b.js('document.documentElement.lang')) === 'pt-BR', await b.js('document.title'));
confere('tema escuro por padrão', (await b.js(`document.documentElement.classList.contains('dark')`)) === true);
confere('o Tailwind gerou o CSS (fundo e fonte do tema)', (await b.js(`getComputedStyle(document.body).fontFamily.includes('Inter') && getComputedStyle(document.querySelector('h1')).fontWeight === '800'`)) === true, await b.js(`getComputedStyle(document.body).fontFamily`));

// Seções e textos (pt-BR), comparados com o dicionário.
const corpo = await texto();
const titulos: Array<[string, string]> = [
    ['hero.title', pt.hero.title], ['hero.subtitle', pt.hero.subtitle], ['problem.title', pt.problem.title], ['features.title', pt.features.title],
    ['showcase.title', pt.showcase.title], ['how.title', pt.how.title], ['security.title', pt.security.title], ['pricing.title', pt.pricing.title],
    ['faq.title', pt.faq.title], ['finalCta.title', pt.finalCta.title], ['footer.tagline', pt.footer.tagline], ['trust.title', pt.trust.title],
    ['highlights.0.title', pt.highlights[0].title], ['highlights.3.title', pt.highlights[3].title], ['pricing.plan.price', pt.pricing.plans[0].price],
    ['pricing.note', pt.pricing.note], ['showcase.install.title', pt.showcase.install.title],
];
// innerText aplica o `text-transform` (kickers em caixa alta) e normaliza espaços; compara sem caixa.
const norm = (s: string) => s.replace(/\s+/g, ' ').toLowerCase();
const faltando = titulos.filter(([, t]) => !norm(corpo).includes(norm(t))).map(([k]) => k);
confere('todos os títulos e textos principais do dicionário aparecem na página', faltando.length === 0, faltando);
const ids = ['topo', 'problema', 'destaques', 'recursos', 'app', 'como-funciona', 'seguranca', 'preco', 'faq', 'form-contratacao'];
confere('as âncoras de todas as seções existem', (await b.js(`${JSON.stringify(ids)}.filter((i) => !document.getElementById(i))`)).length === 0, await b.js(`${JSON.stringify(ids)}.filter((i) => !document.getElementById(i))`));
const contagem = (await b.js(`({ recursos: document.querySelectorAll('#recursos article').length, seguranca: document.querySelectorAll('#seguranca article').length, faq: document.querySelectorAll('#faq details').length, passos: document.querySelectorAll('#como-funciona li').length, telas: document.querySelectorAll('#app figure').length, destaques: document.querySelectorAll('#destaques h2').length, stats: document.querySelectorAll('#topo dt').length, trust: document.querySelectorAll('section ul li.text-sm.font-semibold').length })`)) as Record<string, number>;
confere('quantidade de cartões por seção (8 recursos, 4 segurança, 6 perguntas, 3 passos, 3 telas, 4 destaques, 3 números)', contagem.recursos === pt.features.items.length && contagem.seguranca === pt.security.items.length && contagem.faq === pt.faq.items.length && contagem.passos === 3 && contagem.telas === 3 && contagem.destaques === pt.highlights.length && contagem.stats === 3, contagem);
confere('os ícones saem como SVG (sem imagem a baixar)', ((await b.js(`document.querySelectorAll('svg path, svg rect, svg circle').length`)) as number) > 100, await b.js(`document.querySelectorAll('svg').length`));
confere('a pergunta do FAQ abre e fecha', await (async () => { await b.js(`document.querySelector('#faq details summary').click()`); const aberto = await b.js(`document.querySelector('#faq details').open`); await b.js(`document.querySelector('#faq details summary').click()`); return aberto === true && (await b.js(`document.querySelector('#faq details').open`)) === false; })());
confere('o preço R$ 24,99 está no cartão do plano', (await texto()).includes('R$ 24,99'));

// Links.
confere('Entrar leva ao /login do hub', (await b.js(`document.getElementById('entrar').getAttribute('href')`)) === '/login');
const hrefs = (await b.js(`[...document.querySelectorAll('footer a')].map((a) => a.getAttribute('href'))`)) as string[];
confere('rodapé: links do produto, da empresa e legais', ['#recursos', '#preco', 'https://loginhub.astralwavelabel.com/', 'https://astralwavelabel.com/', 'https://artist.astralwavelabel.com/', 'https://astralwavelabel.com/contact', '/privacidade', '/termos'].every((h) => hrefs.includes(h)), hrefs);
confere('âncoras do cabeçalho apontam para ids que existem', (await b.js(`[...document.querySelectorAll('header ul a')].every((a) => document.getElementById(a.getAttribute('href').slice(1)))`)) === true);
await b.js(`document.getElementById('abrir-produtos').click()`);
confere('menu de produtos abre com 3 itens (2 externos em aba nova)', await b.esperar(`document.querySelectorAll('#menu-products a').length === 3 && document.querySelectorAll('#menu-products a[target=_blank]').length === 2`), await texto());
await b.js(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
confere('Escape fecha o menu de produtos', await b.esperar(`!document.getElementById('menu-products')`));
await b.js(`document.getElementById('abrir-produtos').click()`);
await b.js(`document.body.click()`);
confere('clique fora fecha o menu de produtos', await b.esperar(`!document.getElementById('menu-products')`));

// Idioma e tema.
await b.js(`document.getElementById('trocar-idioma').click()`);
confere('trocar idioma: textos, título e <html lang> em inglês', await b.esperar(`document.querySelector('h1').innerText === ${JSON.stringify(en.hero.title)}`) && (await b.js('document.title')) === en.meta.title && (await b.js('document.documentElement.lang')) === 'en', await b.js(`document.querySelector('h1').innerText`));
const metaEn = await b.js(`document.querySelector('meta[name=description]').content`);
confere('a meta description acompanha o idioma', metaEn === en.meta.description, metaEn);
confere('inglês: cartões e perguntas traduzidos', (await texto()).toLowerCase().includes(en.features.items[0].title.toLowerCase()) && (await texto()).toLowerCase().includes(en.faq.items[0].q.toLowerCase()));
confere('a escolha fica guardada', (await b.js(`localStorage.getItem('aw-security-locale-v2')`)) === 'en');
await abrirPagina(`${tela}/assine/`);
confere('recarregar mantém o inglês', (await b.js(`document.querySelector('h1').innerText`)) === en.hero.title);
await abrirPagina(`${tela}/assine/?lang=pt`);
confere('?lang=pt vence a escolha guardada', (await b.js(`document.querySelector('h1').innerText`)) === pt.hero.title && (await b.js('document.documentElement.lang')) === 'pt-BR');
await b.js(`localStorage.clear()`);
await abrirPagina(`${tela}/assine/`);
confere('sem escolha guardada o padrão é o português', (await b.js(`document.querySelector('h1').innerText`)) === pt.hero.title);
await b.js(`document.getElementById('trocar-tema').click()`);
confere('trocar tema: claro (sem a classe dark) e guardado', (await b.js(`!document.documentElement.classList.contains('dark') && localStorage.getItem('aw-security-theme') === 'light' && document.documentElement.style.colorScheme === 'light'`)) === true);
await b.js(`document.getElementById('trocar-tema').click()`);
confere('voltar ao escuro', (await b.js(`document.documentElement.classList.contains('dark') && localStorage.getItem('aw-security-theme') === 'dark'`)) === true);

// Formulário de assinatura.
await abrirPagina(`${tela}/assine/`);
await b.js(`document.querySelector('#topo button.aw-btn-primary').click()`);
confere('o CTA do topo rola até o formulário e põe o cursor no primeiro campo', await b.esperar(`document.activeElement && document.activeElement.id === 'f-nome'`, 4000), await b.js(`document.activeElement && document.activeElement.id`));
await b.js(`document.getElementById('enviar-assinatura').click()`);
confere('enviar vazio: três erros e o foco no primeiro campo errado', await b.esperar(`['nome', 'email', 'telefone'].every((c) => document.getElementById('e-' + c)) && document.activeElement.id === 'f-nome'`), await texto());
await b.preencher('f-nome', 'Ana');
await b.js(`document.getElementById('f-nome').dispatchEvent(new Event('blur'))`);
await b.preencher('f-email', 'sem-arroba');
await b.js(`document.getElementById('f-email').dispatchEvent(new Event('blur'))`);
confere('validação no blur: nome de uma palavra e e-mail inválido marcam aria-invalid', (await b.js(`document.getElementById('f-nome').getAttribute('aria-invalid') + document.getElementById('f-email').getAttribute('aria-invalid')`)) === 'truetrue');
await b.preencher('f-telefone', '11987654321');
confere('máscara do telefone: (11) 98765-4321', (await b.js(`document.getElementById('f-telefone').value`)) === '(11) 98765-4321', await b.js(`document.getElementById('f-telefone').value`));
await b.preencher('f-telefone', '1155554444');
confere('máscara do telefone fixo: (11) 5555-4444', (await b.js(`document.getElementById('f-telefone').value`)) === '(11) 5555-4444');
await b.preencher('f-nome', 'Ana Lima do Teste');
await b.preencher('f-email', `lp-teste-${Date.now()}@exemplo.invalid`);
// Sem token do Mercado Pago (a API de teste não tem MP_ACCESS_TOKEN) a API recusa: a página mostra o erro e não navega.
await b.js(`window.__enviados = 0; const f = window.fetch; window.fetch = function (...a) { if (String((a[0] && a[0].url) || a[0]).includes('/assinar')) window.__enviados++; return f.apply(window, a); }; document.getElementById('enviar-assinatura').click()`);
confere('com tudo válido a página chama POST /api/venda/apps/28/assinar', await b.esperar(`window.__enviados === 1`), await b.js('window.__enviados'));
confere('a API sem Mercado Pago responde e a página mostra a mensagem de erro (sem navegar)', await b.esperar(`!!document.getElementById('erro-checkout')`, 12000) && (await b.js(`document.getElementById('erro-checkout').innerText`)) === pt.checkout.error && !(await b.js('location.href')).includes('mercadopago'), `${await b.js(`document.getElementById('erro-checkout')?.innerText`)} @ ${await b.js('location.href')}`);
const direta = await fetch(`${tela}/api/venda/apps/28/assinar`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ nome: 'Ana Lima', email: 'lp-direto@exemplo.invalid', telefone: '11987654321' }) });
confere('a mesma chamada direta na API dá erro (sem token do MP), não sucesso', direta.status >= 400, `${direta.status} ${(await direta.text()).slice(0, 200)}`);
confere('o botão volta ao normal depois do erro', (await b.js(`document.getElementById('enviar-assinatura').disabled`)) === false && (await b.js(`document.getElementById('enviar-assinatura').innerText`)) === pt.form.submit);
// Respostas simuladas da API: 409 (e-mail já cadastrado) e sucesso (navega para a URL do Mercado Pago).
await b.js(`window.fetch = async () => new Response(JSON.stringify({ erro: 'duplicado' }), { status: 409, headers: { 'content-type': 'application/json' } }); document.getElementById('enviar-assinatura').click()`);
confere('e-mail já cadastrado (409): mensagem de entrar em vez de pagar', await b.esperar(`document.getElementById('erro-checkout')?.innerText === ${JSON.stringify(pt.checkout.errorDuplicate)}`), await b.js(`document.getElementById('erro-checkout')?.innerText`));
await b.js(`window.fetch = async () => new Response(JSON.stringify({ url: location.origin + '/assine/#mercadopago-simulado' }), { status: 200, headers: { 'content-type': 'application/json' } }); document.getElementById('enviar-assinatura').click()`);
confere('sucesso: navega para a URL devolvida pela API (Mercado Pago)', await b.esperar(`location.hash === '#mercadopago-simulado'`), await b.js('location.href'));

// Volta do Mercado Pago.
await abrirPagina(`${tela}/assine/obrigado?pedido=ref-que-nao-existe`);
confere('/assine/obrigado com pedido inválido mostra o aviso de erro', await b.esperar(`!!document.getElementById('aviso-pagamento')`, 12000) && (await b.js(`document.getElementById('aviso-pagamento').innerText`)).includes(pt.payment.error.title), await b.js(`document.getElementById('aviso-pagamento')?.innerText`));
confere('o aviso de erro não oferece o botão de entrar', (await b.js(`document.querySelectorAll('#aviso-pagamento a').length`)) === 0);
await b.js(`document.querySelector('#aviso-pagamento button').click()`);
confere('fechar o aviso volta o endereço para /assine/', (await b.esperar(`!document.getElementById('aviso-pagamento')`)) && (await b.js('location.pathname')) === '/assine/', await b.js('location.href'));
await abrirPagina(`${tela}/assine/obrigado`);
await dormir(1500);
confere('/assine/obrigado sem pedido não mostra aviso nenhum', (await b.js(`!document.getElementById('aviso-pagamento')`)) === true);
await abrirPagina(`${tela}/assine/rota-que-nao-existe`);
confere('qualquer caminho em /assine/ cai na mesma página', (await b.js(`document.querySelectorAll('section').length`)) >= 11);
const resp = await fetch(`${tela}/assine`, { redirect: 'manual' });
confere('/assine (sem barra) redireciona para /assine/', resp.status === 301 && (resp.headers.get('location') ?? '').endsWith('/assine/'), resp.status);

// Cabeçalhos de segurança e arquivos estáticos pela rota do hub.
const doc = await fetch(`${tela}/assine/`);
const csp = doc.headers.get('content-security-policy') ?? '';
confere('a CSP da página vem junto (script-src self + wasm, sem inline)', csp.includes("script-src 'self' 'wasm-unsafe-eval'") && !csp.includes("script-src 'self' 'unsafe-inline'") && doc.headers.get('x-frame-options') === 'DENY', csp);
const html = await doc.text();
confere('o index não tem script inline (CSP) e aponta para /assine/', !/<script(?![^>]*src=)/.test(html) && html.includes('/assine/iniciar.js') && html.includes('rel="stylesheet"'), html.slice(0, 300));
const wasm = html.match(/\/assine\/[^"']+_bg\.wasm/)?.[0] ?? (await (await fetch(`${tela}/assine/iniciar.js`)).text()).match(/\/assine\/[^"']+_bg\.wasm/)?.[0];
const rw = wasm ? await fetch(`${tela}${wasm}`) : undefined;
confere('o .wasm sai com application/wasm e cache imutável', rw?.headers.get('content-type') === 'application/wasm' && (rw?.headers.get('cache-control') ?? '').includes('immutable'), `${rw?.headers.get('content-type')} ${rw?.headers.get('cache-control')}`);
confere('/assine/A-LOGOS/ e robots.txt saem', (await fetch(`${tela}/assine/A-LOGOS/logo-light.png`)).status === 200 && (await fetch(`${tela}/assine/robots.txt`)).status === 200);
const mf = await fetch(`${tela}/manifest.webmanifest`);
confere('o hub (tela Rust) serve o manifest do PWA e os ícones na raiz (a página de venda usa /pwa-192x192.png)', mf.status === 200 && (mf.headers.get('content-type') ?? '').includes('manifest+json') && (await fetch(`${tela}/pwa-192x192.png`)).status === 200 && (await fetch(`${tela}/pwa-512x512-maskable.png`)).status === 200 && (await fetch(`${tela}/favicon.svg`)).status === 200, `${mf.status} ${mf.headers.get('content-type')}`);
confere('a rota da tela continua: /login mostra a entrada, não a página de venda', await abrirPagina(`${tela}/login`, `!!document.getElementById('email')`) && (await b.js(`!document.getElementById('form-contratacao') && !document.querySelector('h1.aw-title, #topo')`)) === true, await texto());

// Página direta (container da página), sem o hub na frente.
if (direto) {
    confere('a página direta (container) monta em /assine/', await abrirPagina(`${direto}/assine/`) && (await b.js(`document.querySelector('h1').innerText`)) === pt.hero.title, await b.js('location.href'));
    const raiz = await fetch(`${direto}/`, { redirect: 'manual' });
    confere('a página direta redireciona / para /assine/', raiz.status === 301 && (raiz.headers.get('location') ?? '').endsWith('/assine/'), raiz.status);
}
b.fechar();
console.log(JSON.stringify(resultados));
