// A parte que roda dentro da página: acha os campos de login e de código 2FA e mostra o painel do LoginHUB no canto, como o do
// Proton Pass. A senha só chega aqui quando a pessoa clica em Preencher, e só para o site do item.

import { pedir, type Codigo2fa, type ItemPublico } from "./comum";
import { hostDe } from "./dominio";

const host = hostDe(location.hostname);
const fechados = new Set<string>(); // painéis dispensados nesta página
let painel: Painel | null = null;

// ------------------------------------------------------------------ campos

function visivel(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  if (r.width < 4 || r.height < 4) return false;
  const e = getComputedStyle(el);
  return e.visibility !== "hidden" && e.display !== "none" && e.opacity !== "0";
}

function entradas(): HTMLInputElement[] {
  return [...document.querySelectorAll<HTMLInputElement>("input")].filter((i) => !i.disabled && !i.readOnly && visivel(i));
}

const PISTA_OTP = /otp|2fa|totp|one.?time|verif|c[oó]digo|code|token|authenticator|pin\b/i;
const TIPOS_TEXTO = new Set(["text", "tel", "number", "search", ""]);

function ehOtp(i: HTMLInputElement): boolean {
  if (i.autocomplete === "one-time-code") return true;
  if (!TIPOS_TEXTO.has(i.type)) return false;
  const max = i.maxLength > 0 ? i.maxLength : 0;
  const pista = `${i.name} ${i.id} ${i.placeholder} ${i.getAttribute("aria-label") ?? ""}`;
  if (PISTA_OTP.test(pista) && (max === 0 || max <= 10)) return true;
  return false;
}

/** Caixinhas de um dígito só (uma por número do código), se houver. */
function caixasDeDigito(): HTMLInputElement[] {
  const g = entradas().filter((i) => i.maxLength === 1 && TIPOS_TEXTO.has(i.type));
  return g.length >= 4 ? g : [];
}

function camposDeOtp(): HTMLInputElement[] {
  const caixas = caixasDeDigito();
  return caixas.length ? caixas : entradas().filter(ehOtp);
}

function campoSenha(): HTMLInputElement | undefined {
  return entradas().find((i) => i.type === "password");
}

function campoUsuario(senha?: HTMLInputElement): HTMLInputElement | undefined {
  const lista = entradas().filter((i) => i !== senha && !ehOtp(i) && ["text", "email", "tel", ""].includes(i.type));
  if (!senha) return lista.find((i) => /user|login|mail|cpf|conta|account/i.test(`${i.name} ${i.id} ${i.autocomplete} ${i.placeholder}`) || i.type === "email");
  // O último campo de texto antes da senha, no mesmo formulário.
  const antes = lista.filter((i) => i.compareDocumentPosition(senha) & Node.DOCUMENT_POSITION_FOLLOWING && (!senha.form || i.form === senha.form));
  return antes[antes.length - 1];
}

function preencherCampo(el: HTMLInputElement, valor: string): void {
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set;
  el.focus();
  if (set) set.call(el, valor); else el.value = valor;
  el.dispatchEvent(new Event("input", { bubbles: true }));
  el.dispatchEvent(new Event("change", { bubbles: true }));
}

function preencherCodigo(codigo: string): void {
  const campos = camposDeOtp();
  const caixas = campos.length >= 4 && campos.every((c) => c.maxLength === 1);
  if (caixas) campos.forEach((c, i) => preencherCampo(c, codigo[i] ?? ""));
  else if (campos[0]) preencherCampo(campos[0], codigo);
}

// ------------------------------------------------------------------ painel

