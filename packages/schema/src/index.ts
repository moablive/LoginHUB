import { createHash } from 'crypto';
import { pgTable, serial, varchar, integer, timestamp, boolean, text, unique, primaryKey } from 'drizzle-orm/pg-core';

// ==========================================
// USER MODELS
// ==========================================
// `operador` entrou em 17/09/2026 para o Sul Alimentos (estoque e tabelas,
// sem financeiro nem emissão). Os níveis são globais — todo app o vê no
// seletor; app que não o trata cai no comportamento de `user`.
export type UserRole = 'master' | 'admin' | 'operador' | 'user' | 'suporte';

export interface User {
    id: string;
    nome: string;
    email: string;
    role: UserRole | string;
    app_id?: string | null; 
    app_nome?: string;
    status?: 'ativo' | 'inativo' | 'bloqueado' | string;
    telefone?: string | null;   
    ultimo_login?: Date | string | null;
    last_login?: string | null;
    created_at?: Date;
    senha_hash?: string;
    nivel_acesso_id?: string;
    /**
     * Estado do segundo fator, para o painel do master responder "quem ainda
     * nao enrolou?" sem uma consulta por linha.
     */
    dois_fatores?: { ativo: boolean; obrigatorio: boolean };
}

export interface CreateUserDTO {
    app_id: string; 
    nome: string;
    email: string;
    password?: string; 
    role?: UserRole | string;    
    telefone?: string | null; 
    emailHtml?: string;
}

export interface UpdateUserDTO {
    nome: string;
    email: string;
    telefone?: string | undefined;
    password?: string | undefined;
    role?: UserRole | string; 
    status?: 'ativo' | 'inativo' | 'bloqueado' | string;
}

// ==========================================
// AUTH MODELS
// ==========================================
export interface LoginInputDTO {
    email: string;
    password: string;
    /**
     * ID do aplicativo (tenant) ao qual o usuário pertence. Opcional.
     * - Se informado: o login busca apenas usuários daquele app específico.
     * - Se omitido E o e-mail existir em mais de um app: o backend responde
     *   com erro `AMBIGUOUS_EMAIL` + lista `availableApps` para o cliente
     *   escolher qual app está tentando logar.
     */
    app_id?: string | undefined;
    /**
     * Login no painel do hub como admin de organização (db/012). Com `true`, o
     * `app_id` passa a ser o do app "LoginHUB · Painel", seja qual for o enviado.
     */
    painel?: boolean | undefined;
    /**
     * Aparelho de onde vem o login (04/11/2026, Sul Alimentos). Conta de CPF
     * só fica logada em um aparelho: o app gera um id, guarda no navegador e
     * manda junto com um nome legível. Sem id, conta de CPF não entra.
     */
    aparelho_id?: string | undefined;
    aparelho_nome?: string | undefined;
    /**
     * Chave de aparelho confiável (24/11/2026, db/021): o hub a entrega no login
     * completo (com 2FA) de conta de CPF de app com `aparelho_confiavel`, e o app a
     * devolve nos logins seguintes daquele aparelho para entrar só com CPF + CPF.
     */
    aparelho_confianca?: string | undefined;
    /**
     * Login feito pela tela "Meu cofre" do próprio hub (24/11/2026, db/019). Só vale
     * junto do cabeçalho Origin do hub: aí a conta de CPF ocupa a vaga `cofre`.
     */
    cofre?: boolean | undefined;
    /** Login feito dentro do app instalado (db/033): 'desktop' (Tauri) ou 'android'. Navegador não manda. */
    aparelho_app?: string | undefined;
    /** O celular liberado perdeu a biometria (db/033): abre um pedido novo em vez de responder USE_BIOMETRIA. */
    refazer_biometria?: boolean | undefined;
}

/** Aparelho de um login, já limpo (ver `AparelhoService.normalizar`). */
/** Vaga do aparelho (05/11/2026): cada conta de CPF tem um celular e um computador. */
// 24/11/2026: + 'telegram', a vaga do bot do Telegram — só com a chave do bot (db/018).
// 24/11/2026: + 'cofre', a vaga da tela "Meu cofre" do hub — só com o Origin do próprio hub (db/019).
// 30/11/2026: + 'celular2', o segundo celular — só para o nível motorista (db/027).
export type TipoAparelho = 'celular' | 'celular2' | 'computador' | 'telegram' | 'cofre';

