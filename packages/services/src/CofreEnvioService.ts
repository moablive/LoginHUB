import { db } from '@loginhub/database';
import { cofreCofres, cofreEnvios, cofreItens, cofreMembros } from '@loginhub/schema';
import { and, desc, eq, isNotNull, lt, sql } from 'drizzle-orm';

/**
 * Envio de senha por link com validade (db/028, 01/12/2026). O navegador cifra o que vai no link com uma chave que só existe
 * no fragmento (#) do endereço; aqui se guardam o texto cifrado, a validade e o contador. Ler a cifra é público (quem tem o
 * link), então TUDO que nega acesso — expirado, revogado, já aberto, inexistente — responde o mesmo "não encontrado".
 *
 * Quem pode criar: qualquer um que LEIA o item (dono ou membro do cofre, também só leitura): compartilhar é mostrar, e quem
 * lê já pode copiar a senha. A máquina do CLI só alcança cofre do próprio dono e, com alcance por cofre, só os liberados.
 */
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const MAX_CIFRA = 16384;
const MAX_ATIVOS_POR_DONO = 200;
const HISTORICO_APOS_MS = 7 * 24 * 60 * 60 * 1000;
const MIN = 60 * 1000;

/** Validade escolhida na tela. `unico` = a primeira abertura gasta o link; se ninguém abrir, vence em 7 dias. */
export const DURACOES = { '30m': 30 * MIN, '24h': 24 * 60 * MIN, '7d': 7 * 24 * 60 * MIN, unico: 7 * 24 * 60 * MIN } as const;
export type Duracao = keyof typeof DURACOES;

export type EstadoEnvio = 'ativo' | 'aberto' | 'expirado' | 'revogado';
export interface EnvioListado {
    id: string;
    criado_em: string;
    expira_em: string;
    uso_unico: boolean;
    aberturas: number;
    estado: EstadoEnvio;
}
export interface OpcoesDeEnvio {
    aparelho?: boolean;
    permitidos?: string[] | null;
}

const erro = (mensagem: string, code: string) => Object.assign(new Error(mensagem), { code });
function uuid(valor: unknown, campo: string): string {
    if (typeof valor !== 'string' || !UUID.test(valor)) throw erro(`${campo} inválido.`, 'VALIDATION');
    return valor.toLowerCase();
}

export class CofreEnvioService {
    /** O cofre existe e `quem` o lê (dono ou membro). Quem não alcança recebe o mesmo "não encontrado" de cofre inexistente. */
    private async podeLer(quem: string, cofreId: string, op: OpcoesDeEnvio): Promise<void> {
        if (op.permitidos && !op.permitidos.includes(cofreId)) throw erro('Item não encontrado.', 'NOT_FOUND');
        const c = await db.select({ dono: cofreCofres.dono }).from(cofreCofres).where(eq(cofreCofres.id, cofreId)).limit(1);
        if (!c[0]) throw erro('Item não encontrado.', 'NOT_FOUND');
        if (c[0].dono === quem) return;
        if (!op.aparelho) {
            const m = await db.select({ papel: cofreMembros.papel }).from(cofreMembros).where(and(eq(cofreMembros.cofreId, cofreId), eq(cofreMembros.membro, quem))).limit(1);
            if (m[0]) return;
        }
        throw erro('Item não encontrado.', 'NOT_FOUND');
    }

    public async criar(quem: string, corpo: { id?: unknown; cofre_id?: unknown; item_id?: unknown; cifra?: unknown; duracao?: unknown }, op: OpcoesDeEnvio = {}): Promise<{ expira_em: string }> {
        const id = uuid(corpo.id, 'id');
        const cofreId = uuid(corpo.cofre_id, 'cofre_id');
        const itemId = uuid(corpo.item_id, 'item_id');
        const duracao = corpo.duracao as Duracao;
        if (typeof duracao !== 'string' || !Object.prototype.hasOwnProperty.call(DURACOES, duracao)) throw erro('Validade inválida.', 'VALIDATION');
        const cifra = corpo.cifra;
        if (typeof cifra !== 'string' || !/^v1\.[A-Za-z0-9+/=]+\.[A-Za-z0-9+/=]+$/.test(cifra) || cifra.length > MAX_CIFRA) throw erro('Conteúdo cifrado inválido.', 'VALIDATION');

        await this.podeLer(quem, cofreId, op);
        // O item, se existe, tem de estar NESTE cofre: senão alguém listaria/revogaria links de item de outro cofre.
        const item = await db.select({ cofreId: cofreItens.cofreId }).from(cofreItens).where(eq(cofreItens.id, itemId)).limit(1);
        if (!item[0] || item[0].cofreId !== cofreId) throw erro('Item não encontrado.', 'NOT_FOUND');

        // Faxina do dono: histórico vencido há mais de 7 dias sai; link já gasto ou revogado, sem cifra, também.
        const limite = new Date(Date.now() - HISTORICO_APOS_MS);
        await db.delete(cofreEnvios).where(and(eq(cofreEnvios.dono, quem), lt(cofreEnvios.expiraEm, limite)));
        const ativos = await db
            .select({ n: sql<number>`count(*)` })
            .from(cofreEnvios)
            .where(and(eq(cofreEnvios.dono, quem), isNotNull(cofreEnvios.cifra), sql`${cofreEnvios.expiraEm} > now()`));
        if (Number(ativos[0]?.n ?? 0) >= MAX_ATIVOS_POR_DONO) throw erro('Muitos links ativos. Revogue os que não precisa mais.', 'VALIDATION');

        const expiraEm = new Date(Date.now() + DURACOES[duracao]);
        const r = await db
            .insert(cofreEnvios)
            .values({ id, dono: quem, cofreId, itemId, cifra, usoUnico: duracao === 'unico', expiraEm })
            .onConflictDoNothing()
            .returning({ id: cofreEnvios.id });
        if (!r[0]) throw erro('Este link já existe.', 'DUPLICATE_ENTRY');
        return { expira_em: expiraEm.toISOString() };
    }

