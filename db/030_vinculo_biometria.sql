-- =============================================================================
-- 030_vinculo_biometria.sql
--
--   docker exec -i server_db_postgres psql -U admin_root -d login_hub < db/030_vinculo_biometria.sql
--
-- Pedido de 10/12/2026 (Sul Alimentos): "algo próximo ao iToken do Itaú, porém com
-- o convite saindo do LoginHUB". Sai o Google Authenticator das contas de CPF:
--
--   convites_aparelho   link "Vincular dispositivo" que o admin gera no hub para
--       UMA conta. Uso único, 24 h, guarda só o sha256 do token. Quem abre o link
--       digita o CPF (tem de ser o da conta) e cadastra a biometria do aparelho
--       (passkey/WebAuthn): esse aparelho passa a ocupar a vaga do celular.
--   usuarios_passkeys.aparelho_id / vaga   passkey presa a uma vaga de aparelho
--       (celular ou celular2). Passkey sem vaga continua sendo a da conta de e-mail.
--   aprovacoes_qr       entrar no computador (ou no Telegram): CPF + senha no PC,
--       o PC mostra um QR e um número; o celular vinculado abre o QR, escolhe o
--       número e confirma com a biometria. Vale 2 min, uso único.
--   aplicativos.biometria_obrigatoria   TRUE = toda conta de CPF do app segue o
--       fluxo novo, vinculada ou não (o "dia da virada"). Antes disso, só quem já
--       vinculou um aparelho segue o fluxo novo.
-- Idempotente.
-- =============================================================================
BEGIN;

CREATE TABLE IF NOT EXISTS convites_aparelho (
    id            UUID PRIMARY KEY,
    usuario_id    INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
    app_id        INTEGER NOT NULL,
    vaga          VARCHAR(12) NOT NULL DEFAULT 'celular' CHECK (vaga IN ('celular', 'celular2')),
    token_hash    VARCHAR(64) NOT NULL UNIQUE,
    criado_por    VARCHAR(255),
    criado_em     TIMESTAMP NOT NULL DEFAULT NOW(),
    expira_em     TIMESTAMP NOT NULL,
    tentativas    SMALLINT NOT NULL DEFAULT 0,
    usado_em      TIMESTAMP,
    cancelado_em  TIMESTAMP
);
CREATE INDEX IF NOT EXISTS idx_convites_aparelho_usuario ON convites_aparelho (usuario_id, criado_em DESC);

ALTER TABLE usuarios_passkeys ADD COLUMN IF NOT EXISTS aparelho_id VARCHAR(64);
ALTER TABLE usuarios_passkeys ADD COLUMN IF NOT EXISTS vaga VARCHAR(12);

CREATE TABLE IF NOT EXISTS aprovacoes_qr (
    id             UUID PRIMARY KEY,
    usuario_id     INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
    app_id         INTEGER NOT NULL,
    numero         SMALLINT NOT NULL,
    aparelho_nome  VARCHAR(255),
    tipo           VARCHAR(12),
    ip             VARCHAR(64),
    criado_em      TIMESTAMP NOT NULL DEFAULT NOW(),
    expira_em      TIMESTAMP NOT NULL,
    aprovado_em    TIMESTAMP,
    recusado_em    TIMESTAMP,
    consumido_em   TIMESTAMP
);
CREATE INDEX IF NOT EXISTS idx_aprovacoes_qr_expira ON aprovacoes_qr (expira_em);

ALTER TABLE aplicativos ADD COLUMN IF NOT EXISTS biometria_obrigatoria BOOLEAN NOT NULL DEFAULT FALSE;

COMMENT ON TABLE convites_aparelho IS 'Link Vincular dispositivo (db/030): uso único, 24 h, sha256 do token; o aparelho que concluir a biometria ocupa a vaga.';
COMMENT ON TABLE aprovacoes_qr IS 'Aprovação do login no computador pelo celular vinculado (db/030): QR + número, 2 min, uso único.';
COMMENT ON COLUMN aplicativos.biometria_obrigatoria IS 'TRUE: toda conta de CPF do app entra pela biometria do celular vinculado, sem autenticador (db/030).';

COMMIT;
