//! O Rust tem de reproduzir, byte a byte, o que o `cripto.ts` produziu (tests/vetores.json, gerado por
//! `rust/vetores/gerar.ts`). Se um destes testes falhar, um cofre existente deixaria de abrir.

use loginhub_core::cripto::*;
use loginhub_core::totp::{codigo_totp, ler_totp};
use serde_json::Value;

fn vetores() -> Value {
    serde_json::from_str(include_str!("vetores.json")).expect("vetores.json")
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn para_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_else(|| panic!("campo {k}"))
}

#[test]
fn base64_e_base32_batem() {
    for v in vetores()["base"].as_array().unwrap() {
        let bytes = hex(s(v, "hex"));
        assert_eq!(b64(&bytes), s(v, "b64"));
        assert_eq!(de_b64(s(v, "b64")).unwrap(), bytes);
        assert_eq!(para_base32(&bytes), s(v, "b32"));
        assert_eq!(de_base32(s(v, "b32")).unwrap(), bytes);
    }
}

#[test]
fn envelope_com_nonce_fixo_e_igual() {
    for v in vetores()["envelope"].as_array().unwrap() {
        let nonce: [u8; 24] = hex(s(v, "nonce")).try_into().unwrap();
        let env = cifrar_com_nonce(&hex(s(v, "chave")), &nonce, &hex(s(v, "texto")), s(v, "ad")).unwrap();
        assert_eq!(env, s(v, "envelope"));
        assert_eq!(para_hex(&decifrar(&hex(s(v, "chave")), &env, s(v, "ad")).unwrap()), s(v, "texto"));
    }
}

#[test]
fn abre_o_que_o_typescript_cifrou() {
    for v in vetores()["abrir"].as_array().unwrap() {
        let aberto = decifrar(&hex(s(v, "chave")), s(v, "envelope"), s(v, "ad")).unwrap();
        assert_eq!(para_hex(&aberto), s(v, "texto"));
        // dado associado trocado, chave errada e texto mexido: nunca abre
        assert_eq!(decifrar(&hex(s(v, "chave")), s(v, "envelope"), "outro"), Err(Erro::ChaveErrada));
        assert_eq!(decifrar(&[7u8; 32], s(v, "envelope"), s(v, "ad")), Err(Erro::ChaveErrada));
        let mexido = format!("{}A", s(v, "envelope"));
        assert!(decifrar(&hex(s(v, "chave")), &mexido, s(v, "ad")).is_err());
    }
}

#[test]
fn envelope_desconhecido_e_ida_e_volta() {
    let k = [3u8; 32];
    assert_eq!(decifrar(&k, "v2.a.b", "x"), Err(Erro::EnvelopeDesconhecido));
    assert_eq!(decifrar(&k, "v1..b", "x"), Err(Erro::EnvelopeDesconhecido));
    assert_eq!(decifrar(&k, "lixo", "x"), Err(Erro::EnvelopeDesconhecido));
    let env = cifrar_json(&k, &serde_json::json!({"a": "ñ", "n": 1}), "ad").unwrap();
    let volta: Value = decifrar_json(&k, &env, "ad").unwrap();
    assert_eq!(volta["a"], "ñ");
}

#[test]
fn argon2id_igual_ao_noble_com_nfkc() {
    for v in vetores()["argon"].as_array().unwrap() {
        let kdf = Kdf { alg: "argon2id".into(), t: v["t"].as_u64().unwrap() as u32, m: v["m"].as_u64().unwrap() as u32, p: v["p_"].as_u64().unwrap() as u32, salt: s(v, "salt").into() };
        assert_eq!(b64(&chave_mestra_de(s(v, "senha"), &kdf).unwrap()), s(v, "chave_b64"), "t={} m={}", kdf.t, kdf.m);
    }
}

#[test]
fn kit_e_prf_iguais() {
    let v = vetores();
    let k = &v["kit"];
    assert_eq!(para_base32(&hex(s(k, "bytes"))).as_bytes().chunks(4).map(|g| std::str::from_utf8(g).unwrap()).collect::<Vec<_>>().join("-"), s(k, "texto"));
    assert_eq!(para_hex(&chave_do_kit(&hex(s(k, "bytes")))), s(k, "chave"));
    assert_eq!(para_hex(&kit_de_texto(&s(k, "texto").to_lowercase().replace('-', " ")).unwrap()), s(k, "lido"));
    assert_eq!(kit_de_texto("AAAA"), Err(Erro::KitInvalido));
    assert_eq!(para_hex(&chave_do_prf(&hex(s(&v["prf"], "prf")))), s(&v["prf"], "chave"));
}

#[test]
fn dados_associados_iguais() {
    let v = &vetores()["ad"];
    assert_eq!(ad_conta_senha("d"), s(v, "conta_senha"));
    assert_eq!(ad_conta_kit("d"), s(v, "conta_kit"));
    assert_eq!(ad_cofre("d", "x"), s(v, "cofre"));
    assert_eq!(ad_item("c", "i"), s(v, "item"));
    assert_eq!(ad_aparelho("d", "a"), s(v, "aparelho"));
    assert_eq!(ad_conta_prf("d", "k"), s(v, "prf"));
}

