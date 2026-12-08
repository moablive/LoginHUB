<script setup lang="ts">
import { somCopiado } from '@/composables/useToque';
import UiIconeCopiar from '@/components/ui/UiIconeCopiar.vue';
import { computed, ref, watch } from 'vue';
import axios from 'axios';
import { LinkIcon, TrashIcon } from '@heroicons/vue/24/outline';
import { cofreApi, type EnvioListado } from '@loginhub/api-client';
import UiAlert from '@/components/ui/UiAlert.vue';
import UiBadge from '@/components/ui/UiBadge.vue';
import UiButton from '@/components/ui/UiButton.vue';
import UiSegmented from '@/components/ui/UiSegmented.vue';
import UiSheet from '@/components/ui/UiSheet.vue';
import { DURACOES_ENVIO, montarEnvio, type DuracaoEnvio } from '@/features/cofre/envio';

/**
 * Folha de compartilhar a senha de um item por LINK com validade (01/12/2026, db/028): 30 minutos, 24 horas, 7 dias ou
 * visualização única. O navegador cifra usuário, senha e site com uma chave que fica só no link (depois do #); o servidor guarda o
 * texto cifrado e o prazo. Por isso o link só aparece AGORA, uma vez: depois só dá para ver o estado e revogar.
 */
const props = defineProps<{ item: { id: string; cofre_id: string; titulo: string; usuario: string; senha: string; url: string; totp?: string; icone?: string } | null }>();
const emit = defineEmits<{ fechar: [] }>();

const duracao = ref<DuracaoEnvio>('24h');
const link = ref<string | null>(null);
const expira = ref<string | null>(null);
const gerando = ref(false);
const erro = ref<string | null>(null);
const copiado = ref(false);
const envios = ref<EnvioListado[]>([]);
const revogar = ref<EnvioListado | null>(null);

const quando = (iso: string) => new Date(iso).toLocaleString('pt-BR', { dateStyle: 'short', timeStyle: 'short' });
const textoDaDuracao = computed(() => DURACOES_ENVIO.find((d) => d.valor === duracao.value)?.texto ?? '');
const ESTADO: Record<EnvioListado['estado'], { rotulo: string; tom: 'success' | 'neutro' | 'danger' }> = {
  ativo: { rotulo: 'ativo', tom: 'success' },
  aberto: { rotulo: 'já aberto', tom: 'neutro' },
  expirado: { rotulo: 'vencido', tom: 'neutro' },
  revogado: { rotulo: 'revogado', tom: 'danger' },
};

function mensagem(e: unknown, padrao: string): string {
  if (axios.isAxiosError(e)) return (e.response?.data as { message?: string } | undefined)?.message ?? padrao;
  return padrao;
}

async function carregar() {
  if (!props.item) return;
  try {
    envios.value = await cofreApi.listarEnvios(props.item.id);
  } catch {
    envios.value = [];
  }
}

watch(
  () => props.item?.id,
  () => {
    link.value = null;
    expira.value = null;
    erro.value = null;
    copiado.value = false;
    duracao.value = '24h';
    void carregar();
  },
  { immediate: true },
);

async function gerar() {
  const item = props.item;
  if (!item || gerando.value) return;
  gerando.value = true;
  erro.value = null;
  try {
    const m = montarEnvio(item);
    const r = await cofreApi.criarEnvio({ id: m.id, cofre_id: item.cofre_id, item_id: item.id, cifra: m.cifra, duracao: duracao.value });
    link.value = m.link;
    expira.value = r.expira_em;
    copiado.value = false;
    await carregar();
  } catch (e) {
    erro.value = mensagem(e, 'Não foi possível gerar o link. Tente de novo.');
  } finally {
    gerando.value = false;
  }
}

/** Abre o WhatsApp (app ou web) com o link já na mensagem; quem recebe só toca no link. */
const urlWhatsapp = computed(() => {
  if (!link.value || !props.item) return null;
  const texto = `Acesso a "${props.item.titulo}" (link seguro${expira.value ? `, vence em ${quando(expira.value)}` : ''}):\n${link.value}`;
  return `https://wa.me/?text=${encodeURIComponent(texto)}`;
});

async function copiar() {
  if (!link.value) return;
  try {
    await navigator.clipboard.writeText(link.value);
    somCopiado();
    copiado.value = true;
    window.setTimeout(() => { copiado.value = false; }, 2500);
  } catch {
    erro.value = 'O navegador não deixou copiar. Selecione o link e copie à mão.';
  }
}

async function confirmarRevogar() {
  const e = revogar.value;
  revogar.value = null;
  if (!e) return;
  try {
    await cofreApi.revogarEnvio(e.id);
    await carregar();
  } catch (err) {
    erro.value = mensagem(err, 'Não foi possível revogar o link.');
  }
}
</script>

