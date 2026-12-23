//! Estado do cofre no navegador (porte de `useCofre.ts`, só a parte sem tela): abrir a chave da conta pela palavra-passe, pelo kit
//! ou pela digital, abrir cofres próprios e compartilhados e os itens, e cifrar de volta registros de cofre e itens. O item é um
//! JSON solto (`Value`): campos que a tela não conhece (cartão, documento, entrada…) atravessam a edição sem se perder.

use crate::compartilhar::{abrir_cofre_selado, abrir_par, codigo_da_chave, RegistroPar};
use crate::cripto::{self, ad_cofre, ad_conta_kit, ad_conta_prf, ad_conta_senha, ad_item, b64, chave_do_kit, chave_do_prf, chave_mestra_de, cifrar_json, de_b64, decifrar, decifrar_json, Erro, Kdf};
use crate::pareamento::Par;
use serde_json::{json, Map, Value};
use unicode_normalization::UnicodeNormalization;

fn t(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

fn ot(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| x.as_str()).map(String::from)
}

/// `data:image/(png|jpeg|webp);base64,…` de até 28 KB, como o `imagemDoCofreValida`.
pub fn imagem_do_cofre_valida(s: &str) -> bool {
    s.len() <= 28 * 1024
        && ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/webp;base64,"].iter().any(|p| s.starts_with(p))
        && s.split_once(',').is_some_and(|(_, b)| !b.is_empty() && b.chars().all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)))
}

