import { Request, Response } from 'express';
import { createHash, timingSafeEqual } from 'crypto';
import { operadorService, codigoEmailService, codigoArtistaService, normalizarCodigo, AuthService, AppService, UserService, CategoriaService, twoFactorService, bloqueioService, aparelhoService, organizacaoService } from '@loginhub/services';
import { ipDoCliente, escopoDe } from '@loginhub/middlewares';
import { LoginInputDTO, CreateAppDTO, UpdateAppDTO, CreateUserDTO, UpdateUserDTO, DbError, DirecaoMovimento, CreateCategoriaDTO, UpdateCategoriaDTO } from '@loginhub/schema';

const authService = new AuthService();
const appService = new AppService();
const userService = new UserService();
const categoriaService = new CategoriaService();

/** Corpo de PATCH .../mover: `{ direcao: 'cima' | 'baixo' }`. */
function direcaoDoCorpo(body: any): DirecaoMovimento | null {
    const d = body?.direcao;
    return d === 'cima' || d === 'baixo' ? d : null;
}

/**
 * Resposta de quem está na lista negra (ver BloqueioService). O texto não
 * diz se a conta existe nem se foi o IP ou a conta que barrou: é o mesmo
 * aviso para o atacante e para o funcionário que errou a senha — e este
 * último sabe a quem ligar.
 */
const responderBloqueado = (res: Response) =>
    res.status(423).json({
        error: 'ACESSO_BLOQUEADO',
        message: 'Acesso bloqueado após muitas tentativas. Fale com o escritório para liberar.',
    });

// ==========================================
// AUTH CONTROLLER
// ==========================================
export class AuthController {
    static async login(
        req: Request<Record<string, never>, Record<string, never>, LoginInputDTO>, 
        res: Response
    ) {
        try {
            const { email, password, aparelho_id, aparelho_nome, aparelho_confianca, aparelho_app, refazer_biometria } = req.body;
            // Painel do hub (admin de organização, db/012): o tenant é o app do
            // painel, nunca o que o navegador mandar.
            const app_id = req.body.painel === true ? String(await organizacaoService.idDoPainel()) : req.body.app_id;
            if (req.body.painel === true) req.body.app_id = app_id;

            if (!email || !password) {
                return res.status(400).json({
                    error: 'Dados incompletos',
                    message: 'E-mail e senha são obrigatórios.'
                });
            }

            // Lista negra (28/10/2026): IP ou conta barrados nem chegam a
            // conferir a senha. Por app — o `app_id` do pedido; sem ele, 0.
            const ip = ipDoCliente(req);
            const appIdNum = Number(app_id) || 0;
            if (await bloqueioService.estaBloqueado(appIdNum, ip, email)) return responderBloqueado(res);

            // Vaga celular/computador (05/11/2026): o hub decide pelo navegador.
            const ua = req.get('user-agent');
            const mobile = req.get('sec-ch-ua-mobile');
            const navegador: { userAgent?: string; mobile?: string; telegram?: boolean; cofre?: boolean } = {
                ...(ua ? { userAgent: ua } : {}),
                ...(mobile ? { mobile } : {}),
            };
            // Bot do Telegram (24/11/2026): com a chave dele, o login de CPF ocupa a
            // vaga `telegram` e não a do celular da pessoa. Chave errada é recusada
            // (não vira login comum) para o erro de configuração aparecer.
            const chaveTelegram = req.get('x-telegram-key');
            if (chaveTelegram !== undefined) {
                if (!chaveTelegramValida(chaveTelegram)) {
                    return res.status(403).json({ error: 'CHAVE_TELEGRAM_INVALIDA', message: 'Chave do bot do Telegram inválida.' });
                }
                navegador.telegram = true;
            }
            // "Meu cofre" do próprio hub (24/11/2026, db/019): a tela do hub guarda outro id de
            // aparelho que o app da pessoa, e contaria como um segundo celular. Com o pedido
            // marcado E vindo do endereço do hub (Origin, que página de outro site não forja), a
            // conta de CPF ocupa a vaga `cofre`. Sem o Origin certo, a marca é ignorada.
            if (req.body.cofre === true && veioDaTelaDoHub(req.get('origin'))) navegador.cofre = true;
            const result = await authService.login({ email, password, app_id, aparelho_id, aparelho_nome, aparelho_confianca, aparelho_app, refazer_biometria }, ip, navegador);
            await bloqueioService.registrarSucesso(appIdNum, ip, email);
            return res.status(200).json(result);

        } catch (error: unknown) {
            const err = error as Error & { availableApps?: Array<{ id: string; nome: string; logo: string | null }> };
            console.error('[AuthController] Erro:', err.message);

            switch (err.message) {
                case 'CREDENCIAIS_INVALIDAS': {
                    // Soma a falha; se foi a que estourou o limite, já responde
                    // bloqueado — senão a pessoa só descobre na próxima.
                    const novos = await bloqueioService
                        .registrarFalha(Number(req.body?.app_id) || 0, ipDoCliente(req), req.body?.email, 'senha')
                        .catch((e) => { console.error('[bloqueio] falha ao registrar:', e); return []; });
                    if (novos.length) return responderBloqueado(res);
                    return res.status(401).json({ error: 'Acesso Negado', message: 'E-mail ou senha incorretos.' });
                }
                // App só-código (db/034): nada de e-mail e senha.
                case 'USE_O_CODIGO':
                    return res.status(403).json({ error: 'USE_O_CODIGO', message: 'Este aplicativo só aceita o código de artista. Digite o código que enviamos para o seu e-mail.' });
                case 'CODIGO_LIMITE':
                    return res.status(429).json({ error: 'MUITAS_TENTATIVAS', message: 'Muitos códigos pedidos. Tente novamente em alguns minutos.' });
                case 'APP_BLOQUEADO':
                    return res.status(403).json({ error: 'Acesso Suspenso', message: 'Sua app está inativa. Contate o suporte.' });
                case 'USUARIO_BLOQUEADO':
                    return res.status(403).json({ error: 'Conta Inativa', message: 'Seu usuário foi desativado.' });
                // App marcado com `usa_login_hub = false`: o hub só emitiu o
                // convite. 403 e não 500 — a condição é do pedido, não uma
                // falha do servidor, e um 500 manda o admin caçar bug que não
                // existe. Ver db/004_apps_sem_login_hub.sql.
                case 'APP_NAO_AUTENTICA_NO_HUB':
                    return res.status(403).json({
                        error: 'APP_NAO_AUTENTICA_NO_HUB',
                        message: 'Este aplicativo nao usa o login do LoginHUB. Entre pelo proprio aplicativo.',
                    });
                case 'APARELHO_EM_USO':
                case 'APARELHO_DESCONHECIDO':
                    return responderAparelho(res, err);
                // Vincular dispositivo (db/030): no celular a conta entra pela biometria.
                case 'USE_BIOMETRIA':
                    return res.status(403).json({ error: 'USE_BIOMETRIA', message: 'Neste celular você entra pela biometria. Toque em "Entrar com biometria".' });
                // Computador só pelo app instalado (db/033).
                case 'USE_O_APP_DO_COMPUTADOR':
                    return res.status(403).json({ error: 'USE_O_APP_DO_COMPUTADOR', message: 'No computador, o sistema só abre pelo aplicativo instalado. Baixe o aplicativo e entre por ele.' });
                case 'SEM_VINCULO':
                    return res.status(403).json({ error: 'SEM_VINCULO', message: 'Este CPF ainda não tem celular vinculado. Peça ao escritório o link de ativação.' });
                // Liberação do aparelho (db/031): pedidos demais abertos na mesma conta.
                case 'LIBERACAO_LIMITE':
                    return res.status(429).json({ error: 'LIBERACAO_LIMITE', message: 'Já há pedidos de liberação demais para esta conta. Peça ao escritório para liberar ou recusar os abertos.' });
                case 'AMBIGUOUS_EMAIL':
                    return res.status(409).json({
                        error: 'AMBIGUOUS_EMAIL',
                        message: 'Este e-mail está vinculado a mais de um aplicativo. Selecione qual deseja acessar.',
                        availableApps: err.availableApps ?? [],
                    });
                default:
                    return res.status(500).json({ error: 'Erro Interno', message: 'Erro ao processar login.' });
            }
        }
    }

