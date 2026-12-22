//! Armazenamento local do app (SQLite embutido, sem SQLCipher).
//!
//! Só guarda o que o servidor entrega: envelopes `v1` já cifrados de ponta a ponta. A chave da conta NÃO mora aqui
//! (fica no chaveiro do sistema). Além da cópia do cofre há a fila de alterações feitas sem rede: cada uma lembra a
//! versão em que se baseou, para o servidor detectar conflito ao reconectar (db/035).

use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub type Resultado<T> = Result<T, rusqlite::Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub cofre_id: String,
    pub dados: String,
    pub versao: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cofre {
    pub id: String,
    pub dados: String,
    pub versao: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    SalvarItem,
    ApagarItem,
}

impl Tipo {
    fn de(s: &str) -> Tipo {
        if s == "apagar_item" { Tipo::ApagarItem } else { Tipo::SalvarItem }
    }
}

/// Uma alteração feita sem rede, à espera de ser enviada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Op {
    pub seq: i64,
    pub tipo: Tipo,
    pub item_id: String,
    pub cofre_id: String,
    pub dados: Option<String>,
    /// Versão do servidor em que a alteração se baseou; `None` = item criado offline.
    pub versao_base: Option<i64>,
    pub conflito: bool,
}

pub struct Store {
    c: Connection,
}

