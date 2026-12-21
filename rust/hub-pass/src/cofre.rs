//! O estado do cofre aberto com a chave desta máquina (porte de `abrirEstado` do hub-pass.ts).

use crate::{
    api::{self, Sessao},
    util::{comparar, erro, igual, ErroCli},
};
use loginhub_core::{
    cripto::{ad_aparelho, ad_cofre, ad_item, de_b64, decifrar, decifrar_json},
    pareamento::{abrir_selo, ad_selo, Conteudo, Par},
};
use serde::Deserialize;
use serde_json::{Map, Value};

pub struct CofreAberto {
    pub id: String,
    pub nome: String,
    pub chave: Vec<u8>,
}

/// Item aberto: o JSON inteiro fica como veio (cartão, documento, ícone…), para o `update` não perder nada.
pub struct ItemAberto {
    pub id: String,
    pub cofre_id: String,
    pub d: Map<String, Value>,
}

impl ItemAberto {
    pub fn s(&self, campo: &str) -> String {
        self.d.get(campo).and_then(Value::as_str).unwrap_or("").to_string()
    }
}

pub struct Aberto {
    pub s: Sessao,
    pub conta: Option<Vec<u8>>,
    pub cofres: Vec<CofreAberto>,
    pub itens: Vec<ItemAberto>,
}

#[derive(Deserialize)]
struct RegCofre {
    id: String,
    dados: String,
}
#[derive(Deserialize)]
struct RegItem {
    id: String,
    cofre_id: String,
    dados: String,
}
#[derive(Deserialize)]
struct RegAparelho {
    chave_por_aparelho: Option<String>,
    selo: Option<String>,
}
#[derive(Deserialize)]
struct Estado {
    dono: String,
    aparelho: Option<RegAparelho>,
    #[serde(default)]
    cofres: Vec<RegCofre>,
    #[serde(default)]
    itens: Vec<RegItem>,
}

#[derive(Deserialize)]
struct DadosCofre {
    nome: String,
    chave: String,
}

pub fn abrir_estado(s: &Sessao, estado: &Value) -> Result<(Option<Vec<u8>>, Vec<CofreAberto>, Vec<ItemAberto>), ErroCli> {
    let estado: Estado = serde_json::from_value(estado.clone()).or_else(|e| erro(format!("Estado do cofre inesperado: {e}")))?;
    let Some(ap) = estado.aparelho else { return erro("O servidor não devolveu a chave deste aparelho. Rode: hub-pass login") };
    let mut conta: Option<Vec<u8>> = None;
    let mut cofres: Vec<CofreAberto> = Vec::new();
    match (&ap.selo, &s.privada, &s.publica, &ap.chave_por_aparelho, &s.chave) {
        (Some(selo), Some(privada), Some(publica), _, _) if !selo.is_empty() => {
            let par = Par { publica: publica.clone(), privada: privada.clone() };
            match abrir_selo(&par, selo, &ad_selo(&estado.dono, &s.aparelho_id)) {
                Ok(Conteudo::Conta { chave }) => conta = Some(de_b64(&chave).or_else(|_| erro("Chave da conta ilegível."))?),
                // Alcance por cofre: o nome e a chave vêm no selo; o registro do cofre a máquina não consegue ler.
                Ok(Conteudo::Cofres { cofres: lista }) => {
                    for c in lista.into_iter().filter(|c| estado.cofres.iter().any(|x| x.id == c.id)) {
                        cofres.push(CofreAberto { id: c.id, nome: c.nome, chave: de_b64(&c.chave).or_else(|_| erro("Chave de cofre ilegível."))? });
                    }
                }
                Err(_) => return erro("A chave desta máquina não abre o cofre. Rode: hub-pass login"),
            }
        }
        (_, _, _, Some(embrulho), Some(chave)) => {
            let k = de_b64(chave).or_else(|_| erro("Chave da sessão ilegível."))?;
            match decifrar(&k, embrulho, &ad_aparelho(&estado.dono, &s.aparelho_id)) {
                Ok(c) => conta = Some(c),
                Err(_) => return erro("A chave deste aparelho não abre o cofre. Rode: hub-pass login"),
            }
        }
        _ => return erro("A sessão desta máquina não combina com a aprovação dela. Rode: hub-pass login"),
    }
    if let Some(c) = &conta {
        for r in &estado.cofres {
            match decifrar_json::<DadosCofre>(c, &r.dados, &ad_cofre(&estado.dono, &r.id)) {
                Ok(d) => cofres.push(CofreAberto { id: r.id.clone(), nome: d.nome, chave: de_b64(&d.chave).or_else(|_| erro("Chave de cofre ilegível."))? }),
                Err(_) => eprintln!("aviso: cofre {} não abriu (alterado fora do cofre?)", r.id),
            }
        }
    }
    let mut itens = Vec::new();
    for i in &estado.itens {
        let Some(cofre) = cofres.iter().find(|c| c.id == i.cofre_id) else { continue };
        match decifrar_json::<Map<String, Value>>(&cofre.chave, &i.dados, &ad_item(&i.cofre_id, &i.id)) {
            Ok(d) => itens.push(ItemAberto { id: i.id.clone(), cofre_id: i.cofre_id.clone(), d }),
            Err(_) => eprintln!("aviso: item {} não abriu (alterado fora do cofre?)", i.id),
        }
    }
    cofres.sort_by(|a, b| comparar(&a.nome, &b.nome));
    itens.sort_by(|a, b| comparar(&a.s("titulo"), &b.s("titulo")));
    Ok((conta, cofres, itens))
}

