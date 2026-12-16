<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { ChatBubbleLeftRightIcon, ComputerDesktopIcon, DevicePhoneMobileIcon, FingerPrintIcon, LinkIcon, LockClosedIcon, LockOpenIcon, ShieldCheckIcon } from '@heroicons/vue/24/outline';
import { aparelhoApi, vinculoApi, codigoApi } from '@loginhub/api-client';
import type { CodigoDeAcesso } from '@loginhub/api-client';
import type { AparelhosDoApp, ConviteCriado, TipoAparelho, User, VinculoDaConta } from '@loginhub/schema';
import UiSheet from '@/components/ui/UiSheet.vue';
import UiSection from '@/components/ui/UiSection.vue';
import UiButton from '@/components/ui/UiButton.vue';
import UiBadge from '@/components/ui/UiBadge.vue';
import UiAlert from '@/components/ui/UiAlert.vue';
import LiberacoesPanel from '@/components/seguranca/LiberacoesPanel.vue';

/**
 * Ficha de acesso de um membro (04/11/2026, pedido do dono): tocar no nome na
 * lista de usuários abre onde a pessoa está autenticada e o histórico dos
 * logins dela (entrou, recusado, saiu, liberado).
 *
 * Desde 05/11/2026 a conta de CPF tem DUAS vagas — 📱 celular e 💻 computador —
 * cada uma com o próprio Liberar. Conta de e-mail não fica presa: aparece o
 * último login.
 *
 * A ficha busca o registro SÓ desta pessoa (`?usuario=`), para o histórico
 * não depender do corte dos últimos eventos do app inteiro (parecer do Conselho).
 */
const props = defineProps<{ user: User | null; appId: string | undefined; app2fa: boolean; usaCodigo?: boolean }>();
const emit = defineEmits<{ fechar: []; recarregar: [] }>();

type Preso = AparelhosDoApp['presos'][number];

const dados = ref<AparelhosDoApp>({ presos: [], registro: [] });
const carregando = ref(false);
const erro = ref('');

async function carregar() {
  const u = props.user;
  if (!u || !props.appId) return;
  carregando.value = true;
  erro.value = '';
  try {
    dados.value = await aparelhoApi.getByAppId(props.appId, u.id);
  } catch {
    dados.value = { presos: [], registro: [] };
    erro.value = 'Não foi possível carregar os acessos desta pessoa.';
  } finally {
    carregando.value = false;
  }
}

// Código de artista (db/034): o admin vê, copia, reenvia por e-mail, troca e revoga.
const codigo = ref<CodigoDeAcesso | null>(null);
const codigoOcupado = ref(false);
const codigoMsg = ref('');
async function carregarCodigo() {
  const u = props.user;
  codigo.value = null;
  codigoMsg.value = '';
  if (!u || !props.usaCodigo) return;
  try { codigo.value = await codigoApi.doUsuario(u.id); } catch { codigoMsg.value = 'Não foi possível ler o código.'; }
}
async function acaoCodigo(fn: () => Promise<string>) {
  codigoOcupado.value = true;
  codigoMsg.value = '';
  try { codigoMsg.value = await fn(); await carregarCodigo(); emit('recarregar'); } catch { codigoMsg.value = 'Não foi possível concluir.'; } finally { codigoOcupado.value = false; }
}
const gerarCodigo = (enviar: boolean) => acaoCodigo(async () => {
  const r = await codigoApi.gerar(props.user!.id, enviar);
  return enviar ? (r.enviado ? 'Código novo gerado e enviado por e-mail.' : 'Código novo gerado, mas o e-mail não saiu.') : 'Código novo gerado.';
});
const enviarCodigo = () => acaoCodigo(async () => ((await codigoApi.enviar(props.user!.id)) ? 'Código enviado por e-mail.' : 'O e-mail não saiu.'));
const revogarCodigo = () => acaoCodigo(async () => ((await codigoApi.revogar(props.user!.id)) ? 'Código revogado.' : 'Não havia código ativo.'));
const copiarCodigo = () => { if (codigo.value) void navigator.clipboard?.writeText(codigo.value.codigo).then(() => { codigoMsg.value = 'Código copiado.'; }).catch(() => undefined); };

