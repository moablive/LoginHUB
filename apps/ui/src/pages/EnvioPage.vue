<script setup lang="ts">
import { somCopiado } from '@/composables/useToque';
import UiIconeCopiar from '@/components/ui/UiIconeCopiar.vue';
import { computed, h, onMounted, onUnmounted, ref } from 'vue';
import { useRoute } from 'vue-router';
import { ExclamationTriangleIcon, EyeIcon, EyeSlashIcon, KeyIcon, LockClosedIcon } from '@heroicons/vue/24/outline';
import { cofreApi } from '@loginhub/api-client';
import AuthShell from '@/components/AuthShell.vue';
import UiButton from '@/components/ui/UiButton.vue';
import { abrirEnvio, chaveDoFragmento, ICONE_VALIDO, type ConteudoEnvio } from '@/features/cofre/envio';
import { codigoTotp, lerTotp, segundosRestantes } from '@/features/cofre/cripto';

/**
 * /e/:id#<chave> (01/12/2026, db/028): quem recebe o link de uma senha compartilhada. Pública: a credencial é o link inteiro.
 * O id vai ao servidor; a chave (depois do #) NUNCA sai deste navegador — é com ela que o conteúdo é aberto aqui.
 *
 * Abrir é um CLIQUE (POST), não um carregamento de página: pré-visualização de WhatsApp/Telegram e antivírus só buscam a
 * página, então não gastam um link de visualização única.
 */
const route = useRoute();
const id = computed(() => String(route.params.id ?? ''));
const chave = ref<Uint8Array | null>(null);
const etapa = ref<'pronto' | 'abrindo' | 'aberto' | 'invalido' | 'incompleto'>('pronto');
const conteudo = ref<ConteudoEnvio | null>(null);
const expira = ref<string | null>(null);
const usoUnico = ref(false);
const mostrar = ref(false);
const copiado = ref<string | null>(null);
// Relógio do código 2FA: o código muda a cada período e é calculado aqui, no navegador, com a chave que veio no link.
const agora = ref(Date.now());
let relogio: ReturnType<typeof setInterval> | undefined;
const codigo2fa = computed(() => {
  const t = conteudo.value?.totp ? lerTotp(conteudo.value.totp) : null;
  return t ? { codigo: codigoTotp(t, agora.value), resta: segundosRestantes(t, agora.value) } : null;
});

onUnmounted(() => clearInterval(relogio));

onMounted(() => {
  relogio = setInterval(() => (agora.value = Date.now()), 1000);
  document.title = 'Senha compartilhada';
  const meta = document.createElement('meta');
  meta.name = 'robots';
  meta.content = 'noindex, nofollow';
  document.head.appendChild(meta);
  chave.value = chaveDoFragmento(window.location.hash);
  if (!chave.value) etapa.value = 'incompleto';
});

async function revelar() {
  if (!chave.value || etapa.value === 'abrindo') return;
  etapa.value = 'abrindo';
  try {
    const r = await cofreApi.abrirEnvio(id.value);
    conteudo.value = abrirEnvio(id.value, chave.value, r.cifra);
    expira.value = r.expira_em;
    usoUnico.value = r.uso_unico;
    etapa.value = 'aberto';
  } catch {
    // 404 do servidor (vencido, revogado, já usado), rede e chave que não abre caem na mesma tela: nada diz qual foi o motivo.
    etapa.value = 'invalido';
  }
}

async function copiar(texto: string, qual: string) {
  try {
    await navigator.clipboard.writeText(texto);
    somCopiado();
    copiado.value = qual;
    window.setTimeout(() => {
      if (copiado.value === qual) copiado.value = null;
    }, 2500);
  } catch {
    copiado.value = null;
  }
}

