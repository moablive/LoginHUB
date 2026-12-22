//! WebAuthn (passkeys): opções de cadastro e de login e conferência das respostas do aparelho. Porte do que o
//! `@simplewebauthn/server` 13 faz para o `PasskeyService`: o formato das opções é o mesmo, a chave pública é guardada como o COSE cru
//! (`base64url`) que o aparelho mandou, e a conferência segue a especificação (tipo, desafio, origem, hash do RP, presença e
//! verificação do usuário, contador, assinatura).
//!
//! Algoritmos aceitos: ES256 (-7), EdDSA (-8) e RS256 (-257), os três que as opções oferecem. A declaração de atestado (`attStmt`) não é
//! conferida: o hub pede `attestation: 'none'`, não usa o atestado como prova de nada e só quer a chave pública.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ciborium::value::Value as Cbor;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub fn b64(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}

pub fn de_b64(s: &str) -> Result<Vec<u8>, String> {
    URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).map_err(|_| "base64url inválido".to_string())
}

/// 32 bytes sorteados, em `base64url`.
pub fn desafio_novo() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("sorteio do desafio");
    b64(&b)
}

// ------------------------------------------------------------------ opções

/// Opções para `navigator.credentials.create` (o que `generateRegistrationOptions` devolve). `selecao` é o `authenticatorSelection`
/// já com `requireResidentKey` (a biblioteca o acrescenta quando há `residentKey`).
pub fn opcoes_de_registro(rp_nome: &str, rp_id: &str, usuario_id: &[u8], usuario_nome: &str, nome_de_exibicao: &str, excluir: &[String], selecao: Value) -> (Value, String) {
    let desafio = desafio_novo();
    let opcoes = json!({
        "challenge": desafio,
        "rp": { "name": rp_nome, "id": rp_id },
        "user": { "id": b64(usuario_id), "name": usuario_nome, "displayName": nome_de_exibicao },
        "pubKeyCredParams": [ { "alg": -8, "type": "public-key" }, { "alg": -7, "type": "public-key" }, { "alg": -257, "type": "public-key" } ],
        "timeout": 60000,
        "attestation": "none",
        "excludeCredentials": excluir.iter().map(|id| json!({ "id": id.trim_end_matches('='), "type": "public-key" })).collect::<Vec<_>>(),
        "authenticatorSelection": selecao,
        "extensions": { "credProps": true },
        "hints": [],
    });
    (opcoes, desafio)
}

/// Opções para `navigator.credentials.get`. Sem `permitidas`, o aparelho mostra as passkeys que tem para o domínio.
pub fn opcoes_de_login(rp_id: &str, permitidas: Option<&[String]>) -> (Value, String) {
    let desafio = desafio_novo();
    let mut o = json!({ "rpId": rp_id, "challenge": desafio });
    if let Some(p) = permitidas {
        o["allowCredentials"] = json!(p.iter().map(|id| json!({ "id": id.trim_end_matches('='), "type": "public-key" })).collect::<Vec<_>>());
    }
    o["timeout"] = json!(60000);
    o["userVerification"] = json!("required");
    (o, desafio)
}

/// `authenticatorSelection` de cada caso, na ordem em que a biblioteca o monta (com `requireResidentKey` ao final).
/// Conta de app: digital do aparelho ou chave, residente.
pub fn selecao_da_conta() -> Value {
    json!({ "residentKey": "required", "userVerification": "required", "requireResidentKey": true })
}

/// Digital do master: o leitor do próprio aparelho.
pub fn selecao_do_master() -> Value {
    json!({ "authenticatorAttachment": "platform", "residentKey": "preferred", "userVerification": "required", "requireResidentKey": false })
}

/// Biometria do PRÓPRIO celular (vínculo e celular liberado).
pub fn selecao_do_celular() -> Value {
    json!({ "residentKey": "required", "userVerification": "required", "authenticatorAttachment": "platform", "requireResidentKey": true })
}

// ------------------------------------------------------------------ conferência

