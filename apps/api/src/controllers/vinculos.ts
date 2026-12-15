import { Request, Response } from 'express';
import { AuthService, aparelhoService, fotoService, liberacaoService, vinculoService } from '@loginhub/services';
import { escopoDe, ipDoCliente } from '@loginhub/middlewares';

// ==========================================
// VINCULAR DISPOSITIVO + APROVAÇÃO POR QR (db/030, 10/12/2026)
// ==========================================
// O "iToken" da Sul: o admin gera o link na ficha da conta; a pessoa abre no
// celular, digita o CPF e cadastra a biometria. O computador entra com CPF + senha
// e o celular vinculado aprova pelo QR. Regras em packages/services/src/VinculoService.ts.

const authService = new AuthService();

const responder = (res: Response, err: unknown, acao: string) => {
    const e = err as Error & { aparelhoNome?: string | null; tipo?: string };
    switch (e.message) {
        case 'CONVITE_INVALIDO':
            return res.status(410).json({ error: e.message, message: 'Este link não vale mais (já usado, vencido ou cancelado). Peça outro ao escritório.' });
        case 'CPF_NAO_CONFERE':
            return res.status(401).json({ error: e.message, message: 'O CPF não é o desta ativação. Confira e tente de novo.' });
        case 'VAGA_INVALIDA':
            return res.status(400).json({ error: e.message, message: 'Só a conta de motorista tem segundo celular.' });
        case 'APARELHO_DESCONHECIDO':
            return res.status(409).json({ error: e.message, message: 'Atualize o aplicativo e abra o link de novo.' });
        case 'APARELHO_EM_USO':
            return res.status(409).json({ error: e.message, aparelhoNome: e.aparelhoNome ?? null, tipo: e.tipo ?? null, message: 'A vaga deste celular está com outro aparelho. Peça ao escritório um link novo.' });
        case 'PASSKEY_INVALIDA':
            return res.status(401).json({ error: e.message, message: 'Não foi possível confirmar a biometria. Tente de novo.' });
        case 'PASSKEY_JA_CADASTRADA':
            return res.status(409).json({ error: e.message, message: 'Esta biometria já está cadastrada.' });
        case 'PASSKEY_INDISPONIVEL':
            return res.status(404).json({ error: e.message, message: 'A biometria não está disponível para este aplicativo.' });
        case 'CHALLENGE_INVALIDO':
            return res.status(401).json({ error: e.message, message: 'O pedido expirou. Comece de novo.' });
        case 'QR_INVALIDO':
            return res.status(410).json({ error: e.message, message: 'Este QR não vale mais. Gere outro no computador.' });
        case 'QR_RECUSADO':
            return res.status(403).json({ error: e.message, message: 'A entrada foi recusada no celular.' });
        case 'NUMERO_ERRADO':
            return res.status(403).json({ error: e.message, message: 'O número não confere com o do computador. A entrada foi cancelada.' });
        case 'SEM_VINCULO':
            return res.status(403).json({ error: e.message, message: 'Esta conta ainda não tem celular vinculado. Peça o link ao escritório.' });
        case 'LIBERACAO_RECUSADA':
            return res.status(403).json({ error: e.message, message: 'O escritório recusou a liberação deste aparelho.' });
        case 'LIBERACAO_NAO_ENCONTRADA':
            return res.status(404).json({ error: e.message, message: 'Pedido de liberação não encontrado.' });
        case 'FOTO_NAO_SUPORTADA':
            return res.status(404).json({ error: e.message, message: 'Este app não tem foto de conta.' });
        case 'FOTO_INVALIDA':
            return res.status(400).json({ error: e.message, message: 'Foto inválida ou grande demais. Escolha outra imagem.' });
        case 'FOTO_SO_CPF':
            return res.status(400).json({ error: e.message, message: 'A foto vale para as contas de CPF (a ficha do RH é ligada pelo CPF).' });
        case 'SEM_FICHA_NO_APP':
            return res.status(404).json({ error: e.message, message: 'Este CPF não tem ficha no RH do app. Cadastre a pessoa no RH primeiro.' });
        case 'APP_FORA_DO_AR':
            return res.status(502).json({ error: e.message, message: 'O app não respondeu. Tente de novo em instantes.' });
        case 'USUARIO_NAO_ENCONTRADO':
            return res.status(404).json({ error: e.message, message: 'Usuário não encontrado neste app.' });
        case 'LIBERACAO_DECIDIDA':
            return res.status(409).json({ error: e.message, message: 'Este pedido já foi decidido ou venceu.' });
        case 'USUARIO_INVALIDO':
            return res.status(404).json({ error: e.message, message: 'Conta não encontrada.' });
        case 'USUARIO_BLOQUEADO':
        case 'APP_BLOQUEADO':
        case 'APP_NAO_AUTENTICA_NO_HUB':
            return res.status(403).json({ error: e.message, message: 'Acesso bloqueado. Fale com o escritório.' });
        default:
            console.error(`[VinculoController] ${acao}:`, err);
            return res.status(500).json({ error: 'Erro Interno' });
    }
};

