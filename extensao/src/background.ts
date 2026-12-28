// O fundo da extensão (service worker): pareia a máquina com o LoginHUB, abre o cofre, guarda os logins só na memória do navegador
// e entrega à página apenas o que ela precisa, apenas para o site certo.

import init, { abrir_estado, codigo_2fa, codigo_do_pedido, formatar_codigo, novo_id, novo_par } from "./wasm/loginhub_ext.js";
import type { Codigo2fa, Cofre, Estado, Item, ItemPublico, Pedido, Resposta } from "./comum";
import { hostDe, pontos } from "./dominio";

const API_PADRAO = "https://loginhub.astralwavelabel.com/api";
const VALIDADE_CACHE_MS = 5 * 60_000;

/** A máquina aprovada (a chave privada fica no armazenamento da extensão, como o sessao.json do hub-pass). */
interface Maquina {
  api: string;
  id: string;
  token: string;
  publica: string;
  privada: string;
  nome: string;
}

interface Pendente extends Maquina {
  codigo: string;
  expira: number;
}

type CofreBruto = Omit<Cofre, "total">;

interface Cache {
  em: number;
  itens: Item[];
  cofres: CofreBruto[];
}

let wasmPronto: Promise<unknown> | null = null;
const wasm = () => (wasmPronto ??= init({ module_or_path: chrome.runtime.getURL("wasm/loginhub_ext_bg.wasm") }));

const local = chrome.storage.local;
const sessao = chrome.storage.session;

// ------------------------------------------------------------------ apoio

function base64url(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

async function sha256Hex(texto: string): Promise<string> {
  const h = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(texto)));
  return [...h].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function nomeDaMaquina(): string {
  const ua = navigator.userAgent;
  const so = /Mac/.test(ua) ? "Mac" : /Windows/.test(ua) ? "Windows" : /Android/.test(ua) ? "Android" : /Linux/.test(ua) ? "Linux" : "Computador";
  const nav = /Edg\//.test(ua) ? "Edge" : /Brave/.test(ua) ? "Brave" : "Chrome";
  return `${so} · extensão ${nav}`;
}

function raizDaTela(api: string): string {
  return api.replace(/\/+$/, "").replace(/\/api$/, "");
}

class FalhaHttp extends Error {
  constructor(readonly status: number, mensagem: string) {
    super(mensagem);
  }
}

async function chamar(api: string, metodo: string, caminho: string, corpo?: unknown, credencial?: string): Promise<unknown> {
  const cab: Record<string, string> = { "Content-Type": "application/json" };
  if (credencial) cab["x-cofre-aparelho"] = credencial;
  let r: Response;
  try {
    r = await fetch(api.replace(/\/+$/, "") + caminho, { method: metodo, headers: cab, body: corpo === undefined ? undefined : JSON.stringify(corpo) });
  } catch {
    throw new FalhaHttp(0, "Sem conexão com o LoginHUB.");
  }
  const dados: unknown = await r.json().catch(() => null);
  if (!r.ok) {
    const d = (dados ?? {}) as { message?: string; error?: string };
    throw new FalhaHttp(r.status, d.message ?? d.error ?? `HTTP ${r.status}`);
  }
  return dados;
}

const credencial = (m: Maquina) => `${m.id}.${m.token}`;

// ------------------------------------------------------------------ cofre

let memoria: Cache | null = null;

async function lerMaquina(): Promise<Maquina | null> {
  return ((await local.get("maquina")).maquina as Maquina | undefined) ?? null;
}

async function lerPendente(): Promise<Pendente | null> {
  return ((await local.get("pendente")).pendente as Pendente | undefined) ?? null;
}

function abrir(m: Maquina, estado: unknown): { itens: Item[]; cofres: CofreBruto[] } {
  const aberto = JSON.parse(abrir_estado(JSON.stringify(estado), JSON.stringify({ aparelho_id: m.id, publica: m.publica, privada: m.privada }))) as { itens: Item[]; cofres: CofreBruto[] };
  return { itens: aberto.itens, cofres: aberto.cofres };
}

