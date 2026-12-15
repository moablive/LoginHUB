import { pgTable, varchar, integer, timestamp, smallint, uuid, serial } from 'drizzle-orm/pg-core';
import { usuarios } from './index';

// ==========================================
// VINCULAR DISPOSITIVO + APROVAÇÃO POR QR (db/030_vinculo_biometria.sql)
// ==========================================
// Pedido de 10/12/2026 (Sul Alimentos): no lugar do Google Authenticator, o
// celular da pessoa vira a chave (como o iToken). O admin gera no hub um link de
// uso único; quem o abre digita o CPF e cadastra a biometria daquele aparelho.

export type VagaDoVinculo = 'celular' | 'celular2';

export const convitesAparelho = pgTable('convites_aparelho', {
    id: uuid('id').primaryKey(),
    usuarioId: integer('usuario_id').notNull().references(() => usuarios.id, { onDelete: 'cascade' }),
    appId: integer('app_id').notNull(),
    vaga: varchar('vaga', { length: 12 }).notNull().default('celular'),
    tokenHash: varchar('token_hash', { length: 64 }).notNull().unique(),
    criadoPor: varchar('criado_por', { length: 255 }),
    criadoEm: timestamp('criado_em').defaultNow().notNull(),
    expiraEm: timestamp('expira_em').notNull(),
    tentativas: smallint('tentativas').notNull().default(0),
    usadoEm: timestamp('usado_em'),
    canceladoEm: timestamp('cancelado_em'),
});

export const aprovacoesQr = pgTable('aprovacoes_qr', {
    id: uuid('id').primaryKey(),
    usuarioId: integer('usuario_id').notNull().references(() => usuarios.id, { onDelete: 'cascade' }),
    appId: integer('app_id').notNull(),
    numero: smallint('numero').notNull(),
    aparelhoNome: varchar('aparelho_nome', { length: 255 }),
    tipo: varchar('tipo', { length: 12 }),
    ip: varchar('ip', { length: 64 }),
    criadoEm: timestamp('criado_em').defaultNow().notNull(),
    expiraEm: timestamp('expira_em').notNull(),
    aprovadoEm: timestamp('aprovado_em'),
    recusadoEm: timestamp('recusado_em'),
    consumidoEm: timestamp('consumido_em'),
});

// ==========================================
// LIBERAÇÃO DO APARELHO PELO HUB (db/031_liberacao_aparelho.sql, 12/12/2026)
// ==========================================
// No celular, conta de CPF de app com `liberacao_aparelho`: CPF + senha abrem o
// pedido, um admin libera no painel e o aparelho vira confiável (db/021).
export const liberacoesAparelho = pgTable('liberacoes_aparelho', {
    id: uuid('id').primaryKey(),
    usuarioId: integer('usuario_id').notNull().references(() => usuarios.id, { onDelete: 'cascade' }),
    appId: integer('app_id').notNull(),
    aparelhoId: varchar('aparelho_id', { length: 64 }).notNull(),
    aparelhoNome: varchar('aparelho_nome', { length: 255 }),
    tipo: varchar('tipo', { length: 12 }).notNull(),
    ip: varchar('ip', { length: 64 }),
    criadoEm: timestamp('criado_em').defaultNow().notNull(),
    expiraEm: timestamp('expira_em').notNull(),
    aprovadoEm: timestamp('aprovado_em'),
    aprovadoPor: varchar('aprovado_por', { length: 255 }),
    recusadoEm: timestamp('recusado_em'),
    recusadoPor: varchar('recusado_por', { length: 255 }),
    consumidoEm: timestamp('consumido_em'),
});

/** Aparelhos liberados (db/032): sem limite por conta; cada um com a própria chave (só o hash). */
export const aparelhosLiberados = pgTable('aparelhos_liberados', {
    id: serial('id').primaryKey(),
    usuarioId: integer('usuario_id').notNull().references(() => usuarios.id, { onDelete: 'cascade' }),
    appId: integer('app_id').notNull(),
    aparelhoId: varchar('aparelho_id', { length: 64 }).notNull(),
    aparelhoNome: varchar('aparelho_nome', { length: 255 }),
    tipo: varchar('tipo', { length: 12 }).notNull(),
    ip: varchar('ip', { length: 64 }),
    confiancaHash: varchar('confianca_hash', { length: 64 }),
    liberadoEm: timestamp('liberado_em').defaultNow().notNull(),
    liberadoPor: varchar('liberado_por', { length: 255 }),
    ultimoAcesso: timestamp('ultimo_acesso'),
    removidoEm: timestamp('removido_em'),
    removidoPor: varchar('removido_por', { length: 255 }),
});

/** Um pedido de liberação como o painel do hub mostra. */
export interface LiberacaoDeAparelho {
    id: string;
    usuario_id: number;
    nome: string;
    login: string;
    aparelho_nome: string | null;
    tipo: string;
    ip: string | null;
    criado_em: string;
    expira_em: string;
    estado: 'pendente' | 'liberado' | 'recusado' | 'vencido';
    decidido_por: string | null;
    decidido_em: string | null;
    /**
     * Só no liberado: `ativo` (entra hoje), `sem_uso` (liberado e ainda não entrou) ou `removido` (tirado pelo
     * admin, ou trocado por liberação mais nova do mesmo aparelho). O painel mostra o Remover nos dois primeiros e
     * esconde o removido (15/12/2026).
     */
    situacao?: 'ativo' | 'sem_uso' | 'removido';
}

/** O que o admin vê na ficha da conta (botão "Vincular dispositivo"). */
export interface VinculoDaConta {
    convite: { id: string; vaga: VagaDoVinculo; criado_em: string; expira_em: string; criado_por: string | null } | null;
    aparelhos: Array<{ id: number; nome: string; vaga: VagaDoVinculo; criado_em: string | null; ultimo_uso: string | null }>;
    biometria_obrigatoria: boolean;
    dois_celulares: boolean;
}

/** Resposta de "Vincular dispositivo": o link sai UMA vez (no banco fica só o hash). */
export interface ConviteCriado {
    id: string;
    url: string;
    vaga: VagaDoVinculo;
    expira_em: string;
}

/** O que a página do link mostra antes do CPF. */
export interface ConviteDescrito {
    valido: boolean;
    motivo?: 'usado' | 'vencido' | 'cancelado' | 'inexistente' | 'tentativas';
    app?: { id: number; nome: string; logo: string | null };
    primeiro_nome?: string;
    expira_em?: string;
}

/** O que o celular mostra ao abrir o QR do computador. */
export interface AprovacaoDescrita {
    estado: 'pendente' | 'aprovado' | 'recusado' | 'vencido';
    app?: { id: number; nome: string; logo: string | null };
    aparelho_nome?: string | null;
    tipo?: string | null;
    /** Três números, um deles é o da tela do computador. */
    numeros?: number[];
    expira_em?: string;
}