    /** Os links deste item (de qualquer membro que os criou: o dono do cofre vê todos; membro vê os dele). */
    public async listar(quem: string, itemBruto: unknown, op: OpcoesDeEnvio = {}): Promise<EnvioListado[]> {
        const itemId = uuid(itemBruto, 'item');
        const item = await db.select({ cofreId: cofreItens.cofreId }).from(cofreItens).where(eq(cofreItens.id, itemId)).limit(1);
        if (!item[0]) throw erro('Item não encontrado.', 'NOT_FOUND');
        await this.podeLer(quem, item[0].cofreId, op);
        const dono = await db.select({ dono: cofreCofres.dono }).from(cofreCofres).where(eq(cofreCofres.id, item[0].cofreId)).limit(1);
        const ehDono = dono[0]?.dono === quem;
        const linhas = await db
            .select()
            .from(cofreEnvios)
            .where(and(eq(cofreEnvios.itemId, itemId), eq(cofreEnvios.cofreId, item[0].cofreId), ehDono ? undefined : eq(cofreEnvios.dono, quem)))
            .orderBy(desc(cofreEnvios.criadoEm))
            .limit(50);
        const agora = Date.now();
        return linhas.map((l: typeof cofreEnvios.$inferSelect): EnvioListado => ({
            id: l.id,
            criado_em: l.criadoEm.toISOString(),
            expira_em: l.expiraEm.toISOString(),
            uso_unico: l.usoUnico,
            aberturas: l.aberturas,
            estado: l.revogadoEm ? 'revogado' : l.usoUnico && l.aberturas > 0 ? 'aberto' : l.expiraEm.getTime() <= agora ? 'expirado' : 'ativo',
        }));
    }

    /** Revoga: a cifra some na hora. Quem criou ou o dono do cofre. */
    public async revogar(quem: string, idBruto: unknown, op: OpcoesDeEnvio = {}): Promise<void> {
        const id = uuid(idBruto, 'id');
        const e = await db.select({ dono: cofreEnvios.dono, cofreId: cofreEnvios.cofreId }).from(cofreEnvios).where(eq(cofreEnvios.id, id)).limit(1);
        if (!e[0]) throw erro('Link não encontrado.', 'NOT_FOUND');
        await this.podeLer(quem, e[0].cofreId, op);
        const dono = await db.select({ dono: cofreCofres.dono }).from(cofreCofres).where(eq(cofreCofres.id, e[0].cofreId)).limit(1);
        if (e[0].dono !== quem && dono[0]?.dono !== quem) throw erro('Link não encontrado.', 'NOT_FOUND');
        await db.update(cofreEnvios).set({ cifra: null, revogadoEm: new Date() }).where(eq(cofreEnvios.id, id));
    }

    /**
     * PÚBLICO: abre o link. Atômico: o uso único e a validade são conferidos no próprio UPDATE, então duas abas abrindo ao
     * mesmo tempo não levam a cifra as duas. Devolve só a cifra; sem quem pedir, sem log do conteúdo.
     */
    public async abrir(idBruto: unknown): Promise<{ cifra: string; expira_em: string; uso_unico: boolean }> {
        const naoAchou = erro('Link inválido, vencido ou já usado.', 'NOT_FOUND');
        if (typeof idBruto !== 'string' || !UUID.test(idBruto)) throw naoAchou;
        const id = idBruto.toLowerCase();
        const r = await db.execute(sql`
            WITH antes AS (
                SELECT id, cifra FROM cofre_envios
                 WHERE id = ${id} AND cifra IS NOT NULL AND revogado_em IS NULL AND expira_em > now()
                   AND (uso_unico = FALSE OR aberturas = 0)
                   FOR UPDATE
            )
            UPDATE cofre_envios e
               SET aberturas = e.aberturas + 1,
                   aberto_em = now(),
                   cifra = CASE WHEN e.uso_unico THEN NULL ELSE e.cifra END
              FROM antes
             WHERE e.id = antes.id
         RETURNING antes.cifra AS cifra, e.expira_em AS expira_em, e.uso_unico AS uso_unico`);
        const linha = (r as unknown as { rows: { cifra: string; expira_em: Date | string; uso_unico: boolean }[] }).rows[0];
        if (!linha) throw naoAchou;
        return { cifra: linha.cifra, expira_em: new Date(linha.expira_em).toISOString(), uso_unico: linha.uso_unico };
    }
}

export const cofreEnvioService = new CofreEnvioService();
