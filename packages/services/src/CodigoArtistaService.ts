import crypto from 'crypto';
import { db } from '@loginhub/database';
import { aplicativos, codigosAcesso, usuarios } from '@loginhub/schema';
import { and, eq, isNull } from 'drizzle-orm';
import { emailService } from './EmailService';
import { buildCodigoArtistaEmail } from './templates/codigoArtistaEmail';

// ==========================================
// CÓDIGO DE ACESSO DO ARTISTA (db/034_codigo_artista.sql)
// ==========================================
//
// Pedido de 16/12/2026 (Astral Wave): o artista entra com um código único, enviado por e-mail, e o aparelho novo
// pede liberação ao dono pelo hub. Este serviço só cuida do CÓDIGO (gerar, achar a conta, mostrar ao admin, reenviar,
// revogar). Aparelho, liberação e sessão são do AuthService, o mesmo caminho da conta de CPF da Sul.
//
//   - 12 caracteres Crockford (sem I, L, O, U), de CSPRNG: 60 bits. Aparece como AW-XXXX-XXXX-XXXX;
//   - o login acha a conta pelo HMAC (nunca compara texto), e o código é cifrado (AES-256-GCM) para o admin ver;
//   - o primeiro uso vale por CODIGO_ARTISTA_DIAS (7); depois de usado não expira (o aparelho liberado é quem manda);
//   - código novo revoga o antigo (reenviar = trocar), e a troca derruba as sessões (o chamador cuida).

const ALFABETO = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
const TAMANHO = 12;
export const CODIGO_ARTISTA_DIAS = Number(process.env.CODIGO_ARTISTA_DIAS) > 0 ? Number(process.env.CODIGO_ARTISTA_DIAS) : 7;

const segredo = (): string => {
    const s = process.env.JWT_SECRET;
    if (!s) throw new Error('ERRO_INTERNO');
    return s;
};
const chaveHmac = (): Buffer => crypto.createHmac('sha256', segredo()).update('codigo-artista-hmac-v1').digest();
const chaveAes = (): Buffer => crypto.createHmac('sha256', segredo()).update('codigo-artista-aes-v1').digest();

const hashDoCodigo = (corpo: string): string => crypto.createHmac('sha256', chaveHmac()).update(`codigo:${corpo}`).digest('hex');

const cifrar = (texto: string): string => {
    const iv = crypto.randomBytes(12);
    const c = crypto.createCipheriv('aes-256-gcm', chaveAes(), iv);
    const dados = Buffer.concat([c.update(texto, 'utf8'), c.final()]);
    return [iv, c.getAuthTag(), dados].map((b) => b.toString('base64url')).join('.');
};
const decifrar = (cifrado: string): string => {
    const [iv, tag, dados] = cifrado.split('.').map((p) => Buffer.from(p ?? '', 'base64url'));
    if (!iv || !tag || !dados) throw new Error('ERRO_INTERNO');
    const d = crypto.createDecipheriv('aes-256-gcm', chaveAes(), iv);
    d.setAuthTag(tag);
    return Buffer.concat([d.update(dados), d.final()]).toString('utf8');
};

/** Texto digitado → os 12 caracteres canônicos (ou null). Aceita minúsculas, espaços, hífens e o prefixo AW. */
export const normalizarCodigo = (texto: unknown): string | null => {
    if (typeof texto !== 'string' || texto.length > 40) return null;
    let t = texto.toUpperCase().replace(/[^0-9A-Z]/g, '').replace(/O/g, '0').replace(/[IL]/g, '1');
    if (t.length === TAMANHO + 2 && t.startsWith('AW')) t = t.slice(2);
    if (t.length !== TAMANHO) return null;
    for (const ch of t) if (!ALFABETO.includes(ch)) return null;
    return t;
};

const formatar = (corpo: string): string => `AW-${corpo.slice(0, 4)}-${corpo.slice(4, 8)}-${corpo.slice(8, 12)}`;

const sortear = (): string => {
    let out = '';
    while (out.length < TAMANHO) {
        for (const b of crypto.randomBytes(TAMANHO * 2)) {
            if (b < 224 && out.length < TAMANHO) out += ALFABETO[b % 32]; // 224 = 7 × 32: sem viés
        }
    }
    return out;
};

export interface CodigoDoUsuario {
    id: string;
    codigo: string;
    final: string;
    criadoEm: Date;
    expiraEm: Date;
    enviadoEm: Date | null;
    primeiroUsoEm: Date | null;
}

export class CodigoArtistaService {
    /** Gera um código novo para o usuário e revoga o ativo (se houver). Devolve o código em texto UMA vez. */
    public async gerar(usuarioId: number, appId: number, por: string | null = null): Promise<CodigoDoUsuario> {
        const id = crypto.randomUUID();
        const corpo = sortear();
        const expiraEm = new Date(Date.now() + CODIGO_ARTISTA_DIAS * 86_400_000);
        await db.transaction(async (tx) => {
            await tx.update(codigosAcesso).set({ revogadoEm: new Date(), revogadoPor: por ?? 'troca de código' })
                .where(and(eq(codigosAcesso.usuarioId, usuarioId), isNull(codigosAcesso.revogadoEm)));
            await tx.insert(codigosAcesso).values({
                id, usuarioId, appId, codigoHash: hashDoCodigo(corpo), codigoCifrado: cifrar(corpo), final: corpo.slice(-4), expiraEm,
            });
        });
        return { id, codigo: formatar(corpo), final: corpo.slice(-4), criadoEm: new Date(), expiraEm, enviadoEm: null, primeiroUsoEm: null };
    }