#[derive(Debug, Clone, PartialEq)]
pub struct CofreAberto {
    pub id: String,
    pub nome: String,
    pub chave: Vec<u8>,
    pub icone: Option<String>,
    pub cor: Option<String>,
    pub imagem: Option<String>,
    pub ordem: Option<f64>,
    pub geracao: Option<i64>,
    /// Id do cofre pai (sub-cofre de um nível): vive só no registro cifrado; ausente = cofre principal.
    pub pai: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CofreCompartilhado {
    pub base: CofreAberto,
    /// `leitura` ou `escrita`.
    pub papel: String,
    pub dono: String,
    pub dono_nome: Option<String>,
    pub selo: String,
    pub dono_codigo: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NaoVerificado {
    pub id: String,
    pub dono: String,
    pub dono_nome: Option<String>,
    /// `selo` ou `codigo`.
    pub motivo: &'static str,
    pub codigo_novo: Option<String>,
    pub codigo_fixado: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ItemAberto {
    pub id: String,
    pub cofre_id: String,
    pub atualizado_em: String,
    pub dados: Value,
}

impl ItemAberto {
    pub fn texto(&self, campo: &str) -> String {
        t(&self.dados, campo)
    }
}

#[derive(Debug, Default, Clone)]
pub struct Aberto {
    pub cofres: Vec<CofreAberto>,
    pub compartilhados: Vec<CofreCompartilhado>,
    pub nao_verificados: Vec<NaoVerificado>,
    pub itens: Vec<ItemAberto>,
    pub par: Option<Par>,
    /// Par no formato antigo: a tela devolve ao servidor (`PUT /cofre/pessoa`), recifrado.
    pub regravar_par: Option<RegistroPar>,
    /// Códigos de dono vistos pela 1ª vez: a tela os fixa (dono do cofre → código).
    pub a_fixar: Vec<(String, String)>,
    pub ilegiveis: u32,
}

/// `localeCompare('pt-BR')` aproximado: sem acento e sem caixa; empate, o texto original.
pub fn chave_de_ordem(s: &str) -> (String, String) {
    (s.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect::<String>().to_lowercase(), s.to_string())
}

fn abrir_registro(conta: &[u8], dono: &str, c: &Value) -> Result<CofreAberto, Erro> {
    let id = t(c, "id");
    let d: Value = decifrar_json(conta, &t(c, "dados"), &ad_cofre(dono, &id))?;
    Ok(CofreAberto {
        nome: t(&d, "nome"),
        chave: de_b64(&t(&d, "chave"))?,
        icone: ot(&d, "icone"),
        cor: ot(&d, "cor"),
        imagem: ot(&d, "imagem").filter(|i| imagem_do_cofre_valida(i)),
        ordem: d.get("ordem").and_then(|o| o.as_f64()),
        geracao: c.get("geracao").and_then(|g| g.as_i64()),
        pai: ot(&d, "pai").filter(|p| !p.is_empty() && *p != id),
        id,
    })
}

/// Abre tudo o que o estado (`GET /cofre`) traz com a chave da conta. `fixado(dono_do_cofre)` devolve o código que a pessoa já fixou.
pub fn abrir_tudo(conta: &[u8], estado: &Value, fixado: &dyn Fn(&str) -> Option<String>) -> Aberto {
    let dono = t(estado, "dono");
    let lista = |k: &str| estado.get(k).and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut r = Aberto::default();
    for c in lista("cofres") {
        match abrir_registro(conta, &dono, &c) {
            Ok(a) => r.cofres.push(a),
            Err(_) => r.ilegiveis += 1,
        }
    }
    if let Some(p) = estado.get("pessoa").filter(|p| !p.is_null()) {
        match abrir_par(conta, &dono, &RegistroPar { chave_publica: t(p, "chave_publica"), chave_privada: t(p, "chave_privada") }) {
            Ok((par, regravar)) => {
                r.par = Some(par);
                r.regravar_par = regravar;
            }
            Err(_) => r.ilegiveis += 1,
        }
    }
    let mut abertos_ids = Vec::new();
    for c in lista("compartilhados") {
        let (id, dono_c) = (t(&c, "id"), t(&c, "dono"));
        let recusa = |motivo, novo: Option<String>, fix: Option<String>| NaoVerificado { id: id.clone(), dono: dono_c.clone(), dono_nome: ot(&c, "dono_nome"), motivo, codigo_novo: novo, codigo_fixado: fix };
        let (Some(par), Some(pub_dono)) = (r.par.as_ref(), ot(&c, "dono_chave_publica").filter(|s| !s.is_empty())) else {
            r.nao_verificados.push(recusa("selo", None, None));
            continue;
        };
        match abrir_cofre_selado(par, &t(&c, "chave_selada"), &id, &dono_c, &dono, &pub_dono) {
            Ok(d) => {
                let codigo = codigo_da_chave(&pub_dono);
                match fixado(&dono_c) {
                    Some(f) if f != codigo => {
                        r.nao_verificados.push(recusa("codigo", Some(codigo), Some(f)));
                        continue;
                    }
                    Some(_) => {}
                    None => r.a_fixar.push((dono_c.clone(), codigo.clone())),
                }
                let Ok(chave) = de_b64(&d.chave) else {
                    r.nao_verificados.push(recusa("selo", None, None));
                    continue;
                };
                abertos_ids.push(id.clone());
                r.compartilhados.push(CofreCompartilhado {
                    base: CofreAberto { id: id.clone(), nome: d.nome, chave, icone: d.icone, cor: d.cor, imagem: None, ordem: None, geracao: c.get("geracao").and_then(|g| g.as_i64()), pai: None },
                    papel: t(&c, "papel"),
                    dono: dono_c.clone(),
                    dono_nome: ot(&c, "dono_nome"),
                    selo: t(&c, "chave_selada"),
                    dono_codigo: codigo,
                });
            }
            Err(_) => r.nao_verificados.push(recusa("selo", None, None)),
        }
    }
    let mut brutos = lista("itens");
    for c in lista("compartilhados") {
        if abertos_ids.contains(&t(&c, "id")) {
            brutos.extend(c.get("itens").and_then(|i| i.as_array()).cloned().unwrap_or_default());
        }
    }
    for i in brutos {
        let cofre_id = t(&i, "cofre_id");
        let Some(chave) = r.cofres.iter().map(|c| (&c.id, &c.chave)).chain(r.compartilhados.iter().map(|c| (&c.base.id, &c.base.chave))).find(|(id, _)| **id == cofre_id).map(|(_, k)| k.clone()) else {
            r.ilegiveis += 1;
            continue;
        };
        let id = t(&i, "id");
        match decifrar_json::<Value>(&chave, &t(&i, "dados"), &ad_item(&cofre_id, &id)) {
            Ok(d) if d.is_object() => r.itens.push(ItemAberto { atualizado_em: i.get("atualizado_em").map(|a| a.as_str().map(String::from).unwrap_or_else(|| a.to_string())).unwrap_or_default(), id, cofre_id, dados: d }),
            _ => r.ilegiveis += 1,
        }
    }
    r.cofres.sort_by(|a, b| a.ordem.unwrap_or(f64::INFINITY).total_cmp(&b.ordem.unwrap_or(f64::INFINITY)).then_with(|| chave_de_ordem(&a.nome).cmp(&chave_de_ordem(&b.nome))));
    r.compartilhados.sort_by_key(|c| chave_de_ordem(&c.base.nome));
    r.itens.sort_by_key(|i| chave_de_ordem(&i.texto("titulo")));
    r
}

// ------------------------------------------------------------ chave da conta

/// Chave da conta pela palavra-passe (`ChaveErrada` se não abre). Argon2id, lento.
pub fn abrir_conta_com_senha(palavra: &str, conta: &Value, dono: &str) -> Result<Vec<u8>, Erro> {
    let kdf: Kdf = serde_json::from_value(conta.get("kdf").cloned().unwrap_or(Value::Null)).map_err(|e| Erro::Json(e.to_string()))?;
    decifrar(&chave_mestra_de(palavra, &kdf)?, &t(conta, "chave_por_senha"), &ad_conta_senha(dono))
}

pub fn abrir_conta_com_kit(kit_texto: &str, conta: &Value, dono: &str) -> Result<Vec<u8>, Erro> {
    decifrar(&chave_do_kit(&cripto::kit_de_texto(kit_texto)?), &t(conta, "chave_por_kit"), &ad_conta_kit(dono))
}

pub fn abrir_conta_com_prf(segredo: &[u8], digital: &Value, dono: &str) -> Result<Vec<u8>, Erro> {
    decifrar(&chave_do_prf(segredo), &t(digital, "chave_por_digital"), &ad_conta_prf(dono, &t(digital, "credencial_id")))
}

/// Corpo de `POST /cofre/conta` e o kit (texto) a mostrar UMA vez; devolve também a chave da conta.
pub fn nova_conta(palavra: &str, dono: &str) -> Result<(Value, String, Vec<u8>), Erro> {
    let kdf = cripto::novos_parametros_kdf()?;
    let mestra = chave_mestra_de(palavra, &kdf)?;
    let conta = cripto::nova_chave()?;
    let (kit, texto) = cripto::novo_kit()?;
    let corpo = json!({
        "kdf": kdf,
        "chave_por_senha": cripto::cifrar(&mestra, &conta, &ad_conta_senha(dono))?,
        "chave_por_kit": cripto::cifrar(&chave_do_kit(&kit), &conta, &ad_conta_kit(dono))?,
    });
    Ok((corpo, texto, conta))
}

/// Corpo de `PUT /cofre/conta` (palavra-passe nova).
pub fn trocar_senha(nova: &str, conta: &[u8], dono: &str) -> Result<Value, Erro> {
    let kdf = cripto::novos_parametros_kdf()?;
    let mestra = chave_mestra_de(nova, &kdf)?;
    Ok(json!({ "kdf": kdf, "chave_por_senha": cripto::cifrar(&mestra, conta, &ad_conta_senha(dono))? }))
}

// ------------------------------------------------------------ registros cifrados

/// O que vai cifrado no registro do cofre: nome, chave e, quando existem, ícone, cor, imagem, ordem e o cofre pai.
pub fn dados_do_cofre(c: &CofreAberto) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("nome".into(), json!(c.nome));
    m.insert("chave".into(), json!(b64(&c.chave)));
    if let Some(i) = c.icone.as_ref().filter(|s| !s.is_empty()) { m.insert("icone".into(), json!(i)); }
    if let Some(i) = c.cor.as_ref().filter(|s| !s.is_empty()) { m.insert("cor".into(), json!(i)); }
    if let Some(i) = c.imagem.as_ref().filter(|i| imagem_do_cofre_valida(i)) { m.insert("imagem".into(), json!(i)); }
    if let Some(p) = c.pai.as_ref().filter(|p| !p.is_empty() && **p != c.id) { m.insert("pai".into(), json!(p)); }
    if let Some(o) = c.ordem { m.insert("ordem".into(), if o.fract() == 0.0 { json!(o as i64) } else { json!(o) }); }
    m
}

/// Uma marca conhecida do catálogo (`marcas.rs`, gerado): cor oficial, desenho 24x24 (vazio = só a inicial) e como reconhecê-la.
pub struct Marca {
    pub id: &'static str,
    pub nome: &'static str,
    pub hex: &'static str,
    pub caminho: &'static str,
    pub hosts: &'static [&'static str],
    pub palavras: &'static [&'static str],
}