    /**
     * POST /auth/codigo-artista — login pelo código de acesso do artista (db/034). O código sozinho não abre sessão:
     * aparelho novo abre o pedido de liberação (mesma resposta `requires2FA` + `liberacao` da Sul) e o app pergunta em
     * /auth/qr/estado até o admin liberar. Código inexistente, revogado ou vencido: 401 CODIGO_INVALIDO.
     */
    static async codigoArtista(req: Request, res: Response) {
        const { codigo, aparelho_id, aparelho_nome, aparelho_confianca, aparelho_app, refazer_biometria } = req.body ?? {};
        const corpo = normalizarCodigo(codigo);
        if (!corpo) return res.status(400).json({ error: 'Dados incompletos', message: 'Informe o código de artista.' });
        const ip = ipDoCliente(req);
        const appIdNum = Number(req.body?.app_id) || 0;
        const ident = `codigo:${corpo.slice(0, 4)}`;
        try {
            if (await bloqueioService.estaBloqueado(appIdNum, ip, ident)) return responderBloqueado(res);
            const ua = req.get('user-agent');
            const mobile = req.get('sec-ch-ua-mobile');
            const navegador: { userAgent?: string; mobile?: string } = { ...(ua ? { userAgent: ua } : {}), ...(mobile ? { mobile } : {}) };
            const result = await authService.loginPorCodigoArtista(codigo, { aparelho_id, aparelho_nome, aparelho_confianca, aparelho_app, refazer_biometria: refazer_biometria === true }, ip, navegador);
            return res.status(200).json(result);
        } catch (error: unknown) {
            const err = error as Error;
            console.error('[AuthController] codigoArtista:', err.message);
            switch (err.message) {
                case 'CODIGO_INVALIDO': {
                    const novos = await bloqueioService.registrarFalha(appIdNum, ip, ident, 'senha').catch(() => []);
                    if (novos.length) return responderBloqueado(res);
                    return res.status(401).json({ error: 'CODIGO_INVALIDO', message: 'Código de artista incorreto ou vencido. Peça um novo à Astral Wave.' });
                }
                case 'APP_BLOQUEADO':
                    return res.status(403).json({ error: 'Acesso Suspenso', message: 'Sua app está inativa. Contate o suporte.' });
                case 'USUARIO_BLOQUEADO':
                    return res.status(403).json({ error: 'Conta Inativa', message: 'Seu usuário foi desativado.' });
                case 'USE_O_APP_DO_COMPUTADOR':
                    return res.status(403).json({ error: 'USE_O_APP_DO_COMPUTADOR', message: 'No computador, o sistema só abre pelo aplicativo instalado.' });
                case 'USE_BIOMETRIA':
                    return res.status(403).json({ error: 'USE_BIOMETRIA', message: 'Neste celular você entra pela biometria. Toque em "Entrar com biometria".' });
                case 'LIBERACAO_LIMITE':
                    return res.status(429).json({ error: 'LIBERACAO_LIMITE', message: 'Já há pedidos de liberação demais para esta conta. Aguarde a Astral Wave liberar ou recusar.' });
                case 'APARELHO_EM_USO':
                case 'APARELHO_DESCONHECIDO':
                    return responderAparelho(res, err);
                default:
                    return res.status(500).json({ error: 'Erro Interno', message: 'Erro ao processar o código.' });
            }
        }
    }

    /**
     * POST /auth/email/start — pede o código de login por e-mail (db/024).
     * Resposta idêntica exista a conta ou não (e barrado ou não pelo limite de reenvio).
     */
    static async emailStart(req: Request, res: Response) {
        const { email } = req.body ?? {};
        if (typeof email !== 'string' || !/^[^\s@]{1,64}@[^\s@]{1,255}$/.test(email.trim()) || email.length > 320) {
            return res.status(400).json({ error: 'Dados incompletos', message: 'Informe um e-mail válido.' });
        }
        try {
            const appId = req.body.painel === true ? await organizacaoService.idDoPainel() : (Number(req.body.app_id) || undefined);
            const ip = ipDoCliente(req);
            if (await bloqueioService.estaBloqueado(appId ?? 0, ip, email)) return responderBloqueado(res);
            return res.status(200).json(await codigoEmailService.iniciar(email, ip, appId));
        } catch (error: unknown) {
            console.error('[AuthController] emailStart:', (error as Error).message);
            return res.status(500).json({ error: 'Erro Interno', message: 'Erro ao enviar o código.' });
        }
    }

    /** POST /auth/email/verify — confere o código e segue o mesmo caminho do login por senha. */
    static async emailVerify(req: Request, res: Response) {
        const { challengeId, code, aparelho_id, aparelho_nome, aparelho_confianca } = req.body ?? {};
        if (typeof challengeId !== 'string' || typeof code !== 'string') {
            return res.status(400).json({ error: 'Dados incompletos', message: 'Informe o código recebido.' });
        }
        try {
            const appId = req.body.painel === true ? await organizacaoService.idDoPainel() : (Number(req.body.app_id) || undefined);
            const ip = ipDoCliente(req);
            const { usuarioId, resolvido } = await codigoEmailService.verificar(challengeId, code.trim(), appId);
            if (await bloqueioService.estaBloqueado(resolvido.appId ?? 0, ip, resolvido.email)) return responderBloqueado(res);
            const ua = req.get('user-agent');
            const mobile = req.get('sec-ch-ua-mobile');
            const navegador: { userAgent?: string; mobile?: string } = { ...(ua ? { userAgent: ua } : {}), ...(mobile ? { mobile } : {}) };
            const result = await authService.loginComCodigoEmail(usuarioId, { aparelho_id, aparelho_nome, aparelho_confianca }, ip, navegador);
            await bloqueioService.registrarSucesso(resolvido.appId ?? 0, ip, resolvido.email);
            return res.status(200).json(result);
        } catch (error: unknown) {
            const err = error as Error & { availableApps?: Array<{ id: string; nome: string; logo: string | null }> };
            switch (err.message) {
                case 'CODIGO_INVALIDO':
                    return res.status(401).json({ error: 'CODIGO_INVALIDO', message: 'Código inválido ou expirado. Peça um novo.' });
                case 'AMBIGUOUS_EMAIL':
                    return res.status(409).json({
                        error: 'AMBIGUOUS_EMAIL',
                        message: 'Este e-mail está vinculado a mais de um aplicativo. Selecione qual deseja acessar.',
                        availableApps: err.availableApps ?? [],
                    });
                case 'APP_BLOQUEADO':
                    return res.status(403).json({ error: 'Acesso Suspenso', message: 'Sua app está inativa. Contate o suporte.' });
                case 'USUARIO_BLOQUEADO':
                    return res.status(403).json({ error: 'Conta Inativa', message: 'Seu usuário foi desativado.' });
                case 'APP_NAO_AUTENTICA_NO_HUB':
                    return res.status(403).json({ error: 'APP_NAO_AUTENTICA_NO_HUB', message: 'Este aplicativo nao usa o login do LoginHUB. Entre pelo proprio aplicativo.' });
                case 'APARELHO_EM_USO':
                case 'APARELHO_DESCONHECIDO':
                    return responderAparelho(res, err);
                default:
                    console.error('[AuthController] emailVerify:', err.message);
                    return res.status(500).json({ error: 'Erro Interno', message: 'Erro ao processar login.' });
            }
        }
    }

    static async logout(req: Request, res: Response) {
        // Conta de CPF solta o aparelho (04/11/2026). Falha aqui não impede sair.
        const parts = (req.headers.authorization ?? '').split(' ');
        await authService.logout(parts.length === 2 ? parts[1] : undefined, ipDoCliente(req))
            .catch((e: Error) => console.error('[AuthController] logout:', e.message));
        return res.status(200).json({ message: 'Logout realizado.', action: 'CLEAR_LOCAL_STORAGE' });
    }

    /**
     * Piso de sessao desta conta, para o app cliente enxergar revogacao.
     *
     * Responde 200 mesmo para token expirado: a pergunta e "este ainda vale?", e
     * devolver 401 aqui seria circular. Quem decide e quem chamou, comparando o
     * `iat` do token com o piso.
     */
    static async pisoDeSessao(req: Request, res: Response) {
        const parts = (req.headers.authorization ?? '').split(' ');
        if (parts.length !== 2 || !parts[1]) {
            return res.status(401).json({ error: 'TOKEN_AUSENTE', message: 'Token nao fornecido.' });
        }
        try {
            return res.status(200).json(await authService.pisoDeSessao(parts[1]));
        } catch {
            return res.status(401).json({ error: 'TOKEN_INVALIDO', message: 'Token invalido.' });
        }
    }

