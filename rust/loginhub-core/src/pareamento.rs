//! Aprovação de uma máquina do CLI pelo navegador (porte do `pareamento.ts`): par X25519 da máquina, código do
//! pedido, prova do aparelho e o selo (X25519 efêmero → HKDF-SHA256 → XChaCha20-Poly1305), formato `x1.<efêmera>.<nonce>.<cifra>`.

use crate::cripto::{aleatorio, b64, cifrar, de_b64, decifrar, para_base32, Erro};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

/// Cabeçalho PKCS#8 de uma chave X25519 (o que o WebCrypto exporta): 16 bytes + os 32 da chave.
pub(crate) const PKCS8_PREFIXO: [u8; 16] = [0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x04, 0x22, 0x04, 0x20];

/// Par da máquina: pública crua (32 bytes) e privada em PKCS#8, ambas em base64 (o mesmo formato do `sessao.json`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Par {
    pub publica: String,
    pub privada: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CofreSelado {
    pub id: String,
    pub nome: String,
    pub chave: String,
}

/// O que o selo leva: a conta inteira ou só alguns cofres.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "tipo", rename_all = "lowercase")]
pub enum Conteudo {
    Conta { chave: String },
    Cofres { cofres: Vec<CofreSelado> },
}

pub fn ad_selo(dono: &str, aparelho_id: &str) -> String {
    format!("cofre-aparelho-x1:{dono}:{aparelho_id}")
}

pub(crate) fn segredo_de(bytes: &[u8]) -> Result<StaticSecret, Erro> {
    let cru: [u8; 32] = bytes.try_into().map_err(|_| Erro::ChaveInvalida)?;
    Ok(StaticSecret::from(cru))
}

pub fn novo_par() -> Result<Par, Erro> {
    let segredo = segredo_de(&aleatorio(32)?)?;
    let mut pkcs8 = PKCS8_PREFIXO.to_vec();
    pkcs8.extend_from_slice(&segredo.to_bytes());
    Ok(Par { publica: b64(PublicKey::from(&segredo).as_bytes()), privada: b64(&pkcs8) })
}

pub(crate) fn privada_de(par: &Par) -> Result<StaticSecret, Erro> {
    let b = de_b64(&par.privada)?;
    if b.len() == 48 && b[..16] == PKCS8_PREFIXO {
        segredo_de(&b[16..])
    } else {
        Err(Erro::ChaveErrada)
    }
}

/// Código do pedido: 12 letras base32 (60 bits) do sha256 do id e da chave pública.
pub fn codigo_do_pedido(id: &str, publica: &str) -> String {
    let h = Sha256::digest(format!("loginhub-cofre-pedido-v1|{id}|{publica}").as_bytes());
    para_base32(&h[..8])[..12].to_string()
}

/// Prova de que ESTA chave pública foi a aprovada (HMAC-SHA256 com chave derivada da chave da conta), em base64.
pub fn prova_do_aparelho(chave_da_conta: &[u8], dono: &str, id: &str, publica: &str) -> String {
    let mut chave = [0u8; 32];
    Hkdf::<Sha256>::new(None, chave_da_conta).expand(b"loginhub-cofre-aparelho-prova-v1", &mut chave).expect("32 bytes");
    let mut mac = Hmac::<Sha256>::new_from_slice(&chave).expect("HMAC aceita qualquer tamanho");
    mac.update(format!("{dono}|{id}|{publica}").as_bytes());
    b64(&mac.finalize().into_bytes())
}

pub fn formatar_codigo(codigo: &str) -> String {
    codigo.as_bytes().chunks(4).map(|g| String::from_utf8_lossy(g).into_owned()).collect::<Vec<_>>().join("-")
}

/// Só as letras do código, em maiúsculas.
pub fn limpar_codigo(digitado: &str) -> String {
    digitado.to_uppercase().chars().filter(|c| matches!(c, 'A'..='Z' | '2'..='7')).collect()
}

fn chave_do_selo(compartilhado: &[u8], efemera: &[u8], da_maquina: &[u8]) -> [u8; 32] {
    let sal = [efemera, da_maquina].concat();
    let mut chave = [0u8; 32];
    Hkdf::<Sha256>::new(Some(&sal), compartilhado).expand(b"loginhub-cofre-aparelho-x1", &mut chave).expect("32 bytes");
    chave
}

/// Cifra `conteudo` para a chave pública da máquina.
pub fn selar(publica_da_maquina: &str, conteudo: &Conteudo, associado: &str) -> Result<String, Erro> {
    let da_maquina: [u8; 32] = de_b64(publica_da_maquina)?.try_into().map_err(|_| Erro::ChaveInvalida)?;
    let efemera = segredo_de(&aleatorio(32)?)?;
    let efemera_pub = PublicKey::from(&efemera);
    let compartilhado = efemera.diffie_hellman(&PublicKey::from(da_maquina));
    if !compartilhado.was_contributory() {
        return Err(Erro::ChaveInvalida);
    }
    let chave = chave_do_selo(compartilhado.as_bytes(), efemera_pub.as_bytes(), &da_maquina);
    let texto = serde_json::to_vec(conteudo).map_err(|e| Erro::Json(e.to_string()))?;
    let v1 = cifrar(&chave, &texto, associado)?;
    let mut partes = v1.split('.').skip(1);
    Ok(format!("x1.{}.{}.{}", b64(efemera_pub.as_bytes()), partes.next().unwrap_or(""), partes.next().unwrap_or("")))
}

/// Abre o selo com a privada da máquina. `Erro::ChaveErrada` se não for dela (ou se foi mexido).
pub fn abrir_selo(par: &Par, selo: &str, associado: &str) -> Result<Conteudo, Erro> {
    let mut p = selo.split('.');
    let (Some("x1"), Some(efemera), Some(nonce), Some(cifra)) = (p.next(), p.next(), p.next(), p.next()) else {
        return Err(Erro::EnvelopeDesconhecido);
    };
    if efemera.is_empty() || nonce.is_empty() || cifra.is_empty() {
        return Err(Erro::EnvelopeDesconhecido);
    }
    let segredo = privada_de(par)?;
    let efemera_bytes: [u8; 32] = de_b64(efemera).map_err(|_| Erro::ChaveErrada)?.try_into().map_err(|_| Erro::ChaveErrada)?;
    let compartilhado = segredo.diffie_hellman(&PublicKey::from(efemera_bytes));
    if !compartilhado.was_contributory() {
        return Err(Erro::ChaveErrada);
    }
    let da_maquina = de_b64(&par.publica)?;
    let chave = chave_do_selo(compartilhado.as_bytes(), &efemera_bytes, &da_maquina);
    let aberto = decifrar(&chave, &format!("v1.{nonce}.{cifra}"), associado)?;
    serde_json::from_slice(&aberto).map_err(|e| Erro::Json(e.to_string()))
}