/// O ícone de marca de um item de login.
#[derive(Clone, Copy)]
pub enum IconeDeMarca {
    Gmail,
    Outlook,
    Catalogo(&'static Marca),
}

fn sem_acento(t: &str) -> String {
    t.chars().map(|c| match c { 'á' | 'à' | 'â' | 'ã' | 'ä' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'í' | 'ì' | 'î' | 'ï' => 'i', 'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o', 'ú' | 'ù' | 'û' | 'ü' => 'u', 'ç' => 'c', c => c }).collect()
}

/// `" palavra1 palavra2 "`: minúsculas, sem acento, só letras e números separados por um espaço (para achar frases inteiras no título).
fn palavras_do_titulo(t: &str) -> String {
    let mut r = String::from(" ");
    for p in sem_acento(&t.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()) {
        r.push_str(p);
        r.push(' ');
    }
    r
}

fn host_do_endereco(url: &str) -> String {
    let sem_esquema = url.trim().split("://").last().unwrap_or("");
    let h = sem_esquema.split(['/', '?', '#']).next().unwrap_or("").rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("").to_lowercase();
    h.strip_prefix("www.").map(String::from).unwrap_or(h)
}

fn host_confere(host: &str, base: &str) -> bool {
    host == base || host.strip_suffix(base).is_some_and(|r| r.ends_with('.'))
}

const HOSTS_GMAIL: [&str; 3] = ["mail.google.com", "gmail.com", "googlemail.com"];
const HOSTS_OUTLOOK: [&str; 7] = ["outlook.com", "outlook.live.com", "outlook.office.com", "outlook.office365.com", "hotmail.com", "live.com", "outlook.com.br"];

fn dominio_do_usuario(usuario: &str) -> Option<IconeDeMarca> {
    let d = usuario.trim().rsplit_once('@')?.1.trim().to_lowercase();
    if HOSTS_GMAIL.iter().any(|h| host_confere(&d, h)) { return Some(IconeDeMarca::Gmail); }
    let primeiro = d.split('.').next().unwrap_or("");
    if matches!(primeiro, "outlook" | "hotmail" | "live" | "msn") || HOSTS_OUTLOOK.iter().any(|h| host_confere(&d, h)) { return Some(IconeDeMarca::Outlook); }
    None
}

/// Qual ícone de marca o item de login ganha sozinho. O que o item É vale primeiro: o endereço do site e, depois, as palavras do título
/// (um login do AnyDesk com conta Gmail continua sendo AnyDesk). Só quando o item é um e-mail (título com "e-mail", "mail", "webmail"…)
/// e nenhuma marca foi reconhecida, o domínio do usuário (`@gmail.com`, `@outlook.com`…) escolhe entre Gmail e Outlook.
pub fn marca_do_item(titulo: &str, usuario: &str, url: &str) -> Option<IconeDeMarca> {
    let host = host_do_endereco(url);
    if !host.is_empty() {
        if HOSTS_GMAIL.iter().any(|h| host_confere(&host, h)) { return Some(IconeDeMarca::Gmail); }
        if HOSTS_OUTLOOK.iter().any(|h| host_confere(&host, h)) { return Some(IconeDeMarca::Outlook); }
        let melhor = super::marcas::MARCAS.iter().flat_map(|m| m.hosts.iter().filter(|h| host_confere(&host, h)).map(move |h| (h.len(), m))).max_by_key(|(n, _)| *n);
        if let Some((_, m)) = melhor { return Some(IconeDeMarca::Catalogo(m)); }
    }
    let t = palavras_do_titulo(titulo);
    let tem = |p: &str| { let q = palavras_do_titulo(p); t.contains(&q) };
    if tem("gmail") { return Some(IconeDeMarca::Gmail); }
    if tem("outlook") || tem("hotmail") { return Some(IconeDeMarca::Outlook); }
    let melhor = super::marcas::MARCAS.iter().flat_map(|m| m.palavras.iter().filter(|p| tem(p)).map(move |p| (p.len(), m))).max_by_key(|(n, _)| *n);
    let titulo_de_email = ["email", "e mail", "mail", "webmail", "correio"].iter().any(|p| tem(p));
    if let Some((_, m)) = melhor {
        // "E-mail Google" / "Conta de e-mail Microsoft": a conta de e-mail é Gmail ou Outlook (pelo domínio do usuário); sem domínio, fica a marca geral.
        if titulo_de_email && matches!(m.id, "google" | "microsoft") { return dominio_do_usuario(usuario).or(Some(IconeDeMarca::Catalogo(m))); }
        return Some(IconeDeMarca::Catalogo(m));
    }
    if ["email", "e mail", "mail", "webmail", "correio"].iter().any(|p| tem(p)) { return dominio_do_usuario(usuario); }
    None
}

/// O pai que vale para a tela: só de um nível e só entre cofres próprios. Pai que sumiu, que é o próprio cofre ou que também é sub-cofre = raiz.
pub fn pai_efetivo<'a>(cofres: &'a [CofreAberto], c: &CofreAberto) -> Option<&'a str> {
    let p = c.pai.as_deref().filter(|p| *p != c.id)?;
    let pai = cofres.iter().find(|x| x.id == p)?;
    pai.pai.is_none().then_some(pai.id.as_str())
}