pub struct Credencial {
    pub id: String,
    /// A chave pública no formato COSE, os bytes como o aparelho os mandou (guardados em `base64url`).
    pub chave_cose: Vec<u8>,
    pub contador: u32,
    pub transports: Vec<String>,
}

struct DadosDoAutenticador {
    rp_id_hash: Vec<u8>,
    flags: u8,
    contador: u32,
    credencial: Option<(Vec<u8>, Vec<u8>)>,
}

impl DadosDoAutenticador {
    fn presente(&self) -> bool {
        self.flags & 0x01 != 0
    }
    fn verificado(&self) -> bool {
        self.flags & 0x04 != 0
    }
}

/// Lê o primeiro item CBOR de `dados` e diz quantos bytes ele ocupa.
fn primeiro_cbor(dados: &[u8]) -> Result<(Cbor, usize), String> {
    let mut resto: &[u8] = dados;
    let v: Cbor = ciborium::de::from_reader(&mut resto).map_err(|_| "CBOR inválido".to_string())?;
    Ok((v, dados.len() - resto.len()))
}

fn ler_dados(a: &[u8]) -> Result<DadosDoAutenticador, String> {
    if a.len() < 37 {
        return Err("dados do autenticador curtos".into());
    }
    let flags = a[32];
    let contador = u32::from_be_bytes([a[33], a[34], a[35], a[36]]);
    let mut p = 37;
    let mut credencial = None;
    if flags & 0x40 != 0 {
        if a.len() < p + 18 {
            return Err("dados do autenticador curtos".into());
        }
        p += 16;
        let n = u16::from_be_bytes([a[p], a[p + 1]]) as usize;
        p += 2;
        if a.len() < p + n {
            return Err("dados do autenticador curtos".into());
        }
        let id = a[p..p + n].to_vec();
        p += n;
        let (_, usado) = primeiro_cbor(&a[p..])?;
        credencial = Some((id, a[p..p + usado].to_vec()));
        p += usado;
    }
    if flags & 0x80 != 0 {
        primeiro_cbor(&a[p..])?;
    }
    Ok(DadosDoAutenticador { rp_id_hash: a[..32].to_vec(), flags, contador, credencial })
}

fn texto<'a>(v: &'a Value, campo: &str) -> Result<&'a str, String> {
    v.get(campo).and_then(|t| t.as_str()).ok_or_else(|| format!("campo {campo} ausente"))
}

fn dados_do_cliente(cliente_b64: &str, tipo: &str, desafio: &str, origem: &str) -> Result<Vec<u8>, String> {
    let bruto = de_b64(cliente_b64)?;
    let c: Value = serde_json::from_slice(&bruto).map_err(|_| "clientDataJSON inválido".to_string())?;
    if c.get("type").and_then(|t| t.as_str()) != Some(tipo) {
        return Err("tipo da resposta inesperado".into());
    }
    if c.get("challenge").and_then(|t| t.as_str()) != Some(desafio) {
        return Err("desafio inesperado".into());
    }
    if c.get("origin").and_then(|t| t.as_str()) != Some(origem) {
        return Err("origem inesperada".into());
    }
    Ok(bruto)
}

fn confere_rp(hash: &[u8], rp_id: &str) -> Result<(), String> {
    if Sha256::digest(rp_id.as_bytes()).as_slice() == hash {
        Ok(())
    } else {
        Err("hash do RP ID inesperado".into())
    }
}

fn mapa_cose(chave: &[u8]) -> Result<Vec<(i64, Cbor)>, String> {
    let (v, _) = primeiro_cbor(chave)?;
    let Cbor::Map(m) = v else { return Err("chave COSE não é um mapa".into()) };
    Ok(m.into_iter().filter_map(|(k, v)| i64::try_from(k.as_integer()?).ok().map(|k| (k, v))).collect())
}

fn inteiro(m: &[(i64, Cbor)], k: i64) -> Option<i64> {
    m.iter().find(|(c, _)| *c == k).and_then(|(_, v)| v.as_integer()).and_then(|i| i64::try_from(i).ok())
}

