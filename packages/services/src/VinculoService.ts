import { createHash, randomBytes, randomInt, randomUUID } from 'node:crypto';
import {
    generateRegistrationOptions,
    verifyRegistrationResponse,
    generateAuthenticationOptions,
    verifyAuthenticationResponse,
} from '@simplewebauthn/server';
import { db } from '@loginhub/database';
import {
    aplicativos, usuarios, niveisAcesso, usuariosPasskeys, usuariosAparelho, convitesAparelho, aprovacoesQr,
} from '@loginhub/schema';
import type {
    AparelhoDoLogin, AprovacaoDescrita, ConviteCriado, ConviteDescrito, PasskeyOpcoes, TipoAparelho, VagaDoVinculo, VinculoDaConta,
} from '@loginhub/schema';
import { and, desc, eq, gt, inArray, isNotNull, isNull, lt, sql } from 'drizzle-orm';
import { aparelhoService, ehContaDeCpf } from './AparelhoService';
import { emitirPasse, lerPasse, passkeyService, queimarPasse } from './PasskeyService';

/**
 * Vincular dispositivo (10/12/2026, db/030, pedido do dono da Sul Alimentos:
 * "algo próximo ao iToken do Itaú, porém com o convite saindo do LoginHUB").
 *
 * No lugar do Google Authenticator, o CELULAR da pessoa vira a chave da conta de CPF:
 *
 *   1. O admin, na ficha da conta no hub, toca em "Vincular dispositivo": sai um link
 *      de uso único (24 h). No banco fica só o sha256 do token.
 *   2. A pessoa abre o link no celular, digita o CPF (tem de ser o da conta; 5 erros
 *      queimam o link) e cadastra a biometria — uma passkey do domínio do app, com
 *      verificação do usuário obrigatória e presa à vaga `celular` (ou `celular2`).
 *      O aparelho anterior daquela vaga perde a vaga e a passkey na hora.
 *   3. Dali em diante, para essa conta:
 *        - celular: entra pela biometria (a senha sozinha é recusada: USE_BIOMETRIA);
 *        - computador, Telegram e cofre do hub: CPF + senha e o celular aprova pelo
 *          QR, com o número da tela (aprovacoes_qr). O computador aprovado vira
 *          aparelho confiável (db/021) e não pede QR de novo até perder a vaga.
 *
 * Antes da virada (`aplicativos.biometria_obrigatoria` FALSE) o fluxo novo vale só
 * para quem já vinculou um aparelho; o resto segue com o autenticador. Na virada,
 * vale para toda conta de CPF do app.
 */

const CONVITE_TTL_MS = 24 * 60 * 60 * 1000;
const CONVITE_MAX_TENTATIVAS = 5;
const QR_TTL_MS = 2 * 60 * 1000;
const TOKEN_RE = /^[A-Za-z0-9_-]{32}$/;
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const NIVEIS_DOIS_CELULARES = ['motorista'];

const sha256 = (t: string): string => createHash('sha256').update(t).digest('hex');
const soDigitos = (t: string): string => t.replace(/\D/g, '');

/** O que a pessoa digitou é a conta? CPF compara só os dígitos; e-mail, sem caixa. */
const mesmoLogin = (digitado: unknown, conta: string): boolean => {
    if (typeof digitado !== 'string' || !digitado.trim()) return false;
    if (ehContaDeCpf(conta)) return soDigitos(digitado) === conta;
    return digitado.trim().toLowerCase() === conta.toLowerCase();
};

type Conta = { id: number; nome: string; email: string; appId: number; status: string | null; nivel: string | null };

export class VinculoService {
    private async conta(usuarioId: number): Promise<Conta> {
        const [u] = await db.select({
            id: usuarios.id, nome: usuarios.nome, email: usuarios.email, appId: usuarios.appId, status: usuarios.status, nivel: niveisAcesso.nome,
        }).from(usuarios)
          .leftJoin(niveisAcesso, eq(niveisAcesso.id, usuarios.nivelAcessoId))
          .where(eq(usuarios.id, usuarioId)).limit(1);
        if (!u || !u.appId) throw new Error('USUARIO_INVALIDO');
        return { ...u, appId: u.appId as number };
    }

