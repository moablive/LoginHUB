import { generateRegistrationOptions, verifyRegistrationResponse } from '@simplewebauthn/server';
import { db } from '@loginhub/database';
import { aparelhosLiberados, usuarios, usuariosPasskeys } from '@loginhub/schema';
import type { PasskeyOpcoes } from '@loginhub/schema';
import { and, eq, isNull } from 'drizzle-orm';
import { aparelhoService } from './AparelhoService';
import { emitirPasse, lerPasse, passkeyService, queimarPasse } from './PasskeyService';

/**
 * Biometria do celular liberado (db/033, 15/12/2026, pedido do dono da Sul Alimentos: "depois de autenticado, o
 * dispositivo do celular deve logar com biometria").
 *
 * O admin libera o celular (db/031/032), ele entra e, na mesma hora, cadastra a digital ou o rosto: uma passkey do
 * domínio do app com verificação do usuário, presa a ESTE aparelho (`aparelho_id`, sem `vaga`). Quem cadastra prova
 * com a sessão que é um celular liberado da conta (o `apa` do token). Dali em diante aquele celular entra só pela
 * biometria (`AuthService.sessaoPorBiometriaLiberada`); a senha sozinha responde USE_BIOMETRIA.
 */
type Sessao = { sub?: string | undefined; apa?: string | undefined };

export class BiometriaAparelhoService {
    /** A sessão é de um celular liberado e ainda não removido desta conta? */
    private async celularDaSessao(sessao: Sessao) {
        const usuarioId = Number(sessao.sub);
        if (!Number.isInteger(usuarioId) || usuarioId <= 0 || !sessao.apa) throw new Error('APARELHO_NAO_LIBERADO');
        const [l] = await db.select({
            usuarioId: usuarios.id, nome: usuarios.nome, email: usuarios.email, appId: usuarios.appId, status: usuarios.status,
            aparelhoId: aparelhosLiberados.aparelhoId, aparelhoNome: aparelhosLiberados.aparelhoNome, tipo: aparelhosLiberados.tipo,
        }).from(aparelhosLiberados)
            .innerJoin(usuarios, eq(usuarios.id, aparelhosLiberados.usuarioId))
            .where(and(eq(aparelhosLiberados.usuarioId, usuarioId), eq(aparelhosLiberados.aparelhoId, sessao.apa), isNull(aparelhosLiberados.removidoEm)))
            .limit(1);
        if (!l || !l.appId || l.tipo !== 'celular') throw new Error('APARELHO_NAO_LIBERADO');
        if (l.status !== 'ativo') throw new Error('USUARIO_BLOQUEADO');
        return { ...l, appId: l.appId as number };
    }

    async opcoes(sessao: Sessao): Promise<PasskeyOpcoes> {
        const c = await this.celularDaSessao(sessao);
        const cfg = await passkeyService.configDoApp(c.appId);
        const opcoes = await generateRegistrationOptions({
            rpName: cfg.appNome,
            rpID: cfg.rpId,
            userName: c.email,
            userDisplayName: c.nome || c.email,
            userID: new TextEncoder().encode(String(c.usuarioId)),
            attestationType: 'none',
            // A biometria do PRÓPRIO celular (não chave USB, não outro aparelho por QR).
            authenticatorSelection: { residentKey: 'required', userVerification: 'required', authenticatorAttachment: 'platform' },
        });
        return {
            opcoes: opcoes as unknown as Record<string, unknown>,
            challengeToken: emitirPasse({ action: 'biometria-aparelho', ch: opcoes.challenge, sub: String(c.usuarioId), app_id: String(c.appId), apa: c.aparelhoId }),
        };
    }

    async concluir(sessao: Sessao, challengeToken: unknown, resposta: unknown, ip: string | null): Promise<void> {
        const passe = lerPasse(challengeToken, 'biometria-aparelho');
        const c = await this.celularDaSessao(sessao);
        if (passe.sub !== String(c.usuarioId) || passe.apa !== c.aparelhoId) throw new Error('CHALLENGE_INVALIDO');
        const cfg = await passkeyService.configDoApp(c.appId);
        if (!resposta || typeof resposta !== 'object') throw new Error('PASSKEY_INVALIDA');
        queimarPasse(passe);

        let conferido;
        try {
            conferido = await verifyRegistrationResponse({
                response: resposta as Parameters<typeof verifyRegistrationResponse>[0]['response'],
                expectedChallenge: passe.ch, expectedOrigin: cfg.origem, expectedRPID: cfg.rpId, requireUserVerification: true,
            });
        } catch (e) {
            console.warn('[BiometriaAparelho] cadastro recusado:', (e as Error).message);
            throw new Error('PASSKEY_INVALIDA');
        }
        if (!conferido.verified || !conferido.registrationInfo) throw new Error('PASSKEY_INVALIDA');
        const { credential } = conferido.registrationInfo;

        try {
            await db.transaction(async (tx: any) => {
                // Uma biometria por aparelho: a anterior deste celular deixa de valer.
                await tx.update(usuariosPasskeys).set({ revogadaEm: new Date() }).where(and(
                    eq(usuariosPasskeys.usuarioId, c.usuarioId), eq(usuariosPasskeys.aparelhoId, c.aparelhoId),
                    isNull(usuariosPasskeys.vaga), isNull(usuariosPasskeys.revogadaEm),
                ));
                await tx.insert(usuariosPasskeys).values({
                    usuarioId: c.usuarioId, rpId: cfg.rpId, credentialId: credential.id,
                    publicKey: Buffer.from(credential.publicKey).toString('base64url'), counter: credential.counter,
                    transports: (credential.transports ?? []).join(',').slice(0, 255) || null,
                    nome: (c.aparelhoNome || 'Celular').slice(0, 120), aparelhoId: c.aparelhoId,
                });
            });
        } catch (e: any) {
            if (e?.code === '23505' || e?.cause?.code === '23505') throw new Error('PASSKEY_JA_CADASTRADA');
            throw e;
        }
        await aparelhoService.registrar({
            appId: c.appId, usuarioId: c.usuarioId, conta: null, evento: 'liberado',
            aparelho: { id: c.aparelhoId, nome: c.aparelhoNome, ip, tipo: 'celular' }, detalhe: 'biometria cadastrada no celular liberado',
        });
    }
}

export const biometriaAparelhoService = new BiometriaAparelhoService();