const ESTILO = `
:host{all:initial}
*{box-sizing:border-box;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,Inter,sans-serif}
.p{position:fixed;top:16px;right:16px;z-index:2147483647;width:340px;max-width:calc(100vw - 32px);padding:16px;border-radius:20px;
   background:#1c1b2e;color:#f3f2fa;border:1px solid #34324c;box-shadow:0 18px 50px rgba(0,0,0,.45);font-size:14px}
@media (prefers-color-scheme:light){.p{background:#fff;color:#16151f;border-color:#dedcec;box-shadow:0 18px 50px rgba(40,30,90,.22)}
  .c{background:#f4f3fb;border-color:#e3e1f2}.mut{color:#6c6a82}.x{background:#efeefa;color:#34324c}.anel{stroke:#dcdaee}}
.t{display:flex;align-items:center;gap:10px;margin-bottom:12px}.t b{flex:1;font-size:17px;font-weight:650}
.x{width:32px;height:32px;border:0;border-radius:50%;background:#2c2a45;color:#f3f2fa;cursor:pointer;font-size:16px;line-height:1}
.c{padding:12px;border:1px solid #34324c;border-radius:14px;background:#24223a;margin-bottom:10px}
.l{display:flex;align-items:center;gap:10px}.ic{flex:none;width:38px;height:38px;border-radius:10px;background:#fff;color:#0572ec;display:grid;place-items:center;font-weight:700;font-size:16px}
.n{min-width:0;flex:1}.n span{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.n .a{font-weight:600}.mut{color:#a5a3bf;font-size:13px}
.k{display:flex;align-items:center;justify-content:space-between;margin-top:8px}.k b{font-size:34px;letter-spacing:1px;font-weight:600;font-variant-numeric:tabular-nums}
.r{position:relative;width:38px;height:38px}.r svg{width:38px;height:38px;transform:rotate(-90deg)}.r i{position:absolute;inset:0;display:grid;place-items:center;font-style:normal;font-size:12px}
.anel{fill:none;stroke:#3a3857;stroke-width:3}.prog{fill:none;stroke:#3ec7a0;stroke-width:3;stroke-linecap:round;transition:stroke-dashoffset .9s linear}
.b{width:100%;height:46px;margin-top:2px;border:0;border-radius:23px;background:#b5adff;color:#171430;font-size:16px;font-weight:600;cursor:pointer}
.b:hover{filter:brightness(1.06)}.b:disabled{opacity:.6;cursor:default}.e{color:#ff8c8c;font-size:13px;margin:6px 2px 0}
`;

const LOGO = `<svg width="26" height="26" viewBox="0 0 24 24" fill="none"><rect width="24" height="24" rx="6" fill="#2563eb"/><path d="M12 4.5l6 2.2v4.6c0 3.6-2.5 6.2-6 7.7-3.5-1.5-6-4.1-6-7.7V6.7z" fill="#fff"/><circle cx="12" cy="10.2" r="1.4" fill="#2563eb"/><path d="M11.2 11.6h1.6l.5 3.4h-2.6z" fill="#2563eb"/></svg>`;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, classe?: string, texto?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (classe) e.className = classe;
  if (texto !== undefined) e.textContent = texto;
  return e;
}

class Painel {
  private readonly raiz: HTMLElement;
  private readonly corpo: HTMLElement;
  private temporizador = 0;

  constructor(readonly tipo: "otp" | "login", titulo: string) {
    this.raiz = el("div");
    const sombra = this.raiz.attachShadow({ mode: "closed" });
    const estilo = el("style");
    estilo.textContent = ESTILO;
    const caixa = el("div", "p");
    const topo = el("div", "t");
    const logo = el("span");
    logo.innerHTML = LOGO;
    const x = el("button", "x", "✕");
    x.type = "button";
    x.setAttribute("aria-label", "Fechar");
    x.addEventListener("click", (e) => { if (e.isTrusted) { fechados.add(tipo); this.fechar(); } });
    topo.append(logo, el("b", undefined, titulo), x);
    this.corpo = el("div");
    caixa.append(topo, this.corpo);
    sombra.append(estilo, caixa);
    document.documentElement.append(this.raiz);
  }

  fechar(): void {
    clearInterval(this.temporizador);
    this.raiz.remove();
    if (painel === this) painel = null;
  }

  cartaoLogin(item: ItemPublico): void {
    const c = el("div", "c");
    const l = el("div", "l");
    const ic = el("div", "ic", (item.titulo[0] ?? "?").toUpperCase());
    const n = el("div", "n");
    n.append(el("span", "a", item.titulo), el("span", "mut", item.usuario));
    l.append(ic, n);
    const erro = el("p", "e");
    const b = el("button", "b", "Preencher");
    b.type = "button";
    b.addEventListener("click", (e) => {
      if (!e.isTrusted) return;
      b.disabled = true;
      void preencherLogin(item.id).then(() => this.fechar(), (x: Error) => { erro.textContent = x.message; b.disabled = false; });
    });
    c.append(l, b, erro);
    this.corpo.append(c);
  }