    static async refresh(req: Request, res: Response) {
        const authHeader = req.headers.authorization;
        if (!authHeader) {
            return res.status(401).json({ error: 'TOKEN_AUSENTE', message: 'Token não fornecido.' });
        }
        const parts = authHeader.split(' ');
        if (parts.length !== 2 || !parts[1]) {
            return res.status(401).json({ error: 'FORMATO_INVALIDO', message: 'Formato de token inválido.' });
        }

        try {
            const result = await authService.refreshToken(parts[1], ipDoCliente(req));
            return res.status(200).json(result);
        } catch (err: unknown) {
            const error = err as Error;
            switch (error.message) {
                case 'TOKEN_INVALIDO':
                    return res.status(401).json({ error: 'TOKEN_INVALIDO', message: 'Token inválido. Faça login novamente.' });
                case 'TOKEN_EXPIRADO':
                    return res.status(401).json({ error: 'TOKEN_EXPIRADO', message: 'Sessão expirada. Faça login novamente.' });
                case 'SESSAO_REVOGADA':
                    return res.status(401).json({ error: 'SESSAO_REVOGADA', message: 'Sessão encerrada por alteração de segurança. Faça login novamente.' });
                case 'USUARIO_INVALIDO':
                    return res.status(401).json({ error: 'USUARIO_INVALIDO', message: 'Usuário não encontrado.' });
                case 'APP_BLOQUEADO':
                    return res.status(403).json({ error: 'APP_BLOQUEADO', message: 'Acesso da organização foi suspenso.' });
                default:
                    console.error('[AuthController] refresh:', error);
                    return res.status(500).json({ error: 'ERRO_INTERNO', message: 'Falha ao renovar token.' });
            }
        }
    }

    /**
     * Emite um JWT de usuario CURTO para um servico confiavel (o bot), no lugar
     * do `x-user-id` confiado cego. Protegida pelo `delegationMiddleware`.
     */
    static async delegate(req: Request, res: Response) {
        const body = (req.body ?? {}) as { userId?: unknown; user_id?: unknown };
        const userId = String(body.userId ?? body.user_id ?? '').trim();
        if (!userId || isNaN(Number(userId))) {
            return res.status(400).json({ error: 'DADOS_INCOMPLETOS', message: 'userId obrigatorio.' });
        }
        const appsPermitidos = String(process.env.HUB_DELEGATION_ALLOWED_APPS ?? '')
            .split(',').map((v) => Number(v.trim())).filter((n) => Number.isInteger(n) && n > 0);
        const ttl = Number(process.env.HUB_DELEGATION_TTL);
        const opts: { ttlSegundos?: number; appsPermitidos?: number[]; exige2fa?: boolean } = { appsPermitidos };
        if (Number.isFinite(ttl) && ttl > 0) opts.ttlSegundos = ttl;
        if (/^(1|true|yes|on)$/i.test(String(process.env.HUB_DELEGATION_REQUIRE_2FA ?? ''))) opts.exige2fa = true;
        try {
            const result = await authService.emitirSessaoDelegada(userId, opts);
            return res.status(200).json(result);
        } catch (err: unknown) {
            const e = err as Error;
            switch (e.message) {
                case 'USUARIO_INVALIDO': return res.status(404).json({ error: 'USUARIO_INVALIDO', message: 'Usuario nao encontrado.' });
                case 'USUARIO_BLOQUEADO': return res.status(403).json({ error: 'USUARIO_BLOQUEADO', message: 'Usuario desativado.' });
                case 'APP_NAO_AUTENTICA_NO_HUB': return res.status(403).json({ error: 'APP_NAO_AUTENTICA_NO_HUB', message: 'Este aplicativo nao usa o login do LoginHUB.' });
                case 'APP_BLOQUEADO': return res.status(403).json({ error: 'APP_BLOQUEADO', message: 'App inativo.' });
                case 'APP_NAO_PERMITIDO': return res.status(403).json({ error: 'APP_NAO_PERMITIDO', message: 'A chave de delegacao nao serve para o app deste usuario.' });
                case 'DOIS_FATORES_AUSENTE': return res.status(403).json({ error: 'DOIS_FATORES_AUSENTE', message: 'Conta sem 2FA ativo.' });
                default: console.error('[AuthController] delegate:', e); return res.status(500).json({ error: 'ERRO_INTERNO', message: 'Falha ao emitir sessao delegada.' });
            }
        }
    }

    // changePassword removido — troca de senha agora é feita exclusivamente via magic link (setup-password)

    static async setupPassword(req: Request, res: Response) {
        try {
            const { token, novaSenha } = req.body;

            if (!token || !novaSenha) {
                return res.status(400).json({ error: 'Dados incompletos', message: 'O token e a nova senha são obrigatórios.' });
            }

            const resultado = await authService.setupPasswordFromMagicLink(token, novaSenha);
            return res.status(200).json(resultado);
        } catch (err: unknown) {
            const error = err as Error;
            switch (error.message) {
                case 'ERRO_INTERNO':
                    return res.status(500).json({ error: 'Configuração', message: 'JWT_SECRET não configurado.' });
                case 'TOKEN_INVALIDO':
                    return res.status(401).json({ error: 'Token Inválido', message: 'O link de acesso é inválido ou expirou.' });
                case 'ACAO_INVALIDA':
                    return res.status(401).json({ error: 'Token Inválido', message: 'O link de acesso não é válido para esta ação.' });
                case 'USUARIO_NAO_ENCONTRADO':
                    return res.status(404).json({ error: 'Não Encontrado', message: 'Usuário não encontrado.' });
                case 'LINK_JA_UTILIZADO':
                    return res.status(401).json({ error: 'Token Inválido', message: 'Este link de acesso já foi utilizado.' });
                default:
                    console.error('[AuthController] setupPassword:', error.message);
                    return res.status(500).json({ error: 'Erro Interno', message: 'Erro ao definir a senha.' });
            }
        }
    }
}

// ==========================================
// 2FA CONTROLLER
// ==========================================

/**
 * Traduz os erros do domínio de 2FA em HTTP.
 *
 * Códigos errados, reutilizados e de conta sem 2FA saem todos como 401 com a
 * MESMA mensagem de propósito: distinguir "código inválido" de "essa conta nem
 * tem 2FA" entregaria de graça, a quem tem só a senha, a informação de quais
 * contas valem a pena atacar.
 */
/**
 * O segundo fator com a lista negra por volta (28/10/2026): código errado
 * soma no mesmo balde da senha errada — senão a senha certa + 1 milhão de
 * códigos continuaria sendo um caminho. Quem está barrado nem confere.
 */
const verificarComListaNegra = async (
    req: Request,
    res: Response,
    challengeToken: string,
    entrada: { codigo?: string; backupCode?: string },
) => {
    const ip = ipDoCliente(req);
    const dono = await bloqueioService.contaDoDesafio(challengeToken);
    if (dono && (await bloqueioService.estaBloqueado(dono.appId, ip, dono.email))) return responderBloqueado(res);
    try {
        const sessao = await authService.verificarSegundoFator(challengeToken, entrada, ip);
        if (dono) await bloqueioService.registrarSucesso(dono.appId, ip, dono.email);
        return res.status(200).json(sessao);
    } catch (err) {
        const msg = (err as Error).message;
        if (dono && (msg === 'CODIGO_INVALIDO' || msg === 'CODIGO_REUTILIZADO')) {
            const novos = await bloqueioService.registrarFalha(dono.appId, ip, dono.email, '2fa')
                .catch((e) => { console.error('[bloqueio] falha ao registrar (2fa):', e); return []; });
            if (novos.length) return responderBloqueado(res);
        }
        throw err;
    }
};

/**
 * Um aparelho por conta de CPF (04/11/2026). 409: a conta existe e a senha
 * bateu — o que impede é o outro aparelho, e o app mostra o nome dele para a
 * pessoa saber onde sair (ou pedir ao escritório o "Liberar").
 */
