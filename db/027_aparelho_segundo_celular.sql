-- =============================================================================
-- 027_aparelho_segundo_celular.sql
--
--   docker exec -i server_db_postgres psql -U admin_root -d login_hub < db/027_aparelho_segundo_celular.sql
--
-- Pedido de 30/11/2026 (Sul Alimentos): o motorista usa dois celulares — o dele
-- e o da empresa — com o mesmo CPF. A conta de nível `motorista` ganha a vaga
-- 'celular2'; o AparelhoService só a usa quando o 1º celular está ocupado por
-- outro aparelho. Os outros níveis seguem com um celular só. Idempotente.
-- =============================================================================
BEGIN;

ALTER TABLE usuarios_aparelho DROP CONSTRAINT IF EXISTS usuarios_aparelho_tipo_chk;
ALTER TABLE usuarios_aparelho ADD CONSTRAINT usuarios_aparelho_tipo_chk CHECK (tipo IN ('celular', 'celular2', 'computador', 'telegram', 'cofre'));

COMMENT ON TABLE usuarios_aparelho IS
    'Vagas de aparelho de uma conta de CPF: um celular (dois para o nível motorista, 30/11/2026), um computador (05/11/2026), um Telegram (24/11/2026, só pelo bot com a chave) e o cofre do LoginHUB (24/11/2026, só pela tela do hub). Sai por logout no aparelho, Liberar do app, outro CPF no mesmo computador ou 12 h sem uso (computador e cofre).';

COMMIT;
