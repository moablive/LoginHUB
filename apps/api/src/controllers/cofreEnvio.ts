import { Request, Response } from 'express';
import { cofreEnvioService } from '@loginhub/services';
import { donoDoCofre } from '@loginhub/middlewares';

/**
 * Envio de senha por link com validade (db/028, 01/12/2026). Criar, listar e revogar ficam atrás do `cofreAuth` (dono do
 * cofre, membro ou máquina do CLI); `abrir` é público: quem tem o link inteiro (id + chave no #) abre. O corpo é texto cifrado
 * no navegador; aqui só se guarda e devolve.
 */
const donoDe = (req: Request): string | null => donoDoCofre(req)?.dono ?? null;
const opcoes = (req: Request) => ({ aparelho: !!donoDoCofre(req)?.aparelhoId, permitidos: donoDoCofre(req)?.cofresPermitidos ?? null });

function responder(res: Response, err: unknown, acao: string) {
    const e = err as Error & { code?: string };
    if (e.code === 'VALIDATION') return res.status(400).json({ error: 'Dados Inválidos', message: e.message });
    if (e.code === 'NOT_FOUND') return res.status(404).json({ error: 'NAO_ENCONTRADO', message: e.message });
    if (e.code === 'DUPLICATE_ENTRY') return res.status(409).json({ message: e.message });
    // Erro do driver do Postgres traz parâmetros na mensagem (inclusive a cifra): só o código vai para o log.
    console.error(`[CofreEnvioController] ${acao}:`, e.code && /^\d{5}$/.test(String(e.code)) ? `erro do banco ${e.code}` : e.message);
    return res.status(500).json({ error: 'Erro Interno' });
}

export class CofreEnvioController {
    /** POST /cofre/envios `{ id, cofre_id, item_id, cifra, duracao: '30m'|'24h'|'7d'|'unico' }` */
    static async criar(req: Request, res: Response) {
        const dono = donoDe(req);
        if (!dono) return res.status(403).json({ error: 'SO_MASTER' });
        try {
            res.setHeader('Cache-Control', 'no-store');
            return res.status(201).json(await cofreEnvioService.criar(dono, req.body ?? {}, opcoes(req)));
        } catch (err) {
            return responder(res, err, 'criar');
        }
    }

    /** GET /cofre/envios?item=<id> — os links do item (sem a cifra). */
    static async listar(req: Request, res: Response) {
        const dono = donoDe(req);
        if (!dono) return res.status(403).json({ error: 'SO_MASTER' });
        try {
            res.setHeader('Cache-Control', 'no-store');
            return res.status(200).json({ envios: await cofreEnvioService.listar(dono, req.query.item, opcoes(req)) });
        } catch (err) {
            return responder(res, err, 'listar');
        }
    }

    /** DELETE /cofre/envios/:id — revoga (a cifra some na hora). */
    static async revogar(req: Request<{ id: string }>, res: Response) {
        const dono = donoDe(req);
        if (!dono) return res.status(403).json({ error: 'SO_MASTER' });
        try {
            await cofreEnvioService.revogar(dono, req.params.id, opcoes(req));
            return res.status(200).json({ ok: true });
        } catch (err) {
            return responder(res, err, 'revogar');
        }
    }

    /**
     * POST /cofre/envios/:id/abrir — PÚBLICO. POST de propósito: abrir gasta o link de uso único, e um GET seria disparado por
     * pré-visualização de WhatsApp/Telegram ou antivírus. Nunca em cache.
     */
    static async abrir(req: Request<{ id: string }>, res: Response) {
        try {
            res.setHeader('Cache-Control', 'no-store');
            res.setHeader('X-Robots-Tag', 'noindex');
            return res.status(200).json(await cofreEnvioService.abrir(req.params.id));
        } catch (err) {
            return responder(res, err, 'abrir');
        }
    }
}
