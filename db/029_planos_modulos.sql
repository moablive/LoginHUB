-- =============================================================================
-- 029_planos_modulos.sql
--
--   docker exec -i server_db_postgres psql -U admin_root -d login_hub < db/029_planos_modulos.sql
--
-- Pedido de 08/12/2026: o Não Te Esquece (app 4) é vendido por MÓDULOS (tarefas+agenda+kanban,
-- notas, e-mail, dinheiro) e pelo plano Completo, no ciclo mensal ou anual (10 meses cobrados).
--
--   planos_modulos   preço mensal de cada módulo do app. O Completo é o `valor` de planos_app:
--                    vale quando a soma dos módulos marcados chega a ele (ou quando são todos).
--   assinaturas      guarda os módulos e o ciclo contratados. A coluna `modulos` NULL = app sem módulos
--                    (MoneyAPP) ou venda antiga.
-- =============================================================================
BEGIN;

CREATE TABLE IF NOT EXISTS planos_modulos (
    app_id  INTEGER NOT NULL REFERENCES aplicativos(id) ON DELETE CASCADE,
    modulo  VARCHAR(30) NOT NULL,
    nome    VARCHAR(60) NOT NULL,
    mensal  NUMERIC(10,2) NOT NULL CHECK (mensal > 0),
    ordem   INTEGER NOT NULL DEFAULT 0,
    ativo   BOOLEAN NOT NULL DEFAULT TRUE,
    PRIMARY KEY (app_id, modulo)
);

ALTER TABLE assinaturas ADD COLUMN IF NOT EXISTS modulos TEXT[];
ALTER TABLE assinaturas ADD COLUMN IF NOT EXISTS ciclo VARCHAR(10) NOT NULL DEFAULT 'mensal';
ALTER TABLE planos_app ADD COLUMN IF NOT EXISTS meses_ano INTEGER NOT NULL DEFAULT 12;

-- Não Te Esquece (app 4): Completo R$ 34,90/mês; ano cobra 10 meses.
INSERT INTO planos_app (app_id, valor, comissao_padrao_pct, descricao, ativo, meses_ano)
VALUES (4, 34.90, 5, 'Não Te Esquece', TRUE, 10)
ON CONFLICT (app_id) DO NOTHING;

INSERT INTO planos_modulos (app_id, modulo, nome, mensal, ordem) VALUES
    (4, 'tarefas',  'Tarefas e Agenda', 9.90, 1),
    (4, 'notas',    'Notas',            9.90, 2),
    (4, 'email',    'E-mail',          14.90, 3),
    (4, 'dinheiro', 'Dinheiro',        19.90, 4)
ON CONFLICT (app_id, modulo) DO NOTHING;

COMMIT;
