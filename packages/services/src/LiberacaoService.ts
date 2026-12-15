import { createHash, randomBytes, randomUUID, timingSafeEqual } from 'node:crypto';
import { db } from '@loginhub/database';
import { aparelhosLiberados, liberacoesAparelho, usuarios, usuariosPasskeys } from '@loginhub/schema';
import type { AparelhoDoLogin, LiberacaoDeAparelho } from '@loginhub/schema';
import { and, desc, eq, gt, inArray, isNotNull, isNull, lt, sql } from 'drizzle-orm';
import { aparelhoService } from './AparelhoService';

/**
 * Liberação do aparelho pelo hub (12/12/2026, db/031, pedido do dono da Sul Alimentos:
 * "depois de digitar CPF + CPF ele deve enviar o pedido de liberar pelo LoginHUB da Sul
 * Alimentos e, se já tiver liberado, não deve pedir novamente").
 *
 * Só conta de CPF, só em app com `aplicativos.liberacao_aparelho` (celular e computador desde db/032, abaixo):
 *   1. CPF + senha num celular que ainda não é confiável abrem um pedido (um por
 *      aparelho: logar de novo no mesmo celular reaproveita o pedido aberto).
 *   2. O app é avisado por webhook (`LOGIN_LIBERACAO_WEBHOOKS`) e um admin do app libera
 *      ou recusa no painel do hub (Usuários do app → "Aparelhos esperando liberação").
 *   3. O celular pergunta em `/auth/qr/estado`; liberado, troca o pedido UMA vez por
 *      sessão e recebe a chave do aparelho (db/021). Daí em diante o mesmo aparelho entra
 *      só com CPF + CPF, sem pedido. Se o celular fechou antes, o próximo CPF + CPF dele
 *      encontra o pedido liberado e entra direto.
 *
 * Desde a revisão do mesmo dia (db/032, "eu posso liberar quantos dispositivos quiser; deve ficar registrado no
 * LoginHUB"), vale no celular E no computador, e cada aparelho liberado ganha uma linha em `aparelhos_liberados`,
 * sem limite por conta e fora da regra das vagas: entra com CPF + CPF enquanto o admin não o remover. Logout não
 * remove. O cofre do hub segue nas vagas de sempre (AparelhoService).
 *
 * Desde 15/12/2026 (db/033) o Telegram do bot também pede liberação, e o celular liberado cadastra a biometria dele:
 * com passkey, aquele celular não entra mais só com a senha (ver `temBiometria` e BiometriaAparelhoService).
 *
 * A liberação faz o papel do segundo fator: quem sabe só o CPF não entra sem um admin
 * olhar o nome do aparelho, o IP e a hora e decidir. Por isso o pedido não abre nada
 * sozinho e o limite de pedidos abertos por conta segura quem tentar encher a fila.
 */

const PEDIDO_TTL_MS = 24 * 60 * 60 * 1000;
const MAX_ABERTOS_POR_CONTA = 5;
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const CONFIANCA_RE = /^[A-Za-z0-9_-]{43}$/;
const hashDaChave = (chave: string): string => createHash('sha256').update(chave).digest('hex');

/** Aparelhos que passam pela liberação: celular, computador (db/032) e o Telegram do bot (db/033). O cofre, não. */
export const tipoLiberavel = (tipo: string): boolean => tipo === 'celular' || tipo === 'celular2' || tipo === 'computador' || tipo === 'telegram';
/** Na lista de liberados o segundo celular do motorista é só "celular": não há vaga, há aparelhos. */
export const tipoDaLista = (tipo: string): 'computador' | 'telegram' | 'celular' => (tipo === 'computador' || tipo === 'telegram' ? tipo : 'celular');

type Linha = typeof liberacoesAparelho.$inferSelect;
type Conta = { id: number; nome: string; email: string };

export interface AvisoDeLiberacao {
    id: string;
    appId: number;
    usuarioId: number;
    nome: string;
    login: string;
    aparelhoNome: string | null;
    tipo: string;
    ip: string | null;
    criadoEm: string;
}

const estadoDe = (l: Linha): LiberacaoDeAparelho['estado'] => {
    if (l.recusadoEm) return 'recusado';
    if (l.aprovadoEm) return 'liberado';
    return l.expiraEm.getTime() <= Date.now() ? 'vencido' : 'pendente';
};

