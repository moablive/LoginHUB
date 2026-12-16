-- db/034 — Código de acesso do artista (16/12/2026, pedido do dono da Astral Wave: "o artista será logado com o seu
-- código de artista único, enviado por e-mail; daí vem o pedido de liberação pro LoginHUB; mostre o código de cada
-- artista no LoginHUB também").
--
-- Em app com `login_por_codigo`, a conta entra com o CÓDIGO (AW-XXXX-XXXX-XXXX) em vez de e-mail + senha. O código
-- sozinho não abre nada: aparelho novo cai no pedido de liberação (db/031/032/033), e o admin libera no painel do hub.
--   codigos_acesso   um código ativo por usuário. `codigo_hash` é o HMAC (é por ele que o login acha a conta);
--                    `codigo_cifrado` é o texto cifrado (AES-256-GCM) para o admin ver na ficha e reenviar;
--                    `final` são os 4 últimos caracteres, para a lista. Primeiro uso vale até `expira_em`.
-- Nasce desligado: ligar o app 8 (Astral Wave) é o último passo. Aplicar à mão (não há runner): idempotente.
ALTER TABLE aplicativos ADD COLUMN IF NOT EXISTS login_por_codigo BOOLEAN NOT NULL DEFAULT FALSE;
CREATE TABLE IF NOT EXISTS codigos_acesso (
    id              UUID PRIMARY KEY,
    usuario_id      INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
    app_id          INTEGER NOT NULL,
    codigo_hash     VARCHAR(64) NOT NULL UNIQUE,
    codigo_cifrado  TEXT NOT NULL,
    final           VARCHAR(4) NOT NULL,
    criado_em       TIMESTAMP NOT NULL DEFAULT NOW(),
    expira_em       TIMESTAMP NOT NULL,
    enviado_em      TIMESTAMP,
    primeiro_uso_em TIMESTAMP,
    revogado_em     TIMESTAMP,
    revogado_por    VARCHAR(255)
);
CREATE UNIQUE INDEX IF NOT EXISTS uq_codigos_acesso_ativo ON codigos_acesso (usuario_id) WHERE revogado_em IS NULL;
CREATE INDEX IF NOT EXISTS idx_codigos_acesso_app ON codigos_acesso (app_id);
COMMENT ON TABLE codigos_acesso IS 'Código de acesso do artista (db/034): HMAC para achar a conta, texto cifrado para o admin ver; um ativo por usuário.';
COMMENT ON COLUMN aplicativos.login_por_codigo IS 'TRUE = a conta do app entra com o código de acesso + liberação do aparelho (db/034).';