export interface AparelhoDoLogin {
    id: string | null;
    nome: string | null;
    /** Decidido pelo hub a partir do navegador (User-Agent / Sec-CH-UA-Mobile). */
    tipo: TipoAparelho;
    ip: string | null;
}

export interface AvailableAppSummary {
    id: string;
    nome: string;
    logo?: string | null;
}

export interface AmbiguousLoginResponse {
    error: 'AMBIGUOUS_EMAIL';
    message: string;
    availableApps: AvailableAppSummary[];
}

export interface LoginResponse {
    token: string;
    expiresIn?: number;
    /** Chave de aparelho confiável (db/021), só no login completo de conta de CPF de app com `aparelho_confiavel`. */
    aparelho_confianca?: string;
    usuario: User;
    app?: {
        id: string;
        nome: string;
        status: string;
    };
}

export interface LoginResponseDTO {
    token: string;
    expiresIn: number;
    /**
     * Chave de aparelho confiável (db/021): só no login completo de conta de CPF de
     * app com `aparelho_confiavel`. O app guarda no navegador e manda como
     * `aparelho_confianca` nos próximos logins deste aparelho.
     */
    aparelho_confianca?: string;
    /**
     * Celular liberado que ainda não tem biometria (db/033): a tela cadastra a passkey em
     * `/auth/aparelho/biometria/*` antes de entrar. Ausente = nada a cadastrar.
     */
    aparelho_biometria?: 'cadastrar';
    usuario: {
        id: string;
        nome: string;
        email: string;
        role: string;
    };
    app: {
        id: string;
        nome: string;
        status: string;
    };
}

export interface JWTPayload {
    sub: string;
    email: string;
    app_id: string;
    role: string;
    iat?: number;
    exp?: number;
    /** Só na sessão master. Ver `masterKeyFingerprint`. */
    mk?: string;
    /**
     * Id do aparelho preso à conta de CPF (`usuarios_aparelho`). O refresh
     * confere: aparelho liberado ou trocado → `SESSAO_REVOGADA`.
     */
    apa?: string;
}

/** E-mail do login master. Não existe em `usuarios` — é conta do .env. */
export const MASTER_LOGIN_EMAIL = 'master@infra.local';

/** `sub` do JWT master. Não é id de usuário: não há linha para o master. */
export const MASTER_SUB = '0';

/**
 * Impressão digital da MASTER_API_KEY, gravada na claim `mk` da sessão master.
 *
 * O master é a única conta sem linha em `usuarios`, logo sem
 * `sessoes_validas_desde` para servir de piso — sem isto, uma sessão emitida
 * antes de trocar a chave continuaria valendo depois dela, e a rotação não
 * derrubaria ninguém. Mesma ideia do fingerprint do `senha_hash` que faz o
 * magic link morrer sozinho quando a senha muda.
 *
 * Mora aqui, e não em cada pacote, porque quem assina (`services`) e quem
 * confere (`middlewares`) têm de calcular exatamente a mesma coisa: duas cópias
 * que divirjam derrubam todas as sessões master de uma vez.
 */
export const masterKeyFingerprint = (masterKey: string): string =>
    createHash('sha256').update(masterKey).digest('hex').slice(0, 16);

/** A chave mestra configurada no ambiente, com o nome legado como fallback. */
export const masterKeyDoAmbiente = (): string | undefined =>
    process.env.MASTER_API_KEY || process.env.MASTER_KEY;

/**
 * Resposta do `/auth/setup-password`.
 *
 * Devolve uma sessão de verdade para a página emendar direto no enrolamento de
 * 2FA sem pedir login de novo. Não é concessão de segurança: quem acabou de usar
 * o magic link já controla a conta naquele instante.
 */
