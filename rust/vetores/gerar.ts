// Gera rust/loginhub-core/tests/vetores.json com o cripto.ts ATUAL (a referência): a versão Rust tem de reproduzir
// cada saída byte a byte. Roda uma vez (empacotado com esbuild); sai do repositório junto com o TypeScript.
import { xchacha20poly1305 } from '@noble/ciphers/chacha.js';
import { writeFileSync } from 'node:fs';
import {
  adAparelho, adCofre, adContaKit, adContaPrf, adContaSenha, adItem, b64, chaveDoKit, chaveDoPrf, chaveMestraDe,
  cifrar, codigoTotp, deB64, kitDeTexto, lerTotp, paraBase32,
} from '../../apps/ui/src/features/cofre/cripto';
import { abrirCofreSelado, abrirPar, codigoDaChave, novoParDaPessoa, protegerPar, provaDoMembro, selarCofre } from '../../apps/ui/src/features/cofre/compartilhar';
import { assinarEntrada, desafioDoPasse, mensagemDaEntrada, novaChaveDeEntrada } from '../../apps/ui/src/features/cofre/entrada';
import { adSelo, codigoDoPedido, novoParDoAparelho, provaDoAparelho, selar } from '../../apps/ui/src/features/cofre/pareamento';

const te = new TextEncoder();
const bytes = (n: number, passo = 1, ini = 0) => Uint8Array.from({ length: n }, (_, i) => (ini + i * passo) & 255);
const hex = (u: Uint8Array) => Array.from(u, (b) => b.toString(16).padStart(2, '0')).join('');

const saida: Record<string, unknown> = {};

// base64 / base32
saida.base = [0, 1, 2, 3, 5, 10, 32].map((n) => ({ hex: hex(bytes(n, 7, 3)), b64: b64(bytes(n, 7, 3)), b32: paraBase32(bytes(n, 7, 3)) }));

// envelope com nonce fixo (mesmo formato do cifrar): a Rust tem de gerar a MESMA string
const chave = bytes(32, 3, 1);
const nonce = bytes(24, 5, 2);
saida.envelope = [
  { chave: hex(chave), nonce: hex(nonce), ad: 'cofre-item:c1:i1', texto: hex(te.encode('{"titulo":"ação ñ","senha":"x"}')) },
  { chave: hex(chave), nonce: hex(nonce), ad: '', texto: '' },
].map((v) => {
  const cifra = xchacha20poly1305(chave, nonce, te.encode(v.ad)).encrypt(Uint8Array.from(Buffer.from(v.texto, 'hex')));
  return { ...v, envelope: `v1.${b64(nonce)}.${b64(cifra)}` };
});

// envelope produzido pelo cifrar() de verdade (nonce sorteado): a Rust tem de abrir
saida.abrir = ['cofre:dono:1', 'cofre-aparelho:dono:ap1'].map((ad) => ({
  chave: hex(chave), ad, texto: hex(te.encode(`segredo de ${ad}`)), envelope: cifrar(chave, te.encode(`segredo de ${ad}`), ad),
}));

// argon2id (NFKC: "e" + acento combinante tem de virar "é")
const salt = b64(bytes(16, 9, 4));
const senhas = ['correct horse battery staple', 'café çã ñ ①'];
saida.argon = [];
for (const [p, t, m] of [[senhas[0]!, 1, 64], [senhas[1]!, 2, 256], [senhas[1]!, 3, 65536]] as const) {
  (saida.argon as unknown[]).push({ senha: p, t, m, p_: 1, salt, chave_b64: b64(await chaveMestraDe(p, { alg: 'argon2id', t, m, p: 1, salt })) });
}

// kit e PRF
const kit = bytes(32, 11, 5);
const kitTexto = paraBase32(kit).match(/.{1,4}/g)!.join('-');
saida.kit = { bytes: hex(kit), texto: kitTexto, chave: hex(chaveDoKit(kit)), lido: hex(kitDeTexto(kitTexto.toLowerCase().replace(/-/g, ' '))) };
saida.prf = { prf: hex(bytes(32, 13, 7)), chave: hex(chaveDoPrf(bytes(32, 13, 7))) };