/**
 * `x-telegram-key` contra `HUB_TELEGRAM_KEY` (24/11/2026). Sem a variável no
 * `.env`, a vaga do Telegram fica desligada. Compara o hash para o tempo não
 * depender do tamanho da chave.
 */
const chaveTelegramValida = (recebida: string): boolean => {
    const esperada = process.env.HUB_TELEGRAM_KEY ?? '';
    if (esperada.length < 32) return false;
    const h = (v: string) => createHash('sha256').update(v).digest();
    return timingSafeEqual(h(recebida), h(esperada));
};

/** O pedido veio da própria tela do hub? Compara o Origin com o endereço público da UI (`UI_PUBLIC_URL`). */
const veioDaTelaDoHub = (origin: string | undefined): boolean => {
    if (!origin) return false;
    try {
        return new URL(origin).origin === new URL(process.env.UI_PUBLIC_URL || 'https://loginhub.astralwavelabel.com').origin;
    } catch {
        return false;
    }
};

const responderAparelho = (res: Response, erro: Error & { aparelhoNome?: string | null; tipo?: string }) => {
    if (erro.message === 'APARELHO_DESCONHECIDO') {
        return res.status(409).json({
            error: 'APARELHO_DESCONHECIDO',
            message: 'Atualize o aplicativo para entrar (toque em "Reload" ou feche e abra de novo).',
        });
    }
    const onde = erro.aparelhoNome ? ` (${erro.aparelhoNome})` : '';
    // Duas vagas (05/11/2026): a mensagem diz qual está ocupada.
    const vaga = erro.tipo === 'computador' ? 'computador' : erro.tipo === 'celular' ? 'celular' : erro.tipo === 'celular2' ? 'segundo celular' : erro.tipo === 'telegram' ? 'Telegram' : erro.tipo === 'cofre' ? 'navegador (cofre do LoginHUB)' : 'aparelho';
    return res.status(409).json({
        error: 'APARELHO_EM_USO',
        aparelhoNome: erro.aparelhoNome ?? null,
        tipo: erro.tipo ?? null,
        message: `Este CPF já está conectado em outro ${vaga}${onde}. Saia nele ou peça ao escritório para liberar.`,
    });
};

const responder2FA = (res: Response, erro: Error) => {
    switch (erro.message) {
        case 'APARELHO_EM_USO':
        case 'APARELHO_DESCONHECIDO':
            return responderAparelho(res, erro);
        case 'TWOFA_NAO_CONFIGURADO':
            console.error('[2FA] TWOFA_ENC_KEY ausente ou fora do formato (32 bytes em hex ou base64).');
            return res.status(500).json({ error: 'Configuração', message: '2FA não está configurado neste servidor.' });
        case 'SECRET_CORROMPIDO':
            console.error('[2FA] Falha ao decifrar o secret — chave trocada ou registro adulterado.');
            return res.status(500).json({ error: 'Erro Interno', message: 'Não foi possível ler a configuração de 2FA.' });
        case 'JA_ATIVO':
            return res.status(409).json({ error: 'JA_ATIVO', message: 'O 2FA já está ativo nesta conta.' });
        case 'SETUP_NAO_INICIADO':
            return res.status(409).json({ error: 'SETUP_NAO_INICIADO', message: 'Inicie o setup antes de confirmar.' });
        case 'NAO_ATIVO':
            return res.status(409).json({ error: 'NAO_ATIVO', message: 'Esta conta não tem 2FA ativo.' });
        case 'OBRIGATORIO':
            return res.status(403).json({
                error: 'OBRIGATORIO',
                message: 'O 2FA é obrigatório nesta conta e não pode ser desativado por você. Fale com um administrador.',
            });
        case 'CODIGO_AUSENTE':
            return res.status(400).json({ error: 'Dados incompletos', message: 'Informe o código.' });
        case 'CODIGO_EMAIL_AUSENTE':
            return res.status(428).json({ error: 'CODIGO_EMAIL_AUSENTE', message: 'Confirme o código que enviamos ao seu e-mail para continuar.' });
        case 'CODIGO_LIMITE':
            return res.status(429).json({ error: 'MUITAS_TENTATIVAS', message: 'Muitos códigos pedidos. Tente novamente em alguns minutos.' });
        case 'CHALLENGE_INVALIDO':
            return res.status(401).json({ error: 'CHALLENGE_INVALIDO', message: 'Desafio inválido ou expirado. Faça login novamente.' });
        case 'CODIGO_INVALIDO':
        case 'CODIGO_REUTILIZADO':
            return res.status(401).json({ error: 'CODIGO_INVALIDO', message: 'Código inválido.' });
        case 'USUARIO_NAO_ENCONTRADO':
        case 'USUARIO_INVALIDO':
            return res.status(404).json({ error: 'Não Encontrado', message: 'Usuário não encontrado.' });
        case 'APP_BLOQUEADO':
            return res.status(403).json({ error: 'APP_BLOQUEADO', message: 'Acesso da organização suspenso.' });
        case 'USUARIO_BLOQUEADO':
            return res.status(403).json({ error: 'USUARIO_BLOQUEADO', message: 'Seu usuário foi desativado.' });
        default:
            console.error('[2FA]', erro);
            return res.status(500).json({ error: 'Erro Interno', message: 'Falha ao processar 2FA.' });
    }
};

const usuarioDaSessao = (req: Request): string => String((req as any).user?.sub ?? '');

/**
 * Prova recente da caixa de e-mail, para ações sensíveis da conta (27/11/2026). Vale quando a requisição
 * vem de uma sessão (não do passe de enrolamento) e a conta tem e-mail de verdade; o código foi pedido
 * por `POST /auth/2fa/email-code`. Lança CODIGO_INVALIDO / CODIGO_EMAIL_AUSENTE.
 */
const exigirCodigoDoEmail = async (req: Request, usuarioId: string): Promise<void> => {
    const user = (req as any).user as { action?: string; email?: string } | undefined;
    if (user?.action) return; // passe de enrolamento do convite
    const status = await twoFactorService.status(usuarioId);
    if (status.contaDeCpf) return;
    const { challengeId, codigoEmail } = req.body ?? {};
    if (typeof challengeId !== 'string' || typeof codigoEmail !== 'string') throw new Error('CODIGO_EMAIL_AUSENTE');
    const v = await codigoEmailService.verificar(challengeId, codigoEmail);
    if (String(v.usuarioId) !== usuarioId) throw new Error('CODIGO_INVALIDO');
};

export class TwoFactorController {
    /** POST /auth/2fa/setup — gera secret e a URI otpauth (cliente desenha o QR). */
    static async setup(req: Request, res: Response) {
        try {
            const usuarioId = usuarioDaSessao(req);
            // 27/11/2026: ativar o app por uma SESSÃO aberta (botão nas configurações) exige antes um código
            // novo do e-mail — sessão roubada não troca o fator da conta. O passe de enrolamento do convite
            // (`2fa-setup`) e a conta de CPF (sem e-mail) seguem como eram.
            await exigirCodigoDoEmail(req, usuarioId);
            return res.status(200).json(await twoFactorService.iniciarSetup(usuarioId));
        } catch (err) {
            return responder2FA(res, err as Error);
        }
    }

    /** POST /auth/2fa/email-code — manda um código novo ao e-mail da conta, para ativar ou desativar o app. */
    static async emailCode(req: Request, res: Response) {
        try {
            const usuarioId = usuarioDaSessao(req);
            const status = await twoFactorService.status(usuarioId);
            if (status.contaDeCpf) return res.status(400).json({ error: 'SEM_EMAIL', message: 'Esta conta não tem e-mail.' });
            const challengeId = await codigoEmailService.emitirParaConta(Number(usuarioId), ipDoCliente(req));
            return res.status(200).json({ challengeId, expiresIn: 300 });
        } catch (err) {
            return responder2FA(res, err as Error);
        }
    }

