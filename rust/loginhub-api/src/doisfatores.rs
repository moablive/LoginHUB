//! 2FA por aplicativo autenticador (TOTP) e códigos de recuperação: porte de `TwoFactorService` e do `TwoFactorController`.
//!
//! O segredo TOTP fica cifrado no banco (AES-256-GCM, `v1:<iv>:<tag>:<cifra>` em base64) com a `TWOFA_ENC_KEY`; os códigos de
//! recuperação guardam só o HMAC-SHA256. Fora daqui, por enquanto: o código de 2FA por e-mail e o aviso por e-mail ao ativar ou
//! desativar (dependem do envio de e-mail, fase 7); esses caminhos respondem 501 ou são omitidos, como está no MIGRACAO.md.

use crate::{
    aparelho,
    bloqueio, codigoemail, email as emailmod,
    erro::{resposta_nao_portado, ApiErro, Dom},
    limite,
    login::{self, corpo, ip_do_cliente, responder_bloqueado, texto_se_verdade},
    principal::Dono,
    sessao::{Sessao, SessaoEnrolamento, SessaoNormal},
    Estado,
};
use aes_gcm::{aead::{Aead, KeyInit}, Aes256Gcm, Nonce};
use axum::{
    body::Bytes,
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use base64::{engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD}, Engine};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha1::Sha1;
use sha2::Sha256;
use sqlx::Row;
use std::{collections::HashMap, net::SocketAddr};

const STEP_SEGUNDOS: i64 = 30;
const JANELA: i64 = 1;
const QTD_BACKUP_CODES: usize = 10;
const ISSUER_PADRAO: &str = "LoginHUB";
const B32: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
/// Alfabeto sem 0/O/1/I/L: o usuário transcreve o código à mão de um papel.
const ALFA_BACKUP: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";

// ------------------------------------------------------------------ criptografia

fn hex_para_bytes(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

fn base64_indulgente(s: &str) -> Option<Vec<u8>> {
    let limpo: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD].iter().find_map(|e| e.decode(limpo.trim_end_matches('=')).ok().or_else(|| e.decode(&limpo).ok()))
}

/// Chave de 32 bytes de `TWOFA_ENC_KEY` (hex de 64 caracteres ou base64), resolvida a cada uso: a falta derruba só o 2FA.
fn chave(e: &Estado) -> Result<[u8; 32], Dom> {
    let bruta = e.cfg.twofa_key.as_deref().ok_or(Dom::novo("TWOFA_NAO_CONFIGURADO"))?;
    let bytes = if bruta.len() == 64 && bruta.bytes().all(|b| b.is_ascii_hexdigit()) { hex_para_bytes(bruta) } else { base64_indulgente(bruta) };
    bytes.and_then(|b| <[u8; 32]>::try_from(b).ok()).ok_or(Dom::novo("TWOFA_NAO_CONFIGURADO"))
}

fn aleatorio<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("sorteio do sistema");
    b
}

/// Cifra o segredo: `v1:<iv>:<tag>:<cifra>`, tudo em base64 (a cifra do `aes-gcm` vem com a tag colada no fim).
pub fn cifrar(chave: &[u8; 32], texto: &str) -> String {
    let iv = aleatorio::<12>();
    let cifra = Aes256Gcm::new_from_slice(chave).expect("chave de 32 bytes");
    let saida = cifra.encrypt(Nonce::from_slice(&iv), texto.as_bytes()).expect("cifrar");
    let (ct, tag) = saida.split_at(saida.len() - 16);
    format!("v1:{}:{}:{}", STANDARD.encode(iv), STANDARD.encode(tag), STANDARD.encode(ct))
}

pub fn decifrar(chave: &[u8; 32], guardado: &str) -> Result<String, Dom> {
    let corrompido = || Dom::novo("SECRET_CORROMPIDO");
    let mut p = guardado.split(':');
    let (Some("v1"), Some(iv), Some(tag), Some(ct)) = (p.next(), p.next(), p.next(), p.next()) else { return Err(corrompido()) };
    let (iv, tag, mut ct) = (STANDARD.decode(iv).map_err(|_| corrompido())?, STANDARD.decode(tag).map_err(|_| corrompido())?, STANDARD.decode(ct).map_err(|_| corrompido())?);
    if iv.len() != 12 || tag.len() != 16 {
        return Err(corrompido());
    }
    ct.extend_from_slice(&tag);
    let cifra = Aes256Gcm::new_from_slice(chave).expect("chave de 32 bytes");
    // Tag que não confere: chave trocada ou registro adulterado.
    let claro = cifra.decrypt(Nonce::from_slice(&iv), ct.as_ref()).map_err(|_| corrompido())?;
    String::from_utf8(claro).map_err(|_| corrompido())
}

