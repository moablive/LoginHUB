/** Roteiro de apoio: entra como master e despeja o texto da tela e os erros do console (para achar o que a tela não mostra). */
import { abrir } from './cdp.ts';
const [portaCdp, tela, chave] = process.argv.slice(2) as [string, string, string];
const b = await abrir(portaCdp);
await b.cmd('Runtime.enable'); await b.cmd('Log.enable');
await b.ir(`${tela}/login`);
await b.esperar(`!!document.getElementById('email')`);
await b.preencher('email', 'master@infra.local');
await b.preencher('senha', chave);
await b.js(`document.querySelector('button[type=submit]').click()`);
await new Promise((r) => setTimeout(r, 4000));
const texto = await b.js(`document.body.innerText`);
const html = await b.js(`document.body.innerHTML.length`);
b.fechar();
console.log(JSON.stringify([['texto', true, String(texto).slice(0, 400) + ' | html=' + html]]));
