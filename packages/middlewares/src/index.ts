import { RequestHandler } from 'express';
import jwt from 'jsonwebtoken';
import { db } from '@loginhub/database';
import {
    aplicativos,
    usuarios,
    usuarios2fa,
    usuariosAparelho,
    aparelhosLiberados,
    adminsOrganizacao,
    cofreAparelhos,
    JWTPayload,
    MASTER_LOGIN_EMAIL,
    MASTER_SUB,
    masterKeyFingerprint,
    masterKeyDoAmbiente
} from '@loginhub/schema';
import { and, eq, isNull } from 'drizzle-orm';
import { createHash, timingSafeEqual } from 'crypto';
import cors, { CorsOptions } from 'cors';
import client from 'prom-client';

// ==========================================
// 1. ADMIN MIDDLEWARE
// ==========================================
/**
 * Guarda das rotas de administração do hub. Aceita DUAS credenciais, e a
 * distinção entre elas é o ponto da coisa:
 *
 *   `x-api-key: <MASTER_API_KEY>`  → chamador servidor-a-servidor (convite de
 *        vendedor da Sul Alimentos, bot, scripts, curl do operador). Segredo
 *        compartilhado entre servidores, que é onde ele é legítimo.
 *
 *   `Authorization: Bearer <sessão master>` → o painel. Ele prova a posse da
 *        chave UMA vez, no `/auth/login`, e daí em diante carrega um token.
 *
 * O segundo caminho existe porque o primeiro, no navegador, obrigava o front a
 * ter a MASTER_API_KEY — e no Vite isso significa `VITE_MASTER_KEY`, ou seja, a
 * chave inteira servida a QUALQUER visitante da página, sem autenticar. Era o
 * estado até 29/08/2026. O token não tem esse problema: só existe para quem já
 * provou a chave, expira, e morre quando a chave é trocada (claim `mk`).
 *
 * A sessão master é reconhecida pelo conjunto, não por uma claim solta: `sub` 0
 * + e-mail do master + role admin + `mk` conferindo com a chave em vigor. Um JWT
 * de usuário comum com `role: "admin"` (que existe: é o admin DO APP dele) não
 * abre nada aqui.
 */
/**
 * O que a credencial de /admin pode fazer. `master` (chave ou sessão master)
 * pode tudo. Admin de organização (db/012, 19/11/2026) só as categorias da
 * lista — e só nas rotas que o roteador abriu para ele (ver `soMaster` e as
 * guardas `exigir*NoEscopo`): o resto do /admin continua só do master.
 */
export interface EscopoAdmin {
    master: boolean;
    usuarioId?: number;
    nome?: string;
    email?: string;
    categorias: number[];
}

export const escopoDe = (req: unknown): EscopoAdmin | undefined => (req as { escopo?: EscopoAdmin }).escopo;

const ESCOPO_MASTER: EscopoAdmin = { master: true, categorias: [] };

/**
 * Sessão de um admin de organização: conta comum do app do painel
 * (`painel_do_hub`), ativa, sem cair no piso de sessão e com ao
 * menos uma organização. Qualquer coisa fora disso → null (403 lá fora).
 *
 * Confere tudo no banco a cada pedido, de propósito: tirar a pessoa de uma
 * organização, desativá-la ou reiniciar o 2FA dela vale no pedido seguinte,
 * (27/11/2026: o TOTP deixou de ser exigido; todo caminho que abre sessão já passou
 * por um segundo fator, o autenticador ou o código do e-mail),
 * sem esperar o JWT de 24h vencer.
 */
async function escopoDoAdminDeOrganizacao(decoded: JWTPayload & { action?: string }): Promise<EscopoAdmin | null> {
    if (decoded.action) return null;
    const usuarioId = Number(decoded.sub);
    const appId = Number(decoded.app_id);
    if (!Number.isInteger(usuarioId) || usuarioId <= 0 || !Number.isInteger(appId) || appId <= 0) return null;

    const linhas = await db
        .select({
            nome: usuarios.nome,
            email: usuarios.email,
            status: usuarios.status,
            appStatus: aplicativos.status,
            painel: aplicativos.painelDoHub,
            piso: usuarios2fa.sessoesValidasDesde,
        })
        .from(usuarios)
        .innerJoin(aplicativos, eq(aplicativos.id, usuarios.appId))
        .leftJoin(usuarios2fa, eq(usuarios2fa.usuarioId, usuarios.id))
        .where(and(eq(usuarios.id, usuarioId), eq(usuarios.appId, appId)))
        .limit(1);
    const u = linhas[0];
    if (!u || !u.painel || u.appStatus !== 'ativo' || u.status !== 'ativo') return null;
    if (u.piso && decoded.iat && decoded.iat < Math.floor(u.piso.getTime() / 1000)) return null;

    const orgs = await db
        .select({ categoriaId: adminsOrganizacao.categoriaId })
        .from(adminsOrganizacao)
        .where(eq(adminsOrganizacao.usuarioId, usuarioId));
    if (orgs.length === 0) return null;

    return { master: false, usuarioId, nome: u.nome, email: u.email, categorias: orgs.map((o: { categoriaId: number }) => o.categoriaId) };
}