export interface SetupPasswordResponse {
    message: string;
    /**
     * Credencial para o passo imediatamente seguinte:
     *
     *   - sessao de 24h, quando a conta nao tem pendencia de 2FA;
     *   - passe de enrolamento de 10 min (`action: '2fa-setup'`), quando o 2FA
     *     e exigido e ainda nao foi configurado.
     *
     * Ausente quando a conta JA tem 2FA ativo: definir a senha nao substitui o
     * segundo fator, entao o que vale nesse caso e o `challengeToken`.
     */
    token?: string;
    expiresIn: number;
    /** `true` quando o convite exigiu 2FA e o enrolamento ainda falta. */
    require2FASetup: boolean;
    /**
     * Conta com 2FA ja ativo (tipicamente um reset de senha).
     *
     * A senha nova sozinha nao abre sessao — senao o reset seria um caminho
     * lateral para pular o segundo fator. O cliente troca o `challengeToken`
     * por sessao em `/auth/2fa/verify`, exatamente como faria vindo do login.
     */
    requires2FA?: true;
    challengeToken?: string;
    methods?: Array<'totp' | 'backup' | 'email' | 'qr' | 'liberacao'>;
}

// ==========================================
// 2FA MODELS
// ==========================================

/**
 * Resposta do login quando a conta tem 2FA ativo.
 *
 * O JWT definitivo NÃO é emitido aqui. O cliente recebe um `challengeToken` de
 * vida curta que só serve para a segunda etapa (`/auth/2fa/verify`).
 *
 * ⚠️ Contrato: apps clientes que não conhecem 2FA vão ler `token` como
 * `undefined`. Por isso a ativação é recusada para usuário de app não
 * preparado — ver `TwoFactorService.assertTenantPronto`.
 */
export interface TwoFactorChallengeResponse {
    requires2FA: true;
    challengeToken: string;
    /** Segundos de validade do `challengeToken`. */
    expiresIn: number;
    /** Métodos aceitos nesta etapa. */
    methods: Array<'totp' | 'backup' | 'email' | 'qr' | 'liberacao'>;
    /**
     * Só com `methods: ['qr']` (db/030): o computador mostra o QR (`url`) e o
     * `numero`; o celular vinculado aprova com a biometria. O computador pergunta
     * em `/auth/qr/estado` até virar sessão.
     */
    qr?: { url: string; numero: number; expiresIn: number };
    /**
     * Só com `methods: ['liberacao']` (db/031): o celular espera um admin liberar o
     * aparelho no painel do hub, perguntando em `/auth/qr/estado` (202 enquanto
     * espera). `expiresIn` é o prazo do pedido, não o do `challengeToken`.
     */
    liberacao?: { id: string; expiresIn: number };
}

/**
 * Login de conta com 2FA obrigatório e enrolamento pendente.
 *
 * Acontece quando alguém abandona o convite no meio: a senha já existe, a
 * exigência também, mas não há segundo fator. Em vez de barrar sem saída, o
 * backend devolve uma sessão curta que só serve para concluir o enrolamento.
 */
export interface TwoFactorSetupRequiredResponse {
    require2FASetup: true;
    setupToken: string;
    expiresIn: number;
}

export interface TwoFactorSetupResponse {
    /** Secret em Base32 (RFC 4648, sem padding) para digitação manual. */
    secret: string;
    /** URI `otpauth://` — o cliente renderiza o QR Code a partir dela. */
    otpauthUri: string;
    /** Conta mostrada no app autenticador, embaixo do emissor (o e-mail). */
    label: string;
    /**
     * Nome do app — título da entrada no Google Authenticator. A tela de
     * cadastro manda procurar por ele, então tem que bater com o celular.
     */
    issuer: string;
    /**
     * Logo do app (data URL), para o QR sair com a marca no meio. Opcional:
     * serve à tela do próprio hub, que atende todos os apps; o app cliente já
     * tem o seu logo e pode ignorar o campo.
     */
    appLogo?: string | null;
}