/** `LOGIN_LIBERACAO_WEBHOOKS="2=https://api.sulalimentos.com/api/seguranca/aviso-liberacao"`; chave igual à do bloqueio. */
const webhookDoApp = (appId: number): string | null => {
    for (const par of (process.env.LOGIN_LIBERACAO_WEBHOOKS ?? '').split(';')) {
        const [id, ...resto] = par.split('=');
        const url = resto.join('=').trim();
        if (id && Number(id.trim()) === appId && url) return url;
    }
    return null;
};

const avisarApp = (aviso: AvisoDeLiberacao): void => {
    const url = webhookDoApp(aviso.appId);
    const chave = process.env.LOGIN_BLOQUEIO_WEBHOOK_KEY;
    if (!url || !chave) return;
    // Fire-and-forget: o pedido já está gravado e aparece no painel; o app fora do ar
    // só deixa de avisar a equipe, não trava o login.
    void fetch(url, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'x-api-key': chave },
        body: JSON.stringify(aviso),
        signal: AbortSignal.timeout(5000),
    })
        .then((r) => { if (!r.ok) console.error(`[liberacao] webhook do app ${aviso.appId} respondeu ${r.status}.`); })
        .catch((e) => console.error(`[liberacao] webhook do app ${aviso.appId} falhou:`, e?.message ?? e));
};

export class LiberacaoService {
    private async porId(id: unknown): Promise<Linha | null> {
        if (typeof id !== 'string' || !UUID_RE.test(id)) return null;
        const [l] = await db.select().from(liberacoesAparelho).where(eq(liberacoesAparelho.id, id)).limit(1);
        return l ?? null;
    }

    /**
     * CPF + senha certos num celular não confiável. Devolve o pedido aberto deste aparelho
     * (ou um novo) e se ele já foi liberado. Recusado não volta: o próximo login abre outro.
     */
    async pedir(conta: Conta, appId: number, aparelho: AparelhoDoLogin): Promise<{ id: string; estado: 'pendente' | 'liberado'; expiresIn: number }> {
        if (!aparelho.id) throw new Error('APARELHO_DESCONHECIDO');
        const agora = new Date();
        const [aberto] = await db.select().from(liberacoesAparelho).where(and(
            eq(liberacoesAparelho.usuarioId, conta.id), eq(liberacoesAparelho.appId, appId),
            eq(liberacoesAparelho.aparelhoId, aparelho.id), eq(liberacoesAparelho.tipo, aparelho.tipo),
            isNull(liberacoesAparelho.recusadoEm), isNull(liberacoesAparelho.consumidoEm), gt(liberacoesAparelho.expiraEm, agora),
        )).orderBy(desc(liberacoesAparelho.criadoEm)).limit(1);
        if (aberto) {
            const expiresIn = Math.max(1, Math.floor((aberto.expiraEm.getTime() - agora.getTime()) / 1000));
            return { id: aberto.id, estado: aberto.aprovadoEm ? 'liberado' : 'pendente', expiresIn };
        }

        const [{ n }] = await db.select({ n: sql<number>`count(*)::int` }).from(liberacoesAparelho).where(and(
            eq(liberacoesAparelho.usuarioId, conta.id), isNull(liberacoesAparelho.aprovadoEm),
            isNull(liberacoesAparelho.recusadoEm), gt(liberacoesAparelho.expiraEm, agora),
        ));
        if (n >= MAX_ABERTOS_POR_CONTA) throw new Error('LIBERACAO_LIMITE');

        const id = randomUUID();
        await db.insert(liberacoesAparelho).values({
            id, usuarioId: conta.id, appId, aparelhoId: aparelho.id, aparelhoNome: aparelho.nome,
            tipo: aparelho.tipo, ip: aparelho.ip, expiraEm: new Date(agora.getTime() + PEDIDO_TTL_MS),
        });
        // Limpeza fora do caminho: pedido vencido ou decidido há mais de 90 dias não serve a nada.
        void db.delete(liberacoesAparelho).where(lt(liberacoesAparelho.expiraEm, new Date(agora.getTime() - 90 * 24 * 60 * 60 * 1000))).catch(() => undefined);
        avisarApp({
            id, appId, usuarioId: conta.id, nome: conta.nome, login: conta.email,
            aparelhoNome: aparelho.nome, tipo: aparelho.tipo, ip: aparelho.ip, criadoEm: agora.toISOString(),
        });
        return { id, estado: 'pendente', expiresIn: PEDIDO_TTL_MS / 1000 };
    }