  cartaoOtp(item: ItemPublico): void {
    const c = el("div", "c");
    const l = el("div", "l");
    const n = el("div", "n");
    n.append(el("span", "a", item.titulo), el("span", "mut", item.usuario));
    l.append(el("div", "ic", (item.titulo[0] ?? "?").toUpperCase()), n);
    const k = el("div", "k");
    const numero = el("b", undefined, "······");
    const anel = el("div", "r");
    anel.innerHTML = `<svg viewBox="0 0 38 38"><circle class="anel" cx="19" cy="19" r="16"/><circle class="prog" cx="19" cy="19" r="16" stroke-dasharray="100.5" stroke-dashoffset="0"/></svg><i></i>`;
    const prog = anel.querySelector<SVGCircleElement>(".prog");
    const seg = anel.querySelector("i");
    k.append(numero, anel);
    const erro = el("p", "e");
    const b = el("button", "b", "Preencher");
    b.type = "button";
    c.append(l, k, erro);
    this.corpo.append(c, b);
    let atual: { cod: Codigo2fa; fim: number } | null = null;
    const buscar = async () => {
      try {
        const cod = await pedir<Codigo2fa>({ tipo: "codigo", id: item.id });
        atual = { cod, fim: Date.now() + cod.restante * 1000 };
        numero.textContent = `${cod.codigo.slice(0, Math.ceil(cod.codigo.length / 2))} ${cod.codigo.slice(Math.ceil(cod.codigo.length / 2))}`;
        erro.textContent = "";
      } catch (e) { erro.textContent = (e as Error).message; }
    };
    const andar = () => {
      if (!atual) return;
      const resta = Math.max(0, Math.ceil((atual.fim - Date.now()) / 1000));
      if (seg) seg.textContent = String(resta);
      prog?.setAttribute("stroke-dashoffset", String(100.5 * (1 - resta / atual.cod.periodo)));
      if (resta <= 0) void buscar();
    };
    b.addEventListener("click", (e) => { if (e.isTrusted && atual) { preencherCodigo(atual.cod.codigo); this.fechar(); } });
    void buscar().then(andar);
    this.temporizador = window.setInterval(andar, 1000);
  }
}

async function preencherLogin(id: string): Promise<void> {
  const { usuario, senha } = await pedir<{ usuario: string; senha: string }>({ tipo: "preencher", id });
  const s = campoSenha();
  const u = campoUsuario(s);
  if (u && usuario) preencherCampo(u, usuario);
  if (s && senha) preencherCampo(s, senha);
}

// ------------------------------------------------------------------ quando mostrar

let ocupado = false;

async function conferir(): Promise<void> {
  if (ocupado || painel || !host) return;
  ocupado = true;
  try {
    const otp = camposDeOtp().length > 0 && !fechados.has("otp");
    const senha = campoSenha();
    const login = !otp && !fechados.has("login") && (senha !== undefined || (document.activeElement instanceof HTMLInputElement && campoUsuario() === document.activeElement));
    if (!otp && !login) return;
    const itens = await pedir<ItemPublico[]>({ tipo: "buscar", host });
    if (otp) {
      const com2fa = itens.filter((i) => i.tem2fa);
      if (!com2fa.length) return;
      painel = new Painel("otp", "Código de verificação");
      com2fa.slice(0, 3).forEach((i) => painel?.cartaoOtp(i));
    } else {
      if (!itens.length) return;
      painel = new Painel("login", "Entrar com o LoginHUB");
      itens.slice(0, 3).forEach((i) => painel?.cartaoLogin(i));
    }
  } catch {
    // Sem conexão ou sem pareamento: a página fica como está.
  } finally {
    ocupado = false;
  }
}

let espera = 0;
const agendar = () => { clearTimeout(espera); espera = window.setTimeout(() => void conferir(), 350); };
new MutationObserver(agendar).observe(document.documentElement, { childList: true, subtree: true });
document.addEventListener("focusin", agendar, true);
agendar();