export const adminMiddleware: RequestHandler = async (req, res, next) => {
    const validKey = masterKeyDoAmbiente();

    // Fail-safe: Bloqueia se a configuração do servidor estiver incorreta
    if (!validKey) {
        console.error('❌ FATAL: MASTER_API_KEY ausente no .env');
        return res.status(500).json({ error: 'Erro de configuração do servidor.' });
    }

    // Segunda passagem (o roteador das organizações já validou e o pedido caiu
    // no roteador só-master): não confere de novo.
    if (escopoDe(req)) return next();

    const headerValue = req.headers['x-api-key'];

    // Normaliza caso o header venha como array de strings
    const apiKey = Array.isArray(headerValue) ? headerValue[0] : headerValue;

    if (apiKey && apiKey === validKey) {
        (req as any).escopo = ESCOPO_MASTER;
        return next();
    }

    const authHeader = req.headers.authorization;
    const token = authHeader?.startsWith('Bearer ') ? authHeader.slice(7).trim() : '';

    if (token) {
        const jwtSecret = process.env.JWT_SECRET;
        if (!jwtSecret) {
            console.error('❌ FATAL: JWT_SECRET ausente no .env');
            return res.status(500).json({ error: 'Erro de configuração do servidor.' });
        }

        let decoded: (JWTPayload & { action?: string }) | null = null;
        try {
            decoded = jwt.verify(token, jwtSecret) as unknown as JWTPayload & { action?: string };
        } catch (err) {
            // Expirado responde 401, não 403: é o 401 que faz o interceptor do
            // api-client chamar o /auth/refresh. Com 403 a sessão master morria
            // 24h depois do login e o painel aberto ficava "sem conexão" até
            // um login novo, mesmo com o refresh automático pronto para agir.
            // Token inválido de verdade continua no 403 comum, sem vazar o motivo.
            if ((err as Error)?.name === 'TokenExpiredError') {
                return res.status(401).json({
                    error: 'TOKEN_EXPIRADO',
                    message: 'Sessão expirada. Renove o token.',
                });
            }
        }

        if (decoded) {
            // Passe de etapa única nunca é sessão — vale aqui como vale no
            // authMiddleware, e com mais razão: aqui a sessão é a do master.
            const ehSessaoMaster =
                !decoded.action &&
                decoded.sub === MASTER_SUB &&
                decoded.email === MASTER_LOGIN_EMAIL &&
                decoded.role === 'admin' &&
                !!decoded.mk &&
                decoded.mk === masterKeyFingerprint(validKey);

            if (ehSessaoMaster) {
                (req as any).user = { ...decoded };
                (req as any).escopo = ESCOPO_MASTER;
                return next();
            }

            // Admin de organização (db/012). Um JWT de usuário de outro app com
            // `role: "admin"` (o admin DO APP dele) não passa: a conta tem de
            // ser do app do painel e ter organização.
            try {
                const escopo = await escopoDoAdminDeOrganizacao(decoded);
                if (escopo) {
                    (req as any).user = { ...decoded };
                    (req as any).escopo = escopo;
                    return next();
                }
            } catch (err) {
                console.error('[AdminAuth] escopo:', (err as Error).message);
                return res.status(500).json({ error: 'Erro Interno' });
            }
        }
    }

    console.warn(`[AdminAuth] Acesso negado. IP: ${req.ip}`);
    return res.status(403).json({
        error: 'Acesso Proibido',
        message: 'Credencial mestre inválida ou ausente.'
    });
};

// ------------------------------------------------------------------
// Guardas de escopo (admin de organização, 19/11/2026)
// ------------------------------------------------------------------
// Rodam DEPOIS do adminMiddleware. Master passa direto em todas. Para o admin
// de organização, o alvo do pedido tem de cair numa organização dele; alvo que
// não existe recebe a MESMA resposta de alvo alheio (não dá para sondar ids).

const foraDoEscopo = (res: Parameters<RequestHandler>[1]) =>
    res.status(403).json({ error: 'FORA_DA_ORGANIZACAO', message: 'Isto não pertence a uma organização sua.' });

/** Rotas que só o master usa (criar/editar app, categorias, vendas…). */
export const soMaster: RequestHandler = (req, res, next) => {
    if (escopoDe(req)?.master) return next();
    return res.status(403).json({ error: 'SO_MASTER', message: 'Só o master do hub faz isto.' });
};

async function appNoEscopo(escopo: EscopoAdmin, appIdBruto: unknown): Promise<boolean> {
    const appId = Number(appIdBruto);
    if (!Number.isInteger(appId) || appId <= 0) return false;
    const linhas = await db
        .select({ categoriaId: aplicativos.categoriaId, painel: aplicativos.painelDoHub })
        .from(aplicativos)
        .where(eq(aplicativos.id, appId))
        .limit(1);
    const app = linhas[0];
    // O app do painel nunca é de organização: as contas dele (os próprios
    // admins) só se gerem pela gaveta de admins, que tem regra própria.
    return !!app && !app.painel && app.categoriaId !== null && escopo.categorias.includes(app.categoriaId);
}

/**
 * O app do pedido (lido por `onde`: params, body ou query) é de uma
 * organização do admin. Sem app no pedido → recusa (o master pode omitir).
 */
export const exigirAppNoEscopo = (onde: (req: Parameters<RequestHandler>[0]) => unknown): RequestHandler => async (req, res, next) => {
    const escopo = escopoDe(req);
    if (escopo?.master) return next();
    if (!escopo) return foraDoEscopo(res);
    try {
        return (await appNoEscopo(escopo, onde(req))) ? next() : foraDoEscopo(res);
    } catch (err) {
        console.error('[escopo] app:', (err as Error).message);
        return res.status(500).json({ error: 'Erro Interno' });
    }
};