    /** POST /auth/2fa/verify-setup — confirma com um código e devolve os backup codes. */
    static async verifySetup(req: Request, res: Response) {
        try {
            const { codigo } = req.body ?? {};
            if (!codigo) throw new Error('CODIGO_AUSENTE');

            const usuarioId = usuarioDaSessao(req);
            const resultado = await twoFactorService.confirmarSetup(usuarioId, String(codigo));
            // A ativação carimbou o piso de sessão, invalidando o token que veio
            // nesta requisição. Emitir a nova sessão aqui evita deixar o cliente
            // sem credencial no meio do fluxo de convite.
            const sessao = await authService.emitirSessaoParaUsuario(usuarioId);
            void twoFactorService.avisar(usuarioId, 'ativado');

            return res.status(200).json({
                ...resultado,
                token: sessao.token,
                expiresIn: sessao.expiresIn,
                message: 'Guarde os códigos de recuperação: eles não serão exibidos de novo.',
            });
        } catch (err) {
            return responder2FA(res, err as Error);
        }
    }

    /** POST /auth/2fa/verify — troca o desafio do login por sessão de 24h. */
    static async verify(req: Request, res: Response) {
        try {
            const { challengeToken, codigo } = req.body ?? {};
            if (!challengeToken) throw new Error('CHALLENGE_INVALIDO');
            if (!codigo) throw new Error('CODIGO_AUSENTE');

            return await verificarComListaNegra(req, res, String(challengeToken), { codigo: String(codigo) });
        } catch (err) {
            return responder2FA(res, err as Error);
        }
    }

    /** POST /auth/2fa/verify-backup — mesma troca, usando código de recuperação. */
    static async verifyBackup(req: Request, res: Response) {
        try {
            const { challengeToken, backupCode } = req.body ?? {};
            if (!challengeToken) throw new Error('CHALLENGE_INVALIDO');
            if (!backupCode) throw new Error('CODIGO_AUSENTE');

            return await verificarComListaNegra(req, res, String(challengeToken), { backupCode: String(backupCode) });
        } catch (err) {
            return responder2FA(res, err as Error);
        }
    }

    /** POST /auth/2fa/disable — exige código do autenticador OU de recuperação. */
    static async disable(req: Request, res: Response) {
        try {
            const usuarioId = usuarioDaSessao(req);
            const { codigo, backupCode, challengeId, codigoEmail } = req.body ?? {};

            if (backupCode) {
                await twoFactorService.consumirBackupCode(usuarioId, String(backupCode));
            } else if (codigo) {
                await twoFactorService.verificarCodigo(usuarioId, String(codigo));
            } else if (typeof challengeId === 'string' && typeof codigoEmail === 'string') {
                // Perdeu o celular e os códigos: a sessão aberta (senha) + o código novo do e-mail bastam.
                const v = await codigoEmailService.verificar(challengeId, codigoEmail);
                if (String(v.usuarioId) !== usuarioId) throw new Error('CODIGO_INVALIDO');
            } else {
                throw new Error('CODIGO_AUSENTE');
            }

            await twoFactorService.desativar(usuarioId);
            void twoFactorService.avisar(usuarioId, 'desativado');
            return res.status(200).json({ ativo: false, message: '2FA desativado.' });
        } catch (err) {
            return responder2FA(res, err as Error);
        }
    }

    /**
     * GET|POST /auth/2fa/backup-codes — regenera os códigos, exigindo TOTP.
     *
     * O GET existe porque foi especificado assim, mas o código viaja na query
     * string — que vai parar em log de acesso e histórico do navegador. Prefira
     * o POST, que é a mesma rota com o código no corpo.
     */
    static async backupCodes(req: Request, res: Response) {
        try {
            const usuarioId = usuarioDaSessao(req);
            const codigo = (req.body?.codigo ?? req.query?.code ?? req.query?.codigo) as string | undefined;
            if (!codigo) throw new Error('CODIGO_AUSENTE');

            await twoFactorService.verificarCodigo(usuarioId, String(codigo));
            const backupCodes = await twoFactorService.regenerarBackupCodes(usuarioId);

            return res.status(200).json({
                backupCodes,
                message: 'Os códigos anteriores foram invalidados.',
            });
        } catch (err) {
            return responder2FA(res, err as Error);
        }
    }

    /** GET /auth/2fa/status — se está ativo e quantos backup codes restam. */
    static async status(req: Request, res: Response) {
        try {
            return res.status(200).json(await twoFactorService.status(usuarioDaSessao(req)));
        } catch (err) {
            return responder2FA(res, err as Error);
        }
    }
}

