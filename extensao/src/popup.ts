// O popup da extensão: conectar a máquina ao LoginHUB e buscar/copiar itens do cofre.

import { pedir, type Codigo2fa, type Estado, type ItemPublico } from "./comum";
import { hostDe } from "./dominio";

const $ = <T extends HTMLElement>(id: string): T => {
  const e = document.getElementById(id);
  if (!e) throw new Error(`falta #${id}`);
  return e as T;
};

let hostAtual = "";
let verificacao = 0;

function mostrar(v: "sem" | "esp" | "ok"): void {
  for (const n of ["sem", "esp", "ok"] as const) $(`v-${n}`).hidden = n !== v;
  $("sinc").hidden = v !== "ok";
  $("sair").hidden = v === "sem";
}

async function desenhar(e: Estado): Promise<void> {
  clearInterval(verificacao);
  if (e.situacao === "pronta") {
    mostrar("ok");
    $("site").textContent = hostAtual ? `Para ${hostAtual} primeiro` : "";
    await listar();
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

async function listar(): Promise<void> {
  $("erro-ok").textContent = "";
  try {
    const itens = await pedir<ItemPublico[]>({ tipo: "listar", consulta: $<HTMLInputElement>("busca").value, host: hostAtual });
    const ul = $("lista");
    ul.replaceChildren(...itens.slice(0, 60).map(linha));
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
$("sinc").addEventListener("click", () => void pedir<number>({ tipo: "sincronizar" }).then(listar, (e: Error) => { $("erro-ok").textContent = e.message; }));
$("sair").addEventListener("click", () => void pedir<Estado>({ tipo: "sair" }).then(desenhar));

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