#[test]
fn totp_rfc6238_e_entradas_iguais() {
    let v = vetores();
    for t in v["totp"].as_array().unwrap() {
        let totp = ler_totp(s(t, "entrada")).unwrap();
        assert_eq!(codigo_totp(&totp, t["agora_ms"].as_u64().unwrap()).unwrap(), s(t, "codigo"));
    }
    for e in v["totp_entradas"].as_array().unwrap() {
        let lido = ler_totp(s(e, "entrada"));
        assert_eq!(lido.is_some(), e["valido"].as_bool().unwrap(), "entrada {:?}", e["entrada"]);
        if let Some(t) = lido {
            assert_eq!(para_hex(&t.segredo), s(e, "segredo"));
            assert_eq!(u64::from(t.digitos), e["digitos"].as_u64().unwrap());
            assert_eq!(t.periodo, e["periodo"].as_u64().unwrap());
            assert_eq!(codigo_totp(&t, 1_700_000_000_000).unwrap(), s(e, "codigo"));
        }
    }
}

#[test]
fn gerador_de_senha_respeita_tamanho_e_alfabeto() {
    for n in [1usize, 8, 24, 64] {
        let senha = gerar_senha(n).unwrap();
        assert_eq!(senha.len(), n);
        assert!(senha.bytes().all(|b| b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%&*-_=+?".contains(&b)));
    }
    assert_ne!(gerar_senha(24).unwrap(), gerar_senha(24).unwrap());
}

#[test]
fn pareamento_abre_o_selo_do_typescript_e_reproduz_codigo_e_prova() {
    use loginhub_core::pareamento::*;
    let v = &vetores()["pareamento"];
    let par = Par { publica: s(v, "publica").into(), privada: s(v, "privada").into() };
    let chave_conta = b64(&de_b64(s(&v["conta"], "chave_b64")).unwrap());
    // conta inteira
    match abrir_selo(&par, s(&v["conta"], "selo"), s(v, "ad")).unwrap() {
        Conteudo::Conta { chave } => assert_eq!(chave, chave_conta),
        outro => panic!("esperava a conta: {outro:?}"),
    }
    // só alguns cofres
    match abrir_selo(&par, s(&v["cofres"], "selo"), s(v, "ad")).unwrap() {
        Conteudo::Cofres { cofres } => assert_eq!((cofres[0].id.as_str(), cofres[0].nome.as_str()), ("c1", "Sul Alientos")),
        outro => panic!("esperava cofres: {outro:?}"),
    }
    // dado associado trocado e selo de outra máquina não abrem
    assert_eq!(abrir_selo(&par, s(&v["conta"], "selo"), "outro"), Err(Erro::ChaveErrada));
    let outra = novo_par().unwrap();
    assert!(abrir_selo(&outra, s(&v["conta"], "selo"), s(v, "ad")).is_err());
    // código e prova batem com o TypeScript
    assert_eq!(codigo_do_pedido(s(v, "id_pedido"), s(v, "publica")), s(v, "codigo"));
    assert_eq!(prova_do_aparelho(&de_b64(s(&v["conta"], "chave_b64")).unwrap(), "master", "ap1", s(v, "publica")), s(v, "prova"));
}

#[test]
fn pareamento_sela_e_abre_entre_rust_e_rust() {
    use loginhub_core::pareamento::*;
    let par = novo_par().unwrap();
    let conteudo = Conteudo::Conta { chave: b64(&[9u8; 32]) };
    let selo = selar(&par.publica, &conteudo, &ad_selo("master", "ap1")).unwrap();
    assert!(selo.starts_with("x1."));
    assert_eq!(abrir_selo(&par, &selo, &ad_selo("master", "ap1")).unwrap(), conteudo);
    assert_eq!(formatar_codigo("ABCDEFGHJKLM"), "ABCD-EFGH-JKLM");
    assert_eq!(limpar_codigo("abcd-efgh 2345!"), "ABCDEFGH2345");
}

#[test]
fn compartilhar_abre_o_que_o_typescript_selou_e_reproduz_prova_codigo_e_assinatura() {
    use loginhub_core::compartilhar::*;
    use loginhub_core::pareamento::Par;
    let v = &vetores()["compartilhar"];
    let membro = Par { publica: s(v, "membro_publica").into(), privada: s(v, "membro_privada").into() };
    let conta = de_b64(s(v, "conta_membro_b64")).unwrap();
    // o par que o TypeScript protegeu abre aqui, e a pública derivada da privada é a mesma
    let reg = RegistroPar { chave_publica: s(&v["registro_par"], "chave_publica").into(), chave_privada: s(&v["registro_par"], "chave_privada").into() };
    let (par, regravar) = abrir_par(&conta, "u:2", &reg).unwrap();
    assert_eq!((par, regravar), (membro.clone(), None));
    assert_eq!(codigo_da_chave(&membro.publica), s(v, "codigo"));
    // o selo do TypeScript abre, autenticando o dono pela tag
    let c = abrir_cofre_selado(&membro, s(v, "selo"), "cx1", "u:1", "u:2", s(v, "dono_publica")).unwrap();
    assert_eq!((c.chave.as_str(), c.nome.as_str(), c.icone.as_deref(), c.cor.as_deref()), (s(v, "chave_cofre"), "Equipe ação", Some("casa"), Some("azul")));
    assert!(abrir_cofre_selado(&membro, s(v, "selo"), "cx1", "u:1", "u:2", s(v, "membro_publica")).is_err());
    assert_eq!(prova_do_membro(&conta, "u:1", "cx1", "u:2", &membro.publica), s(v, "prova"));
    // entrada pelo cofre: desafio do passe, mensagem e assinatura Ed25519 (determinística) iguais
    let e = &v["entrada"];
    let desafio = desafio_do_passe(s(e, "passe")).unwrap();
    assert_eq!(mensagem_da_entrada("entrar", 7, 9, &desafio), s(e, "mensagem"));
    assert_eq!(assinar_entrada(s(e, "privada"), s(e, "mensagem")).unwrap(), s(e, "assinatura"));
}