/** Baixa o cofre e abre com a chave desta máquina. 401 = a máquina foi revogada: esquece tudo. */
async function sincronizar(forcar = false): Promise<Item[]> {
  return (await cache(forcar)).itens;
}

async function cache(forcar = false): Promise<Cache> {
  await wasm();
  const m = await lerMaquina();
  if (!m) return { em: 0, itens: [], cofres: [] };
  if (!memoria) memoria = ((await sessao.get("cache")).cache as Cache | undefined) ?? null;
  if (!forcar && memoria && Date.now() - memoria.em < VALIDADE_CACHE_MS && memoria.cofres) return memoria;
  try {
    const estado = await chamar(m.api, "GET", "/cofre", undefined, credencial(m));
    memoria = { em: Date.now(), ...abrir(m, estado) };
    await sessao.set({ cache: memoria });
    return memoria;
  } catch (e) {
    if (e instanceof FalhaHttp && e.status === 401) {
      await esquecer();
      throw new Error("Esta máquina não está mais aprovada. Conecte de novo.");
    }
    if (memoria) return memoria; // sem rede: segue com o que já abriu
    throw e;
  }
}

async function esquecer(): Promise<void> {
  memoria = null;
  await Promise.all([local.remove(["maquina", "pendente"]), sessao.remove("cache")]);
}

// ------------------------------------------------------------------ pareamento

async function parear(apiInformada?: string): Promise<Estado> {
  await wasm();
  const api = (apiInformada || API_PADRAO).replace(/\/+$/, "");
  const par = JSON.parse(novo_par()) as { publica: string; privada: string };
  const id = novo_id();
  const token = base64url(crypto.getRandomValues(new Uint8Array(32)));
  const nome = nomeDaMaquina();
  const resp = (await chamar(api, "POST", "/cofre/aparelhos/pedidos", { id, nome, chave_publica: par.publica, token_hash: await sha256Hex(token) })) as { codigo?: string };
  // O código é a mesma conta do hub; se ele devolver outro, alguém mexeu no pedido.
  if (!resp.codigo || resp.codigo !== codigo_do_pedido(id, par.publica)) throw new Error("O servidor devolveu um código que não é desta máquina. Não aprove nada.");
  const pendente: Pendente = { api, id, token, publica: par.publica, privada: par.privada, nome, codigo: resp.codigo, expira: Date.now() + 10 * 60_000 };
  await local.set({ pendente });
  return estadoDoPendente(pendente);
}

function estadoDoPendente(p: Pendente): Estado {
  const codigo = formatar_codigo(p.codigo);
  const raiz = raizDaTela(p.api);
  return { situacao: "aguardando", codigo, aprovar: `${raiz}/cofre?aprovar=${codigo}`, aprovarApp: `${raiz}/meu-cofre?aprovar=${codigo}`, expira: p.expira, nome: p.nome };
}

async function verificar(): Promise<Estado> {
  await wasm();
  const p = await lerPendente();
  if (!p) return estado();
  if (Date.now() > p.expira) {
    await local.remove("pendente");
    return { situacao: "sem", erro: "O pedido venceu sem aprovação. Conecte de novo." };
  }
  try {
    const estadoCofre = await chamar(p.api, "GET", "/cofre", undefined, credencial(p));
    const { codigo: _c, expira: _e, ...maquina } = p;
    memoria = { em: Date.now(), ...abrir(maquina, estadoCofre) };
    await Promise.all([local.set({ maquina }), local.remove("pendente"), sessao.set({ cache: memoria })]);
  } catch (e) {
    if (e instanceof FalhaHttp && (e.status === 401 || e.status === 0)) return estadoDoPendente(p); // ainda não aprovado
    throw e;
  }
  return estado();
}

async function estado(): Promise<Estado> {
  const m = await lerMaquina();
  if (m) {
    const itens = memoria?.itens ?? ((await sessao.get("cache")).cache as Cache | undefined)?.itens;
    return { situacao: "pronta", nome: m.nome, total: itens?.length };
  }
  const p = await lerPendente();
  if (p && Date.now() < p.expira) return estadoDoPendente(p);
  return { situacao: "sem" };
}

