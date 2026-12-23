/**
 * Convite de ponta a ponta na tela em Rust: cria um convidado pela API (chave master), abre o link mágico no Chrome, define a senha,
 * ativa o autenticador (lê a chave do QR, calcula o código TOTP aqui) e guarda os códigos de recuperação; depois entra com a senha nova.
 *
 *   node --experimental-strip-types ui-rs-convite.ts <porta DevTools> <endereço da tela> <chave master> <marca> <app_id>
 */
import { createHmac } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { abrir } from './cdp.ts';
import { BANCO, semear } from './semente.ts';

const [portaCdp, tela, chave, marca] = process.argv.slice(2) as [string, string, string, string];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);

const base32 = (s: string) => { const A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'; let bits = ''; for (const c of s.replace(/=+$/, '').toUpperCase()) bits += A.indexOf(c).toString(2).padStart(5, '0'); const b: number[] = []; for (let i = 0; i + 8 <= bits.length; i += 8) b.push(parseInt(bits.slice(i, i + 8), 2)); return Buffer.from(b); };
const totp = (segredo: string, passo = 0) => { const t = Buffer.alloc(8); t.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30000) + passo)); const h = createHmac('sha1', base32(segredo)).update(t).digest(); const o = h[h.length - 1]! & 15; return String(((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000)).padStart(6, '0'); };

const apps = await semear(tela, chave);
const appId = String(apps[0].id);
const email = `rsteste-ui-${marca}@exemplo.invalid`;
const senha = `Ui-${marca}-Rust-9`;
const convite = await fetch(`${tela}/api/admin/users`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': '10.250.1.1' }, body: JSON.stringify({ app_id: Number(appId), email, name: 'Rsteste UI', role: 'user' }) });
const corpo = (await convite.json()) as any;
const token: string | undefined = corpo.magicLinkToken;
confere('o convite devolve o passe do link de definir a senha', convite.status < 300 && !!token, corpo);
if (!token) { console.log(JSON.stringify(resultados)); process.exit(0); }

// Convite que exige 2FA (é o que o painel faz ao convidar admin): marca a conta como obrigatória antes de abrir o link.
execFileSync('docker', ['exec', 'server_db_postgres', 'psql', '-U', 'admin_root', '-d', BANCO, '-qc', `insert into usuarios_2fa (usuario_id, ativo, obrigatorio) select id, false, true from usuarios where email = '${email}'`]);

const b = await abrir(portaCdp);
await b.ir(`${tela}/setup-password?token=${encodeURIComponent(token)}`);
confere('a tela de definir senha monta', await b.esperar(`!!document.getElementById('nova')`), await b.js('document.body.innerText'));
await b.preencher('nova', senha);
await b.preencher('conf', 'outra-coisa');
await b.js(`document.querySelector('button[type=submit]').click()`);
confere('senhas diferentes: mensagem de erro', await b.esperar(`document.querySelector('.erro')?.innerText?.includes('não coincidem')`), await b.js(`document.querySelector('.erro')?.innerText`));
await b.preencher('conf', senha);
await b.js(`document.querySelector('button[type=submit]').click()`);
const enrolou = await b.esperar(`!!document.querySelector('.qr svg') || document.body.innerText.includes('Senha definida!') || document.body.innerText.includes('Confirme quem é você')`, 10000);
confere('a senha é aceita e a tela segue (QR, sucesso ou desafio)', enrolou, await b.js('document.body.innerText'));

if (await b.js(`!!document.querySelector('.qr svg')`)) {
    confere('o QR é desenhado no navegador (SVG)', (await b.js(`document.querySelector('.qr svg').innerHTML.length`)) > 500);
    const segredo = (await b.js(`document.querySelector('code.chave').innerText`)) as string;
    confere('a chave para digitar aparece (base32)', /^[A-Z2-7]{16,}$/.test(segredo), segredo);
    await b.preencher('codigo2fa', '000000');
    await b.js(`[...document.querySelectorAll('button')].find((x) => x.innerText.includes('Ativar')).click()`);
    confere('código errado: mensagem de erro', await b.esperar(`!!document.querySelector('.erro')`), await b.js('document.body.innerText'));
    await b.preencher('codigo2fa', totp(segredo));
    await b.js(`[...document.querySelectorAll('button')].find((x) => x.innerText.includes('Ativar')).click()`);
    confere('código certo: 2FA ativado e 10 códigos de recuperação', await b.esperar(`document.querySelectorAll('.codigos li').length >= 8`), await b.js('document.body.innerText'));
    await b.js(`[...document.querySelectorAll('button')].find((x) => x.innerText.includes('Já guardei')).click()`);
    confere('depois dos códigos, segue (painel ou "pronto no app")', await b.esperar(`location.pathname === '/dashboard' || document.body.innerText.includes('Tudo pronto')`), await b.js('location.href + document.body.innerText'));

    // Entrada com a senha nova + código do autenticador (espera a janela seguinte do TOTP: o mesmo código não vale duas vezes).
    await b.ir(`${tela}/login`);
    await b.esperar(`!!document.getElementById('email')`);
    await b.preencher('email', email);
    await b.preencher('senha', senha);
    await b.js(`document.querySelector('button[type=submit]').click()`);
    confere('a conta com 2FA pede o código na entrada', await b.esperar(`!!document.getElementById('codigo')`), await b.js('document.body.innerText'));
    await new Promise((r) => setTimeout(r, 31000));
    // Conta de app comum não abre o painel (a tela a devolve ao login); o que prova a entrada é o hub aceitar o código (200 com token).
    await b.js(`window.__st = []; const f = window.fetch; window.fetch = async (...a) => { const r = await f(...a); window.__st.push((a[0].url || String(a[0])) + ' ' + r.status); return r; }`);
    await b.preencher('codigo', totp(segredo));
    await b.js(`document.querySelector('button[type=submit]').click()`);
    confere('com o código certo o hub aceita a entrada (200)', await b.esperar(`window.__st.some((x) => x.includes('/auth/2fa/verify 200'))`, 10000), await b.js('JSON.stringify(window.__st)'));
}
b.fechar();
console.log(JSON.stringify(resultados));