const quemFez = (req: Request): string => {
    const esc = escopoDe(req);
    return (esc?.nome || esc?.email || (esc?.master ? 'master' : 'admin')).slice(0, 200);
};

/**
 * Quem decidiu a liberação. O chamador servidor-a-servidor (`x-api-key` master) diz em `por` quem foi a pessoa: é o bot
 * do Telegram da Sul, que já conferiu que ela é admin (db/033). Sessão de admin do painel nunca usa o corpo.
 */
const quemDecidiu = (req: Request): string => {
    const por = typeof req.body?.por === 'string' ? req.body.por.replace(/[\u0000-\u001f]/g, ' ').trim().slice(0, 200) : '';
    return escopoDe(req)?.master && por ? por : quemFez(req);
};

const idDoParam = (req: Request<{ id: string }>): number | null => {
    const id = Number(req.params.id);
    return Number.isInteger(id) && id > 0 ? id : null;
};

export class VinculoController {
    // ------------------------------------------------------------ admin (orgRouter)

    /** GET /admin/users/:id/vinculo — convite aberto e aparelhos vinculados. */
    static async daConta(req: Request<{ id: string }>, res: Response) {
        const id = idDoParam(req);
        if (!id) return res.status(400).json({ error: 'ID inválido.' });
        try {
            return res.status(200).json(await vinculoService.daConta(id));
        } catch (err) {
            return responder(res, err, 'daConta');
        }
    }

    /** POST /admin/users/:id/vinculo `{ vaga? }` — gera o link (sai uma vez só). */
    static async criarConvite(req: Request<{ id: string }>, res: Response) {
        const id = idDoParam(req);
        if (!id) return res.status(400).json({ error: 'ID inválido.' });
        try {
            res.setHeader('Cache-Control', 'no-store');
            return res.status(201).json(await vinculoService.criarConvite(id, quemFez(req), req.body?.vaga));
        } catch (err) {
            return responder(res, err, 'criarConvite');
        }
    }

    /** DELETE /admin/users/:id/vinculo/convite — cancela o link aberto. */
    static async cancelarConvite(req: Request<{ id: string }>, res: Response) {
        const id = idDoParam(req);
        if (!id) return res.status(400).json({ error: 'ID inválido.' });
        try {
            await vinculoService.cancelarConvite(id);
            return res.status(200).json({ ok: true });
        } catch (err) {
            return responder(res, err, 'cancelarConvite');
        }
    }

