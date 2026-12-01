-- 028 — Envio de senha por link com validade (01/12/2026, pedido do dono: "compartilhar a senha por 30 min, 24 h, 7 dias ou
--        visualização única, no cofre dos clientes e no meu"). Modelo do "Send" do Bitwarden.
--
-- O NAVEGADOR cifra os campos escolhidos (usuário, senha, site) com uma chave aleatória de 256 bits que vive SÓ no link, depois
-- do `#` (o fragmento nunca vai ao servidor). Aqui se guarda apenas o texto cifrado `v1.<nonce>.<cifra>`, a validade e o
-- contador: o servidor não consegue ler o que foi enviado, nem com o banco na mão.
--   - uso_unico: a primeira abertura apaga a cifra (UPDATE atômico); a segunda recebe "não encontrado".
--   - expirado, revogado ou já aberto respondem todos o MESMO 404 (não dá para saber se o link existiu).
--   - `item_id` sem chave estrangeira (como cofre_anexos): serve só para listar os links de um item e revogá-los; apagar o
--     cofre apaga os envios (ON DELETE CASCADE). A linha fica para histórico até 7 dias depois da validade e a cifra some
--     no uso, na revogação e na faxina.
-- Só acrescenta. Idempotente. NÃO mexe em nenhuma tabela existente.

CREATE TABLE IF NOT EXISTS cofre_envios (
    id         UUID PRIMARY KEY,
    dono       VARCHAR(64) NOT NULL REFERENCES cofre_contas(dono) ON DELETE CASCADE,
    cofre_id   UUID NOT NULL REFERENCES cofre_cofres(id) ON DELETE CASCADE,
    item_id    UUID NOT NULL,
    -- texto cifrado no navegador; NULL depois do uso único, da revogação ou da faxina
    cifra      TEXT CHECK (cifra IS NULL OR length(cifra) <= 16384),
    uso_unico  BOOLEAN NOT NULL DEFAULT FALSE,
    expira_em  TIMESTAMP NOT NULL,
    criado_em  TIMESTAMP NOT NULL DEFAULT NOW(),
    aberto_em  TIMESTAMP,
    aberturas  INTEGER NOT NULL DEFAULT 0,
    revogado_em TIMESTAMP
);
CREATE INDEX IF NOT EXISTS cofre_envios_item_idx ON cofre_envios (item_id);
CREATE INDEX IF NOT EXISTS cofre_envios_dono_idx ON cofre_envios (dono);
CREATE INDEX IF NOT EXISTS cofre_envios_expira_idx ON cofre_envios (expira_em);