    /**
     * O celular troca o pedido liberado por sessão, UMA vez. Pendente → LIBERACAO_PENDENTE;
     * recusado → LIBERACAO_RECUSADA; vencido, já usado ou de outro aparelho → CHALLENGE_INVALIDO.
     */
    async consumir(id: unknown, usuarioId: number, aparelhoId: string | null | undefined): Promise<{ por: string | null }> {
        const l = await this.porId(id);
        if (!l || l.usuarioId !== usuarioId || l.consumidoEm || !aparelhoId || l.aparelhoId !== aparelhoId) throw new Error('CHALLENGE_INVALIDO');
        const estado = estadoDe(l);
        if (estado === 'recusado') throw new Error('LIBERACAO_RECUSADA');
        if (estado === 'pendente') throw new Error('LIBERACAO_PENDENTE');
        if (estado === 'vencido') throw new Error('CHALLENGE_INVALIDO');
        const ok = await db.update(liberacoesAparelho).set({ consumidoEm: new Date() })
            .where(and(eq(liberacoesAparelho.id, l.id), isNull(liberacoesAparelho.consumidoEm)))
            .returning({ id: liberacoesAparelho.id });
        if (!ok.length) throw new Error('CHALLENGE_INVALIDO');
        return { por: l.aprovadoPor ?? null };
    }

    // ------------------------------------------------- aparelhos liberados (db/032)

    /** Este aparelho foi liberado para a conta e apresenta a chave dele? Marca o acesso. */
    async liberado(conta: { id: number }, aparelho: AparelhoDoLogin, chave: unknown): Promise<boolean> {
        if (!aparelho.id) return false;
        // Telegram: o bot não guarda chave por conversa. Quem garante o id `telegram-chat-<id>` é a chave do próprio
        // bot (`x-telegram-key`), conferida no controller antes de o tipo virar `telegram`.
        const peloBot = aparelho.tipo === 'telegram';
        if (!peloBot && (typeof chave !== 'string' || !CONFIANCA_RE.test(chave))) return false;
        const [l] = await db.select().from(aparelhosLiberados).where(and(
            eq(aparelhosLiberados.usuarioId, conta.id), eq(aparelhosLiberados.aparelhoId, aparelho.id), isNull(aparelhosLiberados.removidoEm),
        )).limit(1);
        if (!l) return false;
        if (peloBot) {
            if (l.tipo !== 'telegram') return false;
        } else {
            if (l.tipo === 'telegram' || !l.confiancaHash || l.confiancaHash.length !== 64) return false;
            if (!timingSafeEqual(Buffer.from(hashDaChave(String(chave)), 'hex'), Buffer.from(l.confiancaHash, 'hex'))) return false;
        }
        await db.update(aparelhosLiberados).set({ ultimoAcesso: new Date(), ...(aparelho.ip ? { ip: aparelho.ip } : {}), ...(aparelho.nome ? { aparelhoNome: aparelho.nome } : {}) })
            .where(eq(aparelhosLiberados.id, l.id));
        return true;
    }

    /** Este aparelho liberado já tem biometria cadastrada (db/033)? Aí a senha sozinha não entra nele. */
    async temBiometria(usuarioId: number, aparelhoId: string | null): Promise<boolean> {
        if (!aparelhoId) return false;
        const [p] = await db.select({ id: usuariosPasskeys.id }).from(usuariosPasskeys).where(and(
            eq(usuariosPasskeys.usuarioId, usuarioId), eq(usuariosPasskeys.aparelhoId, aparelhoId),
            isNull(usuariosPasskeys.vaga), isNull(usuariosPasskeys.revogadaEm),
        )).limit(1);
        return !!p;
    }

    /** A biometria deste aparelho deixa de valer: liberação nova (cadastra outra) ou aparelho removido. */
    async revogarBiometria(usuarioId: number, aparelhoId: string): Promise<void> {
        await db.update(usuariosPasskeys).set({ revogadaEm: new Date() }).where(and(
            eq(usuariosPasskeys.usuarioId, usuarioId), eq(usuariosPasskeys.aparelhoId, aparelhoId),
            isNull(usuariosPasskeys.vaga), isNull(usuariosPasskeys.revogadaEm),
        ));
    }

