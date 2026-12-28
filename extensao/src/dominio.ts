// Que item serve para qual site: compara o endereço do item com o endereço da página, sem lista de sufixos públicos
// (basta para os domínios de uso comum; o pior erro é não oferecer um login, nunca oferecer o login de outro site).

import type { Item } from "./comum";

const SEGUNDO_NIVEL = new Set(["com", "net", "org", "gov", "edu", "co", "ac"]);

export function hostDe(texto: string): string {
  const t = texto.trim().toLowerCase();
  if (!t) return "";
  try {
    return new URL(t.includes("://") ? t : `https://${t}`).hostname.replace(/^www\./, "");
  } catch {
    return "";
  }
}

/** "contas.google.com" → "google.com"; "x.com.br" → "x.com.br". */
export function registravel(host: string): string {
  const p = host.split(".").filter(Boolean);
  if (p.length <= 2) return p.join(".");
  const [ultimo, penultimo] = [p[p.length - 1] ?? "", p[p.length - 2] ?? ""];
  const tamanho = ultimo.length === 2 && SEGUNDO_NIVEL.has(penultimo) ? 3 : 2;
  return p.slice(-tamanho).join(".");
}

function palavras(texto: string): string[] {
  return texto.toLowerCase().normalize("NFD").replace(/[̀-ͯ]/g, "").split(/[^a-z0-9]+/).filter(Boolean);
}

/** 3 = mesmo endereço, 2 = mesmo domínio, 1 = sem endereço no item mas o nome é o do site, 0 = não serve. */
export function pontos(item: Pick<Item, "url" | "titulo">, host: string): number {
  const h = hostDe(host);
  if (!h) return 0;
  const hi = hostDe(item.url);
  if (hi) {
    if (hi === h) return 3;
    return registravel(hi) === registravel(h) ? 2 : 0;
  }
  const marca = registravel(h).split(".")[0] ?? "";
  return marca.length >= 3 && palavras(item.titulo).includes(marca) ? 1 : 0;
}