const ESQUEMA: &str = "
CREATE TABLE IF NOT EXISTS meta  (chave TEXT PRIMARY KEY, valor TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS cofres (id TEXT PRIMARY KEY, dados TEXT NOT NULL, versao INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS itens  (id TEXT PRIMARY KEY, cofre_id TEXT NOT NULL, dados TEXT NOT NULL, versao INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS itens_cofre_idx ON itens (cofre_id);
CREATE TABLE IF NOT EXISTS fila (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    tipo TEXT NOT NULL CHECK (tipo IN ('salvar_item','apagar_item')),
    item_id TEXT NOT NULL UNIQUE,
    cofre_id TEXT NOT NULL,
    dados TEXT,
    versao_base INTEGER,
    conflito INTEGER NOT NULL DEFAULT 0
);
";

impl Store {
    pub fn abrir(caminho: &Path) -> Resultado<Store> {
        Store::preparar(Connection::open(caminho)?)
    }

    pub fn em_memoria() -> Resultado<Store> {
        Store::preparar(Connection::open_in_memory()?)
    }

    fn preparar(c: Connection) -> Resultado<Store> {
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.pragma_update(None, "synchronous", "FULL")?;
        c.execute_batch(ESQUEMA)?;
        Ok(Store { c })
    }

    // ------------------------------------------------------------ cópia do servidor

    /// Troca a cópia local pelo estado que o servidor acabou de entregar. A fila de alterações NÃO é tocada: o que
    /// o usuário fez offline continua à espera.
    pub fn substituir_estado(&mut self, cofres: &[Cofre], itens: &[Item]) -> Resultado<()> {
        let tx = self.c.transaction()?;
        tx.execute_batch("DELETE FROM cofres; DELETE FROM itens;")?;
        for co in cofres {
            tx.execute("INSERT INTO cofres (id, dados, versao) VALUES (?1, ?2, ?3)", params![co.id, co.dados, co.versao])?;
        }
        for i in itens {
            tx.execute("INSERT INTO itens (id, cofre_id, dados, versao) VALUES (?1, ?2, ?3, ?4)", params![i.id, i.cofre_id, i.dados, i.versao])?;
        }
        tx.commit()
    }

    pub fn cofres(&self) -> Resultado<Vec<Cofre>> {
        let mut q = self.c.prepare("SELECT id, dados, versao FROM cofres ORDER BY id")?;
        let linhas = q.query_map([], |r| Ok(Cofre { id: r.get(0)?, dados: r.get(1)?, versao: r.get(2)? }))?;
        linhas.collect()
    }

    pub fn itens_do_cofre(&self, cofre_id: &str) -> Resultado<Vec<Item>> {
        let mut q = self.c.prepare("SELECT id, cofre_id, dados, versao FROM itens WHERE cofre_id = ?1 ORDER BY id")?;
        let linhas = q.query_map([cofre_id], |r| Ok(Item { id: r.get(0)?, cofre_id: r.get(1)?, dados: r.get(2)?, versao: r.get(3)? }))?;
        linhas.collect()
    }

    pub fn item(&self, id: &str) -> Resultado<Option<Item>> {
        self.c
            .query_row("SELECT id, cofre_id, dados, versao FROM itens WHERE id = ?1", [id], |r| {
                Ok(Item { id: r.get(0)?, cofre_id: r.get(1)?, dados: r.get(2)?, versao: r.get(3)? })
            })
            .optional()
    }

    // ------------------------------------------------------------ alterações offline

    /// Cria ou edita um item na cópia local e põe a alteração na fila. Duas edições do mesmo item viram uma só
    /// (a última), mantendo a versão em que a primeira se baseou.
    pub fn salvar_item_local(&mut self, id: &str, cofre_id: &str, dados: &str) -> Resultado<()> {
        let tx = self.c.transaction()?;
        let atual: Option<i64> = tx.query_row("SELECT versao FROM itens WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        let na_fila: Option<(Option<i64>, i64)> = tx
            .query_row("SELECT versao_base, conflito FROM fila WHERE item_id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let versao_base = match &na_fila {
            Some((v, _)) => *v,
            None => atual,
        };
        tx.execute(
            "INSERT INTO itens (id, cofre_id, dados, versao) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET dados = excluded.dados, cofre_id = excluded.cofre_id",
            params![id, cofre_id, dados, atual.unwrap_or(0)],
        )?;
        tx.execute(
            "INSERT INTO fila (tipo, item_id, cofre_id, dados, versao_base) VALUES ('salvar_item', ?1, ?2, ?3, ?4)
             ON CONFLICT(item_id) DO UPDATE SET tipo = 'salvar_item', cofre_id = excluded.cofre_id, dados = excluded.dados",
            params![id, cofre_id, dados, versao_base],
        )?;
        tx.commit()
    }

    /// Apaga o item da cópia local e põe o apagamento na fila. Item criado offline e apagado antes de enviar some
    /// sem deixar rastro (nunca existiu no servidor).
    pub fn apagar_item_local(&mut self, id: &str) -> Resultado<()> {
        let tx = self.c.transaction()?;
        let local: Option<(String, i64)> = tx.query_row("SELECT cofre_id, versao FROM itens WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let na_fila: Option<Option<i64>> = tx.query_row("SELECT versao_base FROM fila WHERE item_id = ?1", [id], |r| r.get(0)).optional()?;
        tx.execute("DELETE FROM itens WHERE id = ?1", [id])?;
        match (na_fila, local) {
            (Some(None), _) => {
                tx.execute("DELETE FROM fila WHERE item_id = ?1", [id])?;
            }
            (Some(Some(base)), Some((cofre, _))) => {
                tx.execute(
                    "UPDATE fila SET tipo = 'apagar_item', dados = NULL, cofre_id = ?2, versao_base = ?3 WHERE item_id = ?1",
                    params![id, cofre, base],
                )?;
            }
            (None, Some((cofre, versao))) => {
                tx.execute(
                    "INSERT INTO fila (tipo, item_id, cofre_id, dados, versao_base) VALUES ('apagar_item', ?1, ?2, NULL, ?3)",
                    params![id, cofre, versao],
                )?;
            }
            _ => {}
        }
        tx.commit()
    }

    /// Mostra no app o texto que o usuário escreveu (e ainda não foi aceito) por cima da cópia do servidor,
    /// sem mexer na fila nem na versão.
    pub fn sobrepor_item_local(&mut self, id: &str, cofre_id: &str, dados: &str) -> Resultado<()> {
        self.c.execute(
            "INSERT INTO itens (id, cofre_id, dados, versao) VALUES (?1, ?2, ?3, 0)
             ON CONFLICT(id) DO UPDATE SET dados = excluded.dados, cofre_id = excluded.cofre_id",
            params![id, cofre_id, dados],
        )?;
        Ok(())
    }

    /// Tira da cópia local um item cujo apagamento ainda está na fila.
    pub fn esconder_item_local(&mut self, id: &str) -> Resultado<()> {
        self.c.execute("DELETE FROM itens WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn fila(&self) -> Resultado<Vec<Op>> {
        let mut q = self.c.prepare("SELECT seq, tipo, item_id, cofre_id, dados, versao_base, conflito FROM fila ORDER BY seq")?;
        let linhas = q.query_map([], |r| {
            Ok(Op {
                seq: r.get(0)?,
                tipo: Tipo::de(&r.get::<_, String>(1)?),
                item_id: r.get(2)?,
                cofre_id: r.get(3)?,
                dados: r.get(4)?,
                versao_base: r.get(5)?,
                conflito: r.get::<_, i64>(6)? != 0,
            })
        })?;
        linhas.collect()
    }

    /// O servidor aceitou: sai da fila e o item local ganha a versão nova.
    pub fn marcar_enviada(&mut self, seq: i64, nova_versao: Option<i64>) -> Resultado<()> {
        let tx = self.c.transaction()?;
        let item: Option<String> = tx.query_row("SELECT item_id FROM fila WHERE seq = ?1", [seq], |r| r.get(0)).optional()?;
        if let (Some(item), Some(v)) = (item, nova_versao) {
            tx.execute("UPDATE itens SET versao = ?2 WHERE id = ?1", params![item, v])?;
        }
        tx.execute("DELETE FROM fila WHERE seq = ?1", [seq])?;
        tx.commit()
    }

    /// O servidor respondeu 409: a alteração fica na fila, marcada, para o usuário decidir.
    pub fn marcar_conflito(&mut self, seq: i64) -> Resultado<()> {
        self.c.execute("UPDATE fila SET conflito = 1 WHERE seq = ?1", [seq])?;
        Ok(())
    }

    // ------------------------------------------------------------ metadados

    pub fn definir_meta(&self, chave: &str, valor: &str) -> Resultado<()> {
        self.c.execute("INSERT INTO meta (chave, valor) VALUES (?1, ?2) ON CONFLICT(chave) DO UPDATE SET valor = excluded.valor", params![chave, valor])?;
        Ok(())
    }

    pub fn meta(&self, chave: &str) -> Resultado<Option<String>> {
        self.c.query_row("SELECT valor FROM meta WHERE chave = ?1", [chave], |r| r.get(0)).optional()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn item(id: &str, v: i64) -> Item {
        Item { id: id.into(), cofre_id: "c1".into(), dados: format!("v1.n.{id}"), versao: v }
    }

    fn com_estado() -> Store {
        let mut s = Store::em_memoria().unwrap();
        s.substituir_estado(&[Cofre { id: "c1".into(), dados: "v1.n.cofre".into(), versao: 4 }], &[item("a", 3), item("b", 1)]).unwrap();
        s
    }

    #[test]
    fn guarda_e_le_a_copia_do_servidor() {
        let s = com_estado();
        assert_eq!(s.cofres().unwrap().len(), 1);
        assert_eq!(s.itens_do_cofre("c1").unwrap().len(), 2);
        assert_eq!(s.item("a").unwrap().unwrap().versao, 3);
        assert!(s.item("zzz").unwrap().is_none());
    }

    #[test]
    fn edicao_offline_entra_na_fila_com_a_versao_base() {
        let mut s = com_estado();
        s.salvar_item_local("a", "c1", "v1.n.editado").unwrap();
        let f = s.fila().unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].tipo, f[0].versao_base, f[0].dados.as_deref()), (Tipo::SalvarItem, Some(3), Some("v1.n.editado")));
        assert_eq!(s.item("a").unwrap().unwrap().dados, "v1.n.editado");
    }

    #[test]
    fn duas_edicoes_do_mesmo_item_viram_uma_com_a_versao_da_primeira() {
        let mut s = com_estado();
        s.salvar_item_local("a", "c1", "um").unwrap();
        s.salvar_item_local("a", "c1", "dois").unwrap();
        let f = s.fila().unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].versao_base, f[0].dados.as_deref()), (Some(3), Some("dois")));
    }

    #[test]
    fn item_criado_e_apagado_offline_nao_deixa_rastro() {
        let mut s = com_estado();
        s.salvar_item_local("novo", "c1", "x").unwrap();
        assert_eq!(s.fila().unwrap()[0].versao_base, None);
        s.apagar_item_local("novo").unwrap();
        assert!(s.fila().unwrap().is_empty());
        assert!(s.item("novo").unwrap().is_none());
    }

    #[test]
    fn apagar_item_do_servidor_vira_op_de_apagar() {
        let mut s = com_estado();
        s.apagar_item_local("b").unwrap();
        let f = s.fila().unwrap();
        assert_eq!((f[0].tipo, f[0].versao_base, f[0].dados.clone()), (Tipo::ApagarItem, Some(1), None));
        assert!(s.item("b").unwrap().is_none());
    }

    #[test]
    fn editar_depois_apagar_mantem_a_versao_base_original() {
        let mut s = com_estado();
        s.salvar_item_local("a", "c1", "x").unwrap();
        s.apagar_item_local("a").unwrap();
        let f = s.fila().unwrap();
        assert_eq!((f.len(), f[0].tipo, f[0].versao_base), (1, Tipo::ApagarItem, Some(3)));
    }

    #[test]
    fn enviar_tira_da_fila_e_grava_a_versao_nova() {
        let mut s = com_estado();
        s.salvar_item_local("a", "c1", "x").unwrap();
        let seq = s.fila().unwrap()[0].seq;
        s.marcar_enviada(seq, Some(4)).unwrap();
        assert!(s.fila().unwrap().is_empty());
        assert_eq!(s.item("a").unwrap().unwrap().versao, 4);
    }

    #[test]
    fn conflito_fica_na_fila_marcado() {
        let mut s = com_estado();
        s.salvar_item_local("a", "c1", "x").unwrap();
        let seq = s.fila().unwrap()[0].seq;
        s.marcar_conflito(seq).unwrap();
        assert!(s.fila().unwrap()[0].conflito);
    }

    #[test]
    fn trocar_a_copia_nao_perde_o_que_esta_na_fila() {
        let mut s = com_estado();
        s.salvar_item_local("a", "c1", "offline").unwrap();
        s.substituir_estado(&[Cofre { id: "c1".into(), dados: "v1.n.cofre".into(), versao: 5 }], &[item("a", 9)]).unwrap();
        assert_eq!(s.fila().unwrap().len(), 1);
        assert_eq!(s.item("a").unwrap().unwrap().versao, 9);
    }

    #[test]
    fn sobrevive_a_fechar_e_abrir_de_novo() {
        let dir = tempfile::tempdir().unwrap();
        let caminho = dir.path().join("cofre.db");
        {
            let mut s = Store::abrir(&caminho).unwrap();
            s.substituir_estado(&[], &[item("a", 2)]).unwrap();
            s.salvar_item_local("a", "c1", "pendente").unwrap();
            s.definir_meta("dono", "master").unwrap();
        }
        let s = Store::abrir(&caminho).unwrap();
        assert_eq!(s.fila().unwrap().len(), 1);
        assert_eq!(s.item("a").unwrap().unwrap().dados, "pendente");
        assert_eq!(s.meta("dono").unwrap().as_deref(), Some("master"));
    }
}