    private doisCelulares(c: Conta): boolean {
        return NIVEIS_DOIS_CELULARES.includes(String(c.nivel ?? '').toLowerCase());
    }

    private async appDescrito(appId: number): Promise<{ id: number; nome: string; logo: string | null }> {
        const [a] = await db.select({ id: aplicativos.id, nome: aplicativos.nome, logo: aplicativos.logo }).from(aplicativos).where(eq(aplicativos.id, appId)).limit(1);
        return { id: appId, nome: a?.nome ?? 'Aplicativo', logo: a?.logo ?? null };
    }

    /** Passkeys vinculadas (presas a uma vaga) e ainda valendo. */
    private vinculadas(usuarioId: number) {
        return db.select().from(usuariosPasskeys).where(and(
            eq(usuariosPasskeys.usuarioId, usuarioId), isNull(usuariosPasskeys.revogadaEm), isNotNull(usuariosPasskeys.vaga),
        )).orderBy(desc(usuariosPasskeys.criadoEm));
    }

    /**
     * Esta conta entra pelo fluxo novo? Só conta de CPF: ou o app já virou
     * (`biometria_obrigatoria`), ou ela tem um aparelho vinculado.
     */
    async biometriaAtiva(usuarioId: number, email: string, appId: number | null): Promise<{ ativa: boolean; vinculada: boolean }> {
        if (!ehContaDeCpf(email) || !appId) return { ativa: false, vinculada: false };
        const [app] = await db.select({ obr: aplicativos.biometriaObrigatoria }).from(aplicativos).where(eq(aplicativos.id, appId)).limit(1);
        const vinculada = (await this.vinculadas(usuarioId)).length > 0;
        return { ativa: vinculada || !!app?.obr, vinculada };
    }

    // ------------------------------------------------------------ convite (admin)

    /**
     * "Vincular dispositivo": cancela o convite aberto da conta e gera outro. O link
     * sai UMA vez nesta resposta. `vaga` celular2 só para quem tem dois celulares.
     */
    async criarConvite(usuarioId: number, por: string, vagaPedida?: unknown): Promise<ConviteCriado> {
        const c = await this.conta(usuarioId);
        if (c.status !== 'ativo') throw new Error('USUARIO_BLOQUEADO');
        const vaga: VagaDoVinculo = vagaPedida === 'celular2' ? 'celular2' : 'celular';
        if (vaga === 'celular2' && !this.doisCelulares(c)) throw new Error('VAGA_INVALIDA');
        const cfg = await passkeyService.configDoApp(c.appId);

        const token = randomBytes(24).toString('base64url');
        const agora = new Date();
        const expira = new Date(agora.getTime() + CONVITE_TTL_MS);
        const id = randomUUID();
        await db.transaction(async (tx: any) => {
            await tx.update(convitesAparelho).set({ canceladoEm: agora }).where(and(
                eq(convitesAparelho.usuarioId, c.id), isNull(convitesAparelho.usadoEm), isNull(convitesAparelho.canceladoEm),
            ));
            await tx.insert(convitesAparelho).values({
                id, usuarioId: c.id, appId: c.appId, vaga, tokenHash: sha256(token), criadoPor: por.slice(0, 255), criadoEm: agora, expiraEm: expira,
            });
        });
        return { id, url: `${cfg.origem}/ativar?c=${token}`, vaga, expira_em: expira.toISOString() };
    }

    async cancelarConvite(usuarioId: number): Promise<void> {
        await db.update(convitesAparelho).set({ canceladoEm: new Date() }).where(and(
            eq(convitesAparelho.usuarioId, usuarioId), isNull(convitesAparelho.usadoEm), isNull(convitesAparelho.canceladoEm),
        ));
    }