    /** App do usuário e se ele usa código (para o admin gerar/enviar sem conhecer o banco). */
    public async appDoUsuario(usuarioId: number): Promise<{ appId: number; loginPorCodigo: boolean } | null> {
        const [u] = await db.select({ appId: usuarios.appId, loginPorCodigo: aplicativos.loginPorCodigo })
            .from(usuarios).innerJoin(aplicativos, eq(usuarios.appId, aplicativos.id)).where(eq(usuarios.id, usuarioId)).limit(1);
        return u?.appId ? { appId: u.appId, loginPorCodigo: u.loginPorCodigo } : null;
    }

    public async appUsaCodigo(appId: number): Promise<boolean> {
        const [a] = await db.select({ v: aplicativos.loginPorCodigo }).from(aplicativos).where(eq(aplicativos.id, appId)).limit(1);
        return !!a?.v;
    }

    /** O código ativo do usuário (para a ficha do admin). */
    public async doUsuario(usuarioId: number): Promise<CodigoDoUsuario | null> {
        const [l] = await db.select().from(codigosAcesso)
            .where(and(eq(codigosAcesso.usuarioId, usuarioId), isNull(codigosAcesso.revogadoEm))).limit(1);
        if (!l) return null;
        return { id: l.id, codigo: formatar(decifrar(l.codigoCifrado)), final: l.final, criadoEm: l.criadoEm, expiraEm: l.expiraEm, enviadoEm: l.enviadoEm, primeiroUsoEm: l.primeiroUsoEm };
    }

    /** Todos os códigos ativos de um app, por usuário (para a lista do painel). */
    public async doApp(appId: number): Promise<Array<CodigoDoUsuario & { usuarioId: number }>> {
        const linhas = await db.select().from(codigosAcesso).where(and(eq(codigosAcesso.appId, appId), isNull(codigosAcesso.revogadoEm)));
        return linhas.map((l) => ({ id: l.id, usuarioId: l.usuarioId, codigo: formatar(decifrar(l.codigoCifrado)), final: l.final, criadoEm: l.criadoEm, expiraEm: l.expiraEm, enviadoEm: l.enviadoEm, primeiroUsoEm: l.primeiroUsoEm }));
    }

    /**
     * Acha a conta do código digitado. null = código inexistente, revogado, ou nunca usado e vencido.
     * Não diz qual dos casos: o chamador responde sempre CODIGO_INVALIDO.
     */
    public async achar(texto: unknown): Promise<{ id: string; usuarioId: number; appId: number; primeiroUso: boolean } | null> {
        const corpo = normalizarCodigo(texto);
        if (!corpo) return null;
        const [l] = await db.select().from(codigosAcesso).where(eq(codigosAcesso.codigoHash, hashDoCodigo(corpo))).limit(1);
        if (!l || l.revogadoEm) return null;
        if (!l.primeiroUsoEm && l.expiraEm.getTime() < Date.now()) return null;
        return { id: l.id, usuarioId: l.usuarioId, appId: l.appId, primeiroUso: !l.primeiroUsoEm };
    }

    public async marcarUso(id: string): Promise<void> {
        await db.update(codigosAcesso).set({ primeiroUsoEm: new Date() }).where(and(eq(codigosAcesso.id, id), isNull(codigosAcesso.primeiroUsoEm)));
    }

    public async revogar(usuarioId: number, por: string | null): Promise<boolean> {
        const r = await db.update(codigosAcesso).set({ revogadoEm: new Date(), revogadoPor: por ?? 'admin' })
            .where(and(eq(codigosAcesso.usuarioId, usuarioId), isNull(codigosAcesso.revogadoEm))).returning({ id: codigosAcesso.id });
        return r.length > 0;
    }

    /** Envia o código por e-mail. `html` próprio do app pode trazer `__CODIGO__`; sem ele vale o modelo do hub. */
    public async enviar(usuarioId: number, codigo: string, html?: string | null): Promise<boolean> {
        const [u] = await db.select({ nome: usuarios.nome, email: usuarios.email, appId: usuarios.appId, appNome: aplicativos.nome, appLogo: aplicativos.logo })
            .from(usuarios).innerJoin(aplicativos, eq(usuarios.appId, aplicativos.id)).where(eq(usuarios.id, usuarioId)).limit(1);
        if (!u) return false;
        const corpo = html
            ? html.replace(/__CODIGO__/g, codigo)
            : buildCodigoArtistaEmail({ appName: u.appNome, appLogo: u.appLogo ?? null, nome: u.nome, codigo, dias: CODIGO_ARTISTA_DIAS });
        const ok = await emailService.sendEmail(u.email, `Seu código de acesso ao ${u.appNome}`, corpo, { appId: String(u.appId), appNome: u.appNome });
        if (ok) await db.update(codigosAcesso).set({ enviadoEm: new Date() }).where(and(eq(codigosAcesso.usuarioId, usuarioId), isNull(codigosAcesso.revogadoEm)));
        return ok;
    }
}

export const codigoArtistaService = new CodigoArtistaService();
