import { and, eq } from 'drizzle-orm';
import { db } from '@loginhub/database';
import { usuarios } from '@loginhub/schema';

/**
 * Foto da conta (12/12/2026, pedido do dono da Sul Alimentos: "no LoginHUB precisa ter a opção de adicionar a foto
 * igual o RH tem, para manter o padrão entre os apps"; escolha dele: UMA foto só).
 *
 * O hub não guarda foto. Em app que tem cadastro próprio de pessoas com foto (hoje a Sul, pelo RH), a ficha do
 * usuário no painel mostra e troca a foto DE LÁ, ligada pelo login de CPF: trocar aqui troca no RH e vice-versa.
 *
 *   LOGIN_FOTOS_URLS="2=https://api.sulalimentos.com/api/rh-hub"   (vários apps separados por ;)
 *   chave: LOGIN_BLOQUEIO_WEBHOOK_KEY em `x-api-key` (a mesma dos avisos de bloqueio e de liberação)
 *
 * O app responde `GET <url>/fotos` → `{ fotos: [{ cpf, foto }] }` (foto = endereço público da imagem) e
 * `PUT <url>/fotos/:cpf` `{ foto: data URL | null, por }`.
 */

const ehCpf = (login: string | null | undefined): login is string => /^\d{11}$/.test(String(login ?? ''));
/** Data URL de imagem, como o RH grava (160 px WebP fica em ~4 KB; o teto é o do RH, 80 mil caracteres). */
const FOTO_RE = /^data:image\/(webp|jpeg|png);base64,[A-Za-z0-9+/=]+$/;
const FOTO_MAX = 80_000;
const CACHE_MS = 60_000;

const urlDoApp = (appId: number): string | null => {
    for (const par of (process.env.LOGIN_FOTOS_URLS ?? '').split(';')) {
        const [id, ...resto] = par.split('=');
        const url = resto.join('=').trim().replace(/\/+$/, '');
        if (id && Number(id.trim()) === appId && /^https?:\/\//.test(url)) return url;
    }
    return null;
};

const cache = new Map<number, { ate: number; porCpf: Map<string, string> }>();

export class FotoService {
    /** O app tem foto de conta? (a tela só mostra a opção quando tem) */
    suportado(appId: number): boolean {
        return !!urlDoApp(appId) && !!process.env.LOGIN_BLOQUEIO_WEBHOOK_KEY;
    }

    /** Foto de cada usuário do app que tem uma: `{ [usuarioId]: url }`. App fora do ar = sem fotos, sem erro. */
    async doApp(appId: number): Promise<Record<string, string>> {
        const url = urlDoApp(appId);
        const chave = process.env.LOGIN_BLOQUEIO_WEBHOOK_KEY;
        if (!url || !chave) return {};
        let entrada = cache.get(appId);
        if (!entrada || entrada.ate <= Date.now()) {
            const porCpf = new Map<string, string>();
            try {
                const r = await fetch(`${url}/fotos`, { headers: { 'x-api-key': chave }, signal: AbortSignal.timeout(8000) });
                if (!r.ok) throw new Error(`respondeu ${r.status}`);
                const corpo = (await r.json()) as { fotos?: unknown };
                for (const f of Array.isArray(corpo.fotos) ? corpo.fotos : []) {
                    const { cpf, foto } = (f ?? {}) as { cpf?: unknown; foto?: unknown };
                    // Só endereço http(s): é o que o <img> do painel carrega; data URL e lixo ficam de fora.
                    if (typeof cpf === 'string' && ehCpf(cpf) && typeof foto === 'string' && /^https:\/\//.test(foto)) porCpf.set(cpf, foto);
                }
            } catch (e) {
                console.error(`[fotos] app ${appId}:`, (e as Error).message);
                return {};
            }
            entrada = { ate: Date.now() + CACHE_MS, porCpf };
            cache.set(appId, entrada);
        }
        const contas = await db.select({ id: usuarios.id, login: usuarios.email }).from(usuarios).where(eq(usuarios.appId, appId));
        const saida: Record<string, string> = {};
        for (const c of contas) {
            const foto = ehCpf(c.login) ? entrada.porCpf.get(c.login) : undefined;
            if (foto) saida[String(c.id)] = foto;
        }
        return saida;
    }

    /** Troca (data URL) ou remove (null) a foto da conta no app. */
    async trocar(appId: number, usuarioId: number, foto: unknown, por: string): Promise<void> {
        const url = urlDoApp(appId);
        const chave = process.env.LOGIN_BLOQUEIO_WEBHOOK_KEY;
        if (!url || !chave) throw new Error('FOTO_NAO_SUPORTADA');
        if (foto !== null && (typeof foto !== 'string' || foto.length > FOTO_MAX || !FOTO_RE.test(foto))) throw new Error('FOTO_INVALIDA');
        const [conta] = await db.select({ login: usuarios.email }).from(usuarios)
            .where(and(eq(usuarios.id, usuarioId), eq(usuarios.appId, appId))).limit(1);
        if (!conta) throw new Error('USUARIO_NAO_ENCONTRADO');
        if (!ehCpf(conta.login)) throw new Error('FOTO_SO_CPF');
        let r: Response;
        try {
            r = await fetch(`${url}/fotos/${conta.login}`, {
                method: 'PUT',
                headers: { 'Content-Type': 'application/json', 'x-api-key': chave },
                body: JSON.stringify({ foto, por: por.slice(0, 120) }),
                signal: AbortSignal.timeout(10000),
            });
        } catch {
            throw new Error('APP_FORA_DO_AR');
        }
        if (r.status === 404) throw new Error('SEM_FICHA_NO_APP');
        if (r.status === 400) throw new Error('FOTO_INVALIDA');
        if (!r.ok) throw new Error('APP_FORA_DO_AR');
        cache.delete(appId);
    }
}

export const fotoService = new FotoService();
