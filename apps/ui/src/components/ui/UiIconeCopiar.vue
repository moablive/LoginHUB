<script setup lang="ts">
/**
 * Ícone dos botões de copiar: prancheta que vira ✓ verde com um "pulo" quando `feito` fica verdadeiro (01/12/2026:
 * os botões só trocavam o texto, sem animação nenhuma no celular e no PWA do desktop). Tamanho vem da classe (h-5 w-5).
 */
import { CheckIcon, ClipboardDocumentIcon } from '@heroicons/vue/24/outline';

defineProps<{ feito?: boolean }>();
</script>

<template>
  <span class="ic-copiar" :class="{ 'ic-copiar--feito': feito }" aria-hidden="true">
    <Transition name="ic-copiar" mode="out-in">
      <CheckIcon v-if="feito" key="ok" class="ic-copiar__svg text-success" />
      <ClipboardDocumentIcon v-else key="copiar" class="ic-copiar__svg" />
    </Transition>
  </span>
</template>

<style scoped>
.ic-copiar {
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.ic-copiar__svg {
  width: 100%;
  height: 100%;
  stroke-width: 2;
}
.ic-copiar-enter-active {
  animation: ic-copiar-pop 0.42s cubic-bezier(0.34, 1.56, 0.64, 1);
}
.ic-copiar-leave-active {
  transition: transform 0.12s ease-in, opacity 0.12s ease-in;
}
.ic-copiar-leave-to {
  transform: scale(0.6);
  opacity: 0;
}
@keyframes ic-copiar-pop {
  0% { transform: scale(0.3) rotate(-18deg); opacity: 0; }
  60% { transform: scale(1.3) rotate(6deg); opacity: 1; }
  100% { transform: scale(1) rotate(0); opacity: 1; }
}
@media (prefers-reduced-motion: reduce) {
  .ic-copiar-enter-active, .ic-copiar-leave-active { animation: none; transition: none; }
}
</style>
