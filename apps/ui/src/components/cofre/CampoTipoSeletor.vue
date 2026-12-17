<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {
  AtSymbolIcon,
  CalendarDaysIcon,
  DocumentTextIcon,
  EnvelopeIcon,
  GlobeAltIcon,
  HashtagIcon,
  KeyIcon,
  LinkIcon,
  LockClosedIcon,
  PhoneIcon,
  PlusIcon,
  ShieldCheckIcon,
  Bars3BottomLeftIcon,
  XMarkIcon,
} from '@heroicons/vue/24/outline';
import { TIPOS_CAMPO, type TipoCampo } from '@/features/cofre/tipos';

/** Seletor do "+ Adicionar campo" (17/12/2026): pergunta o tipo e deixa repetir à vontade. Fecha com Esc ou clicando fora. */
type Fixo = 'usuario' | 'senha' | 'url' | 'totp' | 'notas';
const props = defineProps<{ aberto: boolean; fixosFaltando: { id: Fixo; rotulo: string }[] }>();
const emit = defineEmits<{ 'update:aberto': [valor: boolean]; fixo: [campo: Fixo]; livre: [tipo: TipoCampo] }>();

const raiz = ref<HTMLElement | null>(null);

const ICONE_LIVRE: Record<TipoCampo, unknown> = {
  texto: Bars3BottomLeftIcon,
  senha: LockClosedIcon,
  url: LinkIcon,
  email: EnvelopeIcon,
  telefone: PhoneIcon,
  data: CalendarDaysIcon,
  numero: HashtagIcon,
  nota: DocumentTextIcon,
};
const ICONE_FIXO: Record<Fixo, unknown> = { usuario: AtSymbolIcon, senha: KeyIcon, url: GlobeAltIcon, totp: ShieldCheckIcon, notas: DocumentTextIcon };
const TEXTO_FIXO: Record<Fixo, string> = {
  usuario: 'Login da conta',
  senha: 'Com gerador de senha forte',
  url: 'Site do item (dá o ícone)',
  totp: 'Mostra o código de 6 dígitos',
  notas: 'Notas do item',
};

const temFixos = computed(() => props.fixosFaltando.length > 0);
const fechar = () => emit('update:aberto', false);

const aoClicarFora = (e: MouseEvent) => {
  if (props.aberto && raiz.value && !raiz.value.contains(e.target as Node)) fechar();
};
const aoTeclar = (e: KeyboardEvent) => {
  if (props.aberto && e.key === 'Escape') {
    e.stopPropagation();
    fechar();
  }
};
onMounted(() => {
  document.addEventListener('click', aoClicarFora);
  document.addEventListener('keydown', aoTeclar, true);
});
onBeforeUnmount(() => {
  document.removeEventListener('click', aoClicarFora);
  document.removeEventListener('keydown', aoTeclar, true);
});
watch(
  () => props.aberto,
  async (v) => {
    if (!v) return;
    await nextTick();
    raiz.value?.querySelector<HTMLButtonElement>('button[data-tipo]')?.focus();
  },
);
</script>

<template>
  <div ref="raiz" class="pt-1">
    <button
      type="button"
      class="seletor-gatilho inline-flex min-h-9 items-center gap-1.5 rounded-full px-3 py-1.5 text-footnote font-semibold text-accent"
      :class="{ 'seletor-gatilho-aberto': aberto }"
      aria-haspopup="true"
      :aria-expanded="aberto"
      @click="emit('update:aberto', !aberto)"
    >
      <component :is="aberto ? XMarkIcon : PlusIcon" class="h-4 w-4" aria-hidden="true" />{{ aberto ? 'Fechar' : 'Adicionar campo' }}
    </button>

    <Transition name="seletor">
      <div v-if="aberto" class="seletor-painel mt-2 rounded-celula border border-separator bg-surface p-3 shadow-xl" role="group" aria-label="Tipo do campo">
        <p class="px-1 pb-2 text-footnote font-semibold text-label-2">Que tipo de campo você quer adicionar?</p>

        <div class="seletor-grade">
          <button v-for="t in TIPOS_CAMPO" :key="t.id" type="button" data-tipo class="seletor-cartao" @click="emit('livre', t.id)">
            <span class="seletor-selo text-white" :class="t.cor" aria-hidden="true"><component :is="ICONE_LIVRE[t.id]" class="h-5 w-5" /></span>
            <span class="min-w-0">
              <span class="block truncate text-subhead font-semibold text-label">{{ t.rotulo }}</span>
              <span class="block text-caption-1 leading-tight text-label-2">{{ t.texto }}</span>
            </span>
          </button>
        </div>

        <template v-if="temFixos">
          <p class="px-1 pb-2 pt-3 text-footnote font-semibold text-label-2">Campos do login</p>
          <div class="seletor-grade">
            <button v-for="f in fixosFaltando" :key="f.id" type="button" class="seletor-cartao" @click="emit('fixo', f.id)">
              <span class="seletor-selo bg-fill-2 text-label-2" aria-hidden="true"><component :is="ICONE_FIXO[f.id]" class="h-5 w-5" /></span>
              <span class="min-w-0">
                <span class="block truncate text-subhead font-semibold text-label">{{ f.rotulo }}</span>
                <span class="block text-caption-1 leading-tight text-label-2">{{ TEXTO_FIXO[f.id] }}</span>
              </span>
            </button>
          </div>
        </template>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
.seletor-grade {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(10.5rem, 1fr));
  gap: 0.5rem;
}
.seletor-cartao {
  display: flex;
  align-items: center;
  gap: 0.65rem;
  min-height: 3.25rem;
  padding: 0.5rem 0.65rem;
  text-align: left;
  border-radius: 14px;
  background: rgb(var(--acento) / 0.04);
  border: 1px solid transparent;
  box-shadow: inset 0 0 0 1px var(--separador);
  transition: transform 0.14s ease, box-shadow 0.14s ease, background 0.14s ease;
}
.seletor-cartao:hover,
.seletor-cartao:focus-visible {
  background: rgb(var(--acento) / 0.1);
  box-shadow: inset 0 0 0 1.5px rgb(var(--acento) / 0.7), 0 4px 14px -6px rgb(var(--acento) / 0.5);
  outline: none;
  transform: translateY(-1px);
}
.seletor-cartao:active {
  transform: scale(0.97);
}
.seletor-selo {
  display: flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 2.25rem;
  height: 2.25rem;
  border-radius: 11px;
  box-shadow: 0 3px 8px -3px rgb(0 0 0 / 0.35), inset 0 1px 0 rgb(255 255 255 / 0.25);
}
.seletor-gatilho {
  background: rgb(var(--acento) / 0.1);
  transition: background 0.14s ease, transform 0.14s ease;
}
.seletor-gatilho:hover {
  background: rgb(var(--acento) / 0.18);
}
.seletor-gatilho:active {
  transform: scale(0.96);
}
.seletor-gatilho-aberto {
  background: var(--fill-2);
  color: var(--label-2);
}
.seletor-enter-active,
.seletor-leave-active {
  transition: opacity 0.16s ease, transform 0.16s ease;
  transform-origin: top left;
}
.seletor-enter-from,
.seletor-leave-to {
  opacity: 0;
  transform: translateY(-6px) scale(0.98);
}
@media (prefers-reduced-motion: reduce) {
  .seletor-enter-active,
  .seletor-leave-active,
  .seletor-cartao,
  .seletor-gatilho {
    transition: none;
  }
}
</style>