/// Confere se `id` (cofre novo = `None`) pode ficar dentro de `pai`. Códigos: `PAI_INVALIDO` (não existe ou é ele mesmo), `PAI_E_SUBCOFRE`
/// (só um nível) e `COFRE_TEM_SUBCOFRES` (quem já tem sub-cofres não vira sub-cofre).
pub fn validar_pai(cofres: &[CofreAberto], id: Option<&str>, pai: Option<&str>) -> Result<(), &'static str> {
    let Some(pai) = pai else { return Ok(()) };
    if Some(pai) == id { return Err("PAI_INVALIDO"); }
    let Some(p) = cofres.iter().find(|x| x.id == pai) else { return Err("PAI_INVALIDO") };
    if pai_efetivo(cofres, p).is_some() { return Err("PAI_E_SUBCOFRE"); }
    if id.is_some_and(|i| cofres.iter().any(|x| x.pai.as_deref() == Some(i))) { return Err("COFRE_TEM_SUBCOFRES"); }
    Ok(())
}

pub fn cifrar_cofre(conta: &[u8], dono: &str, c: &CofreAberto) -> Result<String, Erro> {
    cifrar_json(conta, &dados_do_cofre(c), &ad_cofre(dono, &c.id))
}

pub fn cifrar_item(chave_do_cofre: &[u8], cofre_id: &str, item_id: &str, dados: &Value) -> Result<String, Erro> {
    cifrar_json(chave_do_cofre, dados, &ad_item(cofre_id, item_id))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn estado_de_teste(conta: &[u8], dono: &str) -> (Value, Vec<u8>) {
        let chave_cofre = cripto::nova_chave().unwrap();
        let c = CofreAberto { id: "c1".into(), nome: "Geral".into(), chave: chave_cofre.clone(), icone: Some("casa".into()), cor: None, imagem: None, ordem: Some(0.0), geracao: Some(1), pai: None };
        let item = json!({ "titulo": "Banco", "usuario": "ana", "senha": "s", "url": "", "totp": "", "notas": "", "tipo": "login", "campo_novo_desconhecido": [1, 2] });
        let estado = json!({
            "dono": dono, "conta": null,
            "cofres": [{ "id": "c1", "dados": cifrar_cofre(conta, dono, &c).unwrap(), "geracao": 1 }],
            "itens": [{ "id": "i1", "cofre_id": "c1", "dados": cifrar_item(&chave_cofre, "c1", "i1", &item).unwrap(), "atualizado_em": "2026-01-01T00:00:00Z" }],
            "pessoa": null, "compartilhados": [], "membros": [], "digitais": []
        });
        (estado, chave_cofre)
    }

    fn cofre_de_teste(id: &str, pai: Option<&str>) -> CofreAberto {
        CofreAberto { id: id.into(), nome: id.into(), chave: vec![1; 32], icone: None, cor: None, imagem: None, ordem: None, geracao: None, pai: pai.map(String::from) }
    }

    #[test]
    fn o_pai_atravessa_o_registro_cifrado_e_cofre_antigo_abre_sem_pai() {
        let conta = [6u8; 32];
        let filho = cofre_de_teste("f1", Some("p1"));
        let estado = json!({ "dono": "u:9", "conta": null, "cofres": [
            { "id": "f1", "dados": cifrar_cofre(&conta, "u:9", &filho).unwrap(), "geracao": 0 },
            { "id": "p1", "dados": cifrar_cofre(&conta, "u:9", &cofre_de_teste("p1", None)).unwrap(), "geracao": 0 }],
            "itens": [], "pessoa": null, "compartilhados": [], "membros": [], "digitais": [] });
        let a = abrir_tudo(&conta, &estado, &|_| None);
        assert_eq!(a.ilegiveis, 0);
        assert_eq!(a.cofres.iter().find(|c| c.id == "f1").unwrap().pai.as_deref(), Some("p1"));
        assert_eq!(a.cofres.iter().find(|c| c.id == "p1").unwrap().pai, None);
        assert!(!dados_do_cofre(&cofre_de_teste("p1", None)).contains_key("pai"));
        assert!(!dados_do_cofre(&cofre_de_teste("x", Some("x"))).contains_key("pai"));
    }

    #[test]
    fn regras_do_cofre_pai() {
        let l = vec![cofre_de_teste("a", None), cofre_de_teste("b", Some("a")), cofre_de_teste("c", None), cofre_de_teste("d", Some("sumiu"))];
        assert_eq!(validar_pai(&l, Some("c"), Some("a")), Ok(()));
        assert_eq!(validar_pai(&l, None, Some("a")), Ok(()));
        assert_eq!(validar_pai(&l, Some("c"), None), Ok(()));
        assert_eq!(validar_pai(&l, Some("c"), Some("c")), Err("PAI_INVALIDO"));
        assert_eq!(validar_pai(&l, Some("c"), Some("nao")), Err("PAI_INVALIDO"));
        assert_eq!(validar_pai(&l, Some("c"), Some("b")), Err("PAI_E_SUBCOFRE"));
        assert_eq!(validar_pai(&l, Some("a"), Some("c")), Err("COFRE_TEM_SUBCOFRES"));
        assert_eq!(pai_efetivo(&l, &l[1]), Some("a"));
        assert_eq!(pai_efetivo(&l, &l[3]), None);
        assert_eq!(pai_efetivo(&l, &l[0]), None);
        assert_eq!(validar_pai(&l, Some("c"), Some("d")), Ok(()));
    }

    #[test]
    fn abre_cofres_e_itens_sem_perder_campos_desconhecidos() {
        let conta = [4u8; 32];
        let (estado, chave) = estado_de_teste(&conta, "u:5");
        let a = abrir_tudo(&conta, &estado, &|_| None);
        assert_eq!((a.cofres.len(), a.itens.len(), a.ilegiveis), (1, 1, 0));
        assert_eq!(a.cofres[0].chave, chave);
        assert_eq!(a.itens[0].dados["campo_novo_desconhecido"], json!([1, 2]));
        // chave da conta errada: nada abre, e conta como ilegível
        assert_eq!(abrir_tudo(&[1u8; 32], &estado, &|_| None).ilegiveis, 2);
        // dono de outra conta: o dado associado não bate
        let mut outro = estado.clone();
        outro["dono"] = json!("u:6");
        assert!(abrir_tudo(&conta, &outro, &|_| None).cofres.is_empty());
    }

    #[test]
    fn cofre_compartilhado_abre_fixa_o_codigo_e_recusa_codigo_trocado() {
        use crate::compartilhar::*;
        let (dono_par, membro_par) = (novo_par_da_pessoa().unwrap(), novo_par_da_pessoa().unwrap());
        let (conta_membro, chave_cofre) = ([8u8; 32], [2u8; 32]);
        let selo = selar_cofre(&PedidoDeSelo { par_do_dono: &dono_par, dono: "u:1", membro: "u:2", publica_do_membro: &membro_par.publica, cofre_id: "cx", chave: &b64(&chave_cofre), nome: "Equipe", icone: None, cor: None }).unwrap();
        let reg = proteger_par(&conta_membro, "u:2", &membro_par).unwrap();
        let item = cifrar_item(&chave_cofre, "cx", "ix", &json!({ "titulo": "Wi-Fi" })).unwrap();
        let estado = json!({
            "dono": "u:2", "cofres": [], "itens": [], "pessoa": { "chave_publica": reg.chave_publica, "chave_privada": reg.chave_privada },
            "compartilhados": [{ "id": "cx", "dono": "u:1", "dono_nome": "Ana", "dono_chave_publica": dono_par.publica, "chave_selada": selo, "papel": "escrita", "geracao": 1,
                                 "itens": [{ "id": "ix", "cofre_id": "cx", "dados": item, "atualizado_em": "x" }] }]
        });
        let a = abrir_tudo(&conta_membro, &estado, &|_| None);
        assert_eq!((a.compartilhados.len(), a.itens.len(), a.a_fixar.len()), (1, 1, 1));
        assert_eq!(a.compartilhados[0].papel, "escrita");
        let fixo = a.a_fixar[0].1.clone();
        assert_eq!(abrir_tudo(&conta_membro, &estado, &|_| Some(fixo.clone())).compartilhados.len(), 1);
        let r = abrir_tudo(&conta_membro, &estado, &|_| Some("AAAA-AAAA-AAAA-AAAA-AAAA".into()));
        assert!(r.compartilhados.is_empty());
        assert_eq!((r.nao_verificados[0].motivo, r.nao_verificados[0].codigo_novo.as_deref()), ("codigo", Some(fixo.as_str())));
    }

    #[test]
    fn conta_por_senha_kit_e_digital() {
        // Argon2id de 64 MiB: um teste só, para não pesar
        let (corpo, kit, conta) = nova_conta("palavra-passe longa", "u:9").unwrap();
        assert_eq!(abrir_conta_com_senha("palavra-passe longa", &corpo, "u:9").unwrap(), conta);
        assert_eq!(abrir_conta_com_senha("errada errada", &corpo, "u:9"), Err(Erro::ChaveErrada));
        assert_eq!(abrir_conta_com_kit(&kit, &corpo, "u:9").unwrap(), conta);
        assert!(abrir_conta_com_kit(&kit, &corpo, "u:8").is_err());
        let prf = [3u8; 32];
        let digital = json!({ "credencial_id": "cred1", "chave_por_digital": cripto::cifrar(&chave_do_prf(&prf), &conta, &ad_conta_prf("u:9", "cred1")).unwrap() });
        assert_eq!(abrir_conta_com_prf(&prf, &digital, "u:9").unwrap(), conta);
        let nova = trocar_senha("outra palavra longa", &conta, "u:9").unwrap();
        assert_eq!(abrir_conta_com_senha("outra palavra longa", &json!({ "kdf": nova["kdf"], "chave_por_senha": nova["chave_por_senha"] }), "u:9").unwrap(), conta);
    }

    #[test]
    fn ordem_sem_acento() {
        let mut v = vec!["zebra", "Álamo", "alfa"];
        v.sort_by_key(|s| chave_de_ordem(s));
        assert_eq!(v, ["Álamo", "alfa", "zebra"]);
    }

    #[test]
    fn marca_do_item_pelo_que_o_item_e() {
        let nome = |t: &str, u: &str, url: &str| match marca_do_item(t, u, url) { Some(IconeDeMarca::Gmail) => "gmail".to_string(), Some(IconeDeMarca::Outlook) => "outlook".to_string(), Some(IconeDeMarca::Catalogo(m)) => m.id.to_string(), None => String::new() };
        // o app vale mais que o e-mail do usuário
        assert_eq!(nome("AnyDesk", "ana@gmail.com", ""), "anydesk");
        assert_eq!(nome("Anydesk escritório", "ana@gmail.com", "https://my.anydesk.com/login"), "anydesk");
        assert_eq!(nome("Conta X", "ana@gmail.com", "https://app.anydesk.com"), "anydesk");
        assert_eq!(nome("Netflix", "ana@outlook.com", ""), "netflix");
        // login qualquer com e-mail no usuário NÃO vira Gmail
        assert_eq!(nome("Banco Xyz", "ana@gmail.com", ""), "");
        assert_eq!(nome("Sistema da loja", "ana@outlook.com.br", "https://loja.exemplo.com.br"), "");
        // e-mail de verdade
        assert_eq!(nome("Gmail", "ana@empresa.com", ""), "gmail");
        assert_eq!(nome("E-mail pessoal", "ana@gmail.com", ""), "gmail");
        assert_eq!(nome("Email da Sul", "sul@outlook.com.br", ""), "outlook");
        assert_eq!(nome("Hotmail antigo", "", ""), "outlook");
        assert_eq!(nome("Webmail", "x@hotmail.com", ""), "outlook");
        assert_eq!(nome("Conta", "ana", "https://mail.google.com/mail/u/0"), "gmail");
        assert_eq!(nome("Conta", "ana", "outlook.live.com/mail"), "outlook");
        assert_eq!(nome("E-mail Google", "ana@gmail.com", ""), "gmail");
        assert_eq!(nome("E-mail Microsoft", "ana@outlook.com.br", ""), "outlook");
        assert_eq!(nome("Conta Google", "ana@gmail.com", ""), "google");
        assert_eq!(nome("E-mail", "ana@notgmail.com", ""), "");
        assert_eq!(nome("E-mail", "ana@gmail.com.evil.io", ""), "");
        assert_eq!(nome("! => e-Mail | Proton", "x@proton.me", ""), "proton");
        // catálogo: host (o mais específico) e título (sem acento, frase inteira)
        assert_eq!(nome("Drive", "", "https://drive.google.com"), "googledrive");
        assert_eq!(nome("Google Drive da empresa", "", ""), "googledrive");
        assert_eq!(nome("Google", "", ""), "google");
        assert_eq!(nome("Itaú PJ", "", ""), "itau");
        assert_eq!(nome("Mercado Livre", "", ""), "mercadolivre");
        assert_eq!(nome("Mercado Pago", "", ""), "mercadopago");
        assert_eq!(nome("GitHub | moablive", "", ""), "github");
        assert_eq!(nome("Cloudflare", "", "https://dash.cloudflare.com"), "cloudflare");
        assert_eq!(nome("AWS Console", "", ""), "aws");
        assert_eq!(nome("Spotify", "", ""), "spotify");
        // palavra inteira: "metal" não é "meta", "notgithub" não é github
        assert_eq!(nome("Metal Pesado", "", ""), "");
        assert_eq!(nome("notgithub", "", ""), "");
        assert_eq!(nome("Conta", "", "https://github.com.evil.io"), "");
    }
}
