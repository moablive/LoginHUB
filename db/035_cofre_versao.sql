-- 035 — Versão por item e por cofre (21/12/2026): base da escrita offline com detecção de conflito.
--
-- O app guarda uma cópia do cofre no aparelho e uma fila de alterações feitas sem rede. Ao reconectar, cada
-- alteração diz em que versão se baseou; o servidor só grava se a versão ainda for essa (senão devolve 409 CONFLITO
-- e o app mostra as duas versões). Só ADICIONA coluna e gatilho: o que já existe e a API atual continuam iguais
-- (a API antiga ignora a coluna). Dados cifrados não são tocados. Idempotente.

ALTER TABLE cofre_itens  ADD COLUMN IF NOT EXISTS versao INTEGER NOT NULL DEFAULT 1;
ALTER TABLE cofre_cofres ADD COLUMN IF NOT EXISTS versao INTEGER NOT NULL DEFAULT 1;

CREATE OR REPLACE FUNCTION cofre_soma_versao() RETURNS trigger AS $$
BEGIN
    IF NEW.dados IS DISTINCT FROM OLD.dados THEN
        NEW.versao := OLD.versao + 1;
        NEW.atualizado_em := NOW();
    ELSE
        NEW.versao := OLD.versao;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS cofre_itens_versao ON cofre_itens;
CREATE TRIGGER cofre_itens_versao BEFORE UPDATE ON cofre_itens FOR EACH ROW EXECUTE FUNCTION cofre_soma_versao();

DROP TRIGGER IF EXISTS cofre_cofres_versao ON cofre_cofres;
CREATE TRIGGER cofre_cofres_versao BEFORE UPDATE ON cofre_cofres FOR EACH ROW EXECUTE FUNCTION cofre_soma_versao();