const VAGAS: { tipo: TipoAparelho; rotulo: string; icone: typeof DevicePhoneMobileIcon }[] = [
  { tipo: 'celular', rotulo: 'Celular', icone: DevicePhoneMobileIcon },
  // Segundo celular do motorista (30/11/2026, db/027): só aparece quando ocupado.
  { tipo: 'celular2', rotulo: 'Segundo celular', icone: DevicePhoneMobileIcon },
  { tipo: 'computador', rotulo: 'Computador', icone: ComputerDesktopIcon },
  // Bot do Telegram (24/11/2026, db/018): só aparece quando a pessoa entrou por ele.
  { tipo: 'telegram', rotulo: 'Telegram', icone: ChatBubbleLeftRightIcon },
  // "Meu cofre" do hub (24/11/2026, db/019): só aparece quando a pessoa entrou por lá.
  { tipo: 'cofre', rotulo: 'Cofre do LoginHUB', icone: LockClosedIcon },
];
const vaga = (tipo: TipoAparelho): Preso | null => dados.value.presos.find((p) => p.tipo === tipo && !p.liberadoId) ?? null;
// Aparelhos liberados por admin (db/032, 12/12/2026): sem vaga, quantos o admin quiser; cada um com o próprio Remover.
const liberados = computed(() => dados.value.presos.filter((p) => !!p.liberadoId));
// Celular e computador sempre (livre ou ocupada); Telegram só quando ocupada.
const vagasVisiveis = computed(() => VAGAS.filter((v) => (v.tipo !== 'telegram' && v.tipo !== 'cofre' && v.tipo !== 'celular2') || vaga(v.tipo)));
const historico = computed(() => dados.value.registro);
const ultimoLogin = computed(() => historico.value.find((r) => r.evento === 'entrou') ?? null);
const ehCpf = computed(() => /^\d{11}$/.test(props.user?.email ?? ''));

const ROTULO: Record<string, string> = { entrou: 'Entrou', recusado: 'Recusado', saiu: 'Saiu', liberado: 'Liberado' };
const TOM: Record<string, 'success' | 'danger' | 'neutro' | 'warning'> = { entrou: 'success', recusado: 'danger', saiu: 'neutro', liberado: 'warning' };

function quando(iso: string | null | undefined): string {
  if (!iso) return '';
  const d = new Date(iso);
  const min = Math.round((Date.now() - d.getTime()) / 60000);
  if (min < 1) return 'agora';
  if (min < 60) return `há ${min} min`;
  if (min < 1440) return `há ${Math.round(min / 60)} h`;
  return d.toLocaleString('pt-BR', { day: '2-digit', month: '2-digit', year: '2-digit', hour: '2-digit', minute: '2-digit' });
}
const dataHora = (iso: string) => new Date(iso).toLocaleString('pt-BR');

const aLiberar = ref<Preso | null>(null);
const liberando = ref(false);

// ---------------------------------------------------------------------------
// Vincular dispositivo (10/12/2026, db/030, o "iToken" da Sul): o link de uso único
// que troca o autenticador pela biometria do celular. O link aparece UMA vez, logo
// depois de gerado; fechar a ficha perde o link (basta gerar outro).
// ---------------------------------------------------------------------------
const vinculo = ref<VinculoDaConta | null>(null);
const conviteNovo = ref<ConviteCriado | null>(null);
const gerando = ref(false);
const copiado = ref(false);
const aDesvincular = ref<VinculoDaConta['aparelhos'][number] | null>(null);
const desvinculando = ref(false);
const podeCompartilhar = typeof navigator !== 'undefined' && typeof navigator.share === 'function';
const ROTULO_VAGA: Record<string, string> = { celular: 'Celular', celular2: 'Segundo celular' };