// ==========================================
// APP CONTROLLER
// ==========================================
export class AppController {
    static async createApp(req: Request<{}, {}, CreateAppDTO>, res: Response) {
        try {
            const result = await appService.registerApp(req.body);
            return res.status(201).json(result);
        } catch (err: unknown) {
            const error = err as DbError;
            console.error('[AppController] createApp:', error);

            if (error.code === 'DUPLICATE_ENTRY') {
                return res.status(409).json({ error: 'Conflito de Dados', message: error.message || 'Documento ou E-mail já registrados.' });
            }
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    static async getAllApps(req: Request, res: Response) {
        try {
            const apps = await appService.getAllApps();
            const escopo = escopoDe(req);
            // Admin de organização vê só os apps das organizações dele.
            if (escopo && !escopo.master) {
                return res.status(200).json(apps.filter((a: { painelDoHub?: boolean; categoria_id: number | null }) =>
                    !a.painelDoHub && a.categoria_id !== null && escopo.categorias.includes(a.categoria_id)));
            }
            return res.status(200).json(apps);
        } catch (err: unknown) {
            console.error('[AppController] getAllApps:', err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    static async getById(req: Request<{ id: string }>, res: Response) {
        const { id } = req.params;
        try {
            const app = await appService.getAppById(id);
            return res.status(200).json(app);
        } catch (err: unknown) {
            const error = err as { code?: string, message?: string };
            if (error.code === 'NOT_FOUND') {
                return res.status(404).json({ error: 'Aplicativo não encontrada' });
            }
            console.error('[AppController] getById:', err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    static async toggleAppStatus(req: Request<{ id: string }, {}, { status: string }>, res: Response) {
        const { id } = req.params;
        const { status } = req.body;

        if (!status || !['ativo', 'inativo'].includes(status)) {
            return res.status(400).json({ error: "Status deve ser 'ativo' ou 'inativo'." });
        }

        try {
            const app = await appService.updateAppStatus(id, status as 'ativo' | 'inativo');
            return res.status(200).json({ message: `Status atualizado para ${status}.`, app });
        } catch (err: unknown) {
            const error = err as { code?: string };
            if (error.code === 'NOT_FOUND') {
                return res.status(404).json({ error: 'Aplicativo não encontrada' });
            }
            console.error(`[AppController] toggleAppStatus:`, err);
            return res.status(500).json({ error: "Erro Interno" });
        }
    }

    static async deleteApp(req: Request<{ id: string }>, res: Response) {
        const { id } = req.params;
        try {
            await appService.deleteApp(id);
            return res.status(200).json({ message: 'Aplicativo removida com sucesso.' });
        } catch (err: unknown) {
            const error = err as { code?: string };
            if (error.code === 'NOT_FOUND') {
                return res.status(404).json({ error: 'Aplicativo não encontrada' });
            }
            console.error('[AppController] deleteApp:', err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    static async updateApp(req: Request<{ id: string }, {}, UpdateAppDTO & { logo?: string | null; bot_url?: string | null; platform_url?: string | null }>, res: Response) {
        const { id } = req.params;
        const { nome, email, documento, telefone, logo, bot_url, platform_url, categoria_id, cofre_liberado } = req.body;

        try {
            const updatedApp = await appService.updateApp(id, {
                nome, email, documento, telefone: telefone || undefined, logo, bot_url, platform_url, categoria_id,
                ...(typeof cofre_liberado === 'boolean' ? { cofre_liberado } : {}),
            });
            return res.status(200).json(updatedApp);
        } catch (err: unknown) {
            const error = err as DbError;
            if (error.code === 'NOT_FOUND') {
                return res.status(404).json({ message: 'Aplicativo não encontrada.' });
            }
            if (error.code === 'CATEGORIA_NOT_FOUND') {
                return res.status(422).json({ message: 'Categoria não encontrada.' });
            }
            if (error.code === 'DUPLICATE_ENTRY') {
                return res.status(409).json({ error: 'Conflito de Dados', message: error.message || 'Documento ou E-mail já em uso.' });
            }
            console.error('[AppController] updateApp:', error);
            return res.status(500).json({ message: 'Erro interno ao atualizar app.' });
        }
    }

    /** PATCH /admin/apps/:id/mover `{ direcao }` — uma posição dentro da categoria. */
    static async moverApp(req: Request<{ id: string }>, res: Response) {
        const direcao = direcaoDoCorpo(req.body);
        if (!direcao) return res.status(400).json({ message: "direcao deve ser 'cima' ou 'baixo'." });
        try {
            const r = await appService.moverApp(req.params.id, direcao);
            return res.status(200).json(r);
        } catch (err: unknown) {
            const error = err as DbError;
            if (error.code === 'NOT_FOUND') return res.status(404).json({ message: 'Aplicativo não encontrada.' });
            console.error('[AppController] moverApp:', error);
            return res.status(500).json({ message: 'Erro interno ao mover app.' });
        }
    }
}

// ==========================================
// CATEGORIA CONTROLLER
// ==========================================
/** Grupos de apps do painel (db/005_categorias_ordem.sql). Só o master chega aqui. */
export class CategoriaController {
    static async listar(req: Request, res: Response) {
        try {
            const todas = await categoriaService.listar();
            const escopo = escopoDe(req);
            if (escopo && !escopo.master) return res.status(200).json(todas.filter((c: { id: number }) => escopo.categorias.includes(c.id)));
            return res.status(200).json(todas);
        } catch (err) {
            console.error('[CategoriaController] listar:', err);
            return res.status(500).json({ message: 'Erro Interno' });
        }
    }

    static async criar(req: Request<{}, {}, CreateCategoriaDTO>, res: Response) {
        try {
            return res.status(201).json(await categoriaService.criar(req.body ?? {}));
        } catch (err) {
            return CategoriaController.responder(res, err as DbError, 'criar');
        }
    }

    static async renomear(req: Request<{ id: string }, {}, UpdateCategoriaDTO>, res: Response) {
        try {
            return res.status(200).json(await categoriaService.renomear(req.params.id, req.body ?? {}));
        } catch (err) {
            return CategoriaController.responder(res, err as DbError, 'renomear');
        }
    }

    static async apagar(req: Request<{ id: string }>, res: Response) {
        try {
            await categoriaService.apagar(req.params.id);
            return res.status(200).json({ message: 'Categoria removida. Os apps dela voltaram para "Sem categoria".' });
        } catch (err) {
            return CategoriaController.responder(res, err as DbError, 'apagar');
        }
    }

    static async mover(req: Request<{ id: string }>, res: Response) {
        const direcao = direcaoDoCorpo(req.body);
        if (!direcao) return res.status(400).json({ message: "direcao deve ser 'cima' ou 'baixo'." });
        try {
            return res.status(200).json(await categoriaService.mover(req.params.id, direcao));
        } catch (err) {
            return CategoriaController.responder(res, err as DbError, 'mover');
        }
    }

    private static responder(res: Response, error: DbError, acao: string) {
        if (error.code === 'NOT_FOUND') return res.status(404).json({ message: 'Categoria não encontrada.' });
        if (error.code === 'VALIDATION') return res.status(400).json({ message: error.message });
        if (error.code === 'DUPLICATE_ENTRY') return res.status(409).json({ error: 'Conflito de Dados', message: error.message });
        console.error(`[CategoriaController] ${acao}:`, error);
        return res.status(500).json({ message: 'Erro Interno' });
    }
}

// ==========================================
// USER CONTROLLER
// ==========================================
export class UserController {
    static async addUser(req: Request<Record<string, never>, Record<string, never>, CreateUserDTO>, res: Response) {
        try {
            // Admin de organização (db/012) não manda HTML de e-mail nem senha:
            // o convite sai pelo modelo do hub (sem isso, o SMTP do hub enviaria
            // qualquer HTML que ele escrevesse) e a senha é a pessoa quem define.
            const escopo = escopoDe(req);
            const { emailHtml: _html, password: _senha, ...semHtmlNemSenha } = req.body ?? ({} as CreateUserDTO);
            const dados: CreateUserDTO = escopo && !escopo.master ? semHtmlNemSenha : req.body;
            const result = await userService.addUser(dados);
            return res.status(201).json({
                message: result.emailSent
                    ? 'Convite enviado por e-mail com sucesso.'
                    : 'Usuário criado, mas o e-mail de convite não pôde ser enviado.',
                emailSent: result.emailSent,
                magicLinkToken: result.magicLinkToken,
                user: result.user,
            });
        } catch (err) {
            const error = err as DbError;
            console.error('[UserController] addUser:', error);
            if (error.code === 'DUPLICATE_ENTRY') {
                return res.status(409).json({ error: 'Conflito de Dados', message: error.message || 'E-mail já está em uso.' });
            }
            if (error.code === 'RELATION_ERROR') {
                return res.status(400).json({ error: 'Dados Inválidos', message: error.message || 'A app informada não existe.' });
            }
            if (error.code === 'VALIDATION') {
                return res.status(400).json({ error: 'Dados Inválidos', message: error.message });
            }
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    /** POST /admin/users/operador — operador por CPF + 2FA do Google gerado e guardado no servidor. */
    static async criarOperador(req: Request, res: Response) {
        try {
            const { app_id, cpf } = req.body ?? {};
            if (typeof cpf !== 'string') return res.status(400).json({ error: 'Dados Inválidos', message: 'Informe o CPF.' });
            const r = await operadorService.criar(Number(app_id), cpf);
            // O segredo NÃO sai do servidor: só o caminho do arquivo.
            return res.status(201).json({ message: 'Operador criado.', user: { id: r.usuarioId, cpf: r.cpf }, arquivo: r.arquivo });
        } catch (err) {
            const error = err as DbError;
            console.error('[UserController] criarOperador:', error.message);
            if (error.code === 'DUPLICATE_ENTRY') return res.status(409).json({ error: 'Conflito de Dados', message: 'Já existe uma conta com este CPF neste aplicativo.' });
            if (error.code === 'RELATION_ERROR') return res.status(400).json({ error: 'Dados Inválidos', message: error.message });
            if (error.code === 'VALIDATION') return res.status(400).json({ error: 'Dados Inválidos', message: error.message });
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    static async getAllUsers(req: Request, res: Response) {
        try {
            const users = await userService.getAllUsersGlobal();
            return res.status(200).json(users);
        } catch (err) {
            console.error('[UserController] getAllUsers:', err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    static async getUsersByApp(req: Request<{ id: string }>, res: Response) {
        try {
            const { id } = req.params;
            if (!id) {
                return res.status(400).json({ error: 'ID inválido.' });
            }
            const users = await userService.getUsersByApp(id);
            return res.status(200).json(users);
        } catch (err) {
            console.error(`[UserController] getUsersByApp (ID: ${req.params.id}):`, err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    static async removeUser(req: Request<{ id: string }>, res: Response) {
        const { id } = req.params;
        try {
            await userService.removeUser(id);
            return res.status(200).json({ message: 'Usuário removido.' });
        } catch (err: unknown) {
            const error = err as Error;
            if (error.message === 'Usuário não encontrado.') {
                return res.status(404).json({ error: 'Não encontrado' });
            }
            console.error(`[UserController] removeUser (ID: ${id}):`, err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    static async updateUser(req: Request<{ id: string }, {}, UpdateUserDTO>, res: Response) {
        const { id } = req.params;
        const { nome, email, password, telefone, role } = req.body;
        const payload: UpdateUserDTO = { nome, email, password, telefone };
        if (role !== undefined) {
            payload.role = role;
        }
        try {
            const updatedUser = await userService.updateUser(id, payload);
            return res.status(200).json(updatedUser);
        } catch (err: unknown) {
            const error = err as DbError;
            if (error.code === 'NOT_FOUND') {
                return res.status(404).json({ message: 'Usuário não encontrado.' });
            }
            if (error.code === 'DUPLICATE_ENTRY') {
                return res.status(409).json({ error: 'Conflito de Dados', message: error.message || 'E-mail já está em uso.' });
            }
            console.error('[UserController] updateUser:', err);
            return res.status(500).json({ message: 'Erro interno ao atualizar usuário.' });
        }
    }

    static async toggleUserStatus(req: Request<{ id: string }, {}, { status: string }>, res: Response) {
        const { id } = req.params;
        const { status } = req.body;

        if (!status || !['ativo', 'inativo', 'bloqueado'].includes(status)) {
            return res.status(400).json({ error: "Status deve ser 'ativo', 'inativo' ou 'bloqueado'." });
        }

        try {
            const user = await userService.toggleUserStatus(id, status as 'ativo' | 'inativo' | 'bloqueado');
            return res.status(200).json({ message: `Status atualizado para ${status}.`, user });
        } catch (err: unknown) {
            const error = err as { code?: string };
            if (error.code === 'NOT_FOUND') {
                return res.status(404).json({ error: 'Usuário não encontrado' });
            }
            console.error(`[UserController] toggleUserStatus:`, err);
            return res.status(500).json({ error: "Erro Interno" });
        }
    }

    static async resetPassword(req: Request<{ id: string }, {}, { emailHtml?: string }>, res: Response) {
        const { id } = req.params;
        const escopo = escopoDe(req);
        const daOrganizacao = !!escopo && !escopo.master;
        const emailHtml = daOrganizacao ? undefined : (req.body || {}).emailHtml;
        try {
            // Admin de organização não manda HTML: o e-mail sai pelo modelo do hub.
            const result = await userService.resetUserPassword(id, emailHtml, daOrganizacao);
            return res.status(200).json({
                message: result.emailSent
                    ? 'Link de acesso enviado por e-mail com sucesso.'
                    : 'Link de acesso gerado, mas o e-mail não pôde ser enviado.',
                emailSent: result.emailSent,
                magicLinkToken: result.magicLinkToken,
            });
        } catch (err: unknown) {
            const error = err as { code?: string, message?: string };
            if (error.code === 'NOT_FOUND') {
                return res.status(404).json({ message: 'Usuário não encontrado.' });
            }
            console.error(`[UserController] resetPassword (ID: ${id}):`, err);
            return res.status(500).json({ error: 'Erro Interno', message: 'Falha ao redefinir a senha do usuário.' });
        }
    }

    /**
     * POST /admin/users/:id/reset-2fa — descarta o autenticador da conta.
     *
     * Para quem perdeu o celular e os códigos de recuperação. A exigência de
     * 2FA continua de pé: no próximo login a pessoa cai no enrolamento e
     * escaneia um QR novo. As sessões em curso caem junto — o aparelho perdido
     * não pode continuar dentro da conta.
     */
    /** GET /admin/users/:id/codigo — o código de artista ativo do usuário, para a ficha do admin (db/034). */
    static async verCodigo(req: Request<{ id: string }>, res: Response) {
        try {
            const c = await codigoArtistaService.doUsuario(Number(req.params.id));
            return res.status(200).json({ codigo: c });
        } catch (err) {
            console.error('[UserController] verCodigo:', err);
            return res.status(500).json({ error: 'Erro Interno', message: 'Falha ao ler o código.' });
        }
    }

    /** GET /admin/apps/:id/codigos — os códigos ativos do app, por usuário (lista do painel). */
    static async codigosDoApp(req: Request<{ id: string }>, res: Response) {
        try {
            const appId = Number(req.params.id);
            return res.status(200).json({ usaCodigo: await codigoArtistaService.appUsaCodigo(appId), codigos: await codigoArtistaService.doApp(appId) });
        } catch (err) {
            console.error('[UserController] codigosDoApp:', err);
            return res.status(500).json({ error: 'Erro Interno', message: 'Falha ao ler os códigos.' });
        }
    }

    /**
     * POST /admin/users/:id/codigo — gera um código NOVO (o antigo deixa de valer). Com `{ enviar: true }` manda por
     * e-mail ao artista. Também é como se cria o código de quem já tinha conta (migração dos artistas).
     */
    static async gerarCodigo(req: Request<{ id: string }, unknown, { enviar?: boolean }>, res: Response) {
        try {
            const id = Number(req.params.id);
            const u = await codigoArtistaService.appDoUsuario(id);
            if (!u) return res.status(404).json({ message: 'Usuário não encontrado.' });
            if (!u.loginPorCodigo) return res.status(409).json({ error: 'APP_SEM_CODIGO', message: 'Este app não usa código de acesso.' });
            const c = await codigoArtistaService.gerar(id, u.appId, 'admin');
            const enviado = req.body?.enviar === true ? await codigoArtistaService.enviar(id, c.codigo) : false;
            return res.status(200).json({ codigo: c, enviado });
        } catch (err) {
            console.error('[UserController] gerarCodigo:', err);
            return res.status(500).json({ error: 'Erro Interno', message: 'Falha ao gerar o código.' });
        }
    }

    /** POST /admin/users/:id/codigo/enviar — manda por e-mail o código ativo (gera um se não houver). */
    static async enviarCodigo(req: Request<{ id: string }>, res: Response) {
        try {
            const id = Number(req.params.id);
            let c = await codigoArtistaService.doUsuario(id);
            if (!c) {
                const u = await codigoArtistaService.appDoUsuario(id);
                if (!u) return res.status(404).json({ message: 'Usuário não encontrado.' });
                c = await codigoArtistaService.gerar(id, u.appId, 'admin');
            }
            return res.status(200).json({ enviado: await codigoArtistaService.enviar(id, c.codigo) });
        } catch (err) {
            console.error('[UserController] enviarCodigo:', err);
            return res.status(500).json({ error: 'Erro Interno', message: 'Falha ao enviar o código.' });
        }
    }

    /** DELETE /admin/users/:id/codigo — revoga o código: só um novo volta a abrir o login por código. */
    static async revogarCodigo(req: Request<{ id: string }>, res: Response) {
        try {
            return res.status(200).json({ revogado: await codigoArtistaService.revogar(Number(req.params.id), 'admin') });
        } catch (err) {
            console.error('[UserController] revogarCodigo:', err);
            return res.status(500).json({ error: 'Erro Interno', message: 'Falha ao revogar o código.' });
        }
    }

    static async resetTwoFactor(req: Request<{ id: string }>, res: Response) {
        const { id } = req.params;
        try {
            await userService.resetTwoFactor(id);
            return res.status(200).json({
                message: '2FA reiniciado. O usuário vai configurar um autenticador novo no próximo login.',
                ativo: false,
                obrigatorio: true,
                sessoesAnterioresInvalidadas: true,
            });
        } catch (err: unknown) {
            const error = err as { code?: string, message?: string };
            if (error.code === 'NOT_FOUND') {
                return res.status(404).json({ message: 'Usuário não encontrado.' });
            }
            console.error(`[UserController] resetTwoFactor (ID: ${id}):`, err);
            return res.status(500).json({ error: 'Erro Interno', message: 'Falha ao reiniciar o 2FA do usuário.' });
        }
    }
}


// ==========================================
// BLOQUEIO CONTROLLER (lista negra do login)
// ==========================================
/**
 * Rotas de administração da lista negra, com a chave mestra (adminMiddleware):
 * o app dono lista os bloqueios dele e libera pelo painel dele — é lá que o
 * escritório sabe quem é funcionário e quem é ataque. Ver BloqueioService.
 */
export class BloqueioController {
    /** GET /admin/apps/:id/bloqueios */
    static async listar(req: Request<{ id: string }>, res: Response) {
        try {
            const appId = Number(req.params.id);
            if (!Number.isInteger(appId)) return res.status(400).json({ error: 'ID inválido.' });
            return res.status(200).json(await bloqueioService.listar(appId));
        } catch (err) {
            console.error(`[BloqueioController] listar (app ${req.params.id}):`, err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    /** POST /admin/bloqueios/:id/liberar — corpo `{ por: "quem liberou", app_id?: 2 }`. */
    static async liberar(req: Request<{ id: string }>, res: Response) {
        try {
            const id = Number(req.params.id);
            if (!Number.isInteger(id)) return res.status(400).json({ error: 'ID inválido.' });
            const por = String(req.body?.por ?? '').trim() || 'admin';
            // `app_id` no corpo amarra a liberação ao app: um app não libera linha de outro.
            const appId = req.body?.app_id === undefined || req.body?.app_id === null ? null : Number(req.body.app_id);
            const linha = await bloqueioService.liberar(id, appId, por);
            return res.status(200).json(linha);
        } catch (err) {
            if ((err as Error).message === 'BLOQUEIO_NAO_ENCONTRADO') {
                return res.status(404).json({ error: 'Não Encontrado', message: 'Bloqueio não encontrado ou já liberado.' });
            }
            console.error(`[BloqueioController] liberar (${req.params.id}):`, err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    /** DELETE /admin/bloqueios/:id?app_id=2&por=quem — apaga da lista uma linha já liberada. */
    static async excluir(req: Request<{ id: string }>, res: Response) {
        try {
            const id = Number(req.params.id);
            const appId = Number(req.query.app_id);
            if (!Number.isInteger(id)) return res.status(400).json({ error: 'ID inválido.' });
            if (!Number.isInteger(appId) || appId <= 0) return res.status(400).json({ error: 'app_id obrigatório.' });
            const por = String(req.query.por ?? '').trim().slice(0, 200);
            if (!por) return res.status(400).json({ error: 'por obrigatório.' });
            await bloqueioService.excluir(id, appId, por);
            return res.status(200).json({ ok: true });
        } catch (err) {
            if ((err as Error).message === 'BLOQUEIO_NAO_ENCONTRADO') {
                return res.status(404).json({ error: 'Não Encontrado', message: 'Só sai da lista o que já foi liberado.' });
            }
            console.error(`[BloqueioController] excluir (${req.params.id}):`, err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }
}

// ==========================================
// APARELHOS (04/11/2026) — um aparelho por conta de CPF
// ==========================================
export class AparelhoController {
    /** GET /admin/apps/:id/aparelhos[?usuario=ID] — quem está preso a qual aparelho + registro recente (com `usuario`, só o dessa pessoa). */
    static async listar(req: Request<{ id: string }>, res: Response) {
        try {
            const appId = Number(req.params.id);
            if (!Number.isInteger(appId)) return res.status(400).json({ error: 'ID inválido.' });
            const usuario = req.query.usuario === undefined ? undefined : Number(req.query.usuario);
            if (usuario !== undefined && (!Number.isInteger(usuario) || usuario <= 0)) return res.status(400).json({ error: 'usuario inválido.' });
            return res.status(200).json(await aparelhoService.listar(appId, 200, usuario));
        } catch (err) {
            console.error(`[AparelhoController] listar (app ${req.params.id}):`, err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    /** POST /admin/aparelhos/:usuarioId/liberar — corpo `{ por, app_id, tipo? }`. Solta a vaga (`celular`/`computador`/`telegram`/`cofre`) ou, sem `tipo`, todas. */
    static async liberar(req: Request<{ usuarioId: string }>, res: Response) {
        try {
            const usuarioId = Number(req.params.usuarioId);
            if (!Number.isInteger(usuarioId)) return res.status(400).json({ error: 'ID inválido.' });
            const por = String(req.body?.por ?? '').trim().slice(0, 200) || 'admin';
            // app_id obrigatório (parecer do Conselho): amarra a liberação ao app dono.
            const appId = Number(req.body?.app_id);
            if (!Number.isInteger(appId) || appId <= 0) return res.status(400).json({ error: 'app_id obrigatório.' });
            const tipoBruto = req.body?.tipo;
            if (tipoBruto !== undefined && tipoBruto !== null && tipoBruto !== 'celular' && tipoBruto !== 'celular2' && tipoBruto !== 'computador' && tipoBruto !== 'telegram' && tipoBruto !== 'cofre') {
                return res.status(400).json({ error: 'tipo deve ser celular, celular2, computador, telegram ou cofre.' });
            }
            // Aparelho liberado (db/032): `liberado_id` remove só aquele aparelho. `so_vaga` (15/12/2026): com `tipo`,
            // remove só o aparelho daquela vaga, sem levar os outros liberados do tipo.
            const liberadoId = Number(req.body?.liberado_id);
            await aparelhoService.liberar(usuarioId, appId, por, tipoBruto ?? undefined, Number.isInteger(liberadoId) && liberadoId > 0 ? liberadoId : undefined, req.body?.so_vaga === true);
            return res.status(200).json({ ok: true });
        } catch (err) {
            if ((err as Error).message === 'APARELHO_NAO_ENCONTRADO') {
                return res.status(404).json({ error: 'Não Encontrado', message: 'Esta conta não está presa a nenhum aparelho.' });
            }
            console.error(`[AparelhoController] liberar (${req.params.usuarioId}):`, err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }
}


// ==========================================
// ORGANIZAÇÕES (admins de organização, db/012, 19/11/2026)
// ==========================================
export class OrganizacaoController {
    /** GET /admin/eu — quem está no painel e de quais organizações cuida. */
    static async eu(req: Request, res: Response) {
        try {
            const escopo = escopoDe(req);
            if (!escopo) return res.status(403).json({ error: 'Acesso Proibido' });
            return res.status(200).json(await organizacaoService.paraTela(escopo));
        } catch (err) {
            console.error('[OrganizacaoController] eu:', err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    /** GET /admin/organizacoes/:categoriaId/admins */
    static async listarAdmins(req: Request<{ categoriaId: string }>, res: Response) {
        try {
            return res.status(200).json(await organizacaoService.listarAdmins(Number(req.params.categoriaId)));
        } catch (err) {
            console.error('[OrganizacaoController] listarAdmins:', err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    /** POST /admin/organizacoes/:categoriaId/admins `{ nome, email }` — o botão "Convidar admin". */
    static async convidar(req: Request<{ categoriaId: string }>, res: Response) {
        try {
            const escopo = escopoDe(req);
            const por = escopo?.master ? 'master' : (escopo?.email || 'admin');
            const r = await organizacaoService.convidarAdmin(Number(req.params.categoriaId), req.body ?? {}, por);
            return res.status(201).json(r);
        } catch (err) {
            const e = err as DbError;
            if (e.code === 'VALIDATION') return res.status(400).json({ error: 'Dados Inválidos', message: e.message });
            if (e.code === 'NOT_FOUND') return res.status(404).json({ message: e.message });
            if (e.code === 'DUPLICATE_ENTRY') return res.status(409).json({ error: 'Conflito de Dados', message: e.message });
            console.error('[OrganizacaoController] convidar:', err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    /** POST /admin/organizacoes/:categoriaId/admins/:usuarioId/reset-senha — e-mail com link para senha nova. */
    static async resetarSenha(req: Request<{ categoriaId: string; usuarioId: string }>, res: Response) {
        try {
            const usuarioId = Number(req.params.usuarioId);
            if (!Number.isInteger(usuarioId) || usuarioId <= 0) return res.status(400).json({ error: 'ID inválido.' });
            const r = await organizacaoService.resetarSenhaDoAdmin(Number(req.params.categoriaId), usuarioId);
            return res.status(200).json({
                message: r.emailSent ? 'Link para a senha nova enviado por e-mail.' : 'Link gerado, mas o e-mail não saiu.',
                emailSent: r.emailSent,
                magicLinkToken: r.magicLinkToken,
            });
        } catch (err) {
            const e = err as DbError;
            if (e.code === 'NOT_FOUND') return res.status(404).json({ message: e.message });
            console.error('[OrganizacaoController] resetarSenha:', err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }

    /** DELETE /admin/organizacoes/:categoriaId/admins/:usuarioId — tira da organização (a conta fica). */
    static async remover(req: Request<{ categoriaId: string; usuarioId: string }>, res: Response) {
        try {
            const escopo = escopoDe(req);
            const usuarioId = Number(req.params.usuarioId);
            if (!Number.isInteger(usuarioId) || usuarioId <= 0) return res.status(400).json({ error: 'ID inválido.' });
            // Tirar a si mesmo trancaria a pessoa fora sem querer; quem faz isso é outro admin ou o master.
            if (escopo && !escopo.master && escopo.usuarioId === usuarioId) {
                return res.status(400).json({ error: 'PROPRIO_ADMIN', message: 'Você não pode se tirar da organização. Peça a outro admin.' });
            }
            await organizacaoService.removerAdmin(Number(req.params.categoriaId), usuarioId);
            return res.status(200).json({ ok: true });
        } catch (err) {
            const e = err as DbError;
            if (e.code === 'NOT_FOUND') return res.status(404).json({ message: e.message });
            console.error('[OrganizacaoController] remover:', err);
            return res.status(500).json({ error: 'Erro Interno' });
        }
    }
}