export interface TwoFactorActivationResponse {
    ativo: true;
    /** Códigos de recuperação em texto puro — exibidos UMA única vez. */
    backupCodes: string[];
    /** `true` se as demais sessões do usuário foram invalidadas. */
    sessoesAnterioresInvalidadas: boolean;
    /**
     * Sessão nova, emitida DEPOIS do corte.
     *
     * Sem ela o cliente ficaria sem sessão válida no exato momento em que
     * termina o enrolamento — e no convite isso obrigaria a digitar um segundo
     * código em seguida, que a proteção de replay recusaria se caísse na mesma
     * janela de 30s.
     */
    token: string;
    expiresIn: number;
}

export interface TwoFactorStatus {
    ativo: boolean;
    /** O convite exigiu 2FA: sem enrolamento a conta não abre sessão. */
    obrigatorio?: boolean;
    confirmadoEm?: string | null;
    /** Quantos códigos de recuperação ainda não foram usados. */
    backupCodesRestantes: number;
    /** 27/11/2026: o app autenticador está ativo e a própria pessoa pode desligá-lo (não é exigência do convite). */
    podeDesativar?: boolean;
    /** Segundo fator em uso: o código enviado ao e-mail ('email') ou o app autenticador ('app'). */
    metodo?: 'email' | 'app';
    /** Conta de CPF (sem e-mail): o código do e-mail não existe, o app é o único caminho. */
    contaDeCpf?: boolean;
}

// ==========================================
// APP MODELS
// ==========================================
export interface App {
    id: string;
    nome: string;
    documento: string;
    email: string;
    telefone?: string;
    logo?: string | null;
    bot_url?: string | null;
    platform_url?: string | null;
    dominio?: string;
    /**
     * `false` = o hub so EMITE CONVITE para este app; as contas dele nao
     * autenticam aqui e nao enrolam 2FA. O painel mostra um aviso e troca a
     * coluna "2FA" por "nao se aplica". Ver db/004_apps_sem_login_hub.sql.
     */
    usaLoginHub?: boolean;
    /**
     * Grupo do painel (ver db/005_categorias_ordem.sql). `null` = "Sem
     * categoria", que a lista mostra por último. `categoria_nome` vem junto
     * para a tela não precisar cruzar com /admin/categorias.
     */
    /** Usuários do app podem ter cofre de senhas próprio (db/014). */
    cofreLiberado?: boolean;
    categoria_id?: number | null;
    categoria_nome?: string | null;
    /** Posição dentro da categoria (1..n). Só muda por /admin/apps/:id/mover. */
    ordem?: number;
    status: 'ativo' | 'inativo' | 'bloqueado' | 'ativa' | 'inativa' | 'bloqueada';
    data_cadastro?: string | Date;
    created_at?: Date;
    updated_at?: Date;
    total_usuarios?: number;
}

export interface CreateAppDTO {
    nome: string;
    documento: string;
    email: string;
    telefone?: string;
    logo?: string;
    bot_url?: string;
    platform_url?: string;
    categoria_id?: number | null;
    password?: string;
    admin_nome?: string;
    admin_email?: string;
    admin_telefone?: string;
    emailHtml?: string;
}

export interface UpdateAppDTO {
    nome: string;
    email: string;
    documento: string;
    telefone?: string | undefined;
    logo?: string | null | undefined;
    bot_url?: string | null | undefined;
    platform_url?: string | null | undefined;
    /** `null` tira o app da categoria; `undefined` não mexe. */
    categoria_id?: number | null | undefined;
    /** Liga/desliga o cofre de senhas para os usuários do app (db/014). */
    cofre_liberado?: boolean | undefined;
}

/** Direção de um movimento na lista: troca de lugar com o vizinho. */
export type DirecaoMovimento = 'cima' | 'baixo';

// ==========================================
// CATEGORIA MODELS
// ==========================================
/** Grupo de apps do painel. Ver db/005_categorias_ordem.sql. */
export interface Categoria {
    id: number;
    nome: string;
    ordem: number;
    criado_em?: string | Date | null;
    /** Quantos apps estão no grupo — o painel usa para avisar antes de apagar. */
    total_apps?: number;
    /** Quantos admins de organização cuidam do grupo (db/012) — o selo do botão "Admins". */
    total_admins?: number;
    /** Nomes dos admins de organização do grupo, na ordem em que entraram. */
    admins_nomes?: string[];
}