const quando = (iso: string) => new Date(iso).toLocaleString('pt-BR', { dateStyle: 'short', timeStyle: 'short' });
const urlCurta = computed(() => (conteudo.value?.url ?? '').replace(/^https?:\/\/(www\.)?/i, '').replace(/\/$/, ''));
const iconeDoItem = computed(() => {
  const i = conteudo.value?.icone;
  return i && ICONE_VALIDO.test(i) ? () => h('img', { src: i, alt: '', class: 'h-9 w-9 rounded-lg object-contain' }) : undefined;
});
const siteSeguro = computed(() => (conteudo.value?.url && /^https?:\/\//i.test(conteudo.value.url) ? conteudo.value.url : undefined));
</script>

<template>
  <AuthShell
    :titulo="etapa === 'aberto' ? conteudo?.titulo || 'Senha compartilhada' : etapa === 'invalido' || etapa === 'incompleto' ? 'Link indisponível' : 'Senha compartilhada'"
    :texto="etapa === 'pronto' || etapa === 'abrindo' ? 'Alguém compartilhou um acesso com você por um link seguro.' : undefined"
    :icone="etapa === 'invalido' || etapa === 'incompleto' ? ExclamationTriangleIcon : etapa === 'aberto' ? (iconeDoItem ?? KeyIcon) : LockClosedIcon"
    :tom="etapa === 'invalido' || etapa === 'incompleto' ? 'danger' : 'accent'"
  >
    <div v-if="etapa === 'pronto' || etapa === 'abrindo'" class="space-y-3">
      <UiButton class="w-full" :carregando="etapa === 'abrindo'" @click="revelar"><LockClosedIcon class="h-4 w-4" />Revelar senha</UiButton>
      <p class="text-center text-footnote text-label-2">Se o link for de visualização única, ele deixa de funcionar depois de aberto.</p>
    </div>

    <p v-else-if="etapa === 'invalido'" class="text-center text-subhead text-label-2">
      Este link venceu, já foi usado ou foi revogado. Peça um novo a quem enviou.
    </p>
    <p v-else-if="etapa === 'incompleto'" class="text-center text-subhead text-label-2">
      O link está incompleto (faltou a parte final, depois do <code>#</code>). Copie o endereço inteiro de novo e abra.
    </p>

    <div v-else-if="conteudo" class="space-y-3">
      <p v-if="usoUnico" class="rounded-celula bg-warning/10 px-4 py-3 text-footnote text-warning" role="status">
        Visualização única: este link já foi gasto. Copie os dados agora — se fechar ou recarregar esta página, não dá para abrir de novo.
      </p>
      <div class="divide-y divide-separator overflow-hidden rounded-celula bg-fill-2/50">
        <div v-if="conteudo.usuario" class="flex items-center gap-3 px-4 py-3">
          <div class="min-w-0 flex-1">
            <p class="text-footnote text-label-2">Usuário / e-mail</p>
            <p class="break-all font-mono text-body">{{ conteudo.usuario }}</p>
          </div>
          <span v-if="copiado === 'u'" class="text-caption-1 text-success">copiado</span>
          <button v-tique type="button" class="text-accent transition-transform active:scale-90" aria-label="Copiar usuário" @click="copiar(conteudo.usuario, 'u')"><UiIconeCopiar class="h-5 w-5" :feito="copiado === 'u'" /></button>
        </div>
        <div v-if="conteudo.senha" class="flex items-center gap-3 px-4 py-3">
          <div class="min-w-0 flex-1">
            <p class="text-footnote text-label-2">Senha</p>
            <p class="break-all font-mono text-body">{{ mostrar ? conteudo.senha : '••••••••••••' }}</p>
          </div>
          <span v-if="copiado === 's'" class="text-caption-1 text-success">copiada</span>
          <button type="button" class="text-label-2" :aria-label="mostrar ? 'Esconder a senha' : 'Mostrar a senha'" @click="mostrar = !mostrar">
            <EyeSlashIcon v-if="mostrar" class="h-5 w-5" /><EyeIcon v-else class="h-5 w-5" />
          </button>
          <button v-tique type="button" class="text-accent transition-transform active:scale-90" aria-label="Copiar senha" @click="copiar(conteudo.senha, 's')"><UiIconeCopiar class="h-5 w-5" :feito="copiado === 's'" /></button>
        </div>
        <div v-if="codigo2fa" class="flex items-center gap-3 px-4 py-3">
          <div class="min-w-0 flex-1">
            <p class="text-footnote text-label-2">Código 2FA</p>
            <p class="flex items-baseline gap-2">
              <span class="font-mono text-title-3 tracking-widest text-accent">{{ codigo2fa.codigo }}</span>
              <span class="text-caption-1 text-label-2">{{ codigo2fa.resta }}s</span>
            </p>
          </div>
          <span v-if="copiado === 't'" class="text-caption-1 text-success">copiado</span>
          <button v-tique type="button" class="text-accent transition-transform active:scale-90" aria-label="Copiar código 2FA" @click="copiar(codigo2fa.codigo, 't')"><UiIconeCopiar class="h-5 w-5" :feito="copiado === 't'" /></button>
        </div>
        <div v-if="conteudo.url" class="flex items-center gap-3 px-4 py-3">
          <div class="min-w-0 flex-1">
            <p class="text-footnote text-label-2">Site</p>
            <a v-if="siteSeguro" :href="siteSeguro" :title="conteudo.url" target="_blank" rel="noopener noreferrer" class="block truncate text-body text-accent">{{ urlCurta }}</a>
            <p v-else :title="conteudo.url" class="truncate text-body">{{ urlCurta }}</p>
          </div>
          <button v-tique type="button" class="text-accent transition-transform active:scale-90" aria-label="Copiar endereço" @click="copiar(conteudo.url, 'l')"><UiIconeCopiar class="h-5 w-5" :feito="copiado === 'l'" /></button>
        </div>
      </div>
      <p v-if="expira && !usoUnico" class="text-center text-footnote text-label-2">Este link vale até {{ quando(expira) }}.</p>
    </div>
  </AuthShell>
</template>
