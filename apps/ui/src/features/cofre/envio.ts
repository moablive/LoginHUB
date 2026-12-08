/**
 * Envio de senha por link com validade (01/12/2026, db/028). TUDO acontece aqui, no navegador:
 *
 *   chave aleatória (256 bits) ──cifra──► { titulo, usuario, senha, url }   (XChaCha20-Poly1305, envelope "v1.")
 *   link = <origem>/e/<id>#<chave em base64url>
 *
 * A chave mora SÓ no fragmento (#) do link: o navegador nunca o envia ao servidor, que guarda apenas o texto cifrado, a
 * validade e o contador (não consegue ler o que foi enviado, nem com o banco na mão). O dado associado amarra a cifra ao id do
 * envio, então o servidor não troca o conteúdo de um link pelo de outro. Entram usuário, senha, site e, quando o item tem, a chave
 * do 2FA (01/12/2026: quem recebe vê o código ao vivo, que muda a cada 30 s); notas e anexos não entram. Mesma biblioteca do resto do cofre (cripto.ts, @noble).
 */
import { b64, cifrarJson, decifrarJson, deB64, lerTotp, novaChave, novoId } from './cripto';

export interface ConteudoEnvio {
  v: 1;
  titulo: string;
  usuario: string;
  senha: string;
  url: string;
  /** Chave do 2FA (base32 ou otpauth://), só se o item tem e ela é válida. A página do link calcula o código ao vivo. */
  totp?: string;
  /** Ícone que o dono escolheu para o item (data:image reduzido); a página do link o mostra no topo. */
  icone?: string;
}

export type DuracaoEnvio = '30m' | '24h' | '7d' | 'unico';

export const DURACOES_ENVIO: { valor: DuracaoEnvio; rotulo: string; texto: string }[] = [
  { valor: '30m', rotulo: '30 min', texto: 'vale por 30 minutos' },
  { valor: '24h', rotulo: '24 horas', texto: 'vale por 24 horas' },
  { valor: '7d', rotulo: '7 dias', texto: 'vale por 7 dias' },
  { valor: 'unico', rotulo: 'Uma vez', texto: 'abre uma única vez (se ninguém abrir, vence em 7 dias)' },
];

/** Só imagem embutida (png, jpeg, webp): nunca vira outro esquema de URL. */
export const ICONE_VALIDO = /^data:image\/(png|jpeg|webp);base64,[a-z0-9+/=]+$/i;

const adEnvio = (id: string) => `cofre-envio:${id}`;

const paraB64Url = (bytes: Uint8Array): string => b64(bytes).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
const deB64Url = (s: string): Uint8Array => deB64(s.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - (s.length % 4)) % 4));

/** Cifra o conteúdo com uma chave nova e devolve o id, o texto cifrado e o link completo (a chave só existe nele). */
export function montarEnvio(item: { titulo: string; usuario: string; senha: string; url: string; totp?: string; icone?: string }, origem = window.location.origin) {
  const id = novoId();
  const chave = novaChave();
  const conteudo: ConteudoEnvio = { v: 1, titulo: item.titulo, usuario: item.usuario, senha: item.senha, url: item.url };
  if (item.totp && lerTotp(item.totp)) conteudo.totp = item.totp.trim();
  if (item.icone && ICONE_VALIDO.test(item.icone)) conteudo.icone = item.icone;
  return { id, cifra: cifrarJson(chave, conteudo, adEnvio(id)), link: `${origem}/e/${id}#${paraB64Url(chave)}` };
}

/** Lê a chave do fragmento do endereço ("#<chave>"); `null` se faltar ou não for uma chave de 256 bits. */
export function chaveDoFragmento(fragmento: string): Uint8Array | null {
  const limpo = fragmento.replace(/^#/, '').trim();
  if (!/^[A-Za-z0-9_-]{43}$/.test(limpo)) return null;
  try {
    const chave = deB64Url(limpo);
    return chave.length === 32 ? chave : null;
  } catch {
    return null;
  }
}

/** Abre o texto cifrado que o servidor devolveu. Lança `CHAVE_ERRADA` se a chave do link não confere. */
export function abrirEnvio(id: string, chave: Uint8Array, cifra: string): ConteudoEnvio {
  const c = decifrarJson<ConteudoEnvio>(chave, cifra, adEnvio(id));
  if (c?.v !== 1) throw new Error('ENVELOPE_DESCONHECIDO');
  return c;
}
