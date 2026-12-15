-- db/033 — Computador só pelo aplicativo e biometria do celular liberado (15/12/2026, pedido do dono da Sul Alimentos:
-- "CPF + CPF + liberação do LoginHUB; depois de liberado, o celular entra com a biometria; o computador só entra pelo
-- executável; o 2FA do Google sai de vez; o bot do Telegram também libera e também é liberado").
--
--   * `computador_so_app`: conta de CPF num computador só entra pelo app instalado (Tauri). No navegador o login
--     responde 403 USE_O_APP_DO_COMPUTADOR, antes de abrir pedido.
--   * Celular liberado cadastra a passkey dele (usuarios_passkeys com `aparelho_id` e SEM `vaga`); daí em diante a
--     senha sozinha não entra naquele celular (USE_BIOMETRIA). A passkey só vale junto da chave do aparelho liberado:
--     passkey sincronizada pela conta Google/Apple não abre um celular que ninguém liberou.
--   * Telegram passa a pedir liberação como os outros aparelhos (tipo `telegram` em aparelhos_liberados).
--
-- Nasce desligado; ligar o app 2 é o último passo da publicação (a tela que manda `aparelho_app` tem de estar no ar).
-- Aplicar à mão (não há runner): idempotente.

ALTER TABLE aplicativos ADD COLUMN IF NOT EXISTS computador_so_app BOOLEAN NOT NULL DEFAULT FALSE;
COMMENT ON COLUMN aplicativos.computador_so_app IS 'TRUE = no computador, conta de CPF só entra pelo app instalado, não pelo navegador (db/033).';

CREATE INDEX IF NOT EXISTS usuarios_passkeys_aparelho_idx ON usuarios_passkeys (usuario_id, aparelho_id) WHERE revogada_em IS NULL;