    /**
     * Pedido liberado acabou de virar sessão: o aparelho entra na lista (ou ganha chave nova, se já estava) e a
     * chave sai UMA vez. Aqui fica só o sha256.
     */
    async registrarLiberado(conta: { id: number; app_id: number | null }, aparelho: AparelhoDoLogin, por: string | null): Promise<string> {
        if (!aparelho.id) throw new Error('APARELHO_DESCONHECIDO');
        // Liberação nova no mesmo aparelho (perdeu a biometria, limpou os dados): a passkey antiga cai junto.
        await this.revogarBiometria(conta.id, aparelho.id);
        const chave = randomBytes(32).toString('base64url');
        const agora = new Date();
        const atualizou = await db.update(aparelhosLiberados).set({
            confiancaHash: hashDaChave(chave), aparelhoNome: aparelho.nome, ip: aparelho.ip, ultimoAcesso: agora,
            liberadoEm: agora, liberadoPor: por?.slice(0, 255) ?? null,
        }).where(and(
            eq(aparelhosLiberados.usuarioId, conta.id), eq(aparelhosLiberados.aparelhoId, aparelho.id), isNull(aparelhosLiberados.removidoEm),
        )).returning({ id: aparelhosLiberados.id });
        if (!atualizou.length) {
            await db.insert(aparelhosLiberados).values({
                usuarioId: conta.id, appId: conta.app_id ?? 0, aparelhoId: aparelho.id, aparelhoNome: aparelho.nome,
                tipo: tipoDaLista(aparelho.tipo), ip: aparelho.ip, confiancaHash: hashDaChave(chave),
                liberadoEm: agora, liberadoPor: por?.slice(0, 255) ?? null, ultimoAcesso: agora,
            });
        }
        return chave;
    }

    /** Painel: os abertos primeiro, depois os últimos decididos (com `?usuario=`, só os dessa conta). */
    async listar(appId: number, usuarioId?: number): Promise<LiberacaoDeAparelho[]> {
        const filtro = usuarioId
            ? and(eq(liberacoesAparelho.appId, appId), eq(liberacoesAparelho.usuarioId, usuarioId))
            : eq(liberacoesAparelho.appId, appId);
        const linhas = await db.select({ l: liberacoesAparelho, nome: usuarios.nome, login: usuarios.email })
            .from(liberacoesAparelho)
            .innerJoin(usuarios, eq(liberacoesAparelho.usuarioId, usuarios.id))
            .where(filtro)
            .orderBy(desc(liberacoesAparelho.criadoEm))
            .limit(100);
        // Quais desses aparelhos continuam liberados hoje (o Remover pode ter sido pela ficha ou pelo app).
        const contas = [...new Set(linhas.map(({ l }: { l: Linha }) => l.usuarioId))] as number[];
        const ativos = contas.length
            ? await db.select({ u: aparelhosLiberados.usuarioId, a: aparelhosLiberados.aparelhoId }).from(aparelhosLiberados)
                .where(and(eq(aparelhosLiberados.appId, appId), inArray(aparelhosLiberados.usuarioId, contas), isNull(aparelhosLiberados.removidoEm)))
            : [];
        const chaves = new Set(ativos.map((x: { u: number; a: string }) => `${x.u}|${x.a}`));
        const vistos = new Set<string>();
        const situacaoDe = (l: Linha): LiberacaoDeAparelho['situacao'] => {
            // Liberado e depois cancelado pelo Remover (sem ter sido usado): é remoção, não recusa.
            if (l.aprovadoEm && l.recusadoEm) return 'removido';
            if (estadoDe(l) !== 'liberado') return undefined;
            // A lista vem da mais nova para a mais velha: só a última liberação de cada aparelho vale.
            const chave = `${l.usuarioId}|${l.aparelhoId}`;
            if (vistos.has(chave)) return 'removido';
            vistos.add(chave);
            if (chaves.has(chave)) return 'ativo';
            return !l.consumidoEm && l.expiraEm.getTime() > Date.now() ? 'sem_uso' : 'removido';
        };
        const lista = linhas.map(({ l, nome, login }: { l: Linha; nome: string; login: string }): LiberacaoDeAparelho => {
            const situacao = situacaoDe(l);
            const estado = situacao === 'removido' ? 'liberado' : estadoDe(l);
            return {
                id: l.id, usuario_id: l.usuarioId, nome, login,
                aparelho_nome: l.aparelhoNome, tipo: l.tipo, ip: l.ip,
                criado_em: l.criadoEm.toISOString(), expira_em: l.expiraEm.toISOString(), estado,
                decidido_por: l.recusadoPor ?? l.aprovadoPor ?? null,
                decidido_em: (l.recusadoEm ?? l.aprovadoEm)?.toISOString() ?? null,
                situacao,
            };
        });
        return [...lista.filter((x: LiberacaoDeAparelho) => x.estado === 'pendente'), ...lista.filter((x: LiberacaoDeAparelho) => x.estado !== 'pendente')];
    }

