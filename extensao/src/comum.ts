// Tipos e mensagens trocados entre o fundo (service worker), a página (content script) e o popup.

/** Um login do cofre, já aberto. Fica só na memória do navegador (storage.session). */
export interface Item {
  id: string;
  cofre: string;
  titulo: string;
  usuario: string;
  senha: string;
  url: string;
  totp: string;
}

/** O que a página e o popup podem ver de um item: nunca a senha nem o segredo do 2FA. */
export interface ItemPublico {
  id: string;
  titulo: string;
  usuario: string;
  tem2fa: boolean;
  cofre: string;
  /** Quanto o item combina com o site (3 = endereço igual, 2 = mesmo domínio, 1 = só pelo nome). */
  pontos: number;
}

/** Um cofre (ou sub-cofre, quando tem `pai`) com quantos logins ele tem. */
export interface Cofre {
  id: string;
  nome: string;
  icone: string | null;
  cor: string | null;
  pai: string | null;
  ordem: number | null;
  total: number;
}

export interface Codigo2fa {
  codigo: string;
  restante: number;
  periodo: number;
}

export type Situacao = "sem" | "aguardando" | "pronta";

export interface Estado {
  situacao: Situacao;
  /** Código do pedido (ABCD-EFGH-IJKL) enquanto espera a aprovação. */
  codigo?: string;
  /** Onde aprovar: a tela do cofre já com o código. */
  aprovar?: string;
  aprovarApp?: string;
  expira?: number;
  nome?: string;
  total?: number;
  erro?: string;
}

export type Pedido =
  | { tipo: "estado" }
  | { tipo: "parear"; api?: string }
  | { tipo: "verificar" }
  | { tipo: "sair" }
  | { tipo: "sincronizar" }
  | { tipo: "buscar"; host: string }
  | { tipo: "listar"; consulta: string; host: string; cofre: string }
  | { tipo: "cofres" }
  | { tipo: "preencher"; id: string }
  | { tipo: "codigo"; id: string }
  | { tipo: "copiar"; id: string; campo: "senha" | "usuario" };

export type Resposta<T> = { ok: true; dado: T } | { ok: false; erro: string };

export async function pedir<T>(p: Pedido): Promise<T> {
  const r = (await chrome.runtime.sendMessage(p)) as Resposta<T> | undefined;
  if (!r) throw new Error("A extensão não respondeu. Recarregue a página.");
  if (!r.ok) throw new Error(r.erro);
  return r.dado;
}