export interface CreateCategoriaDTO {
    nome: string;
}

export interface UpdateCategoriaDTO {
    nome: string;
}

export interface CreateAppResponse {
    appId: string;
    nome?: string;
    documento?: string;
    email?: string;
    adminEmail?: string;
    message: string;
}

export interface AppSummaryDTO {
    id: string;
    nome: string;
    documento: string;
    email: string;
    status: string;
    total_usuarios?: number;
}

// ==========================================
// UI MODELS
// ==========================================
export interface StatusModalProps {
  isOpen: boolean;
  onClose: () => void;
  onConfirm: () => void;
  isBlocking: boolean;
  entityName?: string; 
}

// ==========================================
// ERROR MODELS
// ==========================================
export interface DbError extends Error {
    code?: string;
}

// ==========================================
// API CLIENT MODELS
// ==========================================
export interface ApiErrorResponse {
  error?: string;
  message?: string;
  statusCode?: number;
}

export interface ApiResponse<T = unknown> {
  success: boolean;
  message?: string;
  data?: T;
}

export interface AuthResult {
  /** Para onde navegar quando a sessão já está aberta. */
  redirect: string;
  /**
   * `true` quando o login parou na primeira etapa e o segundo fator é exigido.
   * Nesse caso NÃO há token salvo: use `challengeToken` em `twoFactorApi.verify`.
   */
  requires2FA?: boolean;
  challengeToken?: string;
  /** Segundos de validade do `challengeToken`. */
  challengeExpiresIn?: number;
  methods?: Array<'totp' | 'backup' | 'email' | 'qr' | 'liberacao'>;
  /** Enrolamento de 2FA pendente e obrigatório: conclua antes de seguir. */
  require2FASetup?: boolean;
}

export interface SuperAdminSession {
  isMaster: boolean;
  timestamp: number;
}

// ==========================================
// DATABASE SCHEMA (Drizzle)
// ==========================================
export const niveisAcesso = pgTable('niveis_acesso', {
    id: serial('id').primaryKey(),
    nome: varchar('nome', { length: 50 }).notNull().unique(),
});

/**
 * Grupos do painel. `ordem` é a posição do grupo na tela; os apps de cada
 * grupo têm a própria `ordem` em `aplicativos`. Ver db/005_categorias_ordem.sql.
 */
export const categorias = pgTable('categorias', {
    id: serial('id').primaryKey(),
    nome: varchar('nome', { length: 100 }).notNull().unique(),
    ordem: integer('ordem').notNull().default(0),
    criadoEm: timestamp('criado_em').defaultNow(),
});

