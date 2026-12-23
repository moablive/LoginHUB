//! Cofre compartilhado e entrada pelo cofre (porte de `compartilhar.ts` e `entrada.ts`): par X25519 da pessoa (a privada cifrada
//! com a chave da conta), selo `x1` do cofre para um membro com a tag do remetente, prova do membro, giro de chave e a chave
//! Ed25519 com que um app confirma a entrada. Tudo reproduz byte a byte o que o front Vue fazia.

use crate::cripto::{self, ad_cofre, ad_item, aleatorio, b64, cifrar, cifrar_json, de_b64, decifrar, para_base32, Erro};
use crate::pareamento::{novo_par, privada_de, Par, PKCS8_PREFIXO};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use x25519_dalek::PublicKey;

pub fn ad_pessoa(dono: &str, publica: &str) -> String { format!("pessoa:{dono}:{publica}") }
fn ad_pessoa_antigo(dono: &str) -> String { format!("pessoa:{dono}") }
pub fn ad_membro(cofre_id: &str, dono: &str, membro: &str) -> String { format!("cofre-membro-x1:{cofre_id}:{dono}:{membro}") }

/// O registro do par da pessoa como o servidor guarda.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegistroPar {
    pub chave_publica: String,
    pub chave_privada: String,
}

pub fn novo_par_da_pessoa() -> Result<Par, Erro> {
    novo_par()
}

/// A privada (PKCS#8) cifrada com a chave da conta; a pública entra no dado associado.
pub fn proteger_par(chave_da_conta: &[u8], dono: &str, par: &Par) -> Result<RegistroPar, Erro> {
    let pkcs8 = de_b64(&par.privada)?;
    Ok(RegistroPar { chave_publica: par.publica.clone(), chave_privada: cifrar(chave_da_conta, &pkcs8, &ad_pessoa(dono, &par.publica))? })
}

/// Abre o par da conta. Registro feito antes de a pública entrar no dado associado abre pelo formato antigo e volta em `regravar`.
pub fn abrir_par(chave_da_conta: &[u8], dono: &str, registro: &RegistroPar) -> Result<(Par, Option<RegistroPar>), Erro> {
    let (pkcs8, antigo) = match decifrar(chave_da_conta, &registro.chave_privada, &ad_pessoa(dono, &registro.chave_publica)) {
        Ok(b) => (b, false),
        Err(_) => (decifrar(chave_da_conta, &registro.chave_privada, &ad_pessoa_antigo(dono))?, true),
    };
    let par = Par { publica: String::new(), privada: b64(&pkcs8) };
    let publica = b64(PublicKey::from(&privada_de(&par)?).as_bytes());
    if publica != registro.chave_publica {
        return Err(Erro::Json("PAR_ADULTERADO".into()));
    }
    let par = Par { publica, privada: par.privada };
    let regravar = if antigo { Some(proteger_par(chave_da_conta, dono, &par)?) } else { None };
    Ok((par, regravar))
}

/// Código que quem convida confere com a pessoa por outro canal: `XXXX-XXXX-XXXX-XXXX-XXXX`.
pub fn codigo_da_chave(publica: &str) -> String {
    let h = Sha256::digest(format!("loginhub-cofre-pessoa-v1|{publica}").as_bytes());
    let b = para_base32(&h[..13]);
    b.as_bytes()[..20].chunks(4).map(|g| String::from_utf8_lossy(g).into_owned()).collect::<Vec<_>>().join("-")
}

fn dh(par: &Par, publica_do_outro: &[u8]) -> Result<[u8; 32], Erro> {
    let outra: [u8; 32] = publica_do_outro.try_into().map_err(|_| Erro::ChaveInvalida)?;
    let s = privada_de(par)?.diffie_hellman(&PublicKey::from(outra));
    Ok(*s.as_bytes())
}

fn hkdf32(ikm: &[u8], sal: Option<&[u8]>, info: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 32];
    Hkdf::<Sha256>::new(sal, ikm).expand(info, &mut k).expect("32 bytes");
    k
}