/** O usuário `:param` é de um app de uma organização do admin. */
export const exigirUsuarioNoEscopo = (param = 'id'): RequestHandler => async (req, res, next) => {
    const escopo = escopoDe(req);
    if (escopo?.master) return next();
    if (!escopo) return foraDoEscopo(res);
    try {
        const id = Number((req.params as Record<string, string>)[param]);
        if (!Number.isInteger(id) || id <= 0) return foraDoEscopo(res);
        const linhas = await db.select({ appId: usuarios.appId }).from(usuarios).where(eq(usuarios.id, id)).limit(1);
        return linhas[0] && (await appNoEscopo(escopo, linhas[0].appId)) ? next() : foraDoEscopo(res);
    } catch (err) {
        console.error('[escopo] usuario:', (err as Error).message);
        return res.status(500).json({ error: 'Erro Interno' });
    }
};

/** A organização (categoria) `:param` é do admin. */
export const exigirOrganizacaoNoEscopo = (param = 'categoriaId'): RequestHandler => (req, res, next) => {
    const escopo = escopoDe(req);
    if (escopo?.master) return next();
    const id = Number((req.params as Record<string, string>)[param]);
    return escopo && Number.isInteger(id) && escopo.categorias.includes(id) ? next() : foraDoEscopo(res);
};

// ==========================================
// 1a. COFRE DE SENHAS (db/013 e db/014, 19/11/2026)
// ==========================================
/**
 * Quem é o dono do cofre deste pedido. Três credenciais:
 *
 *   `x-cofre-aparelho: <id>.<token>` → máquina aprovada do CLI `hub-pass`
 *        (token conferido pelo sha256 guardado, aparelho não revogado);
 *   sessão master (Master Key ou `x-api-key`) → dono 'master';
 *   sessão de usuário do hub (mesmas checagens do `authMiddleware`: app ativo,
 *        piso de sessão, vaga de aparelho do CPF) cujo app tem
 *        `cofre_liberado` → dono `p:<sha256 do e-mail>` (a pessoa, não a conta do app).
 *
 * O cofre é cifrado no navegador/CLI: o dono só decide QUAIS textos cifrados
 * a pessoa recebe e grava — abrir, só com a palavra-passe ou a chave do aparelho.
 */
export interface DonoDoCofre {
    dono: string;
    /** Preenchido quando a credencial é um aparelho aprovado. */
    aparelhoId?: string;
    /** Aparelho com alcance por cofre (db/017): os ids liberados. Ausente = a conta inteira. */
    cofresPermitidos?: string[];
    /** Sessão de usuário de app (não master, não CLI): a conta dele, para a conta do app no cofre (db/021). */
    usuarioId?: number;
}

export const donoDoCofre = (req: unknown): DonoDoCofre | undefined => (req as { cofre?: DonoDoCofre }).cofre;

const UUID_COFRE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** Dono do cofre de uma pessoa: o mesmo para todas as contas dela (mesmo e-mail) nos apps. */
export const donoDaPessoa = (email: string): string =>
    `p:${createHash('sha256').update(email.trim().toLowerCase()).digest('base64url')}`;

