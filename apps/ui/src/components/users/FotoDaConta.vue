<script setup lang="ts">
/**
 * Foto da conta (12/12/2026, pedido do dono da Sul Alimentos: "no LoginHUB precisa ter a opção de adicionar a foto
 * igual o RH tem"). A foto é a do cadastro do app (RH da Sul), pelo CPF: o hub só mostra e troca (FotoService).
 *
 * Sem `editavel`, é só o avatar (foto ou a inicial). Com `editavel`, ganha Trocar foto / Remover, como o
 * AvatarPicker do RH: a imagem é recortada em quadrado de 160 px e vira WebP (uns 4 KB) antes de sair daqui.
 */
import { ref } from 'vue';
import { CameraIcon, TrashIcon } from '@heroicons/vue/24/outline';
import UiButton from '@/components/ui/UiButton.vue';

const props = withDefaults(defineProps<{ nome: string; src?: string | null; tamanho?: number; editavel?: boolean; ocupado?: boolean }>(), {
  src: null,
  tamanho: 40,
  editavel: false,
  ocupado: false,
});
const emit = defineEmits<{ (e: 'trocar', foto: string | null): void; (e: 'erro', mensagem: string): void }>();

const LADO = 160;
const input = ref<HTMLInputElement | null>(null);
const preparando = ref(false);
const quebrada = ref(false);

function quadrado(arquivo: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(arquivo);
    const img = new Image();
    img.onload = () => {
      URL.revokeObjectURL(url);
      const canvas = document.createElement('canvas');
      canvas.width = LADO;
      canvas.height = LADO;
      const ctx = canvas.getContext('2d');
      if (!ctx) return reject(new Error('Não foi possível processar a imagem neste navegador.'));
      const lado = Math.min(img.width, img.height);
      ctx.drawImage(img, (img.width - lado) / 2, (img.height - lado) / 2, lado, lado, 0, 0, LADO, LADO);
      const webp = canvas.toDataURL('image/webp', 0.8);
      resolve(webp.startsWith('data:image/webp') ? webp : canvas.toDataURL('image/jpeg', 0.8));
    };
    img.onerror = () => {
      URL.revokeObjectURL(url);
      reject(new Error('Arquivo de imagem inválido ou corrompido.'));
    };
    img.src = url;
  });
}

async function escolheu(ev: Event) {
  const alvo = ev.target as HTMLInputElement;
  const arquivo = alvo.files?.[0];
  alvo.value = '';
  if (!arquivo) return;
  if (!arquivo.type.startsWith('image/')) return emit('erro', 'Escolha um arquivo de imagem (JPG, PNG ou WebP).');
  preparando.value = true;
  try {
    emit('trocar', await quadrado(arquivo));
  } catch (e) {
    emit('erro', (e as Error).message || 'Não foi possível ler essa imagem.');
  } finally {
    preparando.value = false;
  }
}

const inicial = () => (props.nome.trim().charAt(0) || '?').toUpperCase();
</script>

<template>
  <div :class="editavel ? 'flex items-center gap-4' : 'contents'">
    <span
      class="relative flex shrink-0 items-center justify-center overflow-hidden rounded-full bg-fill font-semibold text-label-2"
      :style="{ width: `${tamanho}px`, height: `${tamanho}px`, fontSize: `${Math.round(tamanho * 0.4)}px` }"
    >
      <img v-if="src && !quebrada" :src="src" :alt="`Foto de ${nome}`" class="h-full w-full object-cover" loading="lazy" @error="quebrada = true" />
      <template v-else>{{ inicial() }}</template>
      <span v-if="preparando || ocupado" class="absolute inset-0 flex items-center justify-center bg-black/40">
        <span class="h-5 w-5 animate-spin rounded-full border-2 border-white/40 border-t-white" />
      </span>
    </span>
    <div v-if="editavel" class="flex min-w-0 flex-col gap-1.5">
      <input ref="input" type="file" accept="image/*" class="hidden" :disabled="preparando || ocupado" @change="escolheu" />
      <div class="flex flex-wrap items-center gap-2">
        <UiButton variante="tinted" tamanho="small" :disabled="preparando || ocupado" @click="input?.click()">
          <CameraIcon class="h-4 w-4" /> {{ src ? 'Trocar foto' : 'Adicionar foto' }}
        </UiButton>
        <UiButton v-if="src" variante="plain" tamanho="small" :disabled="preparando || ocupado" @click="emit('trocar', null)">
          <TrashIcon class="h-4 w-4 text-danger" /> <span class="text-danger">Remover</span>
        </UiButton>
      </div>
      <p class="text-footnote text-label-2">A mesma foto do RH: trocar aqui troca lá também.</p>
    </div>
  </div>
</template>