export const aplicativos = pgTable('aplicativos', {
    id: serial('id').primaryKey(),
    nome: varchar('nome', { length: 255 }).notNull(),
    documento: varchar('documento', { length: 20 }),
    email: varchar('email', { length: 255 }),
    telefone: varchar('telefone', { length: 20 }),
    logo: text('logo'),
    botUrl: varchar('bot_url', { length: 500 }),
    platformUrl: varchar('platform_url', { length: 500 }),
    status: varchar('status', { length: 20 }).default('ativo'),
    // FALSE = o hub so EMITE CONVITE para este app; as contas dele nao
    // autenticam aqui. O Cofre e o caso: o magic link autoriza a criacao do
    // cofre, e dali em diante quem autentica e a senha mestra, que e a chave de
    // criptografia e o hub nunca ve. Ver db/004_apps_sem_login_hub.sql.
    usaLoginHub: boolean('usa_login_hub').notNull().default(true),
    // Domínio (rpId) das passkeys do app; NULL = sem login por biometria.
    // Ver db/010_passkeys.sql e packages/services/src/PasskeyService.ts.
    webauthnRpId: varchar('webauthn_rp_id', { length: 255 }),
    // TRUE só no app "LoginHUB · Painel": as contas dele são os admins de
    // organização (db/012_admins_organizacao.sql). Um painel só (índice único).
    painelDoHub: boolean('painel_do_hub').notNull().default(false),
    // TRUE = os usuários deste app podem ter cofre de senhas próprio (db/014).
    cofreLiberado: boolean('cofre_liberado').notNull().default(false),
    // TRUE = conta de CPF entra só com CPF + CPF a partir de aparelho registrado (2FA uma vez
    // por aparelho) e o Meu cofre mostra a conta do app sem palavra-passe (db/021, Sul).
    aparelhoConfiavel: boolean('aparelho_confiavel').notNull().default(false),
    // TRUE = toda conta de CPF do app entra pela biometria do celular vinculado, sem
    // autenticador; FALSE = só quem já vinculou um aparelho (db/030, Sul, 10/12/2026).
    biometriaObrigatoria: boolean('biometria_obrigatoria').notNull().default(false),
    // TRUE = no celular, a conta de CPF troca o código do autenticador pela liberação do
    // aparelho por um admin no painel do hub (db/031, Sul, 12/12/2026).
    liberacaoAparelho: boolean('liberacao_aparelho').notNull().default(false),
    // TRUE = no computador, a conta de CPF só entra pelo app instalado, não pelo navegador (db/033, Sul, 15/12/2026).
    computadorSoApp: boolean('computador_so_app').notNull().default(false),
    // TRUE = a conta do app entra com o código de acesso + liberação do aparelho (db/034, Astral Wave, 16/12/2026).
    loginPorCodigo: boolean('login_por_codigo').notNull().default(false),
    // Grupo do painel. NULL = "Sem categoria". Apagar a categoria devolve os
    // apps para NULL (ON DELETE SET NULL), nunca apaga app.
    categoriaId: integer('categoria_id').references(() => categorias.id, { onDelete: 'set null' }),
    // Posicao dentro da categoria (1..n); o servico renumera a cada movimento.
    ordem: integer('ordem').notNull().default(0),
    dataCadastro: timestamp('data_cadastro').defaultNow(),
    dataAtualizacao: timestamp('data_atualizacao'),
});

export const usuarios = pgTable('usuarios', {
    id: serial('id').primaryKey(),
    appId: integer('app_id').references(() => aplicativos.id, { onDelete: 'cascade' }),
    nivelAcessoId: integer('nivel_acesso_id').references(() => niveisAcesso.id),
    nome: varchar('nome', { length: 255 }).notNull(),
    // E-mail é único por aplicativo, não global. O mesmo e-mail pode existir em apps diferentes.
    email: varchar('email', { length: 255 }).notNull(),
    senhaHash: varchar('senha_hash', { length: 255 }).notNull(),
    telefone: varchar('telefone', { length: 20 }),
    status: varchar('status', { length: 20 }).default('ativo'),
    ultimoAcesso: timestamp('ultimo_acesso'),
    dataCadastro: timestamp('data_cadastro').defaultNow(),
    dataAtualizacao: timestamp('data_atualizacao'),
}, (table) => ({
    emailAppIdUnique: unique('usuarios_email_app_id_unique').on(table.email, table.appId),
}));

/**
 * Configuração de 2FA — uma linha por linha de `usuarios`.
 *
 * É por usuário e NÃO por e-mail: o mesmo e-mail pode existir em apps
 * diferentes (unique composto em `usuarios`), e misturar os tenants num secret
 * só quebraria o isolamento. Quem tem conta em vários apps enrola uma vez por
 * app — por isso o `otpauth://` carrega o nome do app no label, senão o
 * autenticador mostra N entradas idênticas.
 *
 * A linha NÃO é apagada ao desativar (só `ativo = false`): `sessoesValidasDesde`
 * precisa sobreviver para que os tokens cortados na ativação continuem inválidos.
 */