    /** Ficha da conta no painel: convite aberto e aparelhos vinculados. */
    async daConta(usuarioId: number): Promise<VinculoDaConta> {
        const c = await this.conta(usuarioId);
        const [conv] = await db.select().from(convitesAparelho).where(and(
            eq(convitesAparelho.usuarioId, usuarioId), isNull(convitesAparelho.usadoEm), isNull(convitesAparelho.canceladoEm),
            gt(convitesAparelho.expiraEm, new Date()), lt(convitesAparelho.tentativas, CONVITE_MAX_TENTATIVAS),
        )).orderBy(desc(convitesAparelho.criadoEm)).limit(1);
        const pks = await this.vinculadas(usuarioId);
        const [app] = await db.select({ obr: aplicativos.biometriaObrigatoria }).from(aplicativos).where(eq(aplicativos.id, c.appId)).limit(1);
        return {
            convite: conv ? { id: conv.id, vaga: conv.vaga as VagaDoVinculo, criado_em: conv.criadoEm.toISOString(), expira_em: conv.expiraEm.toISOString(), criado_por: conv.criadoPor } : null,
            aparelhos: pks.map((p: typeof pks[number]) => ({
                id: p.id, nome: p.nome, vaga: p.vaga as VagaDoVinculo,
                criado_em: p.criadoEm ? p.criadoEm.toISOString() : null, ultimo_uso: p.ultimoUso ? p.ultimoUso.toISOString() : null,
            })),
            biometria_obrigatoria: !!app?.obr,
            dois_celulares: this.doisCelulares(c),
        };
    }

    /** Tira o aparelho vinculado de uma vaga (perdeu o celular): passkey e vaga caem juntas. */
    async desvincular(usuarioId: number, por: string, vaga?: unknown): Promise<number> {
        const c = await this.conta(usuarioId);
        const vagas = vaga === 'celular' || vaga === 'celular2' ? [vaga] : ['celular', 'celular2'];
        const n = await this.revogarDaVaga(usuarioId, vagas);
        await aparelhoService.liberar(usuarioId, c.appId, por, vagas.length === 1 ? (vagas[0] as TipoAparelho) : undefined).catch(() => undefined);
        return n;
    }

    /** Revoga as passkeys vinculadas destas vagas. Chamado também pelo "Liberar" do app. */
    async revogarDaVaga(usuarioId: number, vagas: string[]): Promise<number> {
        if (!vagas.length) return 0;
        const rows = await db.update(usuariosPasskeys).set({ revogadaEm: new Date() }).where(and(
            eq(usuariosPasskeys.usuarioId, usuarioId), isNull(usuariosPasskeys.revogadaEm), inArray(usuariosPasskeys.vaga, vagas),
        )).returning({ id: usuariosPasskeys.id });
        return rows.length;
    }

    // ------------------------------------------------------- convite (o link)

    private async conviteDoToken(token: unknown) {
        if (typeof token !== 'string' || !TOKEN_RE.test(token)) return null;
        const [conv] = await db.select().from(convitesAparelho).where(eq(convitesAparelho.tokenHash, sha256(token))).limit(1);
        return conv ?? null;
    }

    private motivo(conv: typeof convitesAparelho.$inferSelect | null): ConviteDescrito['motivo'] | null {
        if (!conv) return 'inexistente';
        if (conv.usadoEm) return 'usado';
        if (conv.canceladoEm) return 'cancelado';
        if (conv.tentativas >= CONVITE_MAX_TENTATIVAS) return 'tentativas';
        if (conv.expiraEm.getTime() <= Date.now()) return 'vencido';
        return null;
    }