    /** DELETE /admin/users/:id/vinculo?vaga=celular|celular2 — tira o aparelho vinculado (perdeu o celular). */
    static async desvincular(req: Request<{ id: string }>, res: Response) {
        const id = idDoParam(req);
        if (!id) return res.status(400).json({ error: 'ID inválido.' });
        try {
            const n = await vinculoService.desvincular(id, quemFez(req), req.query.vaga);
            return res.status(200).json({ ok: true, revogadas: n });
        } catch (err) {
            return responder(res, err, 'desvincular');
        }
    }

    // ------------------------------------------------------- público: o link

    /** POST /auth/vinculo/descrever `{ c }` */
    static async descrever(req: Request, res: Response) {
        try {
            res.setHeader('Cache-Control', 'no-store');
            return res.status(200).json(await vinculoService.descreverConvite(req.body?.c));
        } catch (err) {
            return responder(res, err, 'descrever');
        }
    }

    /** POST /auth/vinculo/opcoes `{ c, login, aparelho_id, aparelho_nome }` */
    static async opcoes(req: Request, res: Response) {
        try {
            const { c, login, aparelho_id, aparelho_nome } = req.body ?? {};
            const aparelho = aparelhoService.normalizar(aparelho_id, aparelho_nome, ipDoCliente(req), 'celular');
            return res.status(200).json(await vinculoService.opcoesDoVinculo(c, login, aparelho));
        } catch (err) {
            return responder(res, err, 'opcoes');
        }
    }

    /** POST /auth/vinculo/concluir `{ challengeToken, resposta }` → sessão já presa ao aparelho. */
    static async concluir(req: Request, res: Response) {
        try {
            const { challengeToken, resposta } = req.body ?? {};
            const r = await vinculoService.concluirVinculo(challengeToken, resposta, ipDoCliente(req));
            const sessao = await authService.emitirSessaoComAparelho(String(r.usuarioId), r.aparelho);
            return res.status(200).json({ ...sessao, aparelho_id: r.aparelho.id });
        } catch (err) {
            return responder(res, err, 'concluir');
        }
    }

    // ------------------------------------------------- público: aprovação por QR

    /** POST /auth/qr/descrever `{ q }` — o celular mostra o pedido e três números. */
    static async descreverQr(req: Request, res: Response) {
        try {
            res.setHeader('Cache-Control', 'no-store');
            return res.status(200).json(await vinculoService.descreverAprovacao(req.body?.q));
        } catch (err) {
            return responder(res, err, 'descreverQr');
        }
    }

    /** POST /auth/qr/opcoes `{ q }` */
    static async opcoesQr(req: Request, res: Response) {
        try {
            return res.status(200).json(await vinculoService.opcoesDaAprovacao(req.body?.q));
        } catch (err) {
            return responder(res, err, 'opcoesQr');
        }
    }

    /** POST /auth/qr/aprovar `{ challengeToken, resposta, numero }` */
    static async aprovarQr(req: Request, res: Response) {
        try {
            const { challengeToken, resposta, numero } = req.body ?? {};
            await vinculoService.aprovar(challengeToken, resposta, numero);
            return res.status(200).json({ ok: true });
        } catch (err) {
            return responder(res, err, 'aprovarQr');
        }
    }

    /** POST /auth/qr/recusar `{ q }` — "Não fui eu". */
    static async recusarQr(req: Request, res: Response) {
        try {
            await vinculoService.recusar(req.body?.q);
            return res.status(200).json({ ok: true });
        } catch (err) {
            return responder(res, err, 'recusarQr');
        }
    }

    /**
     * POST /auth/qr/estado `{ challengeToken }` — o computador pergunta a cada poucos
     * segundos. 202 enquanto o celular não aprova; 200 com a sessão quando aprova.
     */
    static async estadoQr(req: Request, res: Response) {
        try {
            const token = req.body?.challengeToken;
            if (typeof token !== 'string' || !token) throw new Error('CHALLENGE_INVALIDO');
            res.setHeader('Cache-Control', 'no-store');
            return res.status(200).json(await authService.verificarSegundoFator(token, {}, ipDoCliente(req)));
        } catch (err) {
            // QR (db/030) e liberação do aparelho pelo admin (db/031) esperam do mesmo jeito.
            const m = (err as Error).message;
            if (m === 'QR_PENDENTE' || m === 'LIBERACAO_PENDENTE') return res.status(202).json({ pendente: true });
            return responder(res, err, 'estadoQr');
        }
    }