export const usuarios2fa = pgTable('usuarios_2fa', {
    usuarioId: integer('usuario_id').primaryKey().references(() => usuarios.id, { onDelete: 'cascade' }),
    // AES-256-GCM, formato "v1:<iv>:<tag>:<ciphertext>" em base64. Nunca em claro.
    // NULL enquanto o enrolamento não começou: um convite que exige 2FA já cria
    // a linha para registrar a exigência, antes de existir qualquer secret.
    secretCifrado: text('secret_cifrado'),
    ativo: boolean('ativo').default(false).notNull(),
    // Convite exigiu 2FA — a conta não abre sessão até o enrolamento concluir.
    obrigatorio: boolean('obrigatorio').default(false).notNull(),
    // Maior step TOTP já aceito. Impede replay do mesmo código dentro da janela.
    ultimoStep: integer('ultimo_step'),
    // Piso de validade das sessões: JWT com `iat` anterior a isto é recusado.
    // É o que faz "ativar 2FA" derrubar de fato as sessões já emitidas.
    sessoesValidasDesde: timestamp('sessoes_validas_desde'),
    confirmadoEm: timestamp('confirmado_em'),
    criadoEm: timestamp('criado_em').defaultNow(),
});

/**
 * Códigos de recuperação. Guardados como HMAC-SHA256 (chave = TWOFA_ENC_KEY),
 * nunca em claro — o usuário vê o código uma única vez, na geração.
 *
 * HMAC e não bcrypt de propósito: são 10 códigos por usuário e a verificação
 * varre todos os não usados. Com bcrypt cost 10 isso seria ~1s de CPU por
 * tentativa. Os códigos têm ~50 bits de entropia, então não são atacáveis por
 * dicionário e o HMAC com pepper é suficiente.
 */
export const usuarios2faBackupCodes = pgTable('usuarios_2fa_backup_codes', {
    id: serial('id').primaryKey(),
    usuarioId: integer('usuario_id').notNull().references(() => usuarios.id, { onDelete: 'cascade' }),
    codigoHmac: varchar('codigo_hmac', { length: 64 }).notNull(),
    usadoEm: timestamp('usado_em'),
    criadoEm: timestamp('criado_em').defaultNow(),
}, (table) => ({
    usuarioCodigoUnique: unique('usuarios_2fa_backup_codes_unique').on(table.usuarioId, table.codigoHmac),
}));

/**
 * Lista negra do login (28/10/2026). Uma linha ABERTA (`liberadoEm` nulo) por
 * (app, tipo, alvo): enquanto `bloqueadoEm` é nulo ela é só a contagem de
 * falhas da janela; preenchido, o alvo está barrado até alguém liberar pelo
 * app (`POST /admin/bloqueios/:id/liberar`). Ver db/006_login_bloqueios.sql.
 */
export const loginBloqueios = pgTable('login_bloqueios', {
    id: serial('id').primaryKey(),
    appId: integer('app_id').notNull().default(0),
    /** 'ip' | 'conta' */
    tipo: varchar('tipo', { length: 10 }).notNull(),
    /** O IP, ou o e-mail/CPF da conta. */
    alvo: varchar('alvo', { length: 255 }).notNull(),
    /** ip → última conta tentada; conta → último IP de onde veio. */
    detalhe: varchar('detalhe', { length: 255 }),
    /** 'senha' | '2fa' — de onde veio a última falha. */
    origem: varchar('origem', { length: 10 }).notNull().default('senha'),
    tentativas: integer('tentativas').notNull().default(0),
    janelaInicio: timestamp('janela_inicio').defaultNow().notNull(),
    ultimaTentativa: timestamp('ultima_tentativa').defaultNow().notNull(),
    bloqueadoEm: timestamp('bloqueado_em'),
    liberadoEm: timestamp('liberado_em'),
    liberadoPor: varchar('liberado_por', { length: 255 }),
    criadoEm: timestamp('criado_em').defaultNow().notNull(),
});

export type LoginBloqueioTipo = 'ip' | 'conta';

/** Uma linha da lista negra, como o `/admin/apps/:id/bloqueios` devolve. */
export interface LoginBloqueio {
    id: number;
    appId: number;
    tipo: LoginBloqueioTipo;
    alvo: string;
    detalhe: string | null;
    origem: 'senha' | '2fa';
    tentativas: number;
    janelaInicio: string;
    ultimaTentativa: string;
    bloqueadoEm: string | null;
    liberadoEm: string | null;
    liberadoPor: string | null;
}

/**
 * Aparelho preso a uma conta de CPF (04/11/2026, db/007_login_aparelhos.sql).
 * Uma linha por usuário: enquanto existir, só esse aparelho entra. Sai no
 * logout feito nele ou no "Liberar" do app.
 */
