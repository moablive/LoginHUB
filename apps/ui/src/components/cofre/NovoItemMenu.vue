<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { ChevronDownIcon, CreditCardIcon, IdentificationIcon, KeyIcon, PlusIcon } from '@heroicons/vue/24/outline';
import UiButton from '@/components/ui/UiButton.vue';
import type { TipoItem } from '@/features/cofre/tipos';

/** Botão "Item" com o menu Login · Cartão · Documento (28/11/2026). Fecha com Esc ou clicando fora. */
defineProps<{ desativado?: boolean; dica?: string | undefined }>();
const emit = defineEmits<{ novo: [tipo: TipoItem] }>();

const aberto = ref(false);
const raiz = ref<HTMLElement | null>(null);

const OPCOES: { tipo: TipoItem; titulo: string; texto: string; cor: string }[] = [
  { tipo: 'login', titulo: 'Login', texto: 'Senha, usuário e código 2FA', cor: 'bg-indigo' },
  { tipo: 'cartao', titulo: 'Cartão', texto: 'Crédito, débito ou virtual', cor: 'bg-warning' },
  { tipo: 'documento', titulo: 'Documento', texto: 'CNH, RG, CPF, passaporte e outros', cor: 'bg-success' },
];

function escolher(tipo: TipoItem) {
  aberto.value = false;
  emit('novo', tipo);
}
const aoClicarFora = (e: MouseEvent) => {
  if (aberto.value && raiz.value && !raiz.value.contains(e.target as Node)) aberto.value = false;
};
const aoTeclar = (e: KeyboardEvent) => {
  if (e.key === 'Escape') aberto.value = false;
};
onMounted(() => {
  document.addEventListener('click', aoClicarFora);
  document.addEventListener('keydown', aoTeclar);
});
onBeforeUnmount(() => {
  document.removeEventListener('click', aoClicarFora);
  document.removeEventListener('keydown', aoTeclar);
});
</script>

<template>
  <div ref="raiz" class="relative">
    <UiButton tamanho="small" :disabled="desativado" :title="dica" aria-haspopup="menu" :aria-expanded="aberto" @click="aberto = !aberto">
      <PlusIcon class="h-4 w-4" />Item<ChevronDownIcon class="h-4 w-4" />
    </UiButton>
    <Transition name="novo-item">
      <div v-if="aberto" role="menu" aria-label="Tipo de item" class="novo-item-painel absolute right-0 top-full z-30 mt-2 w-80 max-w-[calc(100vw-2rem)] rounded-celula border border-separator bg-surface p-3 shadow-xl">
        <p class="px-1 pb-2 text-footnote font-semibold text-label-2">Que tipo de item você quer guardar?</p>
        <div class="grid gap-2">
          <button v-for="o in OPCOES" :key="o.tipo" type="button" role="menuitem" class="novo-item-cartao" @click="escolher(o.tipo)">
            <span class="novo-item-selo text-white" :class="o.cor" aria-hidden="true">
              <KeyIcon v-if="o.tipo === 'login'" class="h-5 w-5" /><CreditCardIcon v-else-if="o.tipo === 'cartao'" class="h-5 w-5" /><IdentificationIcon v-else class="h-5 w-5" />
            </span>
            <span class="min-w-0">
              <span class="block text-body font-semibold">{{ o.titulo }}</span>
              <span class="block text-footnote text-label-2">{{ o.texto }}</span>
            </span>
          </button>
        </div>
      </div>
    </Transition>
  </div>
</template>

<style scoped>
.novo-item-cartao {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  width: 100%;
  min-height: 3.5rem;
  padding: 0.55rem 0.7rem;
  text-align: left;
  border-radius: 14px;
  background: rgb(var(--acento) / 0.04);
  box-shadow: inset 0 0 0 1px var(--separador);
  transition: transform 0.14s ease, box-shadow 0.14s ease, background 0.14s ease;
}
.novo-item-cartao:hover,
.novo-item-cartao:focus-visible {
  background: rgb(var(--acento) / 0.1);
  box-shadow: inset 0 0 0 1.5px rgb(var(--acento) / 0.7), 0 4px 14px -6px rgb(var(--acento) / 0.5);
  outline: none;
  transform: translateY(-1px);
}
.novo-item-cartao:active {
  transform: scale(0.97);
}
.novo-item-selo {
  display: flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 2.5rem;
  height: 2.5rem;
  border-radius: 12px;
  box-shadow: 0 3px 8px -3px rgb(0 0 0 / 0.35), inset 0 1px 0 rgb(255 255 255 / 0.25);
}
.novo-item-enter-active,
.novo-item-leave-active {
  transition: opacity 0.16s ease, transform 0.16s ease;
  transform-origin: top right;
}
.novo-item-enter-from,
.novo-item-leave-to {
  opacity: 0;
  transform: translateY(-6px) scale(0.98);
}
@media (prefers-reduced-motion: reduce) {
  .novo-item-enter-active,
  .novo-item-leave-active,
  .novo-item-cartao {
    transition: none;
  }
}
</style>