    /** Público: a página do link mostra o app e o primeiro nome antes de pedir o CPF. */
    async descreverConvite(token: unknown): Promise<ConviteDescrito> {
        const conv = await this.conviteDoToken(token);
        const m = this.motivo(conv);
        if (m || !conv) return { valido: false, motivo: m ?? 'inexistente' };
        const c = await this.conta(conv.usuarioId);
        return {
            valido: true,
            app: await this.appDescrito(conv.appId),
            primeiro_nome: (c.nome || '').trim().split(/\s+/)[0] || undefined,
            expira_em: conv.expiraEm.toISOString(),
        };
    }

    /**
     * Público: confere o CPF digitado e devolve as opções de cadastro da passkey. CPF
     * errado soma tentativa (5 queimam o link). O aparelho que cadastra viaja no passe.
     */
    async opcoesDoVinculo(token: unknown, login: unknown, aparelho: AparelhoDoLogin): Promise<PasskeyOpcoes> {
        const conv = await this.conviteDoToken(token);
        if (this.motivo(conv) || !conv) throw new Error('CONVITE_INVALIDO');
        const c = await this.conta(conv.usuarioId);
        if (!mesmoLogin(login, c.email)) {
            await db.update(convitesAparelho).set({ tentativas: sql`${convitesAparelho.tentativas} + 1` }).where(eq(convitesAparelho.id, conv.id));
            void aparelhoService.registrar({ appId: conv.appId, usuarioId: c.id, conta: null, evento: 'recusado', aparelho, detalhe: 'link Vincular dispositivo: CPF não confere' });
            throw new Error('CPF_NAO_CONFERE');
        }
        if (c.status !== 'ativo') throw new Error('USUARIO_BLOQUEADO');
        if (!aparelho.id) throw new Error('APARELHO_DESCONHECIDO');
        const cfg = await passkeyService.configDoApp(conv.appId);

        const opcoes = await generateRegistrationOptions({
            rpName: cfg.appNome,
            rpID: cfg.rpId,
            userName: c.email,
            userDisplayName: c.nome || c.email,
            userID: new TextEncoder().encode(String(c.id)),
            attestationType: 'none',
            // A biometria do PRÓPRIO aparelho (não chave USB, não outro celular por QR).
            authenticatorSelection: { residentKey: 'required', userVerification: 'required', authenticatorAttachment: 'platform' },
        });
        return {
            opcoes: opcoes as unknown as Record<string, unknown>,
            challengeToken: emitirPasse({
                action: 'vinculo', ch: opcoes.challenge, sub: String(c.id), app_id: String(conv.appId), cv: conv.id,
                apa: aparelho.id, ...(aparelho.nome ? { apn: aparelho.nome } : {}),
            }),
        };
    }