<template>
  <UiSheet :aberto="!!item" titulo="Compartilhar senha" :subtitulo="item?.titulo" largura="md" @fechar="emit('fechar')">
    <div v-if="item" class="space-y-4">
      <p class="text-subhead text-label-2">
        Gera um link com <strong>usuário, senha, site</strong>{{ item.totp ? ' e o código 2FA (ao vivo)' : '' }} deste item. Quem tiver o link vê esses dados, sem conta e sem instalar nada, até
        o prazo acabar. O conteúdo é cifrado aqui no seu navegador: o servidor não consegue ler.
      </p>

      <div>
        <p class="mb-2 text-footnote font-semibold text-label-2">Validade do link</p>
        <UiSegmented v-model="duracao" rotulo="Validade do link" :opcoes="DURACOES_ENVIO.map((d) => ({ valor: d.valor, rotulo: d.rotulo }))" />
        <p class="mt-2 text-footnote text-label-2">O link {{ textoDaDuracao }}.</p>
      </div>

      <p v-if="erro" class="rounded-celula bg-danger/10 px-4 py-3 text-subhead text-danger" role="alert">{{ erro }}</p>

      <div v-if="link" class="space-y-2 rounded-celula bg-surface p-4">
        <p class="flex items-center gap-2 text-footnote font-semibold text-success"><LinkIcon class="h-4 w-4" aria-hidden="true" />Link pronto</p>
        <input :value="link" readonly class="w-full rounded-[10px] bg-fill-2 px-3 py-2 font-mono text-footnote" aria-label="Link de compartilhamento" @focus="($event.target as HTMLInputElement).select()" />
        <div class="flex flex-wrap items-center gap-2">
          <UiButton v-tique tamanho="small" @click="copiar"><UiIconeCopiar class="h-4 w-4" :feito="copiado" />{{ copiado ? 'Copiado' : 'Copiar link' }}</UiButton>
          <a
            v-if="urlWhatsapp"
            :href="urlWhatsapp"
            target="_blank"
            rel="noopener noreferrer"
            class="inline-flex items-center gap-1.5 rounded-full bg-[#25D366] px-3 py-1.5 text-footnote font-semibold text-white transition-transform active:scale-95"
          >
            <svg class="h-4 w-4" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M12.04 2C6.58 2 2.13 6.45 2.13 11.91c0 1.75.46 3.45 1.32 4.95L2.05 22l5.25-1.38a9.9 9.9 0 0 0 4.74 1.21c5.46 0 9.91-4.45 9.91-9.91S17.5 2 12.04 2Zm0 18.15a8.2 8.2 0 0 1-4.19-1.15l-.3-.18-3.12.82.83-3.04-.2-.31a8.2 8.2 0 0 1-1.26-4.38c0-4.54 3.7-8.24 8.25-8.24s8.24 3.7 8.24 8.24-3.7 8.24-8.25 8.24Zm4.52-6.17c-.25-.12-1.47-.72-1.69-.81-.23-.08-.39-.12-.56.12-.16.25-.64.81-.78.97-.14.17-.29.19-.54.06-.25-.12-1.05-.39-2-1.23-.74-.66-1.23-1.47-1.38-1.72-.14-.25-.02-.38.11-.5.11-.11.25-.29.37-.43.12-.14.16-.25.25-.41.08-.17.04-.31-.02-.43-.06-.12-.56-1.34-.76-1.84-.2-.48-.4-.42-.56-.43h-.48c-.17 0-.43.06-.66.31-.22.25-.86.85-.86 2.07 0 1.22.89 2.4 1.01 2.56.12.17 1.75 2.67 4.23 3.74.59.26 1.05.41 1.41.52.59.19 1.13.16 1.56.1.48-.07 1.47-.6 1.67-1.18.21-.58.21-1.07.14-1.18-.06-.1-.22-.16-.47-.28Z" /></svg>
            WhatsApp
          </a>
          <span v-if="expira" class="text-footnote text-label-2">vence em {{ quando(expira) }}</span>
        </div>
        <p class="text-caption-1 text-label-2">Copie agora: por segurança o link completo não fica guardado em lugar nenhum e não dá para vê-lo de novo.</p>
      </div>

      <div v-if="envios.length">
        <p class="mb-2 text-footnote font-semibold text-label-2">Links deste item</p>
        <ul class="divide-y divide-separator overflow-hidden rounded-celula bg-surface">
          <li v-for="e in envios" :key="e.id" class="flex items-center gap-3 px-4 py-2.5">
            <div class="min-w-0 flex-1">
              <p class="flex flex-wrap items-center gap-2 text-subhead">
                {{ e.uso_unico ? 'Visualização única' : 'Com prazo' }}
                <UiBadge :tom="ESTADO[e.estado].tom">{{ ESTADO[e.estado].rotulo }}</UiBadge>
              </p>
              <p class="text-caption-1 text-label-2">criado {{ quando(e.criado_em) }} · vence {{ quando(e.expira_em) }} · {{ e.aberturas }} abertura{{ e.aberturas === 1 ? '' : 's' }}</p>
            </div>
            <button v-if="e.estado === 'ativo'" type="button" class="text-danger" title="Revogar link" aria-label="Revogar link" @click="revogar = e"><TrashIcon class="h-5 w-5" /></button>
          </li>
        </ul>
      </div>
    </div>

    <template #acoes>
      <UiButton variante="plain" @click="emit('fechar')">Fechar</UiButton>
      <UiButton :carregando="gerando" :disabled="gerando" @click="gerar"><LinkIcon class="h-4 w-4" />{{ link ? 'Gerar outro link' : 'Gerar link' }}</UiButton>
    </template>
  </UiSheet>

  <UiAlert
    :aberto="!!revogar"
    tom="danger"
    titulo="Revogar este link?"
    mensagem="Quem tiver o link deixa de conseguir abrir. Não dá para desfazer."
    confirmar="Revogar"
    @confirmar="confirmarRevogar"
    @fechar="revogar = null"
  />
</template>