/// A tag do remetente: HMAC, com chave derivada do segredo DH dono↔membro, de `cofre|membro|dono|chave`. Só o dono (ou o membro) a produz.
pub fn etiqueta_do_remetente(par: &Par, publica_do_outro: &str, cofre: &str, membro: &str, dono: &str, chave: &str) -> Result<String, Erro> {
    let segredo = dh(par, &de_b64(publica_do_outro)?)?;
    let k = hkdf32(&segredo, None, b"loginhub-cofre-remetente-v1");
    let mut mac = Hmac::<Sha256>::new_from_slice(&k).expect("HMAC");
    mac.update(format!("{cofre}|{membro}|{dono}|{chave}").as_bytes());
    Ok(b64(&mac.finalize().into_bytes()))
}

/// O que o selo leva (a ordem dos campos é a do `JSON.stringify` do front).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CofreSeladoDado {
    pub v: u8,
    pub cofre: String,
    pub dono: String,
    pub chave: String,
    pub nome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cor: Option<String>,
    pub tag: String,
}

pub struct PedidoDeSelo<'a> {
    pub par_do_dono: &'a Par,
    pub dono: &'a str,
    pub membro: &'a str,
    pub publica_do_membro: &'a str,
    pub cofre_id: &'a str,
    /// A chave do cofre em base64.
    pub chave: &'a str,
    pub nome: &'a str,
    pub icone: Option<&'a str>,
    pub cor: Option<&'a str>,
}

fn chave_do_selo(compartilhado: &[u8], efemera: &[u8], do_membro: &[u8]) -> [u8; 32] {
    hkdf32(compartilhado, Some(&[efemera, do_membro].concat()), b"loginhub-cofre-membro-x1")
}

pub fn selar_cofre(p: &PedidoDeSelo) -> Result<String, Erro> {
    let do_membro: [u8; 32] = de_b64(p.publica_do_membro)?.try_into().map_err(|_| Erro::ChaveInvalida)?;
    let conteudo = CofreSeladoDado {
        v: 2,
        cofre: p.cofre_id.into(),
        dono: p.dono.into(),
        chave: p.chave.into(),
        nome: p.nome.into(),
        icone: p.icone.filter(|s| !s.is_empty()).map(Into::into),
        cor: p.cor.filter(|s| !s.is_empty()).map(Into::into),
        tag: etiqueta_do_remetente(p.par_do_dono, p.publica_do_membro, p.cofre_id, p.membro, p.dono, p.chave)?,
    };
    let efemera = crate::pareamento::segredo_de(&aleatorio(32)?)?;
    let efemera_pub = PublicKey::from(&efemera);
    let comp = efemera.diffie_hellman(&PublicKey::from(do_membro));
    let chave = chave_do_selo(comp.as_bytes(), efemera_pub.as_bytes(), &do_membro);
    let v1 = cifrar(&chave, &serde_json::to_vec(&conteudo).map_err(|e| Erro::Json(e.to_string()))?, &ad_membro(p.cofre_id, p.dono, p.membro))?;
    let mut partes = v1.split('.').skip(1);
    Ok(format!("x1.{}.{}.{}", b64(efemera_pub.as_bytes()), partes.next().unwrap_or(""), partes.next().unwrap_or("")))
}

/// Abre o selo com o par da conta e AUTENTICA o remetente: `ChaveErrada` (não é desta conta, adulterado) ou
/// `Json("REMETENTE_NAO_CONFERE")` (a tag não bate com o dono que o servidor diz ter).
pub fn abrir_cofre_selado(par: &Par, selo: &str, cofre_id: &str, dono: &str, membro: &str, publica_do_dono: &str) -> Result<CofreSeladoDado, Erro> {
    let mut p = selo.split('.');
    let (Some("x1"), Some(efemera), Some(nonce), Some(cifra)) = (p.next(), p.next(), p.next(), p.next()) else { return Err(Erro::EnvelopeDesconhecido) };
    if efemera.is_empty() || nonce.is_empty() || cifra.is_empty() {
        return Err(Erro::EnvelopeDesconhecido);
    }
    let efemera_b = de_b64(efemera).map_err(|_| Erro::ChaveErrada)?;
    let comp = dh(par, &efemera_b).map_err(|_| Erro::ChaveErrada)?;
    let chave = chave_do_selo(&comp, &efemera_b, &de_b64(&par.publica)?);
    let c: CofreSeladoDado = serde_json::from_slice(&decifrar(&chave, &format!("v1.{nonce}.{cifra}"), &ad_membro(cofre_id, dono, membro))?)
        .map_err(|_| Erro::Json("REMETENTE_NAO_CONFERE".into()))?;
    if c.v != 2 || c.cofre != cofre_id || c.dono != dono {
        return Err(Erro::Json("REMETENTE_NAO_CONFERE".into()));
    }
    let certa = etiqueta_do_remetente(par, publica_do_dono, &c.cofre, membro, &c.dono, &c.chave)?;
    if certa.len() != c.tag.len() || certa.bytes().zip(c.tag.bytes()).fold(0u8, |d, (a, b)| d | (a ^ b)) != 0 {
        return Err(Erro::Json("REMETENTE_NAO_CONFERE".into()));
    }
    Ok(c)
}