async function carregarVinculo() {
  const u = props.user;
  vinculo.value = null;
  if (!u || !ehCpf.value) return;
  try {
    vinculo.value = await vinculoApi.daConta(u.id);
  } catch {
    // App sem biometria (sem rpId) ou fora do escopo: a seção some.
    vinculo.value = null;
  }
}

async function gerarLink(vagaPedida: 'celular' | 'celular2') {
  const u = props.user;
  if (!u) return;
  gerando.value = true;
  erro.value = '';
  copiado.value = false;
  try {
    conviteNovo.value = await vinculoApi.criarConvite(u.id, vagaPedida);
    await carregarVinculo();
  } catch {
    erro.value = 'Não foi possível gerar o link de ativação.';
  } finally {
    gerando.value = false;
  }
}

async function copiarLink() {
  if (!conviteNovo.value) return;
  try {
    await navigator.clipboard.writeText(conviteNovo.value.url);
    copiado.value = true;
  } catch {
    erro.value = 'Não deu para copiar. Selecione o link e copie à mão.';
  }
}

async function compartilharLink() {
  const u = props.user;
  if (!conviteNovo.value || !u) return;
  const primeiro = (u.nome || '').trim().split(/\s+/)[0] || '';
  try {
    await navigator.share({
      title: 'Ativar acesso',
      text: `Olá${primeiro ? ', ' + primeiro : ''}! Abra este link no seu celular, digite o seu CPF e ative a biometria. Vale até ${dataHora(conviteNovo.value.expira_em)}, uma vez só.`,
      url: conviteNovo.value.url,
    });
  } catch {
    // Cancelado pela pessoa: nada a fazer.
  }
}

async function cancelarLink() {
  const u = props.user;
  if (!u) return;
  try {
    await vinculoApi.cancelarConvite(u.id);
    conviteNovo.value = null;
    await carregarVinculo();
  } catch {
    erro.value = 'Não foi possível cancelar o link.';
  }
}

async function desvincular() {
  const u = props.user;
  const a = aDesvincular.value;
  if (!u || !a) return;
  desvinculando.value = true;
  erro.value = '';
  try {
    await vinculoApi.desvincular(u.id, a.vaga);
    emit('recarregar');
    await Promise.all([carregar(), carregarVinculo()]);
  } catch {
    erro.value = 'Não foi possível tirar o aparelho.';
  } finally {
    desvinculando.value = false;
    aDesvincular.value = null;
  }
}

watch(
  () => props.user?.id,
  () => {
    dados.value = { presos: [], registro: [] };
    conviteNovo.value = null;
    copiado.value = false;
    void carregar();
    void carregarVinculo();
    void carregarCodigo();
  },
  { immediate: true },
);

async function liberar() {
  const p = aLiberar.value;
  if (!p) return;
  liberando.value = true;
  erro.value = '';
  try {
    await aparelhoApi.liberar(p.usuarioId, 'painel do hub', props.appId, p.tipo, p.liberadoId);
    emit('recarregar');
    await carregar();
  } catch {
    erro.value = 'Não foi possível liberar o aparelho.';
  } finally {
    liberando.value = false;
    aLiberar.value = null;
  }
}
</script>