pub fn base32_codificar(buf: &[u8]) -> String {
    let (mut bits, mut valor, mut saida) = (0u32, 0u32, String::new());
    for &b in buf {
        valor = (valor << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            saida.push(B32[((valor >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        saida.push(B32[((valor << (5 - bits)) & 31) as usize] as char);
    }
    saida
}

pub fn base32_decodificar(texto: &str) -> Result<Vec<u8>, Dom> {
    let (mut bits, mut valor, mut bytes) = (0u32, 0u32, Vec::new());
    for c in texto.trim_end_matches('=').chars().filter(|c| !c.is_whitespace()).map(|c| c.to_ascii_uppercase()) {
        let i = B32.iter().position(|&b| b as char == c).ok_or(Dom::novo("SECRET_CORROMPIDO"))? as u32;
        valor = (valor << 5) | i;
        bits += 5;
        if bits >= 8 {
            bytes.push(((valor >> (bits - 8)) & 255) as u8);
            bits -= 8;
        }
    }
    Ok(bytes)
}

/// HOTP (RFC 4226): HMAC-SHA1 do contador em 8 bytes big-endian, truncagem dinâmica, 6 dígitos. SHA-1 porque é o que os autenticadores assumem.
fn hotp(segredo: &[u8], contador: i64) -> String {
    let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(segredo).expect("hmac aceita qualquer tamanho");
    mac.update(&(contador as u64).to_be_bytes());
    let h = mac.finalize().into_bytes();
    let off = (h[h.len() - 1] & 0x0f) as usize;
    let trunc = (((h[off] & 0x7f) as u32) << 24) | ((h[off + 1] as u32) << 16) | ((h[off + 2] as u32) << 8) | (h[off + 3] as u32);
    format!("{:06}", trunc % 1_000_000)
}

pub fn step_atual(agora_ms: i64) -> i64 {
    agora_ms / 1000 / STEP_SEGUNDOS
}

fn igual_seguro(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Confere o código dentro da janela de ±30 s. Devolve o passo que casou (para gravar como `ultimo_step`) ou `None`.
pub fn verificar_totp(secret_base32: &str, codigo: &str, agora_ms: i64) -> Result<Option<i64>, Dom> {
    let limpo: String = codigo.chars().filter(|c| !c.is_whitespace()).collect();
    if limpo.len() != 6 || !limpo.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(None);
    }
    let segredo = base32_decodificar(secret_base32)?;
    let base = step_atual(agora_ms);
    Ok((-JANELA..=JANELA).map(|d| base + d).find(|&s| igual_seguro(&hotp(&segredo, s), &limpo)))
}

fn gerar_backup_code() -> String {
    let b = aleatorio::<10>();
    let chars: String = b.iter().map(|&x| ALFA_BACKUP[x as usize % ALFA_BACKUP.len()] as char).collect();
    format!("{}-{}", &chars[..5], &chars[5..])
}

fn hmac_backup_code(chave: &[u8; 32], codigo: &str) -> String {
    let normal: String = codigo.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_uppercase();
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(chave).expect("hmac");
    mac.update(normal.as_bytes());
    crate::auth::hex(&mac.finalize().into_bytes())
}

/// `encodeURIComponent` do JavaScript.
pub fn codificar_componente(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn uri_otpauth(issuer: &str, label: &str, secret: &str) -> String {
    format!("otpauth://totp/{}:{}?secret={secret}&issuer={}&algorithm=SHA1&digits=6&period={STEP_SEGUNDOS}", codificar_componente(issuer), codificar_componente(label), codificar_componente(issuer))
}

// ------------------------------------------------------------------ serviço

struct Config {
    secret: Option<String>,
    ativo: bool,
    ultimo_step: Option<i32>,
    obrigatorio: bool,
    confirmado_em: Option<String>,
}

fn uid(usuario: &str) -> Result<i32, Dom> {
    usuario.trim().parse::<i32>().map_err(|_| Dom::novo("ERRO_INTERNO"))
}

async fn carregar_config(e: &Estado, usuario: i32) -> Result<Option<Config>, Dom> {
    let l = sqlx::query(
        "SELECT secret_cifrado, ativo, ultimo_step, obrigatorio, to_char(confirmado_em, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS confirmado_em FROM usuarios_2fa WHERE usuario_id = $1",
    )
    .bind(usuario)
    .fetch_optional(&e.pg)
    .await?;
    Ok(l.map(|l| Config { secret: l.get("secret_cifrado"), ativo: l.get("ativo"), ultimo_step: l.get("ultimo_step"), obrigatorio: l.get("obrigatorio"), confirmado_em: l.get("confirmado_em") }))
}

struct ContaDoUsuario {
    email: String,
    app_id: Option<i32>,
    app_nome: String,
    app_logo: Option<String>,
}

async fn carregar_conta(e: &Estado, usuario: i32) -> Result<ContaDoUsuario, Dom> {
    let l = sqlx::query("SELECT u.email, u.app_id, a.nome AS app_nome, a.logo AS app_logo FROM usuarios u JOIN aplicativos a ON a.id = u.app_id WHERE u.id = $1")
        .bind(usuario)
        .fetch_optional(&e.pg)
        .await?
        .ok_or(Dom::novo("USUARIO_NAO_ENCONTRADO"))?;
    Ok(ContaDoUsuario { email: l.get("email"), app_id: l.get("app_id"), app_nome: l.get("app_nome"), app_logo: l.get("app_logo") })
}

async fn contar_backup_codes(e: &Estado, usuario: i32) -> Result<i64, Dom> {
    Ok(sqlx::query_scalar("SELECT count(*) FROM usuarios_2fa_backup_codes WHERE usuario_id = $1 AND usado_em IS NULL").bind(usuario).fetch_one(&e.pg).await?)
}

/// Apaga os códigos antigos e grava dez novos (os antigos morrem todos), numa transação só.
async fn regravar_backup_codes(e: &Estado, usuario: i32) -> Result<Vec<String>, Dom> {
    let k = chave(e)?;
    let codigos: Vec<String> = (0..QTD_BACKUP_CODES).map(|_| gerar_backup_code()).collect();
    let mut tx = e.pg.begin().await?;
    sqlx::query("DELETE FROM usuarios_2fa_backup_codes WHERE usuario_id = $1").bind(usuario).execute(&mut *tx).await?;
    for c in &codigos {
        sqlx::query("INSERT INTO usuarios_2fa_backup_codes (usuario_id, codigo_hmac) VALUES ($1, $2)").bind(usuario).bind(hmac_backup_code(&k, c)).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(codigos)
}

/// A conta passa a exigir segundo fator (convite de conta de CPF): cria a linha ou marca a que já existe.
pub async fn marcar_obrigatorio(e: &Estado, usuario: i32) -> Result<(), Dom> {
    let r = sqlx::query("UPDATE usuarios_2fa SET obrigatorio = true WHERE usuario_id = $1").bind(usuario).execute(&e.pg).await?;
    if r.rows_affected() == 0 {
        sqlx::query("INSERT INTO usuarios_2fa (usuario_id, secret_cifrado, ativo, obrigatorio) VALUES ($1, NULL, false, true)").bind(usuario).execute(&e.pg).await?;
    }
    Ok(())
}

/// Operador por CPF: o segredo nasce já ATIVO (quem cadastra não tem o celular do operador). Recusa conta com 2FA em uso (`JA_ATIVO`).
/// Devolve `(segredo, otpauthUri, códigos de recuperação)`; a API nunca devolve o segredo ao chamador.
pub async fn provisionar_ativo(e: &Estado, usuario: i32) -> Result<(String, String, Vec<String>), Dom> {
    let conta = carregar_conta(e, usuario).await?;
    let atual = carregar_config(e, usuario).await?;
    if atual.as_ref().map(|c| c.ativo).unwrap_or(false) {
        return Err(Dom::novo("JA_ATIVO"));
    }
    let secret = base32_codificar(&aleatorio::<20>());
    let cifrado = cifrar(&chave(e)?, &secret);
    if atual.is_some() {
        sqlx::query("UPDATE usuarios_2fa SET secret_cifrado = $2, ativo = true, obrigatorio = true, ultimo_step = NULL, confirmado_em = (now() AT TIME ZONE 'utc'), sessoes_validas_desde = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1").bind(usuario).bind(&cifrado).execute(&e.pg).await?;
    } else {
        sqlx::query("INSERT INTO usuarios_2fa (usuario_id, secret_cifrado, ativo, obrigatorio, confirmado_em, sessoes_validas_desde) VALUES ($1, $2, true, true, (now() AT TIME ZONE 'utc'), (now() AT TIME ZONE 'utc'))").bind(usuario).bind(&cifrado).execute(&e.pg).await?;
    }
    let issuer = {
        let n = conta.app_nome.trim();
        if n.is_empty() { ISSUER_PADRAO.to_string() } else { n.to_string() }
    };
    let backup = regravar_backup_codes(e, usuario).await?;
    Ok((secret.clone(), uri_otpauth(&issuer, &conta.email, &secret), backup))
}

/// Inicia (ou reinicia) o enrolamento: segredo novo cifrado e pendente, e a URI `otpauth://`. Ativo: recusa (`JA_ATIVO`).
pub async fn iniciar_setup(e: &Estado, usuario: &str) -> Result<Value, Dom> {
    let uid = uid(usuario)?;
    let conta = carregar_conta(e, uid).await?;
    let atual = carregar_config(e, uid).await?;
    if atual.as_ref().map(|c| c.ativo).unwrap_or(false) {
        return Err(Dom::novo("JA_ATIVO"));
    }
    let secret = base32_codificar(&aleatorio::<20>());
    let cifrado = cifrar(&chave(e)?, &secret);
    if atual.is_some() {
        // Reenrolamento ou a linha vazia que o convite obrigatório criou: o segredo anterior, se havia, é descartado.
        sqlx::query("UPDATE usuarios_2fa SET secret_cifrado = $2, ultimo_step = NULL, confirmado_em = NULL WHERE usuario_id = $1").bind(uid).bind(&cifrado).execute(&e.pg).await?;
    } else {
        sqlx::query("INSERT INTO usuarios_2fa (usuario_id, secret_cifrado, ativo) VALUES ($1, $2, false)").bind(uid).bind(&cifrado).execute(&e.pg).await?;
    }
    let issuer = {
        let n = conta.app_nome.trim();
        if n.is_empty() { ISSUER_PADRAO.to_string() } else { n.to_string() }
    };
    Ok(json!({ "secret": secret, "otpauthUri": uri_otpauth(&issuer, &conta.email, &secret), "label": conta.email, "issuer": issuer, "appLogo": conta.app_logo }))
}

/// Confirma o enrolamento com um código do autenticador: ativa, carimba o piso de sessão (derruba as sessões anteriores) e gera os códigos de recuperação.
pub async fn confirmar_setup(e: &Estado, usuario: &str, codigo: &str) -> Result<Value, Dom> {
    let uid = uid(usuario)?;
    let cfg = carregar_config(e, uid).await?;
    let Some(secret) = cfg.as_ref().and_then(|c| c.secret.as_deref()) else { return Err(Dom::novo("SETUP_NAO_INICIADO")) };
    if cfg.as_ref().map(|c| c.ativo).unwrap_or(false) {
        return Err(Dom::novo("JA_ATIVO"));
    }
    let step = verificar_totp(&decifrar(&chave(e)?, secret)?, codigo, agora_ms())?.ok_or(Dom::novo("CODIGO_INVALIDO"))?;
    sqlx::query("UPDATE usuarios_2fa SET ativo = true, confirmado_em = (now() AT TIME ZONE 'utc'), ultimo_step = $2, sessoes_validas_desde = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1")
        .bind(uid)
        .bind(step as i32)
        .execute(&e.pg)
        .await?;
    let backup = regravar_backup_codes(e, uid).await?;
    Ok(json!({ "ativo": true, "backupCodes": backup, "sessoesAnterioresInvalidadas": true }))
}

fn agora_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// O que o login deve fazer com esta conta: `sessao` (segue direto), `desafio` (2FA ativo) ou `enrolar` (exigido e ainda não configurado).
pub async fn estado_do_login(e: &Estado, usuario: i32) -> Result<&'static str, Dom> {
    Ok(match carregar_config(e, usuario).await? {
        None => "sessao",
        Some(c) if c.ativo => "desafio",
        Some(c) if c.obrigatorio => "enrolar",
        Some(_) => "sessao",
    })
}

/// Valida um código TOTP de conta ativa e queima o passo usado: um código interceptado não vale uma segunda vez.
pub async fn verificar_codigo(e: &Estado, usuario: &str, codigo: &str) -> Result<(), Dom> {
    let uid = uid(usuario)?;
    let cfg = carregar_config(e, uid).await?;
    let Some(cfg) = cfg.filter(|c| c.ativo && c.secret.is_some()) else { return Err(Dom::novo("NAO_ATIVO")) };
    let step = verificar_totp(&decifrar(&chave(e)?, cfg.secret.as_deref().unwrap_or(""))?, codigo, agora_ms())?.ok_or(Dom::novo("CODIGO_INVALIDO"))?;
    if cfg.ultimo_step.map(|u| step <= u as i64).unwrap_or(false) {
        return Err(Dom::novo("CODIGO_REUTILIZADO"));
    }
    // Condicional: dois envios simultâneos do mesmo código não passam os dois.
    let gravou = sqlx::query("UPDATE usuarios_2fa SET ultimo_step = $2 WHERE usuario_id = $1 AND (ultimo_step IS NULL OR ultimo_step < $2) RETURNING usuario_id")
        .bind(uid)
        .bind(step as i32)
        .fetch_optional(&e.pg)
        .await?;
    if gravou.is_none() {
        return Err(Dom::novo("CODIGO_REUTILIZADO"));
    }
    Ok(())
}

/// Consome um código de recuperação (uso único, marcado no banco). Devolve quantos restam.
pub async fn consumir_backup_code(e: &Estado, usuario: &str, codigo: &str) -> Result<i64, Dom> {
    let uid = uid(usuario)?;
    if !carregar_config(e, uid).await?.map(|c| c.ativo).unwrap_or(false) {
        return Err(Dom::novo("NAO_ATIVO"));
    }
    let alvo = hmac_backup_code(&chave(e)?, codigo);
    let linha = sqlx::query("SELECT id FROM usuarios_2fa_backup_codes WHERE usuario_id = $1 AND codigo_hmac = $2 AND usado_em IS NULL LIMIT 1").bind(uid).bind(&alvo).fetch_optional(&e.pg).await?;
    let Some(linha) = linha else { return Err(Dom::novo("CODIGO_INVALIDO")) };
    let id: i32 = linha.get("id");
    // Marca só se ainda estiver não usado: dois envios simultâneos do mesmo código não podem passar os dois.
    let gasto = sqlx::query("UPDATE usuarios_2fa_backup_codes SET usado_em = (now() AT TIME ZONE 'utc') WHERE id = $1 AND usado_em IS NULL RETURNING id").bind(id).fetch_optional(&e.pg).await?;
    if gasto.is_none() {
        return Err(Dom::novo("CODIGO_INVALIDO"));
    }
    contar_backup_codes(e, uid).await
}

/// Desativa o 2FA. A linha fica (com `ativo = false`) para o piso de sessão continuar valendo. Exigência do convite: só admin remove.
async fn desativar(e: &Estado, usuario: &str) -> Result<(), Dom> {
    let uid = uid(usuario)?;
    let Some(cfg) = carregar_config(e, uid).await?.filter(|c| c.ativo) else { return Err(Dom::novo("NAO_ATIVO")) };
    if cfg.obrigatorio {
        return Err(Dom::novo("OBRIGATORIO"));
    }
    sqlx::query("UPDATE usuarios_2fa SET ativo = false, confirmado_em = NULL, ultimo_step = NULL WHERE usuario_id = $1").bind(uid).execute(&e.pg).await?;
    sqlx::query("DELETE FROM usuarios_2fa_backup_codes WHERE usuario_id = $1").bind(uid).execute(&e.pg).await?;
    Ok(())
}

/// Estado do 2FA da conta e se ela é de CPF (sem e-mail).
async fn status_de(e: &Estado, usuario: &str) -> Result<(Value, bool), Dom> {
    let uid = uid(usuario)?;
    let cfg = carregar_config(e, uid).await?;
    let conta_de_cpf = carregar_conta(e, uid).await.map(|c| aparelho::eh_conta_de_cpf(&c.email)).unwrap_or(false);
    let v = match cfg {
        None => json!({ "ativo": false, "obrigatorio": false, "backupCodesRestantes": 0, "podeDesativar": false, "metodo": "email", "contaDeCpf": conta_de_cpf }),
        Some(c) => json!({
            "ativo": c.ativo,
            "obrigatorio": c.obrigatorio,
            "confirmadoEm": c.confirmado_em,
            "backupCodesRestantes": if c.ativo { contar_backup_codes(e, uid).await? } else { 0 },
            "podeDesativar": c.ativo && !c.obrigatorio,
            "metodo": if c.ativo { "app" } else { "email" },
            "contaDeCpf": conta_de_cpf,
        }),
    };
    Ok((v, conta_de_cpf))
}

/// A conta do app da própria pessoa no "Meu cofre" (db/021): logo, usuário e o TOTP ao vivo. `None` quando não se aplica.
pub async fn conta_do_app(e: &Estado, usuario: i64) -> Result<Option<Value>, Dom> {
    let uid = i32::try_from(usuario).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let l = sqlx::query(
        "SELECT u.email, a.nome AS app_nome, a.logo, a.platform_url, a.aparelho_confiavel, f.ativo, f.secret_cifrado
         FROM usuarios u JOIN aplicativos a ON a.id = u.app_id JOIN usuarios_2fa f ON f.usuario_id = u.id WHERE u.id = $1",
    )
    .bind(uid)
    .fetch_optional(&e.pg)
    .await?;
    let Some(l) = l else { return Ok(None) };
    let (confiavel, ativo, secret): (bool, bool, Option<String>) = (l.get("aparelho_confiavel"), l.get("ativo"), l.get("secret_cifrado"));
    let Some(secret) = secret.filter(|_| confiavel && ativo) else { return Ok(None) };
    let (email, nome): (String, String) = (l.get("email"), l.get("app_nome"));
    let issuer = if nome.trim().is_empty() { ISSUER_PADRAO.to_string() } else { nome.trim().to_string() };
    let totp = uri_otpauth(&issuer, &email, &decifrar(&chave(e)?, &secret)?);
    Ok(Some(json!({ "titulo": issuer, "usuario": email, "url": l.get::<Option<String>, _>("platform_url"), "logo": l.get::<Option<String>, _>("logo"), "totp": totp })))
}

// ------------------------------------------------------------------ rotas

/// Tradução dos erros de domínio do 2FA em HTTP (`responder2FA`).
pub fn responder_2fa(d: Dom) -> ApiErro {
    use StatusCode as S;
    let r = |s: S, corpo: Value| ApiErro::Resposta(s, corpo);
    match d.codigo {
        "APARELHO_EM_USO" | "APARELHO_DESCONHECIDO" => login::responder_aparelho(&d),
        "NAO_PORTADO" => resposta_nao_portado(&d),
        "TWOFA_NAO_CONFIGURADO" => {
            eprintln!("[2FA] TWOFA_ENC_KEY ausente ou fora do formato (32 bytes em hex ou base64).");
            r(S::INTERNAL_SERVER_ERROR, json!({ "error": "Configuração", "message": "2FA não está configurado neste servidor." }))
        }
        "SECRET_CORROMPIDO" => {
            eprintln!("[2FA] Falha ao decifrar o secret — chave trocada ou registro adulterado.");
            r(S::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno", "message": "Não foi possível ler a configuração de 2FA." }))
        }
        "JA_ATIVO" => r(S::CONFLICT, json!({ "error": "JA_ATIVO", "message": "O 2FA já está ativo nesta conta." })),
        "SETUP_NAO_INICIADO" => r(S::CONFLICT, json!({ "error": "SETUP_NAO_INICIADO", "message": "Inicie o setup antes de confirmar." })),
        "NAO_ATIVO" => r(S::CONFLICT, json!({ "error": "NAO_ATIVO", "message": "Esta conta não tem 2FA ativo." })),
        "OBRIGATORIO" => r(S::FORBIDDEN, json!({ "error": "OBRIGATORIO", "message": "O 2FA é obrigatório nesta conta e não pode ser desativado por você. Fale com um administrador." })),
        "CODIGO_AUSENTE" => r(S::BAD_REQUEST, json!({ "error": "Dados incompletos", "message": "Informe o código." })),
        "CODIGO_EMAIL_AUSENTE" => r(S::PRECONDITION_REQUIRED, json!({ "error": "CODIGO_EMAIL_AUSENTE", "message": "Confirme o código que enviamos ao seu e-mail para continuar." })),
        "CODIGO_LIMITE" => r(S::TOO_MANY_REQUESTS, json!({ "error": "MUITAS_TENTATIVAS", "message": "Muitos códigos pedidos. Tente novamente em alguns minutos." })),
        "CHALLENGE_INVALIDO" => r(S::UNAUTHORIZED, json!({ "error": "CHALLENGE_INVALIDO", "message": "Desafio inválido ou expirado. Faça login novamente." })),
        "CODIGO_INVALIDO" | "CODIGO_REUTILIZADO" => r(S::UNAUTHORIZED, json!({ "error": "CODIGO_INVALIDO", "message": "Código inválido." })),
        "USUARIO_NAO_ENCONTRADO" | "USUARIO_INVALIDO" => r(S::NOT_FOUND, json!({ "error": "Não Encontrado", "message": "Usuário não encontrado." })),
        "APP_BLOQUEADO" => r(S::FORBIDDEN, json!({ "error": "APP_BLOQUEADO", "message": "Acesso da organização suspenso." })),
        "USUARIO_BLOQUEADO" => r(S::FORBIDDEN, json!({ "error": "USUARIO_BLOQUEADO", "message": "Seu usuário foi desativado." })),
        _ => r(S::INTERNAL_SERVER_ERROR, json!({ "error": "Erro Interno", "message": "Falha ao processar 2FA." })),
    }
}

/// Chave do limite das rotas de verificação: a CONTA em disputa (o `sub` do desafio), com o IP de reserva.
fn chave_do_desafio(c: &Value, ip: &str) -> String {
    let sub = c
        .get("challengeToken")
        .and_then(|t| t.as_str())
        .and_then(|t| t.split('.').nth(1))
        .and_then(|p| base64_indulgente(p))
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("sub").cloned())
        .and_then(|s| match s {
            Value::String(s) if !s.is_empty() => Some(s),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        });
    sub.map(|s| format!("u{s}")).unwrap_or_else(|| ip.to_string())
}

fn limite_do_usuario(e: &Estado, cota: &limite::Cota, s: &Sessao) -> Result<(), ApiErro> {
    e.limites.conferir(cota, &format!("u{}", s.sub))
}

/// O segundo fator com a lista negra por volta: código errado soma no mesmo balde da senha errada; quem está barrado nem confere.
async fn verificar_com_lista_negra(e: &Estado, ip: &str, desafio: &str, codigo: Option<&str>, backup: Option<&str>) -> Result<Json<Value>, ApiErro> {
    let dono = bloqueio::conta_do_desafio(e, desafio).await.map_err(responder_2fa)?;
    if let Some((app, email)) = &dono {
        if bloqueio::esta_bloqueado(&e.pg, *app, ip, Some(email)).await.map_err(responder_2fa)? {
            return Err(responder_bloqueado());
        }
    }
    match login::verificar_segundo_fator(e, desafio, codigo, backup, ip).await {
        Ok(sessao) => {
            if let Some((app, email)) = &dono {
                bloqueio::registrar_sucesso(&e.pg, *app, ip, Some(email)).await.map_err(responder_2fa)?;
            }
            Ok(Json(sessao))
        }
        Err(d) => {
            if let (Some((app, email)), "CODIGO_INVALIDO" | "CODIGO_REUTILIZADO") = (&dono, d.codigo) {
                let novos = bloqueio::registrar_falha(&e.pg, *app, ip, Some(email), "2fa").await.unwrap_or_else(|_| {
                    eprintln!("[bloqueio] falha ao registrar (2fa)");
                    0
                });
                if novos > 0 {
                    return Err(responder_bloqueado());
                }
            }
            Err(responder_2fa(d))
        }
    }
}

/// POST /auth/2fa/verify: troca o desafio do login por sessão de 24 h.
pub async fn verify(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    let ip = ip_do_cliente(&h, peer);
    e.limites.conferir(&limite::VERIFICACAO_2FA, &chave_do_desafio(&c, &peer.ip().to_string()))?;
    let desafio = texto_se_verdade(c.get("challengeToken")).ok_or_else(|| responder_2fa(Dom::novo("CHALLENGE_INVALIDO")))?;
    let codigo = texto_se_verdade(c.get("codigo")).ok_or_else(|| responder_2fa(Dom::novo("CODIGO_AUSENTE")))?;
    verificar_com_lista_negra(&e, &ip, &desafio, Some(&codigo), None).await
}

/// POST /auth/2fa/verify-backup: a mesma troca, com um código de recuperação.
pub async fn verify_backup(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    let ip = ip_do_cliente(&h, peer);
    e.limites.conferir(&limite::VERIFICACAO_2FA, &chave_do_desafio(&c, &peer.ip().to_string()))?;
    let desafio = texto_se_verdade(c.get("challengeToken")).ok_or_else(|| responder_2fa(Dom::novo("CHALLENGE_INVALIDO")))?;
    let backup = texto_se_verdade(c.get("backupCode")).ok_or_else(|| responder_2fa(Dom::novo("CODIGO_AUSENTE")))?;
    verificar_com_lista_negra(&e, &ip, &desafio, None, Some(&backup)).await
}

/// GET /auth/2fa/status: se está ativo e quantos códigos de recuperação restam.
pub async fn status(State(e): State<Estado>, SessaoEnrolamento(s): SessaoEnrolamento) -> Result<Json<Value>, ApiErro> {
    limite_do_usuario(&e, &limite::STATUS_2FA, &s)?;
    Ok(Json(status_de(&e, &s.usuario()).await.map_err(responder_2fa)?.0))
}

/// Prova recente da caixa de e-mail para ações sensíveis da conta: vale para sessão de conta com e-mail; o passe de enrolamento e a conta de CPF dispensam.
async fn exigir_codigo_do_email(e: &Estado, s: &Sessao, c: &Value) -> Result<(), Dom> {
    if s.action().is_some() {
        return Ok(());
    }
    if status_de(e, &s.usuario()).await?.1 {
        return Ok(());
    }
    let (Some(id), Some(codigo)) = (c.get("challengeId").and_then(|v| v.as_str()), c.get("codigoEmail").and_then(|v| v.as_str())) else {
        return Err(Dom::novo("CODIGO_EMAIL_AUSENTE"));
    };
    let (uid, _) = codigoemail::verificar(e, id, codigo, None).await?;
    if uid.to_string() != s.usuario() {
        return Err(Dom::novo("CODIGO_INVALIDO"));
    }
    Ok(())
}

/// Aviso por e-mail quando o app autenticador é ativado ou desativado: quem não fez isso percebe na hora. Não segura a resposta.
fn avisar(e: &Estado, usuario: String, evento: &'static str) {
    let e = e.clone();
    tokio::spawn(async move {
        let Ok(uid) = uid(&usuario) else { return };
        let Ok(conta) = carregar_conta(&e, uid).await else { return };
        if aparelho::eh_conta_de_cpf(&conta.email) {
            return;
        }
        let nome = if conta.app_nome.trim().is_empty() { ISSUER_PADRAO.to_string() } else { conta.app_nome.trim().to_string() };
        let html = emailmod::aviso_2fa(&nome, evento);
        emailmod::enviar(&conta.email, &format!("Verificação em duas etapas {evento}"), &html, emailmod::Remetente { app_id: conta.app_id, app_nome: Some(conta.app_nome.clone()) }).await;
    });
}

/// POST /auth/2fa/setup: segredo e URI otpauth (o cliente desenha o QR).
pub async fn setup(State(e): State<Estado>, SessaoEnrolamento(s): SessaoEnrolamento, b: Bytes) -> Result<Json<Value>, ApiErro> {
    limite_do_usuario(&e, &limite::GESTAO_2FA, &s)?;
    exigir_codigo_do_email(&e, &s, &corpo(&b)).await.map_err(responder_2fa)?;
    Ok(Json(iniciar_setup(&e, &s.usuario()).await.map_err(responder_2fa)?))
}

/// POST /auth/2fa/email-code: manda um código novo ao e-mail da conta (envio de e-mail ainda não portado).
pub async fn email_code(State(e): State<Estado>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, SessaoNormal(s): SessaoNormal) -> Result<Json<Value>, ApiErro> {
    limite_do_usuario(&e, &limite::GESTAO_2FA, &s)?;
    if status_de(&e, &s.usuario()).await.map_err(responder_2fa)?.1 {
        return Err(ApiErro::Resposta(StatusCode::BAD_REQUEST, json!({ "error": "SEM_EMAIL", "message": "Esta conta não tem e-mail." })));
    }
    let id = codigoemail::emitir_para_conta(&e, uid(&s.usuario()).map_err(responder_2fa)?, &ip_do_cliente(&h, peer)).await.map_err(responder_2fa)?;
    Ok(Json(json!({ "challengeId": id, "expiresIn": 300 })))
}

/// POST /auth/2fa/verify-setup: confirma com um código, devolve os códigos de recuperação e uma sessão nova (a ativação derrubou a em uso).
pub async fn verify_setup(State(e): State<Estado>, SessaoEnrolamento(s): SessaoEnrolamento, b: Bytes) -> Result<Json<Value>, ApiErro> {
    limite_do_usuario(&e, &limite::GESTAO_2FA, &s)?;
    let codigo = texto_se_verdade(corpo(&b).get("codigo")).ok_or_else(|| responder_2fa(Dom::novo("CODIGO_AUSENTE")))?;
    let usuario = s.usuario();
    let mut resultado = confirmar_setup(&e, &usuario, &codigo).await.map_err(responder_2fa)?;
    let sessao = login::emitir_sessao_para_usuario(&e, &usuario).await.map_err(responder_2fa)?;
    avisar(&e, usuario.clone(), "ativado");
    if let Value::Object(m) = &mut resultado {
        m.insert("token".into(), sessao["token"].clone());
        m.insert("expiresIn".into(), sessao["expiresIn"].clone());
        m.insert("message".into(), json!("Guarde os códigos de recuperação: eles não serão exibidos de novo."));
    }
    Ok(Json(resultado))
}

/// POST /auth/2fa/disable: exige código do autenticador OU de recuperação.
pub async fn disable(State(e): State<Estado>, SessaoNormal(s): SessaoNormal, b: Bytes) -> Result<Json<Value>, ApiErro> {
    limite_do_usuario(&e, &limite::GESTAO_2FA, &s)?;
    let c = corpo(&b);
    let usuario = s.usuario();
    let (backup, codigo) = (texto_se_verdade(c.get("backupCode")), texto_se_verdade(c.get("codigo")));
    let feito: Result<(), Dom> = async {
        if let Some(b) = backup {
            consumir_backup_code(&e, &usuario, &b).await.map(|_| ())
        } else if let Some(c) = codigo {
            verificar_codigo(&e, &usuario, &c).await
        } else if let (Some(id), Some(ce)) = (c.get("challengeId").and_then(|v| v.as_str()), c.get("codigoEmail").and_then(|v| v.as_str())) {
            // Perdeu o celular e os códigos: a sessão aberta (senha) + o código novo do e-mail bastam.
            let (uid, _) = codigoemail::verificar(&e, id, ce, None).await?;
            if uid.to_string() == usuario { Ok(()) } else { Err(Dom::novo("CODIGO_INVALIDO")) }
        } else {
            Err(Dom::novo("CODIGO_AUSENTE"))
        }
    }
    .await;
    feito.map_err(responder_2fa)?;
    desativar(&e, &usuario).await.map_err(responder_2fa)?;
    avisar(&e, usuario.clone(), "desativado");
    Ok(Json(json!({ "ativo": false, "message": "2FA desativado." })))
}

/// GET|POST /auth/2fa/backup-codes: regenera os códigos, exigindo TOTP. O GET manda o código na query (vai para log); prefira o POST.
pub async fn backup_codes(State(e): State<Estado>, SessaoNormal(s): SessaoNormal, Query(q): Query<HashMap<String, String>>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    limite_do_usuario(&e, &limite::GESTAO_2FA, &s)?;
    let c = corpo(&b);
    let codigo = texto_se_verdade(c.get("codigo")).or_else(|| q.get("code").cloned().filter(|v| !v.is_empty())).or_else(|| q.get("codigo").cloned().filter(|v| !v.is_empty())).ok_or_else(|| responder_2fa(Dom::novo("CODIGO_AUSENTE")))?;
    let usuario = s.usuario();
    verificar_codigo(&e, &usuario, &codigo).await.map_err(responder_2fa)?;
    let uid = uid(&usuario).map_err(responder_2fa)?;
    let codigos = regravar_backup_codes(&e, uid).await.map_err(responder_2fa)?;
    Ok(Json(json!({ "backupCodes": codigos, "message": "Os códigos anteriores foram invalidados." })))
}

/// GET /cofre/conta-do-app: a conta do app da própria pessoa, só para a sessão de usuário (nunca master nem máquina do CLI).
pub async fn conta_do_app_rota(State(e): State<Estado>, a: Dono) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    let mut h = HeaderMap::new();
    h.insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    let Some(usuario) = a.usuario_id.filter(|_| a.aparelho_id.is_none()) else { return Ok((h, Json(json!({ "conta": null })))) };
    let conta = conta_do_app(&e, usuario).await.map_err(|d| {
        eprintln!("[cofre] contaDoApp: {}", d.codigo);
        ApiErro::Interno
    })?;
    Ok((h, Json(json!({ "conta": conta }))))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::jwt;

    #[test]
    fn base32_vai_e_volta() {
        let b = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        assert_eq!(base32_decodificar(&base32_codificar(&b)).unwrap(), b);
        assert_eq!(base32_codificar(b"foobar"), "MZXW6YTBOI");
    }

    #[test]
    fn totp_do_rfc_6238() {
        // Vetores do RFC 6238 (segredo "12345678901234567890", SHA-1), com os 6 dígitos finais.
        let segredo = base32_codificar(b"12345678901234567890");
        assert_eq!(verificar_totp(&segredo, "287082", 59_000).unwrap(), Some(1));
        assert_eq!(verificar_totp(&segredo, "081804", 1_111_111_109_000).unwrap(), Some(37_037_036));
        assert_eq!(verificar_totp(&segredo, "000000", 59_000).unwrap(), None);
        assert_eq!(verificar_totp(&segredo, "12345", 59_000).unwrap(), None);
    }

    #[test]
    fn cifra_vai_e_volta_e_recusa_adulteracao() {
        let k = [7u8; 32];
        let c = cifrar(&k, "JBSWY3DPEHPK3PXP");
        assert!(c.starts_with("v1:"));
        assert_eq!(decifrar(&k, &c).unwrap(), "JBSWY3DPEHPK3PXP");
        assert!(decifrar(&[8u8; 32], &c).is_err());
        assert!(decifrar(&k, "v1:a:b:c").is_err());
    }

    #[test]
    fn codigo_de_recuperacao_tem_formato_e_hmac_estavel() {
        let c = gerar_backup_code();
        assert_eq!(c.len(), 11);
        assert_eq!(&c[5..6], "-");
        let k = [3u8; 32];
        assert_eq!(hmac_backup_code(&k, "abcde-23456"), hmac_backup_code(&k, " ABCDE 23456 "));
    }

    #[test]
    fn componente_de_uri_como_o_javascript() {
        assert_eq!(codificar_componente("Astral Wave:ana@x.com"), "Astral%20Wave%3Aana%40x.com");
        assert_eq!(codificar_componente("João"), "Jo%C3%A3o");
        assert_eq!(codificar_componente("a-b_c.d!e~f*g'h(i)"), "a-b_c.d!e~f*g'h(i)");
    }

    #[test]
    fn chave_do_desafio_vem_do_sub() {
        let t = jwt::assinar("s", jwt::mapa(vec![("sub", json!("42"))]), 60);
        assert_eq!(chave_do_desafio(&json!({ "challengeToken": t }), "9.9.9.9"), "u42");
        assert_eq!(chave_do_desafio(&json!({ "challengeToken": "lixo" }), "9.9.9.9"), "9.9.9.9");
        assert_eq!(chave_do_desafio(&json!({}), "9.9.9.9"), "9.9.9.9");
    }
}
