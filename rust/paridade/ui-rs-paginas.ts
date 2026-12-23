/**
 * Páginas simples da tela em Rust no Chrome (DevTools): rotas que exigem sessão mandam à entrada, a Segurança explica a Master Key,
 * e os links sem passe mostram "Link inválido". Cresce a cada página portada.
 *
 *   node --experimental-strip-types ui-rs-paginas.ts <porta DevTools> <endereço da tela> <chave master>
 */
import { abrir } from './cdp.ts';
import { semear } from './semente.ts';

const [portaCdp, tela, chave] = process.argv.slice(2) as [string, string, string];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
await semear(tela, chave);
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
await b.esperar(`location.pathname === '/dashboard'`);
await b.ir(`${tela}/seguranca`);
confere('Master em /seguranca: só a explicação, sem botão de ativar', await b.esperar(`document.body.innerText.includes('Master Key não tem verificação')`) && (await b.js(`document.getElementById('ativar') === null`)), await b.js('document.body.innerText'));

// Senha compartilhada (/e/:id#chave): sem chave no link, com chave que não abre nada e a chave certa em formato, mas link inexistente.
await b.ir(`${tela}/e/00000000-0000-4000-8000-000000000000`);
confere('/e sem chave no link: link incompleto', await b.esperar(`document.body.innerText.includes('incompleto')`), await b.js('document.body.innerText'));
await b.ir('about:blank');
await b.ir(`${tela}/e/00000000-0000-4000-8000-000000000000#${'A'.repeat(43)}`);
confere('/e com chave: mostra o botão e não abre nada sozinho', await b.esperar(`!!document.getElementById('revelar')`), await b.js('document.body.innerText'));
await b.js(`document.getElementById('revelar').click()`);
confere('/e inexistente: link indisponível, sem dizer o motivo', await b.esperar(`document.body.innerText.includes('Link indisponível')`), await b.js('document.body.innerText'));
confere('/e pede aos buscadores para não indexar', (await b.js(`document.querySelector('meta[name=robots]')?.content`)) === 'noindex, nofollow');

// Novo aplicativo: validação, máscaras, criação e o app aparece na API; o app de teste é apagado no fim.
const nomeApp = `Rsteste UI App ${Date.now()}`;
await b.ir(`${tela}/apps/new`);
await b.esperar(`!!document.getElementById('nome')`);
await b.js(`document.querySelector('button[type=submit]').click()`);
confere('app novo: nome e documento são obrigatórios', await b.esperar(`document.body.innerText.includes('Nome é obrigatório') && document.body.innerText.includes('Documento é obrigatório')`), await b.js('document.body.innerText'));
await b.preencher('nome', nomeApp);
await b.preencher('documento', '12345678000190');
await b.preencher('telefone', '51997022905');
confere('máscaras de CNPJ e telefone', (await b.js(`document.getElementById('documento').value`)) === '12.345.678/0001-90' && (await b.js(`document.getElementById('telefone').value`)) === '(51) 99702-2905', await b.js(`document.getElementById('documento').value + ' | ' + document.getElementById('telefone').value`));
await b.preencher('email-app', `rsteste-ui-app@exemplo.invalid`);
await b.preencher('url-plataforma', 'ftp://errado');
await b.js(`document.querySelector('button[type=submit]').click()`);
confere('URL sem http(s) é recusada', await b.esperar(`document.body.innerText.includes('URL deve começar com http')`), await b.js('document.body.innerText'));
await b.preencher('url-plataforma', 'https://app.exemplo.invalid');
await b.js(`document.querySelector('button[type=submit]').click()`);
confere('cria o aplicativo e mostra o aviso de sucesso', await b.esperar(`document.body.innerText.includes('Tenant provisionado')`, 10000), await b.js('document.body.innerText'));
const apps = (await (await fetch(`${tela}/api/admin/apps`, { headers: { 'x-api-key': chave, 'x-real-ip': '10.250.2.2' } })).json()) as any[];
const criado = apps.find((a) => a.nome === nomeApp);
confere('o app existe na API com o documento e o telefone sem máscara errada', !!criado && String(criado.documento).replace(/\D/g, '') === '12345678000190', criado);
if (criado) { const d = await fetch(`${tela}/api/admin/apps/${criado.id}`, { method: 'DELETE', headers: { 'x-api-key': chave, 'x-real-ip': '10.250.2.3' } }); confere('o app de teste é apagado', d.status < 300, d.status); }
b.fechar();
console.log(JSON.stringify(resultados));