    /** Admin libera: o pedido tem de ser deste app e ainda estar aberto. */
    async liberar(id: unknown, appId: number, por: string): Promise<void> {
        const l = await this.porId(id);
        if (!l || l.appId !== appId) throw new Error('LIBERACAO_NAO_ENCONTRADA');
        if (estadoDe(l) !== 'pendente') throw new Error('LIBERACAO_DECIDIDA');
        const ok = await db.update(liberacoesAparelho).set({ aprovadoEm: new Date(), aprovadoPor: por.slice(0, 255) }).where(and(
            eq(liberacoesAparelho.id, l.id), isNull(liberacoesAparelho.aprovadoEm), isNull(liberacoesAparelho.recusadoEm), gt(liberacoesAparelho.expiraEm, new Date()),
        )).returning({ id: liberacoesAparelho.id });
        if (!ok.length) throw new Error('LIBERACAO_DECIDIDA');
    }

    /**
     * Remover na lista dos decididos (15/12/2026, pedido do dono): o aparelho deste pedido deixa de entrar. Cancela a
     * liberação que ele ainda não usou e tira o aparelho da lista de liberados (sessão e biometria caem junto).
     */
    async remover(id: unknown, appId: number, por: string): Promise<void> {
        const l = await this.porId(id);
        if (!l || l.appId !== appId) throw new Error('LIBERACAO_NAO_ENCONTRADA');
        if (estadoDe(l) !== 'liberado') throw new Error('LIBERACAO_DECIDIDA');
        // Primeiro a liberação sem uso (de qualquer pedido deste aparelho), para ele não entrar no meio do caminho.
        const cancelados = await db.update(liberacoesAparelho).set({ recusadoEm: new Date(), recusadoPor: por.slice(0, 255) }).where(and(
            eq(liberacoesAparelho.usuarioId, l.usuarioId), eq(liberacoesAparelho.appId, appId), eq(liberacoesAparelho.aparelhoId, l.aparelhoId),
            isNotNull(liberacoesAparelho.aprovadoEm), isNull(liberacoesAparelho.recusadoEm), isNull(liberacoesAparelho.consumidoEm),
        )).returning({ id: liberacoesAparelho.id });
        const [ativo] = await db.select({ id: aparelhosLiberados.id }).from(aparelhosLiberados).where(and(
            eq(aparelhosLiberados.usuarioId, l.usuarioId), eq(aparelhosLiberados.appId, appId),
            eq(aparelhosLiberados.aparelhoId, l.aparelhoId), isNull(aparelhosLiberados.removidoEm),
        )).limit(1);
        if (ativo) await aparelhoService.liberar(l.usuarioId, appId, por, undefined, ativo.id);
        else if (!cancelados.length) throw new Error('LIBERACAO_DECIDIDA');
    }

    /** Admin recusa ("não reconheço este aparelho"): o celular cai em LIBERACAO_RECUSADA. */
    async recusar(id: unknown, appId: number, por: string): Promise<void> {
        const l = await this.porId(id);
        if (!l || l.appId !== appId) throw new Error('LIBERACAO_NAO_ENCONTRADA');
        if (estadoDe(l) !== 'pendente') throw new Error('LIBERACAO_DECIDIDA');
        const ok = await db.update(liberacoesAparelho).set({ recusadoEm: new Date(), recusadoPor: por.slice(0, 255) }).where(and(
            eq(liberacoesAparelho.id, l.id), isNull(liberacoesAparelho.aprovadoEm), isNull(liberacoesAparelho.recusadoEm),
        )).returning({ id: liberacoesAparelho.id });
        if (!ok.length) throw new Error('LIBERACAO_DECIDIDA');
        void aparelhoService.registrar({
            appId: l.appId, usuarioId: l.usuarioId, conta: null, evento: 'recusado',
            detalhe: `liberação do aparelho recusada por ${por} (${l.aparelhoNome ?? 'celular'})`,
        });
    }
}

export const liberacaoService = new LiberacaoService();
