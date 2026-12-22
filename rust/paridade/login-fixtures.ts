/**
 * Dados de teste do roteiro de paridade do login: hash bcrypt da senha de teste, um segredo TOTP já CIFRADO como a API Node
 * o grava (AES-256-GCM, `TWOFA_ENC_KEY`) e códigos de recuperação com o HMAC que a API guarda. Imprime um JSON e nada mais.
 * Roda dentro do contêiner Node (`ts-node --transpile-only`), que tem a chave no ambiente; a senha é só de teste.
 *
 *   login-fixtures.ts <senha>
 */
import { createCipheriv, createHmac, randomBytes } from 'crypto';
// eslint-disable-next-line @typescript-eslint/no-var-requires
const bcrypt = require('bcryptjs');

const senha = process.argv[2] as string;
const bruta = process.env.TWOFA_ENC_KEY as string;
const chave = /^[0-9a-fA-F]{64}$/.test(bruta) ? Buffer.from(bruta, 'hex') : Buffer.from(bruta, 'base64');

const B32 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
const base32 = (buf: Buffer): string => {
    let bits = 0, valor = 0, saida = '';
    for (const byte of buf) {
        valor = (valor << 8) | byte;
        bits += 8;
        while (bits >= 5) { saida += B32[(valor >>> (bits - 5)) & 31]; bits -= 5; }
    }
    if (bits > 0) saida += B32[(valor << (5 - bits)) & 31];
    return saida;
};

const secret = base32(randomBytes(20));
const iv = randomBytes(12);
const c = createCipheriv('aes-256-gcm', chave, iv);
const ct = Buffer.concat([c.update(secret, 'utf8'), c.final()]);
const cifrado = `v1:${iv.toString('base64')}:${c.getAuthTag().toString('base64')}:${ct.toString('base64')}`;

const ALFA = 'ABCDEFGHJKMNPQRSTUVWXYZ23456789';
const codigo = (): string => {
    const chars = Array.from(randomBytes(10), (b) => ALFA[b % ALFA.length]).join('');
    return `${chars.slice(0, 5)}-${chars.slice(5)}`;
};
const backups = Array.from({ length: 4 }, () => {
    const cod = codigo();
    return { codigo: cod, hmac: createHmac('sha256', chave).update(cod.replace(/[\s-]/g, '').toUpperCase()).digest('hex') };
});

console.log(JSON.stringify({ hash: bcrypt.hashSync(senha, 10), secret, cifrado, backups }));
