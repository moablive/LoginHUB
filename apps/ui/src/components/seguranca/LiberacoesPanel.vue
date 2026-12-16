<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { ArrowPathIcon, ChatBubbleLeftRightIcon, CheckIcon, ComputerDesktopIcon, DevicePhoneMobileIcon, TrashIcon, XMarkIcon } from '@heroicons/vue/24/outline';
import { liberacaoApi } from '@loginhub/api-client';
import type { LiberacaoDeAparelho } from '@loginhub/schema';
import UiSection from '@/components/ui/UiSection.vue';
import UiButton from '@/components/ui/UiButton.vue';
import UiBadge from '@/components/ui/UiBadge.vue';
import UiAlert from '@/components/ui/UiAlert.vue';

/**
 * Aparelhos esperando liberação (12/12/2026, db/031, pedido do dono da Sul Alimentos).
 *
 * No celular, a conta de CPF de app com `liberacao_aparelho` não digita mais o código do
 * autenticador: CPF + senha abrem um pedido aqui e o celular fica esperando. Liberar dá a
 * sessão ao celular e o torna confiável (os próximos logins dele são só CPF + CPF);
 * Recusar derruba o pedido. Nos decididos, Remover (15/12/2026) tira o acesso do aparelho liberado. O painel só aparece quando há pedido aberto ou decidido.
 */
const props = defineProps<{ appId: string | undefined; usuarioId?: string | number }>();

const itens = ref<LiberacaoDeAparelho[]>([]);
const carregando = ref(true);
const erro = ref('');
const ocupado = ref<string | null>(null);
const aDecidir = ref<{ item: LiberacaoDeAparelho; acao: 'liberar' | 'recusar' | 'remover' } | null>(null);

/** Textos da confirmação, por ação. */
const CONFIRMA = {
  liberar: { titulo: 'Liberar', andando: 'Liberando…', falhou: 'Não foi possível liberar o aparelho.', icone: CheckIcon },
  recusar: { titulo: 'Recusar', andando: 'Recusando…', falhou: 'Não foi possível recusar o pedido.', icone: XMarkIcon },
  remover: { titulo: 'Remover', andando: 'Removendo…', falhou: 'Não foi possível remover o aparelho.', icone: TrashIcon },
} as const;
const confirma = computed(() => CONFIRMA[aDecidir.value?.acao ?? 'liberar']);
const mensagem = computed(() => {
  const d = aDecidir.value;
  if (!d) return '';
  const nome = d.item.aparelho_nome || 'Este aparelho';
  if (d.acao === 'liberar') return `${nome} passa a entrar no sistema sem pedir de novo. Libere só se a pessoa confirmou que é ela.`;
  if (d.acao === 'recusar') return 'O aparelho não entra. Se for mesmo a pessoa, ela tenta de novo e um pedido novo aparece aqui.';
  return `${nome} deixa de entrar: a sessão cai em até 1 minuto${oQue(d.item.tipo) === 'celular' ? ' e a biometria dele não vale mais' : ''}. Para voltar, a pessoa pede liberação de novo.`;
});
/** O que aconteceu com o pedido decidido. */
const desfecho = (i: LiberacaoDeAparelho) => (i.estado === 'recusado' ? 'recusado' : i.situacao === 'sem_uso' ? 'ainda não entrou · liberado' : 'liberado');

function quando(iso: string | null): string {
  if (!iso) return '';
  const d = new Date(iso);
  const min = Math.round((Date.now() - d.getTime()) / 60000);
  if (min < 1) return 'agora';
  if (min < 60) return `há ${min} min`;
  if (min < 1440) return `há ${Math.round(min / 60)} h`;
  return d.toLocaleString('pt-BR', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });
}

/** O que está sendo liberado: celular, computador (só o app instalado) ou o Telegram do bot (db/033). */
const TIPO: Record<string, string> = { celular: 'celular', celular2: 'celular', computador: 'computador', telegram: 'Telegram' };
const oQue = (tipo: string) => TIPO[tipo] ?? 'aparelho';
const iconeDe = (tipo: string) => (tipo === 'computador' ? ComputerDesktopIcon : tipo === 'telegram' ? ChatBubbleLeftRightIcon : DevicePhoneMobileIcon);

const cpf = (login: string) => (/^\d{11}$/.test(login) ? login.replace(/^(\d{3})(\d{3})(\d{3})(\d{2})$/, '$1.$2.$3-$4') : login);

async function carregar() {
  if (!props.appId) return;
  try {
    itens.value = await liberacaoApi.getByAppId(props.appId, props.usuarioId);
    erro.value = '';
  } catch {
    erro.value = 'Não foi possível carregar os pedidos de liberação.';
  } finally {
    carregando.value = false;
  }
}

// A pessoa está parada no celular esperando: 15 s mantém a fila fresca sem pesar.
let timer: ReturnType<typeof setInterval> | undefined;
onMounted(() => {
  void carregar();
  timer = setInterval(() => void carregar(), 15000);
});
onBeforeUnmount(() => clearInterval(timer));
watch(() => [props.appId, props.usuarioId], () => void carregar());

const pendentes = computed(() => itens.value.filter((i) => i.estado === 'pendente'));
// Decididos dos últimos 7 dias, para o admin ver o que já fez; aparelho removido sai da lista (15/12/2026); vencidos sem decisão ficam fora.
const decididos = computed(() =>
  itens.value
    .filter((i) => i.situacao !== 'removido' && (i.estado === 'liberado' || i.estado === 'recusado') && i.decidido_em && Date.now() - new Date(i.decidido_em).getTime() < 7 * 86400000)
    .slice(0, 10),
);

