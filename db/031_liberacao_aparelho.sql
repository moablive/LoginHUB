-- db/031 — Liberação do aparelho pelo LoginHUB (12/12/2026, pedido do dono da Sul Alimentos):
-- "depois de digitar CPF + CPF ele deve enviar o pedido de liberar pelo LoginHUB da Sul
-- Alimentos e, se já tiver liberado, não deve pedir novamente".
--
-- No CELULAR, a conta de CPF de app com `liberacao_aparelho` deixa de digitar o código do
-- Google Authenticator: CPF + senha abrem um pedido; um admin do app (ou o master) libera
-- o aparelho no painel do hub; o celular, que fica perguntando em /auth/qr/estado, recebe a
-- sessão e a chave do aparelho (db/021). Dali em diante o mesmo aparelho entra só com
-- CPF + CPF. O computador segue como era (código ou QR do celular vinculado).
-- Aplicar à mão (não há runner): idempotente.

CREATE TABLE IF NOT EXISTS liberacoes_aparelho (
    id             UUID PRIMARY KEY,
    usuario_id     INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
    app_id         INTEGER NOT NULL,
    aparelho_id    VARCHAR(64) NOT NULL,
    aparelho_nome  VARCHAR(255),
    tipo           VARCHAR(12) NOT NULL,
    ip             VARCHAR(64),
    criado_em      TIMESTAMP NOT NULL DEFAULT NOW(),
    expira_em      TIMESTAMP NOT NULL,
    aprovado_em    TIMESTAMP,
    aprovado_por   VARCHAR(255),
    recusado_em    TIMESTAMP,
    recusado_por   VARCHAR(255),
    consumido_em   TIMESTAMP
);
CREATE INDEX IF NOT EXISTS idx_liberacoes_aparelho_app ON liberacoes_aparelho (app_id, criado_em DESC);
CREATE INDEX IF NOT EXISTS idx_liberacoes_aparelho_usuario ON liberacoes_aparelho (usuario_id, aparelho_id);

ALTER TABLE aplicativos ADD COLUMN IF NOT EXISTS liberacao_aparelho BOOLEAN NOT NULL DEFAULT FALSE;
UPDATE aplicativos SET liberacao_aparelho = TRUE WHERE id = 2 AND aparelho_confiavel = TRUE;

COMMENT ON TABLE liberacoes_aparelho IS 'Pedido de liberação do celular (db/031): CPF + senha no celular novo abrem o pedido; o admin libera no hub; o aparelho vira confiável (db/021).';
COMMENT ON COLUMN aplicativos.liberacao_aparelho IS 'TRUE = no celular, conta de CPF troca o código do autenticador pela liberação do aparelho por um admin (db/031).';