fn bytes(m: &[(i64, Cbor)], k: i64) -> Option<&Vec<u8>> {
    m.iter().find(|(c, _)| *c == k).and_then(|(_, v)| v.as_bytes())
}

/// Confere a assinatura sobre `dados` com a chave COSE (ES256, EdDSA ou RS256).
fn confere_assinatura(chave_cose: &[u8], dados: &[u8], assinatura: &[u8]) -> Result<(), String> {
    let m = mapa_cose(chave_cose)?;
    let (kty, alg) = (inteiro(&m, 1), inteiro(&m, 3));
    let ruim = || "assinatura inválida".to_string();
    match (kty, alg) {
        (Some(2), Some(-7)) => {
            use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
            let (x, y) = (bytes(&m, -2).ok_or_else(ruim)?, bytes(&m, -3).ok_or_else(ruim)?);
            if inteiro(&m, -1) != Some(1) || x.len() != 32 || y.len() != 32 {
                return Err("chave EC2 inválida".into());
            }
            let mut ponto = vec![0x04];
            ponto.extend_from_slice(x);
            ponto.extend_from_slice(y);
            let vk = VerifyingKey::from_sec1_bytes(&ponto).map_err(|_| "chave EC2 inválida".to_string())?;
            let sig = Signature::from_der(assinatura).map_err(|_| ruim())?;
            vk.verify(dados, &sig).map_err(|_| ruim())
        }
        (Some(1), Some(-8)) => {
            use ed25519_dalek::{Signature, Verifier, VerifyingKey};
            let x: [u8; 32] = bytes(&m, -2).and_then(|x| x.as_slice().try_into().ok()).ok_or_else(|| "chave OKP inválida".to_string())?;
            if inteiro(&m, -1) != Some(6) {
                return Err("chave OKP inválida".into());
            }
            let vk = VerifyingKey::from_bytes(&x).map_err(|_| "chave OKP inválida".to_string())?;
            let sig = Signature::from_slice(assinatura).map_err(|_| ruim())?;
            vk.verify(dados, &sig).map_err(|_| ruim())
        }
        (Some(3), Some(-257)) => {
            use rsa::{pkcs1v15::{Signature, VerifyingKey}, signature::Verifier, BigUint, RsaPublicKey};
            let (n, e) = (bytes(&m, -1).ok_or_else(ruim)?, bytes(&m, -2).ok_or_else(ruim)?);
            let pk = RsaPublicKey::new(BigUint::from_bytes_be(n), BigUint::from_bytes_be(e)).map_err(|_| "chave RSA inválida".to_string())?;
            let vk = VerifyingKey::<Sha256>::new(pk);
            let sig = Signature::try_from(assinatura).map_err(|_| ruim())?;
            vk.verify(dados, &sig).map_err(|_| ruim())
        }
        _ => Err("algoritmo da chave não suportado".into()),
    }
}