export const cofreAuth: RequestHandler = async (req, res, next) => {
    const negar = () => res.status(401).json({ error: 'COFRE_SEM_CREDENCIAL', message: 'Entre de novo para usar o cofre.' });

    // 1. Aparelho aprovado (CLI)
    const cab = req.headers['x-cofre-aparelho'];
    const bruto = Array.isArray(cab) ? cab[0] : cab;
    if (bruto) {
        const ponto = bruto.indexOf('.');
        const id = bruto.slice(0, ponto);
        const token = bruto.slice(ponto + 1);
        if (ponto < 0 || !UUID_COFRE.test(id) || token.length < 20) return negar();
        try {
            const linhas = await db
                .select({ dono: cofreAparelhos.dono, hash: cofreAparelhos.tokenHash, selo: cofreAparelhos.selo, cofres: cofreAparelhos.cofres })
                .from(cofreAparelhos)
                .where(and(eq(cofreAparelhos.id, id), isNull(cofreAparelhos.revogadoEm)))
                .limit(1);
            const a = linhas[0];
            const hash = createHash('sha256').update(token).digest();
            if (!a || a.hash.length !== 64 || !timingSafeEqual(hash, Buffer.from(a.hash, 'hex'))) {
                return res.status(401).json({ error: 'APARELHO_REVOGADO', message: 'Este aparelho não está mais aprovado. Rode hub-pass login.' });
            }
            db.update(cofreAparelhos).set({ ultimoUso: new Date(), ip: ipDoCliente(req).slice(0, 64) }).where(eq(cofreAparelhos.id, id)).execute().catch(() => undefined);
            // O alcance só vale junto do selo (aprovação pelo navegador); a antiga é sempre a conta inteira.
            const permitidos = a.selo && Array.isArray(a.cofres) ? (a.cofres as string[]) : undefined;
            (req as any).cofre = { dono: a.dono, aparelhoId: id.toLowerCase(), ...(permitidos ? { cofresPermitidos: permitidos } : {}) } satisfies DonoDoCofre;
            return next();
        } catch (err) {
            console.error('[cofreAuth] aparelho:', (err as Error).message);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    // 2. Master (chave ou sessão)
    const validKey = masterKeyDoAmbiente();
    const apiKey = req.headers['x-api-key'];
    if (validKey && apiKey && (Array.isArray(apiKey) ? apiKey[0] : apiKey) === validKey) {
        (req as any).cofre = { dono: 'master' } satisfies DonoDoCofre;
        return next();
    }
    const authHeader = req.headers.authorization;
    const token = authHeader?.startsWith('Bearer ') ? authHeader.slice(7).trim() : '';
    const jwtSecret = process.env.JWT_SECRET;
    if (!token || !jwtSecret) return negar();
    let decoded: (JWTPayload & { action?: string }) | null = null;
    try {
        decoded = jwt.verify(token, jwtSecret) as unknown as JWTPayload & { action?: string };
    } catch (err) {
        if ((err as Error)?.name === 'TokenExpiredError') return res.status(401).json({ error: 'TOKEN_EXPIRADO', message: 'Sessão expirada. Renove o token.' });
        return negar();
    }
    if (
        validKey && !decoded.action && decoded.sub === MASTER_SUB && decoded.email === MASTER_LOGIN_EMAIL &&
        !!decoded.mk && decoded.mk === masterKeyFingerprint(validKey)
    ) {
        (req as any).cofre = { dono: 'master' } satisfies DonoDoCofre;
        return next();
    }

    // 3. Usuário de app liberado: as checagens da sessão são as do authMiddleware.
    //    Dono = a PESSOA, não a conta do app (21/11/2026, pedido do dono): 'p:' + sha256 do e-mail
    //    normalizado. Quem tem conta em vários apps liberados abre o MESMO cofre por qualquer um deles.
    //    O e-mail vem do banco (não do JWT), e o hash não expõe o e-mail no dump do cofre.
    return authMiddleware(req, res, async () => {
        try {
            const linha = await db
                .select({ liberado: aplicativos.cofreLiberado, email: usuarios.email })
                .from(usuarios)
                .innerJoin(aplicativos, eq(aplicativos.id, usuarios.appId))
                .where(and(eq(usuarios.id, Number(decoded!.sub)), eq(aplicativos.id, Number(decoded!.app_id))))
                .limit(1);
            if (!linha[0]?.liberado) {
                return res.status(403).json({ error: 'COFRE_NAO_LIBERADO', message: 'O cofre não está liberado para o seu aplicativo. Fale com o administrador.' });
            }
            (req as any).cofre = { dono: donoDaPessoa(linha[0].email), usuarioId: Number(decoded!.sub) } satisfies DonoDoCofre;
            return next();
        } catch (err) {
            console.error('[cofreAuth] app:', (err as Error).message);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    });
};

// ==========================================
// 1b. DELEGATION MIDDLEWARE (fase 2 — sessao delegada p/ o bot)
// ==========================================
/**
 * Guarda de `/auth/service/delegate`: o servico (bot) apresenta uma chave
 * DEDICADA (`x-service-key: HUB_DELEGATION_KEY`) e recebe um JWT de usuario
 * curto. Chave separada da MASTER e da BOT_SERVICE_KEY compartilhada, para o
 * estrago de um vazamento nao escalar para o ecossistema.
 */
export const delegationMiddleware: RequestHandler = (req, res, next) => {
    const validKey = process.env.HUB_DELEGATION_KEY;
    // Sem a chave configurada a rota fica DESLIGADA: publicar o codigo nao abre
    // uma porta nova sozinho — o dono liga a fase 2 setando a chave.
    if (!validKey) {
        return res.status(503).json({ error: 'DELEGACAO_DESLIGADA', message: 'Emissao delegada nao configurada.' });
    }
    // Borda publica: no LoginHub o tunel Cloudflare resolve o backend direto e
    // carimba cf-ray/cf-connecting-ip; o bot chama por dentro da rede docker, sem
    // eles. TRUST_EDGE_DELEGATION=1 desliga a checagem (topologia atipica).
    const trustEdge = /^(1|true|yes|on)$/i.test(String(process.env.TRUST_EDGE_DELEGATION ?? ''));
    if (!trustEdge && (req.headers['cf-ray'] !== undefined || req.headers['cf-connecting-ip'] !== undefined)) {
        console.warn(`[Delegation] borda publica recusada. IP: ${req.ip}`);
        return res.status(403).json({ error: 'ACESSO_PROIBIDO' });
    }
    const headerValue = req.headers['x-service-key'];
    const key = Array.isArray(headerValue) ? headerValue[0] : headerValue;
    if (!key || key !== validKey) {
        console.warn(`[Delegation] chave invalida. IP: ${req.ip}`);
        return res.status(403).json({ error: 'ACESSO_PROIBIDO', message: 'Credencial de servico invalida.' });
    }
    return next();
};

// ==========================================
// 2. AUTH MIDDLEWARE
// ==========================================
/**
 * Guarda de sessão, parametrizada pelas claims `action` que ela tolera.
 *
 * Todo token com `action` é passe de etapa única — magic link
 * (`setup-password`), desafio de 2FA (`2fa-challenge`), enrolamento
 * (`2fa-setup`) — e por padrão NENHUM deles vale como sessão aqui. Antes disso
 * a claim era simplesmente ignorada: um `challengeToken`, que se obtém só com a
 * senha, abria `/auth/2fa/status` sem nunca provar o segundo fator.
 *
 * `acoesPermitidas` abre exceção onde a etapa é justamente o que a rota serve —
 * as rotas de enrolamento, que por definição são alcançadas antes de existir
 * sessão.
 */
export const criarAuthMiddleware = (acoesPermitidas: readonly string[] = []): RequestHandler => async (req, res, next) => {
    const authHeader = req.headers.authorization;

    if (!authHeader) {
        return res.status(401).json({ error: 'Token não fornecido.' });
    }

    const parts = authHeader.split(' ');
    
    // Verifica se tem 2 partes E se a segunda parte existe (pra calar o TypeScript)
    if (parts.length !== 2 || !parts[1]) {
        return res.status(401).json({ error: 'Formato de token inválido.' });
    }
    
    // 'as string' garante que o token é string (resolve o erro no 1º argumento)
    const token = parts[1] as string;
    
    // Fallback para garantir string (resolve o erro no 2º argumento)
    const secretKey = process.env.JWT_SECRET || '';

    if (!secretKey) {
        console.error("❌ FATAL: JWT_SECRET não configurado no .env");
        return res.status(500).json({ error: 'Erro interno de configuração.' });
    }

    try {
        // Agora ambos são strings garantidas
        const decoded = jwt.verify(token, secretKey) as unknown as JWTPayload & { action?: string };

        // Passe de etapa única onde a rota espera sessão.
        if (decoded.action && !acoesPermitidas.includes(decoded.action)) {
            return res.status(401).json({
                error: 'TOKEN_NAO_E_SESSAO',
                message: 'Este token serve a uma etapa do login, não à sessão. Conclua o login.',
            });
        }

        // As duas checagens são independentes — uma ida só ao banco.
        // Conta de CPF com aparelho no token: a vaga também é conferida (05/11/2026).
        const confereVaga = !!decoded.apa; // CPF (05/11/2026) e artista do código (db/034): toda sessão presa a aparelho
        const [appRows, doisFatoresRows, vagaRows] = await Promise.all([
            db.select({ status: aplicativos.status })
              .from(aplicativos)
              .where(eq(aplicativos.id, Number(decoded.app_id))),
            db.select({ sessoesValidasDesde: usuarios2fa.sessoesValidasDesde })
              .from(usuarios2fa)
              .where(eq(usuarios2fa.usuarioId, Number(decoded.sub)))
              .limit(1),
            confereVaga
              ? db.select({ u: usuariosAparelho.usuarioId }).from(usuariosAparelho)
                  .where(and(eq(usuariosAparelho.usuarioId, Number(decoded.sub)), eq(usuariosAparelho.aparelhoId, String(decoded.apa))))
                  .limit(1)
                  // Aparelho liberado por admin (db/032) não ocupa vaga e vale do mesmo jeito. Faltava aqui: a sessão
                  // dele era recusada nas rotas do hub que passam por este guarda (achado em 15/12/2026, db/033).
                  .then(async (vaga: { u: number }[]) => vaga.length ? vaga : db.select({ u: aparelhosLiberados.usuarioId }).from(aparelhosLiberados)
                      .where(and(eq(aparelhosLiberados.usuarioId, Number(decoded.sub)), eq(aparelhosLiberados.aparelhoId, String(decoded.apa)), isNull(aparelhosLiberados.removidoEm)))
                      .limit(1))
              : Promise.resolve([{ u: 0 }]),
        ]);

        const app = appRows[0];

        if (!app) {
            return res.status(401).json({ error: 'Aplicativo vinculada não encontrada.' });
        }

        if (app.status !== 'ativo') {
            return res.status(403).json({ 
                error: 'Acesso Bloqueado',
                message: 'O acesso da sua organização foi suspenso.' 
            });
        }

        // Piso de sessão: ativar 2FA carimba um instante a partir do qual só
        // valem tokens novos. Sem isto, um JWT emitido antes da ativação seguiria
        // válido por 24h — e renovável por mais 7 dias pelo grace do /auth/refresh.
        const piso = doisFatoresRows[0]?.sessoesValidasDesde;
        // Comparação em SEGUNDOS: `iat` do JWT é truncado para segundo, enquanto
        // o piso tem milissegundos. Sem truncar os dois lados, um token emitido
        // no mesmo segundo do corte cairia como "anterior" a ele — o que
        // invalidava a própria sessão emitida ao concluir o enrolamento.
        if (piso && decoded.iat && decoded.iat < Math.floor(piso.getTime() / 1000)) {
            return res.status(401).json({
                error: 'SESSAO_REVOGADA',
                message: 'Sessão encerrada por alteração de segurança. Faça login novamente.',
            });
        }

        // Revogação por aparelho (05/11/2026): conta de CPF tem duas vagas
        // (celular e computador). Sair, Liberar ou outro CPF no mesmo PC soltam
        // só a vaga daquele aparelho, sem carimbar o piso da conta — então o
        // token cujo aparelho perdeu a vaga é recusado aqui (parecer do Conselho).
        if (!vagaRows[0]) {
            return res.status(401).json({
                error: 'SESSAO_REVOGADA',
                message: 'Este aparelho foi desconectado da conta. Faça login novamente.',
            });
        }

        (req as any).user = {
            ...decoded
        };
        
        return next();

    } catch (err) {
        return res.status(401).json({ error: 'Token inválido ou expirado.' });
    }
};

/** Exige sessão de verdade. Recusa qualquer passe de etapa única. */
export const authMiddleware: RequestHandler = criarAuthMiddleware();

/**
 * Aceita também o passe de enrolamento (`2fa-setup`).
 *
 * Só nas rotas que existem para concluir o enrolamento: quem chega nelas ainda
 * não tem sessão, porque é exatamente isso que está indo configurar.
 */
export const authMiddlewareEnrolamento: RequestHandler = criarAuthMiddleware(['2fa-setup']);

// ==========================================
// 3. RATE LIMIT
// ==========================================
/**
 * Limitador em memória, por processo.
 *
 * A stack roda um container de API só, então um Map resolve. Duas consequências
 * assumidas: o contador zera a cada restart (e o `ts-node-dev --respawn` faz
 * isso a cada save em dev), e ele não serve para escalar horizontalmente — se
 * um dia houver réplica, isto vira Redis.
 *
 * A chave NUNCA é só o IP nas rotas de 2FA: as APIs dos tenants falam com o hub
 * pela rede interna e chegam todas pelo mesmo gateway. Limitar por IP puro
 * trataria todos os apps como um cliente só.
 */
interface Balde { contador: number; expiraEm: number; }
const baldes = new Map<string, Balde>();

const varrerExpirados = (agora: number): void => {
    for (const [k, v] of baldes) if (v.expiraEm <= agora) baldes.delete(k);
};

export interface RateLimitOpcoes {
    /** Prefixo do balde — separa as contagens de rotas diferentes. */
    nome: string;
    janelaMs: number;
    max: number;
    /** Identidade a limitar. Padrão: IP. */
    chave?: (req: Parameters<RequestHandler>[0]) => string;
}

export const criarRateLimit = (opcoes: RateLimitOpcoes): RequestHandler => {
    const { nome, janelaMs, max, chave } = opcoes;

    return (req, res, next) => {
        const agora = Date.now();
        if (baldes.size > 1000) varrerExpirados(agora);

        const id = `${nome}:${chave ? chave(req) : (req.ip || 'sem-ip')}`;
        const balde = baldes.get(id);

        if (!balde || balde.expiraEm <= agora) {
            baldes.set(id, { contador: 1, expiraEm: agora + janelaMs });
            return next();
        }

        balde.contador += 1;
        if (balde.contador > max) {
            const retryApos = Math.ceil((balde.expiraEm - agora) / 1000);
            res.setHeader('Retry-After', String(retryApos));
            return res.status(429).json({
                error: 'MUITAS_TENTATIVAS',
                message: `Limite de tentativas excedido. Tente novamente em ${retryApos}s.`,
            });
        }

        return next();
    };
};

/**
 * Chave derivada do `sub` do token de desafio (corpo `challengeToken`), com o
 * IP como reserva. Assim o limite é por CONTA em disputa, e não por origem —
 * que é o que importa contra força bruta de 6 dígitos.
 */
export const chaveDoChallenge = (req: any): string => {
    const bruto = req.body?.challengeToken;
    if (typeof bruto === 'string') {
        try {
            const payload = JSON.parse(
                Buffer.from(bruto.split('.')[1] ?? '', 'base64').toString('utf8'),
            );
            if (payload?.sub) return `u${payload.sub}`;
        } catch {
            // token ilegível: cai no IP
        }
    }
    return req.ip || 'sem-ip';
};

/** Chave para rotas já autenticadas: o usuário do JWT. */
export const chaveDoUsuario = (req: any): string =>
    req.user?.sub ? `u${req.user.sub}` : (req.ip || 'sem-ip');

/**
 * 6 dígitos = 1 milhão de combinações. Com 5 tentativas por 15 min por conta, a
 * chance de acerto por força bruta em 24h fica na ordem de 1 em 2 mil.
 */
export const rateLimitVerificacao2FA = criarRateLimit({
    nome: '2fa-verify',
    janelaMs: 15 * 60 * 1000,
    max: 5,
    chave: chaveDoChallenge,
});

/** Rotas de gestão (setup, disable, backup codes) — já exigem sessão válida. */
export const rateLimitGestao2FA = criarRateLimit({
    nome: '2fa-gestao',
    janelaMs: 15 * 60 * 1000,
    max: 10,
    chave: chaveDoUsuario,
});

/**
 * `GET /2fa/status` é LEITURA e estava no balde de gestão, gastando o mesmo
 * orçamento de 10/15min que o `setup`. A tela de enrolamento consulta o status
 * a cada carregamento, então três recarregamentos — banal no celular, onde a
 * aba é descartada ao trocar de app — bastavam para o próprio dono da conta
 * levar MUITAS_TENTATIVAS e não conseguir mais ativar o 2FA.
 *
 * Separar não afrouxa nada: a força bruta que os 10 protegem é a de adivinhar
 * o código, e essa mora em `/2fa/verify*` e no `verify-setup`, que continuam
 * nos baldes estreitos. O limite aqui só existe contra laço descontrolado.
 */
export const rateLimitStatus2FA = criarRateLimit({
    nome: '2fa-status',
    janelaMs: 15 * 60 * 1000,
    max: 60,
    chave: chaveDoUsuario,
});

/**
 * Chave do login: a CONTA em disputa, com IP de reserva.
 *
 * Pelo mesmo motivo do desafio de 2FA — as APIs dos tenants falam com o hub
 * pela rede interna e chegam todas pelo mesmo gateway, então limitar por IP
 * puro trataria todos os apps como um cliente só. O e-mail normalizado separa
 * as tentativas por conta, que é o que interessa contra força bruta de senha.
 *
 * Contrapartida assumida (a mesma já aceita em `chaveDoChallenge`): quem souber
 * o e-mail de alguém consegue queimar o balde daquela conta por 15 min.
 */
export const chaveDoLogin = (req: any): string => {
    const email = req.body?.email;
    return typeof email === 'string' && email.trim()
        ? `e:${email.trim().toLowerCase()}`
        : (req.ip || 'sem-ip');
};

/**
 * Senha continua sendo o primeiro fator, e até aqui `/auth/login` não tinha
 * limite nenhum: dava para varrer senhas à vontade contra qualquer conta. Com
 * 2FA ativo o acerto ainda esbarraria no segundo fator, mas devolveria ao
 * atacante a confirmação de que a senha está certa — e nas contas que ainda
 * não enrolaram, a sessão inteira.
 */
export const rateLimitLogin = criarRateLimit({
    nome: 'login',
    janelaMs: 15 * 60 * 1000,
    max: 10,
    chave: chaveDoLogin,
});

/**
 * Login pelo código de artista (db/034): sem e-mail no corpo, a chave é o IP REAL do cliente (não o do proxy). O
 * código tem 60 bits, então o freio de verdade é este mais a lista negra do hub; o resto é a liberação do aparelho.
 */
export const rateLimitCodigoArtista = criarRateLimit({
    nome: 'codigo-artista',
    janelaMs: 15 * 60 * 1000,
    max: 30,
    chave: (req) => ipDoCliente(req as any),
});

/**
 * Checkout público da venda de app (db/009). Cada chamada abre uma assinatura
 * pendente no Mercado Pago, então o limite é por IP real do visitante e curto.
 */
export const rateLimitCheckout = criarRateLimit({
    nome: 'checkout',
    janelaMs: 15 * 60 * 1000,
    max: 8,
    chave: (req) => ipDoCliente(req as any),
});

/** Leituras públicas da venda (preço, estado do pedido): folgado, por IP. */
export const rateLimitVendaLeitura = criarRateLimit({
    nome: 'venda-leitura',
    janelaMs: 60 * 1000,
    max: 40,
    chave: (req) => ipDoCliente(req as any),
});

/**
 * Login por biometria (db/010). A assinatura da passkey não se adivinha por
 * tentativa, então aqui o limite só segura abuso de volume, por IP real.
 */
/**
 * O computador perguntando se o celular já aprovou o QR (db/030): uma pergunta a cada
 * 3 s por até 2 min. Por IP, e folgado, porque o escritório inteiro sai pelo mesmo IP.
 * Não protege segredo nenhum (o desafio é assinado e de uso único): só segura laço.
 */
export const rateLimitQrEstado = criarRateLimit({
    nome: 'qr-estado',
    janelaMs: 15 * 60 * 1000,
    max: 600,
    chave: (req) => ipDoCliente(req as any),
});

export const rateLimitPasskey = criarRateLimit({
    nome: 'passkey',
    janelaMs: 5 * 60 * 1000,
    max: 30,
    chave: (req) => ipDoCliente(req as any),
});

/**
 * Cofre compartilhado (db/022): procurar uma conta pelo e-mail e convidar. A resposta é igual para "não existe" e "não
 * tem cofre", mas o volume de tentativas ainda revelaria quem tem conta: dois limites independentes: por dono do cofre (não depende de cabeçalho nenhum) e por IP.
 * Vale depois do `cofreAuth` (precisa do dono).
 */
export const rateLimitCofreConviteDono = criarRateLimit({
    nome: 'cofre-convite-dono',
    janelaMs: 10 * 60 * 1000,
    max: 30,
    chave: (req) => donoDoCofre(req)?.dono ?? 'sem-dono',
});

/** Separado do limite por dono, e folgado (NAT compartilhado): o IP vem de cabeçalho e sozinho não seguraria ninguém. */
export const rateLimitCofreConviteIp = criarRateLimit({
    nome: 'cofre-convite-ip',
    janelaMs: 10 * 60 * 1000,
    max: 60,
    chave: (req) => ipDoCliente(req as any),
});

/** Anexos cifrados do cofre (db/026): subir arquivo é caro (até 10 MiB), então limite por dono; baixar é mais folgado. */
export const rateLimitCofreAnexoEnvio = criarRateLimit({
    nome: 'cofre-anexo-envio',
    janelaMs: 60 * 1000,
    max: 20,
    chave: (req) => donoDoCofre(req)?.dono ?? 'sem-dono',
});

export const rateLimitCofreAnexoBaixa = criarRateLimit({
    nome: 'cofre-anexo-baixa',
    janelaMs: 60 * 1000,
    max: 60,
    chave: (req) => donoDoCofre(req)?.dono ?? 'sem-dono',
});

/** Envio de senha por link (db/028): criar e revogar são por dono; ABRIR é público, então o limite é por IP real e apertado. */
export const rateLimitCofreEnvio = criarRateLimit({
    nome: 'cofre-envio',
    janelaMs: 60 * 1000,
    max: 30,
    chave: (req) => donoDoCofre(req)?.dono ?? 'sem-dono',
});

export const rateLimitCofreEnvioAbrir = criarRateLimit({
    nome: 'cofre-envio-abrir',
    janelaMs: 10 * 60 * 1000,
    max: 40,
    chave: (req) => ipDoCliente(req as any),
});

// ==========================================
// 4. CORS MIDDLEWARE
// ==========================================
// Aceita qualquer subdomínio de astralwavelabel.com automaticamente.
// Novos apps em *.astralwavelabel.com não precisam ser adicionados manualmente.
const ASTRALWAVE_ORIGIN_RE = /^https:\/\/([\w-]+\.)*astralwavelabel\.com$/;

/**
 * Origens permitidas fora de astralwavelabel.com, via `CORS_EXTRA_ORIGINS`.
 *
 * Nem todo app cliente mora num subdomínio nosso: a Sul Alimentos serve o painel
 * em app.sulalimentos.com e o login dela batia em preflight bloqueado, porque a
 * regex acima só cobre a nossa zona.
 *
 * Aceita a origem exata (`https://app.exemplo.com`) ou a curinga de domínio
 * (`*.exemplo.com`, que cobre o apex e os subdomínios). Só https — em texto
 * claro nenhum painel deveria estar falando com o hub.
 */
const origensExtras = (): string[] =>
    (process.env.CORS_EXTRA_ORIGINS || '')
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);

const casaComPadrao = (origin: string, padrao: string): boolean => {
    if (padrao === origin) return true;
    if (!padrao.startsWith('*.')) return false;

    const base = padrao.slice(2);
    try {
        const url = new URL(origin);
        if (url.protocol !== 'https:') return false;
        return url.hostname === base || url.hostname.endsWith(`.${base}`);
    } catch {
        return false;
    }
};

const corsOptions: CorsOptions = {
    origin: (origin, callback) => {
        // 1. Permitir requisições sem 'origin' (Postman, cURL, Server-to-Server)
        if (!origin) {
            return callback(null, true);
        }

        // 2. Permitir Localhost (Desenvolvimento)
        if (origin.startsWith('http://localhost') || origin.startsWith('http://127.0.0.1')) {
            return callback(null, true);
        }

        // 3. Permitir qualquer *.astralwavelabel.com (Produção)
        if (ASTRALWAVE_ORIGIN_RE.test(origin)) {
            return callback(null, true);
        }

        // 4. Permitir as origens declaradas em CORS_EXTRA_ORIGINS
        if (origensExtras().some((padrao) => casaComPadrao(origin, padrao))) {
            return callback(null, true);
        }

        // 5. Bloquear resto
        console.warn(`[CORS] Origem recusada: ${origin}`);
        return callback(new Error('Bloqueado por CORS: Origem não permitida.'));
    },
    methods: ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'OPTIONS'],
    
    allowedHeaders: [
        'Content-Type', 
        'Authorization', 
        'x-api-key',
        'x-master-key'
    ], 
    
    credentials: true,
    optionsSuccessStatus: 200
};

export const corsMiddleware = cors(corsOptions);

// ==========================================
// 5. MONITORING MIDDLEWARE
// ==========================================
const register = new client.Registry();
client.collectDefaultMetrics({ register });

const httpRequestDuration = new client.Histogram({
  name: 'http_request_duration_seconds',
  help: 'Duração das requisições HTTP em segundos',
  labelNames: ['method', 'route', 'status_code'],
  buckets: [0.1, 0.5, 1, 2, 5],
  registers: [register],
});

export const monitoringMiddleware: RequestHandler = (req, res, next) => {
  const end = httpRequestDuration.startTimer();
  res.on('finish', () => {
    // Sem rota casada o valor vira 'unmatched', NUNCA o path cru: a API é
    // publica pelo tunel Cloudflare, e cada URL inventada por scanner
    // (/wp-admin/setup-config.php e afins) criaria uma serie nova e permanente
    // no Prometheus. O label 'route' e o unico aqui com cardinalidade aberta.
    const route = req.route ? req.route.path : 'unmatched';
    end({
      method: req.method,
      route: route,
      status_code: res.statusCode.toString(),
    });
  });
  next();
};

export const metricsEndpoint: RequestHandler = async (req, res) => {
  res.set('Content-Type', register.contentType);
  res.end(await register.metrics());
};

// ==========================================
// 6. IP DO CLIENTE
// ==========================================
/**
 * O IP de quem está tentando entrar — para a lista negra (BloqueioService).
 *
 * O hub fica atrás do túnel Cloudflare, e o Express não está com `trust
 * proxy`: `req.ip` é o IP do cloudflared, o mesmo para todo mundo. Bloquear
 * por ele bloquearia a internet inteira na quinta senha errada. O Cloudflare
 * carimba o IP real em `cf-connecting-ip`; sem ele (chamada de dentro da
 * rede docker, ou de outro proxy), vale `x-real-ip`, o primeiro do
 * `x-forwarded-for` e por fim o `req.ip`.
 */
export const ipDoCliente = (req: { headers: Record<string, unknown>; ip?: string | undefined }): string => {
    const um = (v: unknown): string => (Array.isArray(v) ? String(v[0] ?? '') : String(v ?? '')).trim();
    const cf = um(req.headers['cf-connecting-ip']);
    if (cf) return cf.slice(0, 64);
    const real = um(req.headers['x-real-ip']);
    if (real) return real.slice(0, 64);
    const xff = um(req.headers['x-forwarded-for']).split(',')[0]?.trim();
    if (xff) return xff.slice(0, 64);
    return (req.ip || 'sem-ip').replace(/^::ffff:/, '').slice(0, 64);
};

/**
 * Código de login por e-mail (db/024). `start`: por IP real, folgado, porque o
 * limite de verdade (1/min e 5/h por e-mail) mora no serviço e é silencioso.
 * `verify`: por desafio, que é o que importa contra força bruta de 6 dígitos
 * (o serviço ainda corta em 5 tentativas por código).
 */
export const rateLimitCodigoEmailStart = criarRateLimit({
    nome: 'codigo-email-start',
    janelaMs: 15 * 60 * 1000,
    max: 20,
    chave: (req) => ipDoCliente(req as any),
});

export const rateLimitCodigoEmailVerify = criarRateLimit({
    nome: 'codigo-email-verify',
    janelaMs: 15 * 60 * 1000,
    max: 15,
    chave: (req: any) => (typeof req.body?.challengeId === 'string' ? `c:${req.body.challengeId.slice(0, 40)}` : ipDoCliente(req)),
});