async function decidir() {
  const d = aDecidir.value;
  if (!d || !props.appId) return;
  ocupado.value = d.item.id;
  try {
    if (d.acao === 'liberar') await liberacaoApi.liberar(d.item.id, props.appId);
    else if (d.acao === 'recusar') await liberacaoApi.recusar(d.item.id, props.appId);
    else await liberacaoApi.remover(d.item.id, props.appId);
    await carregar();
  } catch {
    // Recarrega antes: carregar() limpa o aviso quando dá certo.
    await carregar();
    erro.value = CONFIRMA[d.acao].falhou;
  } finally {
    ocupado.value = null;
    aDecidir.value = null;
  }
}
</script>

<template>
  <UiSection v-if="pendentes.length || decididos.length || erro" titulo="Aparelhos esperando liberação" lista>
    <template #acao>
      <UiButton variante="plain" tamanho="small" @click="carregar">
        <ArrowPathIcon class="h-4 w-4" :class="carregando ? 'animate-spin' : ''" />
        Atualizar
      </UiButton>
    </template>

    <div class="flex items-start gap-3 px-4 py-3">
      <DevicePhoneMobileIcon class="mt-0.5 h-6 w-6 shrink-0 text-accent" />
      <div class="min-w-0 flex-1">
        <div class="flex flex-wrap items-center gap-2">
          <p class="text-headline font-semibold">Liberação de aparelho</p>
          <UiBadge :tom="pendentes.length ? 'warning' : 'neutro'">{{ pendentes.length }} esperando</UiBadge>
        </div>
        <p class="mt-0.5 text-footnote text-label-2">
          Quem entra com CPF + senha num celular, no aplicativo do computador ou no bot do Telegram fica esperando aqui. O celular liberado cadastra a biometria e passa a entrar por ela; recusado, não entra.
        </p>
      </div>
    </div>

    <p v-if="erro" role="alert" class="bg-danger/10 px-4 py-2.5 text-subhead text-danger">{{ erro }}</p>

    <div v-for="i in pendentes" :key="i.id" class="flex flex-wrap items-center gap-3 px-4 py-3">
      <component :is="iconeDe(i.tipo)" class="h-5 w-5 shrink-0 text-label-2" />
      <div class="min-w-0 flex-1">
        <p class="truncate text-subhead font-medium">{{ i.nome }} <span class="font-mono text-label-2">· {{ cpf(i.login) }}</span></p>
        <p class="text-footnote text-label-2">
          {{ i.aparelho_nome || `${oQue(i.tipo)} sem nome` }} · pediu {{ quando(i.criado_em) }}
          <template v-if="i.ip"> · IP <span class="font-mono">{{ i.ip }}</span></template>
        </p>
      </div>
      <div class="flex shrink-0 gap-2">
        <UiButton variante="plain" tamanho="small" :disabled="ocupado === i.id" @click="aDecidir = { item: i, acao: 'recusar' }">
          <XMarkIcon class="h-4 w-4 text-danger" />
          <span class="text-danger">Recusar</span>
        </UiButton>
        <UiButton variante="tinted" tamanho="small" :carregando="ocupado === i.id" @click="aDecidir = { item: i, acao: 'liberar' }">
          <CheckIcon v-if="ocupado !== i.id" class="h-4 w-4" />
          Liberar
        </UiButton>
      </div>
    </div>

    <template v-if="decididos.length">
      <p class="bg-fill-2 px-4 pb-1 pt-3 text-caption-1 font-medium uppercase tracking-wide text-label-2">Decididos (7 dias)</p>
      <div v-for="i in decididos" :key="i.id" class="flex min-h-toque items-center gap-3 px-4 py-2 text-label-2">
        <CheckIcon v-if="i.estado === 'liberado'" class="h-5 w-5 shrink-0 text-success" />
        <XMarkIcon v-else class="h-5 w-5 shrink-0 text-danger" />
        <div class="min-w-0 flex-1 sm:flex sm:items-center sm:gap-3">
          <p class="min-w-0 text-subhead text-label sm:flex-1 sm:truncate">{{ i.nome }} · {{ i.aparelho_nome || oQue(i.tipo) }}</p>
          <p class="text-footnote sm:shrink-0">{{ desfecho(i) }} {{ quando(i.decidido_em) }}{{ i.decidido_por ? ` por ${i.decidido_por}` : '' }}</p>
        </div>
        <UiButton
          v-if="i.situacao === 'ativo' || i.situacao === 'sem_uso'"
          variante="plain"
          tamanho="small"
          class="shrink-0"
          :carregando="ocupado === i.id"
          :aria-label="`Remover ${i.aparelho_nome || 'aparelho'} de ${i.nome}`"
          @click="aDecidir = { item: i, acao: 'remover' }"
        >
          <TrashIcon v-if="ocupado !== i.id" class="h-4 w-4 text-danger" />
          <span class="text-danger">Remover</span>
        </UiButton>
      </div>
    </template>
  </UiSection>

  <UiAlert
    :aberto="!!aDecidir"
    :tom="aDecidir?.acao === 'liberar' ? 'warning' : 'danger'"
    :icone="confirma.icone"
    :titulo="aDecidir ? `${confirma.titulo} o ${oQue(aDecidir.item.tipo)} de ${aDecidir.item.nome}?` : ''"
    :mensagem="mensagem"
    :confirmar="confirma.titulo"
    :carregando="ocupado !== null"
    :texto-carregando="confirma.andando"
    @fechar="aDecidir = null"
    @confirmar="decidir"
  />
</template>