/// HMAC (base64) de cofre, membro e chave pública com chave derivada da chave da conta: o servidor não troca a pública de um membro sem a tela notar.
pub fn prova_do_membro(chave_da_conta: &[u8], dono: &str, cofre_id: &str, membro: &str, publica: &str) -> String {
    let k = hkdf32(chave_da_conta, None, b"loginhub-cofre-membro-prova-v1");
    let mut mac = Hmac::<Sha256>::new_from_slice(&k).expect("HMAC");
    mac.update(format!("{dono}|{cofre_id}|{membro}|{publica}").as_bytes());
    b64(&mac.finalize().into_bytes())
}

// ------------------------------------------------------------ giro de chave

pub struct MembroDoGiro {
    pub membro: String,
    pub chave_publica: String,
    pub prova: Option<String>,
}

pub struct EntradaDoGiro<'a> {
    pub dono: &'a str,
    pub par_do_dono: &'a Par,
    pub chave_da_conta: &'a [u8],
    pub cofre_id: &'a str,
    pub chave_antiga: &'a [u8],
    /// O registro do cofre SEM a chave (nome, ícone, cor, imagem, ordem).
    pub registro: Map<String, Value>,
    /// Todos os itens do cofre como o servidor tem: (id, dados cifrados, atualizado_em).
    pub itens: Vec<(String, String, String)>,
    pub membros: Vec<MembroDoGiro>,
    pub remover: Option<&'a str>,
}

/// O corpo de `POST /cofre/cofres/:id/girar-chave` e a chave nova (para trocar na memória depois que o servidor aceitar).
pub fn preparar_giro(e: &EntradaDoGiro) -> Result<(Vec<u8>, Value), Erro> {
    let ficam: Vec<&MembroDoGiro> = e.membros.iter().filter(|m| Some(m.membro.as_str()) != e.remover).collect();
    for m in &ficam {
        if m.prova.as_deref() != Some(&prova_do_membro(e.chave_da_conta, e.dono, e.cofre_id, &m.membro, &m.chave_publica)) {
            return Err(Erro::Json("MEMBRO_ADULTERADO".into()));
        }
    }
    let nova = cripto::nova_chave()?;
    let mut itens = Vec::new();
    for (id, dados, atualizado) in &e.itens {
        let claro = decifrar(e.chave_antiga, dados, &ad_item(e.cofre_id, id))?;
        itens.push(json!({ "id": id, "dados": cifrar(&nova, &claro, &ad_item(e.cofre_id, id))?, "atualizado_em": atualizado }));
    }
    let mut reg = e.registro.clone();
    reg.insert("chave".into(), Value::String(b64(&nova)));
    let dados = cifrar_json(e.chave_da_conta, &reg, &ad_cofre(e.dono, e.cofre_id))?;
    let nome = e.registro.get("nome").and_then(|v| v.as_str()).unwrap_or_default();
    let (icone, cor) = (e.registro.get("icone").and_then(|v| v.as_str()), e.registro.get("cor").and_then(|v| v.as_str()));
    let mut membros = Vec::new();
    for m in ficam {
        let selo = selar_cofre(&PedidoDeSelo { par_do_dono: e.par_do_dono, dono: e.dono, membro: &m.membro, publica_do_membro: &m.chave_publica, cofre_id: e.cofre_id, chave: &b64(&nova), nome, icone, cor })?;
        membros.push(json!({ "membro": m.membro, "chave_publica": m.chave_publica, "chave_selada": selo, "prova": m.prova }));
    }
    let mut giro = json!({ "dados": dados, "itens": itens, "membros": membros });
    if let Some(r) = e.remover {
        giro["remover"] = json!(r);
    }
    Ok((nova, giro))
}