// dados associados
saida.ad = { conta_senha: adContaSenha('d'), conta_kit: adContaKit('d'), cofre: adCofre('d', 'x'), item: adItem('c', 'i'), aparelho: adAparelho('d', 'a'), prf: adContaPrf('d', 'k') };

// TOTP (RFC 6238 e URIs)
const segredoRfc = te.encode('12345678901234567890');
const base32Rfc = paraBase32(segredoRfc);
saida.totp = [59_000, 1_111_111_109_000, 1_234_567_890_000, 2_000_000_000_000].flatMap((agora) =>
  [6, 8].map((digitos) => ({
    entrada: `otpauth://totp/x?secret=${base32Rfc}&digits=${digitos}&period=30`, agora_ms: agora,
    codigo: codigoTotp(lerTotp(`otpauth://totp/x?secret=${base32Rfc}&digits=${digitos}&period=30`)!, agora),
  })),
);
saida.totp_entradas = ['JBSW Y3DP-EHPK 3PXP', 'jbswy3dpehpk3pxp', 'otpauth://totp/a?secret=JBSWY3DPEHPK3PXP&period=60&digits=8', 'otpauth://totp/a?secret=JBSWY3DPEHPK3PXP&period=999&digits=7', 'curta', 'otpauth://totp/a?issuer=x', '']
  .map((e) => {
    const t = lerTotp(e);
    return { entrada: e, valido: t !== null, segredo: t ? hex(t.segredo) : null, digitos: t?.digitos ?? null, periodo: t?.periodo ?? null, codigo: t ? codigoTotp(t, 1_700_000_000_000) : null };
  });

// pareamento (selo X25519): a Rust tem de abrir o que o TypeScript selou, e reproduzir código e prova
const par = await novoParDoAparelho();
const idPedido = '7c1d2e3f-0000-4000-8000-000000000001';
const chaveConta = bytes(32, 17, 9);
saida.pareamento = {
  publica: par.publica, privada: par.privada, ad: adSelo('master', 'ap1'),
  conta: { chave_b64: b64(chaveConta), selo: await selar(par.publica, { tipo: 'conta', chave: b64(chaveConta) }, adSelo('master', 'ap1')) },
  cofres: { selo: await selar(par.publica, { tipo: 'cofres', cofres: [{ id: 'c1', nome: 'Sul Alientos', chave: b64(bytes(32, 19, 3)) }] }, adSelo('master', 'ap1')) },
  id_pedido: idPedido, codigo: codigoDoPedido(idPedido, par.publica),
  prova: provaDoAparelho(chaveConta, 'master', 'ap1', par.publica),
};

// cofre compartilhado, par da pessoa e entrada pelo cofre: a Rust tem de abrir o que o TypeScript fez
const dono = await novoParDaPessoa();
const membro = await novoParDaPessoa();
const chaveDoCofre = b64(bytes(32, 11, 5));
const contaMembro = bytes(32, 13, 7);
const selo = await selarCofre({ parDoDono: dono, dono: 'u:1', membro: 'u:2', publicaDoMembro: membro.publica, cofreId: 'cx1', chave: chaveDoCofre, nome: 'Equipe ação', icone: 'casa', cor: 'azul' });
const reg = protegerPar(contaMembro, 'u:2', membro);
const entrada = await novaChaveDeEntrada();
const passe = `h.${Buffer.from(JSON.stringify({ ch: 'desafio-xyz' })).toString('base64url')}.s`;
saida.compartilhar = {
  dono_publica: dono.publica, membro_publica: membro.publica, membro_privada: membro.privada, conta_membro_b64: b64(contaMembro),
  registro_par: reg, codigo: codigoDaChave(membro.publica), chave_cofre: chaveDoCofre, selo,
  prova: provaDoMembro(contaMembro, 'u:1', 'cx1', 'u:2', membro.publica),
  entrada: { publica: entrada.publica, privada: entrada.privada, mensagem: mensagemDaEntrada('entrar', 7, 9, desafioDoPasse(passe)), assinatura: await assinarEntrada(entrada.privada, mensagemDaEntrada('entrar', 7, 9, desafioDoPasse(passe))), passe },
};
void abrirCofreSelado; void abrirPar;

writeFileSync(process.argv[2]!, JSON.stringify(saida, null, 1));
console.log('ok');