<template>
  <UiSheet :aberto="!!user" :titulo="user?.nome || ''" :subtitulo="user?.email" largura="lg" @fechar="emit('fechar')">
    <div v-if="user" class="space-y-6">
      <p v-if="erro" role="alert" class="rounded-celula bg-danger/10 p-3 text-subhead text-danger">{{ erro }}</p>

      <UiSection v-if="usaCodigo && !ehCpf" titulo="Código de artista" lista>
        <div class="space-y-3 px-4 py-3">
          <template v-if="codigo">
            <p class="select-all break-all rounded-celula bg-fill-2 p-3 text-center font-mono text-title-3 font-semibold tracking-wider">{{ codigo.codigo }}</p>
            <p class="text-footnote text-label-2">
              {{ codigo.enviadoEm ? `Enviado por e-mail ${dataHora(codigo.enviadoEm)}` : 'Ainda não enviado por e-mail' }}
              · {{ codigo.primeiroUsoEm ? `usado pela 1ª vez ${dataHora(codigo.primeiroUsoEm)}` : `vale para o 1º uso até ${dataHora(codigo.expiraEm)}` }}
            </p>
            <div class="flex flex-wrap gap-2">
              <UiButton variante="filled" tamanho="small" @click="copiarCodigo">Copiar</UiButton>
              <UiButton variante="tinted" tamanho="small" :disabled="codigoOcupado" @click="enviarCodigo">Enviar por e-mail</UiButton>
              <UiButton variante="tinted" tamanho="small" :disabled="codigoOcupado" @click="gerarCodigo(true)">Gerar novo e enviar</UiButton>
              <UiButton variante="plain" tamanho="small" :disabled="codigoOcupado" @click="revogarCodigo">Revogar</UiButton>
            </div>
          </template>
          <template v-else>
            <p class="text-subhead text-label-2">Esta conta ainda não tem código de artista.</p>
            <div class="flex flex-wrap gap-2">
              <UiButton variante="filled" tamanho="small" :disabled="codigoOcupado" @click="gerarCodigo(false)">Gerar código</UiButton>
              <UiButton variante="tinted" tamanho="small" :disabled="codigoOcupado" @click="gerarCodigo(true)">Gerar e enviar por e-mail</UiButton>
            </div>
          </template>
          <p v-if="codigoMsg" class="text-footnote text-label-2" role="status">{{ codigoMsg }}</p>
        </div>
      </UiSection>

      <!-- Pedidos de liberação desta pessoa (código de artista): Liberar e Recusar, e Remover nos decididos. -->
      <LiberacoesPanel v-if="usaCodigo && !ehCpf" :app-id="appId" :usuario-id="user.id" />

      <UiSection v-if="ehCpf && vinculo" titulo="Celular vinculado (biometria)" lista>
        <div v-for="a in vinculo.aparelhos" :key="a.id" class="flex flex-wrap items-center gap-3 px-4 py-3">
          <FingerPrintIcon class="h-7 w-7 shrink-0 text-success" />
          <div class="min-w-0 flex-1">
            <p class="flex flex-wrap items-center gap-2 text-subhead font-medium">
              {{ a.nome }}
              <UiBadge tom="success">{{ ROTULO_VAGA[a.vaga] ?? a.vaga }}</UiBadge>
            </p>
            <p class="text-footnote text-label-2">
              Vinculado {{ a.criado_em ? dataHora(a.criado_em) : '' }}<template v-if="a.ultimo_uso"> · última biometria {{ quando(a.ultimo_uso) }}</template>
            </p>
          </div>
          <UiButton variante="tinted" tamanho="small" @click="aDesvincular = a">
            <LockOpenIcon class="h-4 w-4" />
            Tirar
          </UiButton>
        </div>
        <p v-if="!vinculo.aparelhos.length" class="px-4 py-3 text-subhead text-label-2">
          Nenhum celular vinculado.
          {{ vinculo.biometria_obrigatoria ? 'Esta conta só entra depois de vincular.' : 'Enquanto isso, entra com o autenticador.' }}
        </p>

        <div v-if="conviteNovo" class="space-y-2 px-4 py-3">
          <p class="text-subhead font-medium">Link de ativação ({{ ROTULO_VAGA[conviteNovo.vaga] }})</p>
          <p class="break-all rounded-celula bg-fill-2 p-3 font-mono text-footnote select-all">{{ conviteNovo.url }}</p>
          <p class="text-footnote text-label-2">Vale uma vez, até {{ dataHora(conviteNovo.expira_em) }}. Ele só aparece agora: copie ou envie antes de fechar.</p>
          <div class="flex flex-wrap gap-2">
            <UiButton variante="filled" tamanho="small" @click="copiarLink">{{ copiado ? 'Copiado' : 'Copiar link' }}</UiButton>
            <UiButton v-if="podeCompartilhar" variante="tinted" tamanho="small" @click="compartilharLink">Enviar…</UiButton>
            <UiButton variante="plain" tamanho="small" @click="cancelarLink">Cancelar link</UiButton>
          </div>
        </div>
        <div v-else-if="vinculo.convite" class="flex flex-wrap items-center gap-3 px-4 py-3">
          <LinkIcon class="h-6 w-6 shrink-0 text-label-2" />
          <p class="min-w-0 flex-1 text-footnote text-label-2">
            Link aberto ({{ ROTULO_VAGA[vinculo.convite.vaga] }}) gerado {{ quando(vinculo.convite.criado_em) }}<template v-if="vinculo.convite.criado_por"> por {{ vinculo.convite.criado_por }}</template>,
            vale até {{ dataHora(vinculo.convite.expira_em) }}. Gerar outro cancela este.
          </p>
          <UiButton variante="plain" tamanho="small" @click="cancelarLink">Cancelar</UiButton>
        </div>

        <div class="flex flex-wrap gap-2 px-4 py-3">
          <UiButton variante="filled" tamanho="small" :carregando="gerando" @click="gerarLink('celular')">
            <FingerPrintIcon class="h-4 w-4" />
            Vincular dispositivo
          </UiButton>
          <UiButton v-if="vinculo.dois_celulares" variante="tinted" tamanho="small" :carregando="gerando" @click="gerarLink('celular2')">
            Vincular segundo celular
          </UiButton>
        </div>
        <p class="px-4 pb-3 text-footnote text-label-2">
          A pessoa abre o link no celular, digita o CPF e ativa a biometria. Esse celular passa a ser a chave da conta: entra
          pela digital ou rosto e aprova o computador pelo QR. Um link novo troca o celular vinculado.
        </p>
      </UiSection>

      <UiSection v-if="(ehCpf || usaCodigo) && liberados.length" :titulo="`Aparelhos liberados (${liberados.length})`" lista>
        <div v-for="p in liberados" :key="p.liberadoId" class="flex flex-wrap items-center gap-3 px-4 py-3">
          <component :is="p.tipo === 'computador' ? ComputerDesktopIcon : p.tipo === 'telegram' ? ChatBubbleLeftRightIcon : DevicePhoneMobileIcon" class="h-7 w-7 shrink-0 text-success" />
          <div class="min-w-0 flex-1">
            <p class="flex flex-wrap items-center gap-2 text-subhead font-medium">
              {{ p.aparelhoNome || 'aparelho sem nome' }}
              <UiBadge tom="success">Liberado</UiBadge>
            </p>
            <p class="text-footnote text-label-2">
              {{ p.tipo === 'computador' ? 'Computador' : p.tipo === 'telegram' ? 'Telegram' : 'Celular' }}<template v-if="p.ip"> · IP <span class="font-mono">{{ p.ip }}</span></template>
              · liberado {{ dataHora(p.desde) }}<template v-if="p.liberadoPor"> por {{ p.liberadoPor }}</template> · último acesso {{ quando(p.ultimoAcesso) }}
            </p>
          </div>
          <UiButton variante="plain" tamanho="small" :carregando="liberando && aLiberar?.liberadoId === p.liberadoId" @click="aLiberar = p">
            <LockOpenIcon class="h-4 w-4 text-danger" />
            <span class="text-danger">Remover</span>
          </UiButton>
        </div>
        <p class="px-4 py-3 text-footnote text-label-2">
          O celular liberado entra pela biometria; o computador, pelo aplicativo instalado; o Telegram, com CPF + senha. Nenhum pede código. Sair do app não tira o aparelho daqui; Remover tira e a sessão dele cai em até 1 minuto.
        </p>
      </UiSection>

      <UiSection titulo="Onde está autenticado" lista>
        <!-- Conta de CPF: as duas vagas -->
        <template v-if="ehCpf">
          <div v-for="v in vagasVisiveis" :key="v.tipo" class="flex flex-wrap items-center gap-3 px-4 py-3">
            <component :is="v.icone" class="h-7 w-7 shrink-0" :class="vaga(v.tipo) && !vaga(v.tipo)!.expirado ? 'text-success' : 'text-label-3'" />
            <div class="min-w-0 flex-1">
              <template v-if="vaga(v.tipo)">
                <p class="flex flex-wrap items-center gap-2 text-subhead font-medium">
                  {{ vaga(v.tipo)!.aparelhoNome || 'aparelho sem nome' }}
                  <UiBadge v-if="vaga(v.tipo)!.expirado" tom="warning">Parado há mais de 12 h</UiBadge>
                  <UiBadge v-else tom="success">Conectado</UiBadge>
                </p>
                <p class="text-footnote text-label-2">
                  {{ v.rotulo }}<template v-if="vaga(v.tipo)!.ip"> · IP <span class="font-mono">{{ vaga(v.tipo)!.ip }}</span></template>
                  · desde {{ dataHora(vaga(v.tipo)!.desde) }} · último acesso {{ quando(vaga(v.tipo)!.ultimoAcesso) }}
                </p>
                <p v-if="vaga(v.tipo)!.expirado" class="mt-1 text-footnote text-label-2">
                  O próximo login de outro computador assume a vaga sozinho.
                </p>
              </template>
              <template v-else>
                <p class="text-subhead text-label-2">{{ v.rotulo }}: vaga livre</p>
                <p class="text-footnote text-label-2">
                  {{ carregando ? 'Carregando…' : `O próximo login completo num ${v.rotulo.toLowerCase()} ocupa esta vaga.` }}
                </p>
              </template>
            </div>
            <UiButton
              v-if="vaga(v.tipo)"
              variante="tinted"
              tamanho="small"
              :carregando="liberando && aLiberar?.tipo === v.tipo"
              @click="aLiberar = vaga(v.tipo)"
            >
              <LockOpenIcon class="h-4 w-4" />
              Liberar
            </UiButton>
          </div>
          <p class="px-4 py-3 text-footnote text-label-2">
            Um celular e um computador por CPF. O computador pode ser compartilhado: quando outra pessoa entra nele, a vaga de
            quem estava antes é solta. Computador parado há mais de 12 h também libera a vaga.
          </p>
        </template>

        <!-- Conta de e-mail: não fica presa, aparece o último login -->
        <div v-else class="flex items-start gap-3 px-4 py-3">
          <DevicePhoneMobileIcon class="mt-0.5 h-7 w-7 shrink-0 text-label-2" />
          <div class="min-w-0 flex-1">
            <template v-if="ultimoLogin">
              <p class="text-subhead font-medium">{{ ultimoLogin.aparelhoNome || 'aparelho sem nome' }}</p>
              <p class="text-footnote text-label-2">
                Último login {{ quando(ultimoLogin.criadoEm) }}<template v-if="ultimoLogin.ip"> · IP <span class="font-mono">{{ ultimoLogin.ip }}</span></template>
              </p>
            </template>
            <p v-else-if="carregando" class="text-subhead text-label-2">Carregando…</p>
            <p v-else class="text-subhead text-label-2">Sem login no registro (o registro começou em 04/11/2026 e guarda 6 meses).</p>
            <p class="mt-1 text-footnote text-label-2">Conta de e-mail: entra em mais de um aparelho, por isso não fica presa — aqui aparece o último login.</p>
          </div>
        </div>

        <div class="flex items-center gap-2 px-4 py-3 text-footnote text-label-2">
          <ShieldCheckIcon class="h-4 w-4 shrink-0" />
          <template v-if="!app2fa">2FA não se aplica a este aplicativo.</template>
          <template v-else-if="user.dois_fatores?.ativo">2FA ativo.</template>
          <template v-else>2FA pendente: configura no próximo login.</template>
        </div>
      </UiSection>

      <UiSection :titulo="`Histórico de logins (${historico.length})`" lista>
        <p v-if="!historico.length" class="px-4 py-3 text-subhead text-label-2">
          {{ carregando ? 'Carregando…' : 'Sem eventos no registro (começou em 04/11/2026 e guarda 6 meses).' }}
        </p>
        <p v-else-if="historico.length >= 200" class="px-4 py-2 text-footnote text-label-2">Mostrando os 200 eventos mais recentes.</p>
        <div v-for="r in historico" :key="r.id" class="flex min-h-toque flex-wrap items-center gap-2 px-4 py-2 text-footnote text-label-2">
          <UiBadge :tom="TOM[r.evento] ?? 'neutro'">{{ ROTULO[r.evento] ?? r.evento }}</UiBadge>
          <ComputerDesktopIcon v-if="r.tipo === 'computador'" class="h-4 w-4" />
          <DevicePhoneMobileIcon v-else-if="r.tipo === 'celular'" class="h-4 w-4" />
          <ChatBubbleLeftRightIcon v-else-if="r.tipo === 'telegram'" class="h-4 w-4" />
          <LockClosedIcon v-else-if="r.tipo === 'cofre'" class="h-4 w-4" />
          <span class="text-label">{{ r.aparelhoNome || 'aparelho sem nome' }}</span>
          <span v-if="r.ip" class="font-mono">{{ r.ip }}</span>
          <span v-if="r.detalhe">— {{ r.detalhe }}</span>
          <span class="ml-auto" :title="dataHora(r.criadoEm)">{{ quando(r.criadoEm) }}</span>
        </div>
      </UiSection>
    </div>
  </UiSheet>

  <UiAlert
    :aberto="!!aLiberar"
    tom="warning"
    :icone="LockOpenIcon"
    :titulo="user && aLiberar ? (aLiberar.liberadoId ? `Remover “${aLiberar.aparelhoNome || 'aparelho sem nome'}” de ${user.nome}?` : `Liberar o ${aLiberar.tipo} de ${user.nome}?`) : ''"
    :mensagem="
      aLiberar
        ? aLiberar.liberadoId
          ? 'O aparelho sai da lista de liberados e a sessão dele cai em até 1 minuto. Para entrar de novo, ele pede liberação outra vez.'
          : `A vaga de ${aLiberar.tipo} sai de “${aLiberar.aparelhoNome || 'aparelho sem nome'}” e a sessão dele cai em até 1 minuto. A outra vaga não muda.`
        : ''
    "
    :confirmar="aLiberar?.liberadoId ? 'Remover' : 'Liberar'"
    :carregando="liberando"
    texto-carregando="Liberando…"
    @fechar="aLiberar = null"
    @confirmar="liberar"
  />

  <UiAlert
    :aberto="!!aDesvincular"
    tom="warning"
    :icone="LockOpenIcon"
    :titulo="user && aDesvincular ? `Tirar o celular vinculado de ${user.nome}?` : ''"
    :mensagem="
      aDesvincular
        ? `“${aDesvincular.nome}” perde a biometria e a vaga na hora. Para entrar de novo, a pessoa precisa de um link novo.`
        : ''
    "
    confirmar="Tirar"
    :carregando="desvinculando"
    texto-carregando="Tirando…"
    @fechar="aDesvincular = null"
    @confirmar="desvincular"
  />
</template>
