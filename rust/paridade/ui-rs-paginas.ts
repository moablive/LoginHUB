/**
 * Páginas simples da tela em Rust no Chrome (DevTools): rotas que exigem sessão mandam à entrada, a Segurança explica a Master Key,
 * e os links sem passe mostram "Link inválido". Cresce a cada página portada.
 *
 *   node --experimental-strip-types ui-rs-paginas.ts <porta DevTools> <endereço da tela> <chave master>
 */
import { abrir } from './cdp.ts';

const [portaCdp, tela, chave] = process.argv.slice(2) as [string, string, string];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
const b = await abrir(portaCdp);

await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`);
await b.js(`localStorage.clear()`);
await b.ir(`${tela}/seguranca`);
confere('/seguranca sem sessão manda à entrada', await b.esperar(`location.pathname === '/login'`), await b.js('location.href'));

await b.ir(`${tela}/enrolar-2fa`);
confere('/enrolar-2fa sem passe: link inválido', await b.esperar(`document.body.innerText.includes('Link inválido')`), await b.js('document.body.innerText'));
await b.ir(`${tela}/setup-password`);
confere('/setup-password sem passe: link inválido', await b.esperar(`document.body.innerText.includes('Link inválido')`), await b.js('document.body.innerText'));
await b.ir(`${tela}/enrolar-2fa?token=passe-falso&retorno=javascript:alert(1)`);
confere('/enrolar-2fa com passe falso mostra erro e não oferece link javascript:', await b.esperar(`!!document.querySelector('.erro')`) && (await b.js(`document.querySelector('a.botao') === null`)), await b.js('document.body.innerText'));

await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`);
await b.preencher('email', 'master@infra.local');
await b.preencher('senha', chave);
await b.js(`document.querySelector('button[type=submit]').click()`);
await b.esperar(`location.pathname === '/'`);
await b.ir(`${tela}/seguranca`);
confere('Master em /seguranca: só a explicação, sem botão de ativar', await b.esperar(`document.body.innerText.includes('Master Key não tem verificação')`) && (await b.js(`document.getElementById('ativar') === null`)), await b.js('document.body.innerText'));
b.fechar();
console.log(JSON.stringify(resultados));