async function sair(): Promise<Estado> {
  const m = await lerMaquina();
  if (m) await chamar(m.api, "DELETE", `/cofre/aparelhos/${m.id}`, undefined, credencial(m)).catch(() => undefined);
  await esquecer();
  return { situacao: "sem" };
}

// ------------------------------------------------------------------ o que a página e o popup pedem

function publico(i: Item, p: number): ItemPublico {
  return { id: i.id, titulo: i.titulo, usuario: i.usuario, tem2fa: i.totp.trim() !== "", cofre: i.cofre, pontos: p };
}

async function buscar(host: string): Promise<ItemPublico[]> {
  const itens = await sincronizar();
  return itens
    .map((i) => publico(i, pontos(i, host)))
    .filter((i) => i.pontos > 0)
    .sort((a, b) => b.pontos - a.pontos || a.titulo.localeCompare(b.titulo, "pt-BR"));
}

async function cofres(): Promise<Cofre[]> {
  const c = await cache();
  const total = new Map<string, number>();
  for (const i of c.itens) total.set(i.cofre, (total.get(i.cofre) ?? 0) + 1);
  return c.cofres
    .map((x) => ({ ...x, total: total.get(x.id) ?? 0 }))
    .sort((a, b) => (a.ordem ?? 1e9) - (b.ordem ?? 1e9) || a.nome.localeCompare(b.nome, "pt-BR"));
}

async function listar(consulta: string, host: string, cofre: string): Promise<ItemPublico[]> {
  const itens = await sincronizar();
  const q = consulta.trim().toLowerCase();
  return itens
    .filter((i) => !cofre || i.cofre === cofre)
    .filter((i) => !q || `${i.titulo} ${i.usuario} ${i.url}`.toLowerCase().includes(q))
    .map((i) => publico(i, pontos(i, host)))
    .sort((a, b) => b.pontos - a.pontos || a.titulo.localeCompare(b.titulo, "pt-BR"));
}

/** O item só sai para a página do site dele. O popup (a pessoa escolhendo) não tem essa trava. */
async function itemPara(id: string, remetente: chrome.runtime.MessageSender): Promise<Item> {
  const item = (await sincronizar()).find((i) => i.id === id);
  if (!item) throw new Error("Item não encontrado. Sincronize o cofre.");
  const dePagina = remetente.tab?.url !== undefined && remetente.url !== undefined && !remetente.url.startsWith(chrome.runtime.getURL(""));
  if (dePagina && pontos(item, hostDe(remetente.tab?.url ?? "")) === 0) throw new Error("Este login não é deste site.");
  return item;
}

function codigoDe(item: Item): Codigo2fa {
  const r = codigo_2fa(item.totp, Date.now());
  if (!r) throw new Error("Este item não tem 2FA.");
  return JSON.parse(r) as Codigo2fa;
}

async function tratar(p: Pedido, remetente: chrome.runtime.MessageSender): Promise<unknown> {
  switch (p.tipo) {
    case "estado": return estado();
    case "parear": return parear(p.api);
    case "verificar": return verificar();
    case "sair": return sair();
    case "sincronizar": return (await sincronizar(true)).length;
    case "buscar": return buscar(p.host);
    case "listar": return listar(p.consulta, p.host, p.cofre);
    case "cofres": return cofres();
    case "preencher": { const i = await itemPara(p.id, remetente); return { usuario: i.usuario, senha: i.senha }; }
    case "codigo": return codigoDe(await itemPara(p.id, remetente));
    case "copiar": { const i = await itemPara(p.id, remetente); return p.campo === "senha" ? i.senha : i.usuario; }
  }
}

chrome.runtime.onMessage.addListener((p: Pedido, remetente, responder: (r: Resposta<unknown>) => void) => {
  tratar(p, remetente).then(
    (dado) => responder({ ok: true, dado }),
    (e: unknown) => responder({ ok: false, erro: e instanceof Error ? e.message : String(e) }),
  );
  return true;
});

// Mantém o cofre fresco enquanto o navegador está aberto.
chrome.alarms.create("sincronizar", { periodInMinutes: 5 });
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name === "sincronizar") void sincronizar(true).catch(() => undefined);
});
