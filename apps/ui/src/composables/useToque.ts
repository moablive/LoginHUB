/**
 * Retorno de toque (01/12/2026, pedido do dono): som curto ao copiar e, desde 03/12/2026, em todo clique de botão.
 *
 * SOM — Web Audio API, sintetizado (sem arquivo para baixar). No iPhone o contexto só toca depois de um toque do
 * usuário; o clique de copiar já é esse toque. Respeita a chave de silencioso do iPhone, como um app nativo.
 *
 * VIBRAÇÃO — o Safari do iOS NUNCA implementou `navigator.vibrate` (nem no PWA instalado). O único tique que uma página
 * consegue no iPhone é o do `<input type="checkbox" switch>` nativo (iOS 18+). Desde o iOS 26.5 o tique só sai com o
 * dedo de verdade no switch (clique por script é ignorado), então a diretiva `v-tique` deita um switch invisível por
 * cima do botão: o dedo acerta o switch, o iOS vibra, e o clique é repassado ao botão uma vez só.
 * No Android usa `navigator.vibrate`. iPad e computador: nada (não há motor), sem erro.
 */
import type { Directive } from 'vue';

let ctx: AudioContext | null = null;

let ultimoTic = 0;

/** "Tic": dois senos curtos subindo (~90 ms), volume baixo. */
function tic(): void {
  ultimoTic = Date.now();
  try {
    const AC = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AC) return;
    ctx ??= new AC();
    if (ctx.state === 'suspended') void ctx.resume();
    const t0 = ctx.currentTime;
    for (const [freq, ini] of [[880, 0], [1320, 0.045]] as const) {
      const osc = ctx.createOscillator();
      const ganho = ctx.createGain();
      osc.type = 'sine';
      osc.frequency.value = freq;
      ganho.gain.setValueAtTime(0.0001, t0 + ini);
      ganho.gain.exponentialRampToValueAtTime(0.12, t0 + ini + 0.008);
      ganho.gain.exponentialRampToValueAtTime(0.0001, t0 + ini + 0.07);
      osc.connect(ganho).connect(ctx.destination);
      osc.start(t0 + ini);
      osc.stop(t0 + ini + 0.08);
    }
  } catch {
    /* sem áudio: o visual do botão continua sendo o retorno */
  }
}

/** Confirmação de copiado: o tic (já tocado pelo clique no botão, não repete) e, no Android, vibração curta. */
export function somCopiado(): void {
  if (Date.now() - ultimoTic > 600) tic();
  // Android: vibração curta. (No iPhone não existe; lá quem vibra é a diretiva v-tique.)
  try { navigator.vibrate?.(12); } catch { /* ignora */ }
}

const ALVO_CLIQUE = 'button, [role="button"], input[type="submit"], input[type="button"], summary, .btn';

/**
 * Som de clique em qualquer botão do app (03/12/2026, pedido do dono: "ao clicar em qualquer botão deve fazer o som
 * de clique igual dos botões que já temos"): o mesmo tic do copiar. Um ouvinte só no documento, na fase de CAPTURA
 * (antes do handler do botão): botões como "Abrir com a digital" viram `disabled` (carregando) assim que o handler
 * roda, e na borbulha o botão já estaria desabilitado e mudo. Botão desabilitado de verdade fica mudo.
 */
export function ligarSomDeClique(): void {
  document.addEventListener('click', (e) => {
    const el = (e.target as Element | null)?.closest?.(ALVO_CLIQUE);
    if (!el || el.matches(':disabled, [aria-disabled="true"]')) return;
    tic();
  }, true);
}

const ALVO_HOVER = '.item-cofre, .campo-cofre';
let ultimoHover = 0;

/** "Tick" de hover: um seno curto (~35 ms) bem mais baixo e agudo-suave que o tic do clique. */
function tickHover(): void {
  // Só toca com o áudio já liberado por um clique/toque (autoplay do navegador); sem isso, fica mudo.
  if (!ctx || ctx.state !== 'running') return;
  const agora = Date.now();
  if (agora - ultimoHover < 60) return;
  ultimoHover = agora;
  try {
    const t0 = ctx.currentTime;
    const osc = ctx.createOscillator();
    const ganho = ctx.createGain();
    osc.type = 'sine';
    osc.frequency.value = 1040;
    ganho.gain.setValueAtTime(0.0001, t0);
    ganho.gain.exponentialRampToValueAtTime(0.025, t0 + 0.006);
    ganho.gain.exponentialRampToValueAtTime(0.0001, t0 + 0.04);
    osc.connect(ganho).connect(ctx.destination);
    osc.start(t0);
    osc.stop(t0 + 0.05);
  } catch {
    /* sem áudio: o efeito visual do hover continua */
  }
}

/**
 * Som de hover (05/12/2026, pedido do dono): leve e baixo ao passar o mouse nos itens da lista e nos campos do detalhe.
 * Só com mouse (toque não tem hover) e uma vez por entrada no elemento (não repete ao passar sobre os filhos).
 */
export function ligarSomDeHover(): void {
  document.addEventListener('pointerover', (e) => {
    if (e.pointerType !== 'mouse') return;
    const alvo = (e.target as Element | null)?.closest?.(ALVO_HOVER);
    if (!alvo) return;
    const veioDe = e.relatedTarget as Node | null;
    if (veioDe && alvo.contains(veioDe)) return;
    tickHover();
  });
}

const ehIPhone = typeof navigator !== 'undefined' && /iPhone|iPod/.test(navigator.userAgent);

/** `v-tique` no botão: tique háptico nativo no iPhone. Em outros aparelhos não faz nada. */
export const vTique: Directive<HTMLElement> = {
  mounted(el) {
    if (!ehIPhone) return;
    if (getComputedStyle(el).position === 'static') el.style.position = 'relative';
    const sw = document.createElement('input');
    sw.type = 'checkbox';
    sw.setAttribute('switch', '');
    sw.tabIndex = -1;
    sw.setAttribute('aria-hidden', 'true');
    // Cobre o botão inteiro; opacidade 0 (sem apagar a aparência nativa, que desligaria o tique).
    sw.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;margin:0;opacity:0;z-index:1;cursor:pointer;';
    // O clique do dedo bate no switch (que vibra) e é repassado ao botão uma vez: sem isso o @click rodaria duas vezes ou nenhuma.
    sw.addEventListener('click', (e) => {
      e.stopPropagation();
      el.click();
    });
    el.appendChild(sw);
  },
};