pub fn abrir() -> Result<Aberto, ErroCli> {
    let s = api::ler_sessao()?;
    let cred = format!("{}.{}", s.aparelho_id, s.token);
    let estado = match api::chamar(&s.api, "GET", "/cofre", None, Some(&cred)) {
        Ok(v) => v,
        Err(f) if f.status() == Some(401) => return erro("Esta máquina não está mais aprovada (revogada?). Rode: hub-pass login"),
        Err(f) => return Err(f.into()),
    };
    let (conta, cofres, itens) = abrir_estado(&s, &estado)?;
    Ok(Aberto { s, conta, cofres, itens })
}

pub fn achar_cofre<'a>(cofres: &'a [CofreAberto], nome: Option<&str>) -> Result<&'a CofreAberto, ErroCli> {
    let Some(nome) = nome else { return erro("Informe o cofre: --vault <nome>") };
    cofres.iter().find(|c| igual(&c.nome, nome) || c.id == nome).ok_or_else(|| {
        let nomes = cofres.iter().map(|c| c.nome.as_str()).collect::<Vec<_>>().join(", ");
        ErroCli { msg: format!("Cofre \"{nome}\" não existe. Cofres: {}", if nomes.is_empty() { "(nenhum)" } else { &nomes }), codigo: 1 }
    })
}

pub fn achar_item<'a>(itens: &'a [ItemAberto], cofre: &CofreAberto, titulo: Option<&str>) -> Result<&'a ItemAberto, ErroCli> {
    let Some(titulo) = titulo else { return erro("Informe o item: --item <título>") };
    let achados: Vec<&ItemAberto> = itens.iter().filter(|i| i.cofre_id == cofre.id && (i.id == titulo || igual(&i.s("titulo"), titulo))).collect();
    match achados.len() {
        0 => erro(format!("Item \"{titulo}\" não existe no cofre {}.", cofre.nome)),
        1 => Ok(achados[0]),
        n => erro(format!("Há {n} itens \"{titulo}\" no cofre {}; use --item <id>: {}", cofre.nome, achados.iter().map(|i| i.id.as_str()).collect::<Vec<_>>().join(", "))),
    }
}
