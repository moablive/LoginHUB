// O popup da extensão: conectar a máquina ao LoginHUB e buscar/copiar itens do cofre.

import { pedir, type Codigo2fa, type Cofre, type Estado, type ItemPublico } from "./comum";
import { hostDe } from "./dominio";

const $ = <T extends HTMLElement>(id: string): T => {
  const e = document.getElementById(id);
  if (!e) throw new Error(`falta #${id}`);
  return e as T;
};

let hostAtual = "";
let verificacao = 0;

/** "" = todos os itens; SITE = só os do site da aba; senão o id de um cofre. */
const SITE = "@site";
let selecionado = "";
let totalSite = 0;
let primeira = true;

function mostrar(v: "sem" | "esp" | "ok"): void {
  document.body.classList.toggle("larga", v === "ok");
  for (const n of ["sem", "esp", "ok"] as const) $(`v-${n}`).hidden = n !== v;
  $("sinc").hidden = v !== "ok";
  $("sair").hidden = v === "sem";
}

async function desenhar(e: Estado): Promise<void> {
  clearInterval(verificacao);
  if (e.situacao === "pronta") {
    mostrar("ok");
    // Um erro ao abrir o cofre aparece aqui mesmo: a máquina continua conectada, não volta para "Conectar".
    await desenharCofres().catch((x: Error) => { $("erro-ok").textContent = `Não consegui abrir o cofre: ${x.message}`; });
  } else if (e.situacao === "aguardando") {
    mostrar("esp");
    $("codigo").textContent = e.codigo ?? "";
    $<HTMLAnchorElement>("abrir").href = e.aprovar ?? "#";
    $<HTMLAnchorElement>("abrir-app").href = e.aprovarApp ?? "#";
    verificacao = window.setInterval(() => void pedir<Estado>({ tipo: "verificar" }).then(desenhar, (x: Error) => { $("erro-esp").textContent = x.message; }), 3000);
  } else {
    mostrar("sem");
    $("erro-sem").textContent = e.erro ?? "";
  }
}

async function copiar(texto: string, botao: HTMLButtonElement): Promise<void> {
  await navigator.clipboard.writeText(texto);
  const antes = botao.textContent;
  botao.textContent = "Copiado";
  setTimeout(() => { botao.textContent = antes; }, 1200);
  // Limpa a área de transferência depois de 30 s, se ainda for o mesmo texto.
  setTimeout(() => { void navigator.clipboard.readText().then((t) => (t === texto ? navigator.clipboard.writeText("") : undefined)).catch(() => undefined); }, 30_000);
}

function linha(i: ItemPublico): HTMLLIElement {
  const li = document.createElement("li");
  const ini = document.createElement("div");
  ini.className = "ini";
  ini.textContent = (i.titulo[0] ?? "?").toUpperCase();
  const d = document.createElement("div");
  d.className = "dados";
  const t = document.createElement("span");
  t.className = "t";
  t.textContent = i.titulo;
  const u = document.createElement("span");
  u.className = "u";
  u.textContent = i.usuario;
  d.append(t, u);
  const a = document.createElement("div");
  a.className = "acoes";
  const botao = (rotulo: string, acao: (b: HTMLButtonElement) => Promise<void>) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = rotulo;
    b.addEventListener("click", () => void acao(b).catch((e: Error) => { $("erro-ok").textContent = e.message; }));
    a.append(b);
  };
  botao("Usuário", async (b) => copiar(await pedir<string>({ tipo: "copiar", id: i.id, campo: "usuario" }), b));
  botao("Senha", async (b) => copiar(await pedir<string>({ tipo: "copiar", id: i.id, campo: "senha" }), b));
  if (i.tem2fa) botao("2FA", async (b) => copiar((await pedir<Codigo2fa>({ tipo: "codigo", id: i.id })).codigo, b));
  li.append(ini, d, a);
  return li;
}