    /**
     * Público: confere a passkey e vincula. Numa transação: queima o convite (só um
     * aparelho conclui), revoga a passkey anterior da vaga e prende a vaga a este
     * aparelho. Devolve o id da conta e o aparelho; a sessão quem emite é o AuthService.
     */
    async concluirVinculo(challengeToken: unknown, resposta: unknown, ip: string | null): Promise<{ usuarioId: number; aparelho: AparelhoDoLogin }> {
        const passe = lerPasse(challengeToken, 'vinculo');
        if (!passe.cv || !passe.sub || !passe.apa) throw new Error('CHALLENGE_INVALIDO');
        const apa: string = passe.apa;
        const [conv] = await db.select().from(convitesAparelho).where(eq(convitesAparelho.id, passe.cv)).limit(1);
        if (this.motivo(conv ?? null) || !conv || String(conv.usuarioId) !== passe.sub) throw new Error('CONVITE_INVALIDO');
        const c = await this.conta(conv.usuarioId);
        if (c.status !== 'ativo') throw new Error('USUARIO_BLOQUEADO');
        const cfg = await passkeyService.configDoApp(conv.appId);
        if (!resposta || typeof resposta !== 'object') throw new Error('PASSKEY_INVALIDA');
        queimarPasse(passe);

        let conferido;
        try {
            conferido = await verifyRegistrationResponse({
                response: resposta as Parameters<typeof verifyRegistrationResponse>[0]['response'],
                expectedChallenge: passe.ch,
                expectedOrigin: cfg.origem,
                expectedRPID: cfg.rpId,
                requireUserVerification: true,
            });
        } catch (e) {
            console.warn('[VinculoService] cadastro recusado:', (e as Error).message);
            throw new Error('PASSKEY_INVALIDA');
        }
        if (!conferido.verified || !conferido.registrationInfo) throw new Error('PASSKEY_INVALIDA');
        const { credential } = conferido.registrationInfo;

        const vaga = conv.vaga as VagaDoVinculo;
        const agora = new Date();
        const nome = (passe.apn || 'Celular').slice(0, 120);
        const aparelho: AparelhoDoLogin = { id: apa, nome: passe.apn ?? null, ip: ip ? ip.slice(0, 64) : null, tipo: vaga };

        await db.transaction(async (tx: any) => {
            const queimou = await tx.update(convitesAparelho).set({ usadoEm: agora }).where(and(
                eq(convitesAparelho.id, conv.id), isNull(convitesAparelho.usadoEm), isNull(convitesAparelho.canceladoEm),
            )).returning({ id: convitesAparelho.id });
            if (!queimou.length) throw new Error('CONVITE_INVALIDO');
            // O aparelho anterior desta vaga perde a biometria.
            await tx.update(usuariosPasskeys).set({ revogadaEm: agora }).where(and(
                eq(usuariosPasskeys.usuarioId, c.id), eq(usuariosPasskeys.vaga, vaga), isNull(usuariosPasskeys.revogadaEm),
            ));
            try {
                await tx.insert(usuariosPasskeys).values({
                    usuarioId: c.id, rpId: cfg.rpId, credentialId: credential.id,
                    publicKey: Buffer.from(credential.publicKey).toString('base64url'), counter: credential.counter,
                    transports: (credential.transports ?? []).join(',').slice(0, 255) || null,
                    nome, aparelhoId: apa, vaga,
                });
            } catch (e: any) {
                if (e?.code === '23505') throw new Error('PASSKEY_JA_CADASTRADA');
                throw e;
            }
            // A vaga passa para este aparelho, tomando-a de quem estava (o convite é a autorização).
            // Este aparelho sai de outra vaga da conta, se estava nela.
            await tx.delete(usuariosAparelho).where(and(eq(usuariosAparelho.usuarioId, c.id), eq(usuariosAparelho.aparelhoId, apa)));
            await tx.insert(usuariosAparelho).values({
                usuarioId: c.id, tipo: vaga, appId: c.appId, aparelhoId: apa, aparelhoNome: aparelho.nome, ip: aparelho.ip, desde: agora, ultimoAcesso: agora,
            }).onConflictDoUpdate({
                target: [usuariosAparelho.usuarioId, usuariosAparelho.tipo],
                set: { appId: c.appId, aparelhoId: apa, aparelhoNome: aparelho.nome, ip: aparelho.ip, desde: agora, ultimoAcesso: agora, confiancaHash: null },
            });
        });
        await aparelhoService.registrar({ appId: c.appId, usuarioId: c.id, conta: null, evento: 'entrou', aparelho, detalhe: 'biometria vinculada pelo link Vincular dispositivo' });
        return { usuarioId: c.id, aparelho };
    }

    // ------------------------------------------------- aprovação do computador