    // ------------------------------------------------- admin: liberação do aparelho (db/031)

    /** GET /admin/apps/:id/liberacoes[?usuario=] — os pedidos abertos primeiro, depois os decididos. */
    static async listarLiberacoes(req: Request<{ id: string }>, res: Response) {
        try {
            const appId = idDoParam(req);
            if (!appId) return res.status(400).json({ error: 'APP_INVALIDO' });
            const usuario = Number((req.query as Record<string, unknown>)?.usuario);
            res.setHeader('Cache-Control', 'no-store');
            return res.status(200).json(await liberacaoService.listar(appId, Number.isInteger(usuario) && usuario > 0 ? usuario : undefined));
        } catch (err) {
            return responder(res, err, 'listarLiberacoes');
        }
    }

    /** GET /admin/apps/:id/fotos — `{ suportado, fotos: { [usuarioId]: url } }` (foto do RH do app, pelo CPF). */
    static async listarFotos(req: Request<{ id: string }>, res: Response) {
        try {
            const appId = idDoParam(req);
            if (!appId) return res.status(400).json({ error: 'APP_INVALIDO' });
            res.setHeader('Cache-Control', 'no-store');
            const suportado = fotoService.suportado(appId);
            return res.status(200).json({ suportado, fotos: suportado ? await fotoService.doApp(appId) : {} });
        } catch (err) {
            return responder(res, err, 'listarFotos');
        }
    }

    /** PUT /admin/apps/:id/usuarios/:usuarioId/foto `{ foto: data URL | null }` — grava no RH do app. */
    static async trocarFoto(req: Request<{ id: string; usuarioId: string }>, res: Response) {
        try {
            const appId = idDoParam(req as unknown as Request<{ id: string }>);
            const usuarioId = Number(req.params.usuarioId);
            if (!appId || !Number.isInteger(usuarioId) || usuarioId <= 0) return res.status(400).json({ error: 'PARAMETRO_INVALIDO' });
            await fotoService.trocar(appId, usuarioId, req.body?.foto ?? null, quemFez(req as unknown as Request));
            return res.status(200).json({ ok: true });
        } catch (err) {
            return responder(res, err, 'trocarFoto');
        }
    }

    /** POST /admin/liberacoes/:lid/liberar `{ app_id }` */
    static async liberarAparelho(req: Request<{ lid: string }>, res: Response) {
        try {
            await liberacaoService.liberar(req.params.lid, Number(req.body?.app_id), quemDecidiu(req as unknown as Request));
            return res.status(200).json({ ok: true });
        } catch (err) {
            return responder(res, err, 'liberarAparelho');
        }
    }

    /** POST /admin/liberacoes/:lid/remover `{ app_id }` — tira o acesso do aparelho já liberado. */
    static async removerAparelho(req: Request<{ lid: string }>, res: Response) {
        try {
            await liberacaoService.remover(req.params.lid, Number(req.body?.app_id), quemDecidiu(req as unknown as Request));
            return res.status(200).json({ ok: true });
        } catch (err) {
            return responder(res, err, 'removerAparelho');
        }
    }

    /** POST /admin/liberacoes/:lid/recusar `{ app_id }` */
    static async recusarAparelho(req: Request<{ lid: string }>, res: Response) {
        try {
            await liberacaoService.recusar(req.params.lid, Number(req.body?.app_id), quemDecidiu(req as unknown as Request));
            return res.status(200).json({ ok: true });
        } catch (err) {
            return responder(res, err, 'recusarAparelho');
        }
    }
}