// ------------------------------------------------------------ entrada pelo cofre (Ed25519)

pub fn mensagem_da_entrada(acao: &str, app_id: i64, usuario_id: i64, desafio: &str) -> String {
    format!("loginhub-cofre-entrada-v1|{acao}|{app_id}|{usuario_id}|{desafio}")
}

/// O desafio (`ch`) que o passe leva no meio do JWT.
pub fn desafio_do_passe(passe: &str) -> Result<String, Erro> {
    let meio = passe.split('.').nth(1).ok_or_else(|| Erro::Json("PASSE_INVALIDO".into()))?;
    let dados: Value = serde_json::from_slice(&cripto::de_b64url(meio)?).map_err(|_| Erro::Json("PASSE_INVALIDO".into()))?;
    dados.get("ch").and_then(|c| c.as_str()).filter(|c| !c.is_empty()).map(String::from).ok_or_else(|| Erro::Json("PASSE_INVALIDO".into()))
}

const PKCS8_ED25519: [u8; 16] = [0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20];

/// (pública crua, privada PKCS#8), ambas em base64url: o mesmo formato que o WebCrypto exportava.
pub fn nova_chave_de_entrada() -> Result<(String, String), Erro> {
    let semente: [u8; 32] = aleatorio(32)?.try_into().map_err(|_| Erro::Aleatorio)?;
    let chave = ed25519_dalek::SigningKey::from_bytes(&semente);
    Ok((cripto::b64url(chave.verifying_key().as_bytes()), cripto::b64url(&[&PKCS8_ED25519[..], &semente[..]].concat())))
}

pub fn assinar_entrada(privada: &str, mensagem: &str) -> Result<String, Erro> {
    use ed25519_dalek::Signer;
    let b = cripto::de_b64url(privada)?;
    if b.len() != 48 || b[..16] != PKCS8_ED25519 {
        return Err(Erro::ChaveInvalida);
    }
    let semente: [u8; 32] = b[16..].try_into().map_err(|_| Erro::ChaveInvalida)?;
    Ok(cripto::b64url(&ed25519_dalek::SigningKey::from_bytes(&semente).sign(mensagem.as_bytes()).to_bytes()))
}