    /** Cria a aprovação que o computador mostra em QR (CPF + senha já conferidos). */
    async criarAprovacao(usuarioId: number, appId: number, aparelho: AparelhoDoLogin): Promise<{ id: string; numero: number; url: string; expiresIn: number }> {
        const cfg = await passkeyService.configDoApp(appId);
        const id = randomUUID();
        const numero = randomInt(10, 100);
        await db.insert(aprovacoesQr).values({
            id, usuarioId, appId, numero, aparelhoNome: aparelho.nome, tipo: aparelho.tipo, ip: aparelho.ip, expiraEm: new Date(Date.now() + QR_TTL_MS),
        });
        // Limpeza fora do caminho: aprovação vencida há mais de um dia não serve a nada.
        void db.delete(aprovacoesQr).where(lt(aprovacoesQr.expiraEm, new Date(Date.now() - 24 * 60 * 60 * 1000))).catch(() => undefined);
        return { id, numero, url: `${cfg.origem}/aprovar?q=${id}`, expiresIn: QR_TTL_MS / 1000 };
    }

    private async aprovacao(qid: unknown) {
        if (typeof qid !== 'string' || !UUID_RE.test(qid)) return null;
        const [a] = await db.select().from(aprovacoesQr).where(eq(aprovacoesQr.id, qid)).limit(1);
        return a ?? null;
    }

    private estado(a: typeof aprovacoesQr.$inferSelect): AprovacaoDescrita['estado'] {
        if (a.recusadoEm) return 'recusado';
        if (a.aprovadoEm) return 'aprovado';
        return a.expiraEm.getTime() <= Date.now() ? 'vencido' : 'pendente';
    }

    /** Público (o id é o segredo do QR): o celular mostra o pedido e três números. */
    async descreverAprovacao(qid: unknown): Promise<AprovacaoDescrita> {
        const a = await this.aprovacao(qid);
        if (!a) return { estado: 'vencido' };
        const estado = this.estado(a);
        if (estado !== 'pendente') return { estado };
        const outros = new Set<number>([a.numero]);
        while (outros.size < 3) outros.add(randomInt(10, 100));
        const numeros = [...outros].sort(() => randomInt(0, 3) - 1);
        return { estado, app: await this.appDescrito(a.appId), aparelho_nome: a.aparelhoNome, tipo: a.tipo, numeros, expira_em: a.expiraEm.toISOString() };
    }

    /** Opções da biometria para aprovar: só as passkeys vinculadas da conta do pedido. */
    async opcoesDaAprovacao(qid: unknown): Promise<PasskeyOpcoes> {
        const a = await this.aprovacao(qid);
        if (!a || this.estado(a) !== 'pendente') throw new Error('QR_INVALIDO');
        const cfg = await passkeyService.configDoApp(a.appId);
        const pks = await this.vinculadas(a.usuarioId);
        if (!pks.length) throw new Error('SEM_VINCULO');
        const opcoes = await generateAuthenticationOptions({
            rpID: cfg.rpId, userVerification: 'required',
            allowCredentials: pks.map((p: typeof pks[number]) => ({ id: p.credentialId })),
        });
        return {
            opcoes: opcoes as unknown as Record<string, unknown>,
            challengeToken: emitirPasse({ action: 'qr-aprovar', ch: opcoes.challenge, sub: String(a.usuarioId), app_id: String(a.appId), qid: a.id }),
        };
    }