/// Confere o cadastro: devolve a credencial a guardar. `rp_id` e `origem` são os do app.
pub fn verificar_registro(resposta: &Value, desafio: &str, origem: &str, rp_id: &str) -> Result<Credencial, String> {
    let id = resposta.get("id").and_then(|i| i.as_str()).filter(|i| !i.is_empty()).ok_or("credencial sem id")?;
    if resposta.get("rawId").and_then(|i| i.as_str()) != Some(id) {
        return Err("id da credencial não é base64url".into());
    }
    if resposta.get("type").and_then(|t| t.as_str()) != Some("public-key") {
        return Err("tipo de credencial inesperado".into());
    }
    let r = resposta.get("response").ok_or("resposta ausente")?;
    dados_do_cliente(texto(r, "clientDataJSON")?, "webauthn.create", desafio, origem)?;
    let atestado = de_b64(texto(r, "attestationObject")?)?;
    let (obj, _) = primeiro_cbor(&atestado)?;
    let Cbor::Map(campos) = obj else { return Err("atestado inválido".into()) };
    let campo = |nome: &str| campos.iter().find(|(k, _)| k.as_text() == Some(nome)).map(|(_, v)| v);
    let fmt = campo("fmt").and_then(|f| f.as_text()).ok_or("atestado sem fmt")?;
    let auth = campo("authData").and_then(|a| a.as_bytes()).ok_or("atestado sem authData")?;
    let dados = ler_dados(auth)?;
    confere_rp(&dados.rp_id_hash, rp_id)?;
    if !dados.presente() {
        return Err("o usuário não estava presente".into());
    }
    if !dados.verificado() {
        return Err("o usuário não foi verificado".into());
    }
    let (cred_id, cose) = dados.credencial.ok_or("o autenticador não mandou a credencial")?;
    let alg = inteiro(&mapa_cose(&cose)?, 3).ok_or("a chave não tem alg")?;
    if !matches!(alg, -7 | -8 | -257) {
        return Err("algoritmo da chave não suportado".into());
    }
    match fmt {
        "none" => {
            if !matches!(campo("attStmt"), Some(Cbor::Map(m)) if m.is_empty()) {
                return Err("atestado none com declaração".into());
            }
        }
        "packed" | "fido-u2f" | "android-safetynet" | "android-key" | "tpm" | "apple" => {}
        _ => return Err("formato de atestado não suportado".into()),
    }
    let transports = r.get("transports").and_then(|t| t.as_array()).map(|t| t.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    Ok(Credencial { id: b64(&cred_id), chave_cose: cose, contador: dados.contador, transports })
}

/// Confere o login: devolve o contador novo a guardar.
pub fn verificar_autenticacao(resposta: &Value, desafio: &str, origem: &str, rp_id: &str, chave_cose: &[u8], contador_salvo: u32) -> Result<u32, String> {
    let id = resposta.get("id").and_then(|i| i.as_str()).filter(|i| !i.is_empty()).ok_or("credencial sem id")?;
    if resposta.get("rawId").and_then(|i| i.as_str()) != Some(id) {
        return Err("id da credencial não é base64url".into());
    }
    if resposta.get("type").and_then(|t| t.as_str()) != Some("public-key") {
        return Err("tipo de credencial inesperado".into());
    }
    let r = resposta.get("response").ok_or("resposta ausente")?;
    let cliente = dados_do_cliente(texto(r, "clientDataJSON")?, "webauthn.get", desafio, origem)?;
    let auth = de_b64(texto(r, "authenticatorData")?)?;
    let assinatura = de_b64(texto(r, "signature")?)?;
    if let Some(h) = r.get("userHandle").filter(|h| !h.is_null() && h.as_str() != Some("")) {
        if !h.is_string() {
            return Err("userHandle não é texto".into());
        }
    }
    let dados = ler_dados(&auth)?;
    confere_rp(&dados.rp_id_hash, rp_id)?;
    if !dados.presente() {
        return Err("o usuário não estava presente".into());
    }
    if !dados.verificado() {
        return Err("o usuário não foi verificado".into());
    }
    if (dados.contador > 0 || contador_salvo > 0) && dados.contador <= contador_salvo {
        return Err("contador menor que o esperado".into());
    }
    let mut base = auth.clone();
    base.extend_from_slice(&Sha256::digest(&cliente));
    confere_assinatura(chave_cose, &base, &assinatura)?;
    Ok(dados.contador)
}

#[cfg(test)]
mod testes {
    use super::*;
    use p256::ecdsa::{signature::Signer, Signature, SigningKey};

    const RP: &str = "exemplo.invalid";
    const ORIGEM: &str = "https://app.exemplo.invalid";

    fn cbor(v: &Cbor) -> Vec<u8> {
        let mut o = Vec::new();
        ciborium::ser::into_writer(v, &mut o).unwrap();
        o
    }

    /// Um autenticador de mentira com uma chave ES256 fixa.
    struct Aparelho {
        chave: SigningKey,
    }

    impl Aparelho {
        fn novo() -> Self {
            Aparelho { chave: SigningKey::from_slice(&[7u8; 32]).unwrap() }
        }

        fn cose(&self) -> Vec<u8> {
            let ponto = self.chave.verifying_key().to_encoded_point(false);
            let m = vec![
                (Cbor::Integer(1.into()), Cbor::Integer(2.into())),
                (Cbor::Integer(3.into()), Cbor::Integer((-7).into())),
                (Cbor::Integer((-1).into()), Cbor::Integer(1.into())),
                (Cbor::Integer((-2).into()), Cbor::Bytes(ponto.x().unwrap().to_vec())),
                (Cbor::Integer((-3).into()), Cbor::Bytes(ponto.y().unwrap().to_vec())),
            ];
            cbor(&Cbor::Map(m))
        }

        fn auth_data(rp: &str, flags: u8, contador: u32, cred: Option<(&[u8], Vec<u8>)>) -> Vec<u8> {
            let mut a = Sha256::digest(rp.as_bytes()).to_vec();
            a.push(flags);
            a.extend_from_slice(&contador.to_be_bytes());
            if let Some((id, cose)) = cred {
                a.extend_from_slice(&[0u8; 16]);
                a.extend_from_slice(&(id.len() as u16).to_be_bytes());
                a.extend_from_slice(id);
                a.extend_from_slice(&cose);
            }
            a
        }

        fn cadastro(&self, desafio: &str, origem: &str, rp: &str, flags: u8) -> Value {
            let cliente = json!({ "type": "webauthn.create", "challenge": desafio, "origin": origem }).to_string();
            let auth = Self::auth_data(rp, flags | 0x40, 0, Some((b"cred-1", self.cose())));
            let obj = Cbor::Map(vec![
                (Cbor::Text("fmt".into()), Cbor::Text("none".into())),
                (Cbor::Text("attStmt".into()), Cbor::Map(vec![])),
                (Cbor::Text("authData".into()), Cbor::Bytes(auth)),
            ]);
            json!({ "id": b64(b"cred-1"), "rawId": b64(b"cred-1"), "type": "public-key",
                    "response": { "clientDataJSON": b64(cliente.as_bytes()), "attestationObject": b64(&cbor(&obj)), "transports": ["internal"] } })
        }

        fn login(&self, desafio: &str, origem: &str, rp: &str, flags: u8, contador: u32) -> Value {
            let cliente = json!({ "type": "webauthn.get", "challenge": desafio, "origin": origem }).to_string();
            let auth = Self::auth_data(rp, flags, contador, None);
            let mut base = auth.clone();
            base.extend_from_slice(&Sha256::digest(cliente.as_bytes()));
            let sig: Signature = self.chave.sign(&base);
            json!({ "id": b64(b"cred-1"), "rawId": b64(b"cred-1"), "type": "public-key",
                    "response": { "clientDataJSON": b64(cliente.as_bytes()), "authenticatorData": b64(&auth), "signature": b64(sig.to_der().as_bytes()) } })
        }
    }

    const UP_UV: u8 = 0x05;

    #[test]
    fn cadastro_valido_devolve_a_credencial_e_a_chave_cose_crua() {
        let a = Aparelho::novo();
        let c = verificar_registro(&a.cadastro("desafio", ORIGEM, RP, UP_UV), "desafio", ORIGEM, RP).unwrap();
        assert_eq!(c.id, b64(b"cred-1"));
        assert_eq!(c.chave_cose, a.cose());
        assert_eq!(c.contador, 0);
        assert_eq!(c.transports, vec!["internal".to_string()]);
    }

    #[test]
    fn cadastro_recusa_desafio_origem_rp_e_falta_de_verificacao() {
        let a = Aparelho::novo();
        assert!(verificar_registro(&a.cadastro("outro", ORIGEM, RP, UP_UV), "desafio", ORIGEM, RP).is_err());
        assert!(verificar_registro(&a.cadastro("desafio", "https://mau.invalid", RP, UP_UV), "desafio", ORIGEM, RP).is_err());
        assert!(verificar_registro(&a.cadastro("desafio", ORIGEM, "mau.invalid", UP_UV), "desafio", ORIGEM, RP).is_err());
        assert!(verificar_registro(&a.cadastro("desafio", ORIGEM, RP, 0x01), "desafio", ORIGEM, RP).is_err());
        assert!(verificar_registro(&a.cadastro("desafio", ORIGEM, RP, 0x04), "desafio", ORIGEM, RP).is_err());
    }

    #[test]
    fn login_valido_devolve_o_contador_e_recusa_repeticao() {
        let a = Aparelho::novo();
        let c = a.cose();
        assert_eq!(verificar_autenticacao(&a.login("d", ORIGEM, RP, UP_UV, 5), "d", ORIGEM, RP, &c, 0).unwrap(), 5);
        // O mesmo contador (ou menor) é um aparelho clonado ou uma resposta repetida.
        assert!(verificar_autenticacao(&a.login("d", ORIGEM, RP, UP_UV, 5), "d", ORIGEM, RP, &c, 5).is_err());
        assert!(verificar_autenticacao(&a.login("d", ORIGEM, RP, UP_UV, 4), "d", ORIGEM, RP, &c, 5).is_err());
        // Contador zero nos dois lados (passkey sincronizada) é aceito.
        assert_eq!(verificar_autenticacao(&a.login("d", ORIGEM, RP, UP_UV, 0), "d", ORIGEM, RP, &c, 0).unwrap(), 0);
    }

    #[test]
    fn login_recusa_assinatura_de_outra_chave_e_resposta_adulterada() {
        let a = Aparelho::novo();
        let outra = Aparelho { chave: SigningKey::from_slice(&[9u8; 32]).unwrap() };
        assert!(verificar_autenticacao(&outra.login("d", ORIGEM, RP, UP_UV, 1), "d", ORIGEM, RP, &a.cose(), 0).is_err());
        let mut r = a.login("d", ORIGEM, RP, UP_UV, 1);
        r["response"]["clientDataJSON"] = json!(b64(json!({ "type": "webauthn.get", "challenge": "d", "origin": ORIGEM, "x": 1 }).to_string().as_bytes()));
        assert!(verificar_autenticacao(&r, "d", ORIGEM, RP, &a.cose(), 0).is_err());
        assert!(verificar_autenticacao(&a.login("d", ORIGEM, RP, 0x01, 1), "d", ORIGEM, RP, &a.cose(), 0).is_err());
        assert!(verificar_autenticacao(&a.login("d", ORIGEM, RP, UP_UV, 1), "e", ORIGEM, RP, &a.cose(), 0).is_err());
    }

    #[test]
    fn eddsa_confere_e_rejeita() {
        use ed25519_dalek::{Signer as _, SigningKey as Ed};
        let ed = Ed::from_bytes(&[3u8; 32]);
        let cose = cbor(&Cbor::Map(vec![
            (Cbor::Integer(1.into()), Cbor::Integer(1.into())),
            (Cbor::Integer(3.into()), Cbor::Integer((-8).into())),
            (Cbor::Integer((-1).into()), Cbor::Integer(6.into())),
            (Cbor::Integer((-2).into()), Cbor::Bytes(ed.verifying_key().to_bytes().to_vec())),
        ]));
        let sig = ed.sign(b"mensagem");
        assert!(confere_assinatura(&cose, b"mensagem", &sig.to_bytes()).is_ok());
        assert!(confere_assinatura(&cose, b"outra", &sig.to_bytes()).is_err());
    }

    #[test]
    fn opcoes_tem_o_formato_da_biblioteca() {
        let (o, d) = opcoes_de_registro("App", RP, b"7", "a@b", "A B", &["x==".to_string()], selecao_da_conta());
        assert_eq!(o["challenge"], d);
        assert_eq!(o["user"]["id"], b64(b"7"));
        assert_eq!(o["excludeCredentials"][0]["id"], "x");
        assert_eq!(o["authenticatorSelection"], json!({ "residentKey": "required", "userVerification": "required", "requireResidentKey": true }));
        let (l, _) = opcoes_de_login(RP, None);
        assert!(l.get("allowCredentials").is_none());
        assert_eq!(l["userVerification"], "required");
    }
}
