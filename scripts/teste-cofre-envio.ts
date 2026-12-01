// Teste do envio de senha por link (db/028): ida e volta, chave errada, dado associado, adulteração.
// Rodar: npx tsx scripts/teste-cofre-envio.ts (precisa de @noble instalado, como o teste-cofre-cripto.ts).
import { montarEnvio, chaveDoFragmento, abrirEnvio } from '../apps/ui/src/features/cofre/envio';
let falhas = 0;
const ok = (n: string, c: boolean) => { console.log(`${c ? 'OK  ' : 'FALHA'} ${n}`); if (!c) falhas++; };
const ORIGEM = 'https://loginhub.astralwavelabel.com';
const item = { titulo: 'PayPal', usuario: 'astralwavelabel@gmail.com', senha: 'S3nh@-çãõ-€€', url: 'https://www.paypal.com/signin' };
const m = montarEnvio(item, ORIGEM);
const [base, frag] = m.link.split('#') as [string, string];
ok('link tem /e/<id>#<chave>', base === `${ORIGEM}/e/${m.id}` && /^[A-Za-z0-9_-]{43}$/.test(frag));
ok('cifra v1 sem o texto claro', m.cifra.startsWith('v1.') && !m.cifra.includes('paypal') && !m.cifra.includes('S3nh'));
const k = chaveDoFragmento('#' + frag)!;
ok('chave do fragmento tem 32 bytes', k?.length === 32);
const c = abrirEnvio(m.id, k, m.cifra);
ok('ida e volta (acentos e símbolos)', c.senha === item.senha && c.usuario === item.usuario && c.url === item.url && c.titulo === 'PayPal');
const falha = (f: () => unknown) => { try { f(); return ''; } catch (e) { return (e as Error).message; } };
ok('chave de outro link não abre', falha(() => abrirEnvio(m.id, chaveDoFragmento(montarEnvio(item, ORIGEM).link.split('#')[1]!)!, m.cifra)) === 'CHAVE_ERRADA');
ok('cifra de um id não abre sob outro id (dado associado)', falha(() => abrirEnvio('00000000-0000-4000-8000-000000000000', k, m.cifra)) === 'CHAVE_ERRADA');
const p = m.cifra.split('.');
ok('cifra adulterada é recusada', falha(() => abrirEnvio(m.id, k, `${p[0]}.${p[1]}.${p[2]!.slice(0, -4)}AAAA`)) === 'CHAVE_ERRADA');
ok('fragmento ausente, curto ou inválido → null', chaveDoFragmento('') === null && chaveDoFragmento('#abc') === null && chaveDoFragmento('#' + 'A'.repeat(42) + '!') === null);
ok('duas cifras do mesmo conteúdo diferem (nonce)', montarEnvio(item, ORIGEM).cifra !== montarEnvio(item, ORIGEM).cifra);
console.log(falhas ? `${falhas} falha(s)` : 'tudo certo');
process.exit(falhas ? 1 : 0);