    /** Público: a biometria de um aparelho vinculado da conta + o número certo aprovam o pedido. */
    async aprovar(challengeToken: unknown, resposta: unknown, numero: unknown): Promise<void> {
        const passe = lerPasse(challengeToken, 'qr-aprovar');
        const a = await this.aprovacao(passe.qid);
        if (!a || String(a.usuarioId) !== passe.sub || this.estado(a) !== 'pendente') throw new Error('QR_INVALIDO');
        const cfg = await passkeyService.configDoApp(a.appId);
        const credencialId = (resposta as { id?: unknown } | null)?.id;
        if (typeof credencialId !== 'string' || !credencialId) throw new Error('PASSKEY_INVALIDA');
        queimarPasse(passe);

        const [p] = await db.select().from(usuariosPasskeys).where(and(
            eq(usuariosPasskeys.credentialId, credencialId), eq(usuariosPasskeys.usuarioId, a.usuarioId),
            isNull(usuariosPasskeys.revogadaEm), isNotNull(usuariosPasskeys.vaga),
        )).limit(1);
        if (!p || p.rpId !== cfg.rpId) throw new Error('PASSKEY_INVALIDA');
        let conferido;
        try {
            conferido = await verifyAuthenticationResponse({
                response: resposta as Parameters<typeof verifyAuthenticationResponse>[0]['response'],
                expectedChallenge: passe.ch, expectedOrigin: cfg.origem, expectedRPID: cfg.rpId, requireUserVerification: true,
                credential: { id: p.credentialId, publicKey: new Uint8Array(Buffer.from(p.publicKey, 'base64url')), counter: p.counter },
            });
        } catch (e) {
            console.warn(`[VinculoService] aprovação recusada (passkey ${p.id}):`, (e as Error).message);
            throw new Error('PASSKEY_INVALIDA');
        }
        if (!conferido.verified) throw new Error('PASSKEY_INVALIDA');
        await db.update(usuariosPasskeys).set({ counter: conferido.authenticationInfo.newCounter, ultimoUso: new Date() }).where(eq(usuariosPasskeys.id, p.id));

        // Número errado = a pessoa não está olhando para ESTE computador: recusa o pedido.
        if (Number(numero) !== a.numero) {
            await db.update(aprovacoesQr).set({ recusadoEm: new Date() }).where(eq(aprovacoesQr.id, a.id));
            void aparelhoService.registrar({ appId: a.appId, usuarioId: a.usuarioId, conta: null, evento: 'recusado', detalhe: `aprovação por QR: número errado (${a.aparelhoNome ?? a.tipo ?? 'computador'})` });
            throw new Error('NUMERO_ERRADO');
        }
        const ok = await db.update(aprovacoesQr).set({ aprovadoEm: new Date() }).where(and(
            eq(aprovacoesQr.id, a.id), isNull(aprovacoesQr.aprovadoEm), isNull(aprovacoesQr.recusadoEm), gt(aprovacoesQr.expiraEm, new Date()),
        )).returning({ id: aprovacoesQr.id });
        if (!ok.length) throw new Error('QR_INVALIDO');
    }

    /** Público: "Não fui eu". Quem tem o QR pode recusar; aprovar exige a biometria. */
    async recusar(qid: unknown): Promise<void> {
        const a = await this.aprovacao(qid);
        if (!a || this.estado(a) !== 'pendente') return;
        await db.update(aprovacoesQr).set({ recusadoEm: new Date() }).where(and(eq(aprovacoesQr.id, a.id), isNull(aprovacoesQr.aprovadoEm)));
        void aparelhoService.registrar({ appId: a.appId, usuarioId: a.usuarioId, conta: null, evento: 'recusado', detalhe: `aprovação por QR recusada no celular (${a.aparelhoNome ?? a.tipo ?? 'computador'})` });
    }

    /**
     * O computador pergunta: aprovado vira sessão UMA vez. Pendente → QR_PENDENTE;
     * recusado → QR_RECUSADO; vencido ou já usado → CHALLENGE_INVALIDO.
     */
    async consumirAprovacao(qid: unknown, usuarioId: number): Promise<void> {
        const a = await this.aprovacao(qid);
        if (!a || a.usuarioId !== usuarioId || a.consumidoEm) throw new Error('CHALLENGE_INVALIDO');
        const estado = this.estado(a);
        if (estado === 'recusado') throw new Error('QR_RECUSADO');
        if (estado === 'pendente') throw new Error('QR_PENDENTE');
        if (estado === 'vencido') throw new Error('CHALLENGE_INVALIDO');
        const ok = await db.update(aprovacoesQr).set({ consumidoEm: new Date() }).where(and(eq(aprovacoesQr.id, a.id), isNull(aprovacoesQr.consumidoEm))).returning({ id: aprovacoesQr.id });
        if (!ok.length) throw new Error('CHALLENGE_INVALIDO');
    }
}

export const vinculoService = new VinculoService();
