//! Sincronização: primeiro envia a fila de alterações feitas sem rede (cada uma condicionada à versão em que se
//! baseou, `se_versao`), depois baixa o estado do servidor para a cópia local. Conflito (409 CONFLITO) não perde
//! nada: a alteração fica na fila marcada, para o usuário decidir.

use loginhub_store::{Cofre, Item, Op, Store, Tipo};
use serde_json::{json, Value};

/// O que o servidor pode responder a uma escrita.
#[derive(Debug, PartialEq, Eq)]
pub enum Falha {
    /// Sem rede ou servidor fora do ar: tenta de novo depois, a fila continua.
    SemConexao,
    /// 409 CONFLITO: o item mudou no servidor; carrega a versão atual.
    Conflito(i64),
    /// 404: o item (ou cofre) não existe mais no servidor.
    NaoEncontrado,
    /// Outra recusa (400, 401, 403…): a alteração não vai passar sozinha.
    Recusada(u16, String),
}

/// A API do cofre vista pelo sincronizador (HTTP de verdade em `Http`, um falso nos testes).
pub trait Servidor {
    fn estado(&self) -> Result<Value, Falha>;
    /// Devolve a versão nova do item, se o servidor informar.
    fn salvar_item(&self, id: &str, cofre_id: &str, dados: &str, se_versao: Option<i64>) -> Result<Option<i64>, Falha>;
    fn apagar_item(&self, id: &str, se_versao: Option<i64>) -> Result<(), Falha>;
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Resumo {
    pub enviadas: usize,
    pub conflitos: usize,
    pub recusadas: usize,
    pub baixou: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Erro {
    Local(String),
    Rede,
}

/// Roda um ciclo: envia a fila na ordem e, se não caiu a rede, baixa o estado.
pub fn sincronizar(store: &mut Store, srv: &dyn Servidor) -> Result<Resumo, Erro> {
    let mut r = Resumo::default();
    let fila = store.fila().map_err(|e| Erro::Local(e.to_string()))?;
    for op in fila.iter().filter(|o| !o.conflito) {
        match enviar(srv, op) {
            Ok(versao) => {
                store.marcar_enviada(op.seq, versao).map_err(|e| Erro::Local(e.to_string()))?;
                r.enviadas += 1;
            }
            Err(Falha::SemConexao) => return Err(Erro::Rede),
            Err(Falha::NaoEncontrado) if op.tipo == Tipo::ApagarItem => {
                // Já não existe no servidor: o objetivo do apagamento está cumprido.
                store.marcar_enviada(op.seq, None).map_err(|e| Erro::Local(e.to_string()))?;
                r.enviadas += 1;
            }
            Err(Falha::Conflito(_)) | Err(Falha::NaoEncontrado) => {
                store.marcar_conflito(op.seq).map_err(|e| Erro::Local(e.to_string()))?;
                r.conflitos += 1;
            }
            Err(Falha::Recusada(..)) => {
                store.marcar_conflito(op.seq).map_err(|e| Erro::Local(e.to_string()))?;
                r.recusadas += 1;
            }
        }
    }
    baixar(store, srv)?;
    r.baixou = true;
    Ok(r)
}

fn enviar(srv: &dyn Servidor, op: &Op) -> Result<Option<i64>, Falha> {
    match op.tipo {
        Tipo::SalvarItem => srv.salvar_item(&op.item_id, &op.cofre_id, op.dados.as_deref().unwrap_or_default(), op.versao_base),
        Tipo::ApagarItem => srv.apagar_item(&op.item_id, op.versao_base).map(|_| None),
    }
}

/// Troca a cópia local pelo estado do servidor. Alterações que ainda estão na fila (conflito ou recusa) continuam
/// à vista no app: o item local mostra o que o usuário escreveu até ele resolver.
pub fn baixar(store: &mut Store, srv: &dyn Servidor) -> Result<(), Erro> {
    let estado = srv.estado().map_err(|_| Erro::Rede)?;
    let cofres: Vec<Cofre> = estado["cofres"].as_array().into_iter().flatten().filter_map(cofre_de).collect();
    let itens: Vec<Item> = estado["itens"].as_array().into_iter().flatten().filter_map(item_de).collect();
    let pendentes = store.fila().map_err(|e| Erro::Local(e.to_string()))?;
    store.substituir_estado(&cofres, &itens).map_err(|e| Erro::Local(e.to_string()))?;
    for op in pendentes.iter().filter(|o| o.tipo == Tipo::SalvarItem) {
        if let Some(d) = &op.dados {
            // Reaplica o texto do usuário por cima da cópia do servidor sem mexer na fila (a versão base fica).
            store.sobrepor_item_local(&op.item_id, &op.cofre_id, d).map_err(|e| Erro::Local(e.to_string()))?;
        }
    }
    for op in pendentes.iter().filter(|o| o.tipo == Tipo::ApagarItem) {
        store.esconder_item_local(&op.item_id).map_err(|e| Erro::Local(e.to_string()))?;
    }
    Ok(())
}

fn cofre_de(v: &Value) -> Option<Cofre> {
    Some(Cofre { id: v["id"].as_str()?.into(), dados: v["dados"].as_str()?.into(), versao: v["versao"].as_i64().unwrap_or(1) })
}

fn item_de(v: &Value) -> Option<Item> {
    Some(Item { id: v["id"].as_str()?.into(), cofre_id: v["cofre_id"].as_str()?.into(), dados: v["dados"].as_str()?.into(), versao: v["versao"].as_i64().unwrap_or(1) })
}

// ------------------------------------------------------------ HTTP

/// Servidor de verdade: a API do LoginHUB com o cabeçalho da máquina aprovada (`x-cofre-aparelho: <id>.<token>`).
pub struct Http {
    pub api: String,
    pub aparelho: String,
}

impl Http {
    fn chamar(&self, metodo: &str, caminho: &str, corpo: Option<&Value>) -> Result<Value, Falha> {
        let url = format!("{}{}", self.api.trim_end_matches('/'), caminho);
        let req = ureq::request(metodo, &url).set("x-cofre-aparelho", &self.aparelho).set("User-Agent", "loginhub-sync/0.1").timeout(std::time::Duration::from_secs(30));
        let resp = match corpo {
            Some(c) => req.send_json(c),
            None => req.call(),
        };
        match resp {
            Ok(r) => Ok(r.into_json::<Value>().unwrap_or(Value::Null)),
            Err(ureq::Error::Status(status, r)) => {
                let dados = r.into_json::<Value>().unwrap_or(Value::Null);
                Err(match (status, dados["error"].as_str()) {
                    (409, Some("CONFLITO")) => Falha::Conflito(dados["versao"].as_i64().unwrap_or(0)),
                    (404, _) => Falha::NaoEncontrado,
                    (s, _) if s >= 500 => Falha::SemConexao,
                    (s, _) => Falha::Recusada(s, dados["message"].as_str().unwrap_or("").to_string()),
                })
            }
            Err(_) => Err(Falha::SemConexao),
        }
    }
}

impl Servidor for Http {
    fn estado(&self) -> Result<Value, Falha> {
        self.chamar("GET", "/cofre", None)
    }

    fn salvar_item(&self, id: &str, cofre_id: &str, dados: &str, se_versao: Option<i64>) -> Result<Option<i64>, Falha> {
        let mut corpo = json!({ "cofre_id": cofre_id, "dados": dados });
        if let Some(v) = se_versao {
            corpo["se_versao"] = json!(v);
        }
        self.chamar("PUT", &format!("/cofre/itens/{id}"), Some(&corpo)).map(|r| r["versao"].as_i64())
    }

    fn apagar_item(&self, id: &str, se_versao: Option<i64>) -> Result<(), Falha> {
        let caminho = match se_versao {
            Some(v) => format!("/cofre/itens/{id}?se_versao={v}"),
            None => format!("/cofre/itens/{id}"),
        };
        self.chamar("DELETE", &caminho, None).map(|_| ())
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    /// Servidor falso em memória, com a mesma regra de versão do real (sobe 1 a cada escrita).
    struct Falso {
        itens: RefCell<HashMap<String, (String, String, i64)>>,
        fora: bool,
    }

    impl Falso {
        fn novo(itens: &[(&str, &str, i64)]) -> Falso {
            Falso { itens: RefCell::new(itens.iter().map(|(i, d, v)| (i.to_string(), ("c1".to_string(), d.to_string(), *v))).collect()), fora: false }
        }
    }

    impl Servidor for Falso {
        fn estado(&self) -> Result<Value, Falha> {
            if self.fora {
                return Err(Falha::SemConexao);
            }
            let itens: Vec<Value> = self.itens.borrow().iter().map(|(id, (c, d, v))| json!({ "id": id, "cofre_id": c, "dados": d, "versao": v })).collect();
            Ok(json!({ "cofres": [{ "id": "c1", "dados": "v1.n.cofre", "versao": 1 }], "itens": itens }))
        }

        fn salvar_item(&self, id: &str, cofre_id: &str, dados: &str, se: Option<i64>) -> Result<Option<i64>, Falha> {
            if self.fora {
                return Err(Falha::SemConexao);
            }
            let mut m = self.itens.borrow_mut();
            let atual = m.get(id).map(|x| x.2);
            if let (Some(e), Some(a)) = (se, atual) {
                if e != a {
                    return Err(Falha::Conflito(a));
                }
            }
            let nova = atual.unwrap_or(0) + 1;
            m.insert(id.into(), (cofre_id.into(), dados.into(), nova));
            Ok(Some(nova))
        }

        fn apagar_item(&self, id: &str, se: Option<i64>) -> Result<(), Falha> {
            if self.fora {
                return Err(Falha::SemConexao);
            }
            let mut m = self.itens.borrow_mut();
            let Some(a) = m.get(id).map(|x| x.2) else { return Err(Falha::NaoEncontrado) };
            if se.is_some_and(|e| e != a) {
                return Err(Falha::Conflito(a));
            }
            m.remove(id);
            Ok(())
        }
    }

    fn app_com(srv: &Falso) -> Store {
        let mut s = Store::em_memoria().unwrap();
        baixar(&mut s, srv).unwrap();
        s
    }

    #[test]
    fn baixa_o_estado_do_servidor() {
        let srv = Falso::novo(&[("a", "v1.n.a", 3)]);
        let s = app_com(&srv);
        assert_eq!(s.item("a").unwrap().unwrap().versao, 3);
        assert_eq!(s.cofres().unwrap().len(), 1);
    }

    #[test]
    fn edicao_offline_sobe_e_a_versao_local_acompanha() {
        let srv = Falso::novo(&[("a", "v1.n.a", 3)]);
        let mut s = app_com(&srv);
        s.salvar_item_local("a", "c1", "v1.n.editado").unwrap();
        let r = sincronizar(&mut s, &srv).unwrap();
        assert_eq!((r.enviadas, r.conflitos), (1, 0));
        assert!(s.fila().unwrap().is_empty());
        assert_eq!(srv.itens.borrow()["a"].1, "v1.n.editado");
        assert_eq!(s.item("a").unwrap().unwrap().versao, 4);
    }

    #[test]
    fn item_criado_offline_sobe_sem_condicao() {
        let srv = Falso::novo(&[]);
        let mut s = app_com(&srv);
        s.salvar_item_local("novo", "c1", "v1.n.novo").unwrap();
        sincronizar(&mut s, &srv).unwrap();
        assert!(srv.itens.borrow().contains_key("novo"));
    }

    #[test]
    fn conflito_nao_sobrescreve_o_servidor_e_fica_na_fila() {
        let srv = Falso::novo(&[("a", "v1.n.a", 3)]);
        let mut s = app_com(&srv);
        s.salvar_item_local("a", "c1", "v1.n.do-app").unwrap();
        // Enquanto o app estava sem rede, outra máquina mudou o item.
        srv.salvar_item("a", "c1", "v1.n.da-outra", Some(3)).unwrap();
        let r = sincronizar(&mut s, &srv).unwrap();
        assert_eq!((r.enviadas, r.conflitos), (0, 1));
        assert_eq!(srv.itens.borrow()["a"].1, "v1.n.da-outra");
        let f = s.fila().unwrap();
        assert!(f.len() == 1 && f[0].conflito);
        // O app continua mostrando o que o usuário escreveu, mas já com a versão nova do servidor como base de leitura.
        assert_eq!(s.item("a").unwrap().unwrap().dados, "v1.n.do-app");
    }

    #[test]
    fn sem_rede_mantem_a_fila_inteira() {
        let mut srv = Falso::novo(&[("a", "v1.n.a", 3)]);
        let mut s = app_com(&srv);
        s.salvar_item_local("a", "c1", "x").unwrap();
        srv.fora = true;
        assert_eq!(sincronizar(&mut s, &srv), Err(Erro::Rede));
        assert_eq!(s.fila().unwrap().len(), 1);
        assert!(!s.fila().unwrap()[0].conflito);
    }

    #[test]
    fn apagar_offline_sobe_e_apagar_o_que_ja_sumiu_conta_como_feito() {
        let srv = Falso::novo(&[("a", "v1.n.a", 1), ("b", "v1.n.b", 1)]);
        let mut s = app_com(&srv);
        s.apagar_item_local("a").unwrap();
        s.apagar_item_local("b").unwrap();
        srv.itens.borrow_mut().remove("b");
        let r = sincronizar(&mut s, &srv).unwrap();
        assert_eq!((r.enviadas, r.conflitos), (2, 0));
        assert!(srv.itens.borrow().is_empty());
        assert!(s.fila().unwrap().is_empty());
    }

    #[test]
    fn apagar_item_que_outra_maquina_editou_vira_conflito() {
        let srv = Falso::novo(&[("a", "v1.n.a", 1)]);
        let mut s = app_com(&srv);
        s.apagar_item_local("a").unwrap();
        srv.salvar_item("a", "c1", "v1.n.editado-la", Some(1)).unwrap();
        let r = sincronizar(&mut s, &srv).unwrap();
        assert_eq!(r.conflitos, 1);
        assert!(srv.itens.borrow().contains_key("a"));
        // Apagamento pendente continua escondido no app.
        assert!(s.item("a").unwrap().is_none());
    }

    #[test]
    fn conflito_marcado_nao_e_reenviado_a_cada_ciclo() {
        let srv = Falso::novo(&[("a", "v1.n.a", 3)]);
        let mut s = app_com(&srv);
        s.salvar_item_local("a", "c1", "meu").unwrap();
        srv.salvar_item("a", "c1", "outro", Some(3)).unwrap();
        sincronizar(&mut s, &srv).unwrap();
        let r = sincronizar(&mut s, &srv).unwrap();
        assert_eq!((r.enviadas, r.conflitos), (0, 0));
        assert_eq!(srv.itens.borrow()["a"].1, "outro");
    }
}