#[allow(dead_code)]
const _USA: [u8; 16] = PKCS8_PREFIXO;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn par_da_pessoa_protege_e_abre() {
        let conta = [5u8; 32];
        let par = novo_par_da_pessoa().unwrap();
        let reg = proteger_par(&conta, "u:1", &par).unwrap();
        let (aberto, regravar) = abrir_par(&conta, "u:1", &reg).unwrap();
        assert_eq!(aberto, par);
        assert!(regravar.is_none());
        assert!(abrir_par(&[6u8; 32], "u:1", &reg).is_err());
        assert!(abrir_par(&conta, "u:2", &reg).is_err());
        // registro no formato antigo (sem a pública no dado associado) abre e pede regravação
        let pk = de_b64(&par.privada).unwrap();
        let antigo = RegistroPar { chave_publica: par.publica.clone(), chave_privada: cifrar(&conta, &pk, &ad_pessoa_antigo("u:1")).unwrap() };
        assert!(abrir_par(&conta, "u:1", &antigo).unwrap().1.is_some());
    }

    #[test]
    fn selo_do_cofre_ida_e_volta_e_autentica_o_dono() {
        let dono = novo_par_da_pessoa().unwrap();
        let membro = novo_par_da_pessoa().unwrap();
        let chave = b64(&[7u8; 32]);
        let selo = selar_cofre(&PedidoDeSelo { par_do_dono: &dono, dono: "u:1", membro: "u:2", publica_do_membro: &membro.publica, cofre_id: "c1", chave: &chave, nome: "Equipe", icone: Some("ic"), cor: None }).unwrap();
        assert!(selo.starts_with("x1."));
        let c = abrir_cofre_selado(&membro, &selo, "c1", "u:1", "u:2", &dono.publica).unwrap();
        assert_eq!((c.nome.as_str(), c.chave.as_str(), c.icone.as_deref()), ("Equipe", chave.as_str(), Some("ic")));
        // outro dono (chave pública diferente) não autentica; id trocado não abre
        let intruso = novo_par_da_pessoa().unwrap();
        assert_eq!(abrir_cofre_selado(&membro, &selo, "c1", "u:1", "u:2", &intruso.publica), Err(Erro::Json("REMETENTE_NAO_CONFERE".into())));
        assert!(abrir_cofre_selado(&membro, &selo, "c2", "u:1", "u:2", &dono.publica).is_err());
        assert!(abrir_cofre_selado(&dono, &selo, "c1", "u:1", "u:2", &dono.publica).is_err());
    }

    #[test]
    fn giro_recifra_os_itens_e_sela_para_quem_fica() {
        let (conta, dono_par) = ([3u8; 32], novo_par_da_pessoa().unwrap());
        let (ana, bia) = (novo_par_da_pessoa().unwrap(), novo_par_da_pessoa().unwrap());
        let antiga = [9u8; 32];
        let item = cifrar_json(&antiga, &json!({ "titulo": "x" }), &ad_item("c1", "i1")).unwrap();
        let m = |n: &str, p: &Par| MembroDoGiro { membro: n.into(), chave_publica: p.publica.clone(), prova: Some(prova_do_membro(&conta, "u:1", "c1", n, &p.publica)) };
        let mut reg = Map::new();
        reg.insert("nome".into(), json!("Equipe"));
        let (nova, giro) = preparar_giro(&EntradaDoGiro { dono: "u:1", par_do_dono: &dono_par, chave_da_conta: &conta, cofre_id: "c1", chave_antiga: &antiga, registro: reg, itens: vec![("i1".into(), item, "2026-01-01".into())], membros: vec![m("u:2", &ana), m("u:3", &bia)], remover: Some("u:3") }).unwrap();
        assert_eq!(giro["membros"].as_array().unwrap().len(), 1);
        let novo = giro["itens"][0]["dados"].as_str().unwrap();
        assert_eq!(decifrar_json_valor(&nova, novo, &ad_item("c1", "i1"))["titulo"], "x");
        assert!(decifrar(&antiga, novo, &ad_item("c1", "i1")).is_err());
        let selo = giro["membros"][0]["chave_selada"].as_str().unwrap();
        assert_eq!(abrir_cofre_selado(&ana, selo, "c1", "u:1", "u:2", &dono_par.publica).unwrap().chave, b64(&nova));
        // prova adulterada: o giro se recusa
        let mut ruim = m("u:2", &ana);
        ruim.prova = Some("x".into());
        assert!(preparar_giro(&EntradaDoGiro { dono: "u:1", par_do_dono: &dono_par, chave_da_conta: &conta, cofre_id: "c1", chave_antiga: &antiga, registro: Map::new(), itens: vec![], membros: vec![ruim], remover: None }).is_err());
    }

    fn decifrar_json_valor(k: &[u8], e: &str, ad: &str) -> Value {
        cripto::decifrar_json(k, e, ad).unwrap()
    }

    #[test]
    fn codigo_da_chave_tem_5_grupos() {
        let c = codigo_da_chave("abc");
        assert_eq!(c.len(), 24);
        assert_eq!(c.matches('-').count(), 4);
    }

    #[test]
    fn entrada_assina_e_confere() {
        use ed25519_dalek::{Signature, Verifier, VerifyingKey};
        let (publica, privada) = nova_chave_de_entrada().unwrap();
        let msg = mensagem_da_entrada("entrar", 7, 9, "desafio");
        assert_eq!(msg, "loginhub-cofre-entrada-v1|entrar|7|9|desafio");
        let sig = cripto::de_b64url(&assinar_entrada(&privada, &msg).unwrap()).unwrap();
        let v = VerifyingKey::from_bytes(&cripto::de_b64url(&publica).unwrap().try_into().unwrap()).unwrap();
        assert!(v.verify(msg.as_bytes(), &Signature::from_slice(&sig).unwrap()).is_ok());
        let jwt = format!("a.{}.c", cripto::b64url(br#"{"ch":"xyz"}"#));
        assert_eq!(desafio_do_passe(&jwt).unwrap(), "xyz");
        assert!(desafio_do_passe("a.b").is_err());
    }
}
