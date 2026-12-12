-- db/032 — Aparelhos liberados (12/12/2026, pedido do dono da Sul Alimentos: "somente via CPF + CPF + liberação no
-- LoginHUB; eu posso liberar quantos dispositivos quiser; deve ficar registrado no LoginHUB da Sul Alimentos").
--
-- Em app com `liberacao_aparelho` (db/031), a conta de CPF deixa a regra das vagas (um celular e um computador,
-- db/007/008) no celular e no computador: cada aparelho que um admin libera ganha uma linha aqui, com a própria
-- chave (só o sha256), e entra com CPF + CPF enquanto não for removido. Quantos o admin quiser. Logout não remove;
-- só o Remover do painel (ou o Liberar/Remover do app). Telegram e cofre do hub seguem nas vagas de sempre.
-- Aplicar à mão (não há runner): idempotente.

CREATE TABLE IF NOT EXISTS aparelhos_liberados (
    id              SERIAL PRIMARY KEY,
    usuario_id      INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
    app_id          INTEGER NOT NULL,
    aparelho_id     VARCHAR(64) NOT NULL,
    aparelho_nome   VARCHAR(255),
    tipo            VARCHAR(12) NOT NULL,
    ip              VARCHAR(64),
    confianca_hash  VARCHAR(64),
    liberado_em     TIMESTAMP NOT NULL DEFAULT NOW(),
    liberado_por    VARCHAR(255),
    ultimo_acesso   TIMESTAMP,
    removido_em     TIMESTAMP,
    removido_por    VARCHAR(255)
);
CREATE UNIQUE INDEX IF NOT EXISTS uq_aparelhos_liberados_ativo ON aparelhos_liberados (usuario_id, aparelho_id) WHERE removido_em IS NULL;
CREATE INDEX IF NOT EXISTS idx_aparelhos_liberados_app ON aparelhos_liberados (app_id, usuario_id);

-- Os aparelhos que JÁ eram registrados (login completo com 2FA, db/021) nos apps com a opção entram como liberados:
-- "se já tiver liberado não deve pedir novamente". Só celular e computador; sem chave, o aparelho pede liberação.
INSERT INTO aparelhos_liberados (usuario_id, app_id, aparelho_id, aparelho_nome, tipo, ip, confianca_hash, liberado_em, liberado_por, ultimo_acesso)
SELECT ua.usuario_id, ua.app_id, ua.aparelho_id, ua.aparelho_nome, CASE WHEN ua.tipo = 'computador' THEN 'computador' ELSE 'celular' END,
       ua.ip, ua.confianca_hash, ua.desde, 'registrado antes (código 2FA)', ua.ultimo_acesso
FROM usuarios_aparelho ua
JOIN aplicativos a ON a.id = ua.app_id AND a.liberacao_aparelho = TRUE
WHERE ua.tipo IN ('celular', 'celular2', 'computador') AND ua.confianca_hash IS NOT NULL
ON CONFLICT DO NOTHING;

COMMENT ON TABLE aparelhos_liberados IS 'Aparelhos liberados por admin (db/032): conta de CPF de app com liberacao_aparelho entra com CPF + CPF de cada um deles, sem limite; logout não remove.';