export const usuariosAparelho = pgTable('usuarios_aparelho', {
    usuarioId: integer('usuario_id').notNull().references(() => usuarios.id, { onDelete: 'cascade' }),
    /** 'celular' | 'computador' — uma vaga de cada por conta (db/008). */
    tipo: varchar('tipo', { length: 12 }).notNull().default('celular'),
    appId: integer('app_id').notNull().default(0),
    aparelhoId: varchar('aparelho_id', { length: 64 }).notNull(),
    aparelhoNome: varchar('aparelho_nome', { length: 255 }),
    ip: varchar('ip', { length: 64 }),
    desde: timestamp('desde').defaultNow().notNull(),
    ultimoAcesso: timestamp('ultimo_acesso').defaultNow().notNull(),
    /** sha256 hex da chave de aparelho confiável (db/021). NULL = aparelho ainda não registrado. */
    confiancaHash: varchar('confianca_hash', { length: 64 }),
}, (t) => [primaryKey({ columns: [t.usuarioId, t.tipo] })]);

/** Registro dos logins por aparelho: entrou, recusado, saiu, liberado. */
export const loginAparelhos = pgTable('login_aparelhos', {
    id: serial('id').primaryKey(),
    appId: integer('app_id').notNull().default(0),
    usuarioId: integer('usuario_id').references(() => usuarios.id, { onDelete: 'cascade' }),
    conta: varchar('conta', { length: 255 }),
    /** 'entrou' | 'recusado' | 'saiu' | 'liberado' */
    evento: varchar('evento', { length: 20 }).notNull(),
    aparelhoId: varchar('aparelho_id', { length: 64 }),
    aparelhoNome: varchar('aparelho_nome', { length: 255 }),
    /** 'celular' | 'computador' (db/008); nulo nos eventos de antes de 05/11/2026. */
    tipo: varchar('tipo', { length: 12 }),
    ip: varchar('ip', { length: 64 }),
    detalhe: varchar('detalhe', { length: 255 }),
    criadoEm: timestamp('criado_em').defaultNow().notNull(),
});

export type LoginAparelhoEvento = 'entrou' | 'recusado' | 'saiu' | 'liberado';

/** Como o `/admin/apps/:id/aparelhos` devolve: os presos e o registro recente. */
export interface AparelhosDoApp {
    presos: Array<{
        usuarioId: number;
        nome: string;
        conta: string;
        tipo: TipoAparelho;
        aparelhoNome: string | null;
        ip: string | null;
        desde: string;
        ultimoAcesso: string;
        /** Computador parado há mais de 12 h: a vaga vale como livre no próximo login. */
        expirado: boolean;
        /** Aparelho registrado (db/021): entra só com CPF + CPF, sem o código do 2FA. */
        confiavel: boolean;
        /** Aparelho liberado por admin (db/032): id da linha (para Remover) e quem liberou. Sem isto, é vaga. */
        liberadoId?: number;
        liberadoPor?: string | null;
    }>;
    registro: Array<{
        id: number;
        usuarioId: number | null;
        nome: string | null;
        conta: string | null;
        evento: LoginAparelhoEvento;
        tipo: TipoAparelho | null;
        aparelhoNome: string | null;
        ip: string | null;
        detalhe: string | null;
        criadoEm: string;
    }>;
}

// Venda de app por assinatura: planos, afiliados, assinantes (db/009_assinaturas_afiliados.sql).
export * from './assinaturas';

// Login por biometria: passkeys / WebAuthn (db/010_passkeys.sql).
export * from './passkeys';

// Admins de organização: contas do app do painel com poder sobre as categorias
// (organizações) em que têm linha (db/012_admins_organizacao.sql).
export * from './organizacoes';

// Cofre de senhas cifrado de ponta a ponta (db/013_cofre.sql).
export * from './cofre';

// Login por código de e-mail (db/024_login_codigo_email.sql).
export * from './codigoEmail';

// Vincular dispositivo por convite + aprovação do computador por QR (db/030).
export * from './vinculo';

// Código de acesso do artista (db/034).
export * from './codigoArtista';