function botaoCofre(rotulo: string, total: number, ativo: boolean, sub: boolean, cor: string | null, aoClicar: () => void): HTMLLIElement {
  const li = document.createElement("li");
  const b = document.createElement("button");
  b.type = "button";
  b.className = `cofre${ativo ? " ativo" : ""}${sub ? " sub" : ""}`;
  const bola = document.createElement("span");
  bola.className = "bola";
  bola.textContent = (rotulo[0] ?? "?").toUpperCase();
  if (cor && /^#[0-9a-f]{3,8}$/i.test(cor) && !ativo) bola.style.color = cor;
  const nome = document.createElement("span");
  nome.className = "nome";
  nome.textContent = rotulo;
  const n = document.createElement("span");
  n.className = "n";
  n.textContent = String(total);
  b.append(bola, nome, n);
  b.addEventListener("click", aoClicar);
  li.append(b);
  return li;
}

/** A coluna da esquerda: este site, todos os itens e cada cofre (os sub-cofres logo abaixo do pai). */
async function desenharCofres(): Promise<void> {
  const lista = await pedir<Cofre[]>({ tipo: "cofres" });
  const todos = await pedir<ItemPublico[]>({ tipo: "listar", consulta: "", host: hostAtual, cofre: "" });
  totalSite = todos.filter((i) => i.pontos > 0).length;
  if (primeira) { primeira = false; if (hostAtual && totalSite > 0) selecionado = SITE; }
  const ids = new Set(lista.map((c) => c.id));
  const principais = lista.filter((c) => !c.pai || !ids.has(c.pai));
  const filhos = (pai: string) => lista.filter((c) => c.pai === pai);
  const ul = $("cofres");
  const itens: HTMLLIElement[] = [];
  if (hostAtual && totalSite > 0) itens.push(botaoCofre(`Este site`, totalSite, selecionado === SITE, false, null, () => escolher(SITE)));
  itens.push(botaoCofre("Todos os itens", todos.length, selecionado === "", false, null, () => escolher("")));
  for (const c of principais) {
    itens.push(botaoCofre(c.nome, c.total, selecionado === c.id, false, c.cor, () => escolher(c.id)));
    for (const f of filhos(c.id)) itens.push(botaoCofre(f.nome, f.total, selecionado === f.id, true, f.cor, () => escolher(f.id)));
  }
  ul.replaceChildren(...itens);
  await listar(lista);
}

function escolher(id: string): void {
  selecionado = id;
  void desenharCofres().catch((e: Error) => { $("erro-ok").textContent = e.message; });
}

async function listar(cofres?: Cofre[]): Promise<void> {
  $("erro-ok").textContent = "";
  try {
    const q = $<HTMLInputElement>("busca").value;
    let itens = await pedir<ItemPublico[]>({ tipo: "listar", consulta: q, host: hostAtual, cofre: selecionado === SITE ? "" : selecionado });
    if (selecionado === SITE) itens = itens.filter((i) => i.pontos > 0);
    const nome = selecionado === SITE ? `Este site (${hostAtual})` : selecionado === "" ? "Todos os itens" : (cofres ?? []).find((c) => c.id === selecionado)?.nome ?? "Cofre";
    $("titulo-lista").textContent = nome;
    $("lista").replaceChildren(...itens.slice(0, 80).map(linha));
    $("vazio").hidden = itens.length > 0;
  } catch (e) {
    $("erro-ok").textContent = (e as Error).message;
  }
}

$("conectar").addEventListener("click", () => {
  $("erro-sem").textContent = "";
  pedir<Estado>({ tipo: "parear" }).then(desenhar, (e: Error) => { $("erro-sem").textContent = e.message; });
});
$("busca").addEventListener("input", () => void listar());
$("sinc").addEventListener("click", () => void pedir<number>({ tipo: "sincronizar" }).then(() => desenharCofres(), (e: Error) => { $("erro-ok").textContent = e.message; }));
$("sair").addEventListener("click", () => void pedir<Estado>({ tipo: "sair" }).then(desenhar));

$("versao").textContent = `LoginHUB ${chrome.runtime.getManifest().version_name ?? chrome.runtime.getManifest().version}`;

void (async () => {
  const [aba] = await chrome.tabs.query({ active: true, currentWindow: true });
  hostAtual = hostDe(aba?.url ?? "");
  try {
    await desenhar(await pedir<Estado>({ tipo: "estado" }));
  } catch (e) {
    mostrar("sem");
    $("erro-sem").textContent = (e as Error).message;
  }
})();
