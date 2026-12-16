import { pgTable, varchar, integer, timestamp, uuid, text } from 'drizzle-orm/pg-core';
import { usuarios } from './index';

// ==========================================
// CÓDIGO DE ACESSO DO ARTISTA (db/034_codigo_artista.sql)
// ==========================================
// Em app com `aplicativos.login_por_codigo`, a conta entra com o código (AW-XXXX-XXXX-XXXX) e o aparelho
// novo cai na liberação (db/031/032/033). Um código ativo por usuário.
export const codigosAcesso = pgTable('codigos_acesso', {
    id: uuid('id').primaryKey(),
    usuarioId: integer('usuario_id').notNull().references(() => usuarios.id, { onDelete: 'cascade' }),
    appId: integer('app_id').notNull(),
    /** HMAC do código normalizado: é por ele que o login acha a conta. */
    codigoHash: varchar('codigo_hash', { length: 64 }).notNull().unique(),
    /** AES-256-GCM (iv.tag.texto, base64url): o admin vê o código na ficha e reenvia. */
    codigoCifrado: text('codigo_cifrado').notNull(),
    final: varchar('final', { length: 4 }).notNull(),
    criadoEm: timestamp('criado_em').defaultNow().notNull(),
    expiraEm: timestamp('expira_em').notNull(),
    enviadoEm: timestamp('enviado_em'),
    primeiroUsoEm: timestamp('primeiro_uso_em'),
    revogadoEm: timestamp('revogado_em'),
    revogadoPor: varchar('revogado_por', { length: 255 }),
});
