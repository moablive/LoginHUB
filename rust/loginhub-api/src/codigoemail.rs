//! Login por código de e-mail (db/024; porte do `CodigoEmailService`): a pessoa informa o e-mail, recebe 6 dígitos e digita. Prova só que ela
//! LÊ a caixa; aparelho, 2FA e sessão são do login. O código vale 5 min, 5 tentativas, uso único, e só o HMAC dele fica no banco.
//! O pedido responde SEMPRE o mesmo (exista a conta ou não, barrado ou não pelo limite), e o envio nunca é aguardado.
//! Como SEGUNDO fator de quem já provou a senha (`emitir_para_conta`), o envio é aguardado e o desafio nasce amarrado à conta.

use crate::{aparelho::{eh_conta_de_cpf, igual_texto}, auth::hex, email::{self, Remetente}, erro::Dom, Estado};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::Row;

pub const CODIGO_TTL_SEGUNDOS: i64 = 300;
pub const CODIGO_REENVIO_SEGUNDOS: i64 = 60;
const MAX_POR_HORA: i64 = 5;
const MAX_TENTATIVAS: i16 = 5;

fn hmac_bytes(chave: &[u8], texto: &str) -> Vec<u8> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(chave).expect("hmac");
    mac.update(texto.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// Chave derivada do `JWT_SECRET`, para não pedir variável nova ao `.env` nem reusar o segredo cru.
fn chave(e: &Estado) -> Result<Vec<u8>, Dom> {
    Ok(hmac_bytes(e.jwt_secret.as_deref().ok_or(Dom::novo("ERRO_INTERNO"))?.as_bytes(), "login-codigo-email-v1"))
}

fn hmac_hex(e: &Estado, texto: &str) -> Result<String, Dom> {
    Ok(hex(&hmac_bytes(&chave(e)?, texto)))
}

fn normalizar_email(e: &str) -> String {
    e.trim().to_lowercase()
}

fn hash_do_codigo(e: &Estado, id: &str, codigo: &str) -> Result<String, Dom> {
    hmac_hex(e, &format!("codigo:{id}:{codigo}"))
}

pub fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("sorteio do sistema");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// Seis dígitos sorteados sem viés.
fn sortear_codigo() -> String {
    loop {
        let mut b = [0u8; 4];
        getrandom::fill(&mut b).expect("sorteio do sistema");
        let n = u32::from_be_bytes(b);
        if n < 4_294_000_000 {
            return format!("{:06}", n % 1_000_000);
        }
    }
}

#[derive(Clone)]
pub struct Conta {
    pub id: i32,
    pub nome: String,
    pub email: String,
    pub app_id: Option<i32>,
    pub app_nome: String,
    pub app_logo: Option<String>,
}

fn conta_da_linha(l: &sqlx::postgres::PgRow) -> Conta {
    Conta { id: l.get("id"), nome: l.get("nome"), email: l.get("email"), app_id: l.get("app_id"), app_nome: l.get("app_nome"), app_logo: l.get("app_logo") }
}

/// Conta que PODE entrar por código: ativa, num app ativo que usa o login do hub, que não é só-código, e com e-mail de verdade (não CPF).
async fn contas_do_email(e: &Estado, email: &str, app_id: Option<i32>) -> Result<Vec<Conta>, Dom> {
    if eh_conta_de_cpf(email) {
        return Ok(vec![]);
    }
    let linhas = sqlx::query(
        "SELECT u.id, u.nome, u.email, u.app_id, a.nome AS app_nome, a.logo AS app_logo FROM usuarios u JOIN aplicativos a ON a.id = u.app_id
         WHERE u.email = $1 AND u.status = 'ativo' AND a.status = 'ativo' AND a.usa_login_hub AND NOT a.login_por_codigo AND ($2::int IS NULL OR u.app_id = $2) ORDER BY u.id",
    )
    .bind(normalizar_email(email))
    .bind(app_id)
    .fetch_all(&e.pg)
    .await?;
    Ok(linhas.iter().map(conta_da_linha).collect())
}

/// Contas candidatas do desafio, reconferidas agora (podem ter sido bloqueadas desde o pedido).
async fn contas_por_ids(e: &Estado, ids: &[i32], app_id: Option<i32>) -> Result<Vec<Conta>, Dom> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let linhas = sqlx::query(
        "SELECT u.id, u.nome, u.email, u.app_id, a.nome AS app_nome, a.logo AS app_logo FROM usuarios u JOIN aplicativos a ON a.id = u.app_id
         WHERE u.id = ANY($1) AND u.status = 'ativo' AND a.status = 'ativo' AND a.usa_login_hub AND ($2::int IS NULL OR u.app_id = $2) ORDER BY u.id",
    )
    .bind(ids)
    .bind(app_id)
    .fetch_all(&e.pg)
    .await?;
    Ok(linhas.iter().map(conta_da_linha).collect())
}

/// Grava o desafio novo (o anterior do mesmo e-mail é consumido: só um vivo por e-mail) numa transação.
async fn gravar_desafio(e: &Estado, id: &str, email_hash: &str, usuarios: &[i32], codigo: &str, ip: Option<&str>) -> Result<(), Dom> {
    let ip_hash = match ip { Some(i) => Some(hmac_hex(e, &format!("ip:{i}"))?), None => None };
    let mut tx = e.pg.begin().await?;
    sqlx::query("UPDATE login_codigos_email SET consumido_em = (now() AT TIME ZONE 'utc') WHERE email_hash = $1 AND consumido_em IS NULL").bind(email_hash).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO login_codigos_email (id, email_hash, usuario_ids, codigo_hash, max_tentativas, expira_em, ip_hash)
         VALUES ($1::uuid, $2, $3, $4, $5, (now() AT TIME ZONE 'utc') + make_interval(secs => $6), $7)",
    )
    .bind(id)
    .bind(email_hash)
    .bind(usuarios)
    .bind(hash_do_codigo(e, id, codigo)?)
    .bind(MAX_TENTATIVAS)
    .bind(CODIGO_TTL_SEGUNDOS as f64)
    .bind(ip_hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Pede um código. A resposta é SEMPRE a mesma; o envio acontece em segundo plano.
pub fn iniciar(e: &Estado, email: String, ip: String, app_id: Option<i32>) -> Value {
    let challenge = uuid_v4();
    let resposta = json!({ "challengeId": challenge, "expiresIn": CODIGO_TTL_SEGUNDOS, "reenvioEm": CODIGO_REENVIO_SEGUNDOS });
    let e = e.clone();
    tokio::spawn(async move {
        if let Err(d) = emitir(&e, &email, &ip, app_id, &challenge).await {
            eprintln!("[CodigoEmail] falha ao emitir código: {}", d.codigo);
        }
    });
    resposta
}

async fn emitir(e: &Estado, email: &str, ip: &str, app_id: Option<i32>, challenge: &str) -> Result<(), Dom> {
    let contas = contas_do_email(e, email, app_id).await?;
    if contas.is_empty() {
        return Ok(());
    }
    let email_hash = hmac_hex(e, &format!("email:{}", normalizar_email(email)))?;
    // Limites por e-mail: 1/min e 5/h. Passou, ignora sem avisar o cliente.
    let (na_hora, no_minuto): (i64, i64) = {
        let l = sqlx::query(
            "SELECT count(*) AS hora, count(*) FILTER (WHERE criado_em > (now() AT TIME ZONE 'utc') - make_interval(secs => $2)) AS minuto
             FROM login_codigos_email WHERE email_hash = $1 AND criado_em > (now() AT TIME ZONE 'utc') - interval '1 hour'",
        )
        .bind(&email_hash)
        .bind(CODIGO_REENVIO_SEGUNDOS as f64)
        .fetch_one(&e.pg)
        .await?;
        (l.get("hora"), l.get("minuto"))
    };
    if na_hora >= MAX_POR_HORA || no_minuto > 0 {
        return Ok(());
    }
    let codigo = sortear_codigo();
    let unica = if contas.len() == 1 { contas.first() } else { None };
    gravar_desafio(e, challenge, &email_hash, &contas.iter().map(|c| c.id).collect::<Vec<_>>(), &codigo, Some(ip)).await?;
    let dest = unica.unwrap_or(&contas[0]);
    // Ambíguo: o e-mail não diz de qual app é; usa o nome do hub, sem logo.
    let html = email::codigo_login(unica.map(|c| c.app_nome.as_str()).unwrap_or("LoginHub"), unica.and_then(|c| c.app_logo.as_deref()), unica.map(|c| c.nome.as_str()), &codigo, CODIGO_TTL_SEGUNDOS / 60);
    let rem = unica.map(|c| Remetente { app_id: c.app_id, app_nome: Some(c.app_nome.clone()) }).unwrap_or_default();
    if !email::enviar(&dest.email, "Seu código de acesso", &html, rem).await {
        eprintln!("[CodigoEmail] e-mail do código não saiu (challenge {challenge}).");
    }
    Ok(())
}

/// Código como SEGUNDO fator de quem acabou de provar a senha: o desafio já nasce amarrado à conta e o envio é aguardado.
/// Devolve o id do desafio. O limite por hora vale; o intervalo de 1 min não (o login em si já tem limite).
pub async fn emitir_para_conta(e: &Estado, usuario_id: i32, ip: &str) -> Result<String, Dom> {
    let conta = contas_por_ids(e, &[usuario_id], None).await?.into_iter().next().ok_or(Dom::novo("CODIGO_INVALIDO"))?;
    let email_hash = hmac_hex(e, &format!("email:{}", normalizar_email(&conta.email)))?;
    let recentes: i64 = sqlx::query_scalar("SELECT count(*) FROM login_codigos_email WHERE email_hash = $1 AND criado_em > (now() AT TIME ZONE 'utc') - interval '1 hour'").bind(&email_hash).fetch_one(&e.pg).await?;
    if recentes >= MAX_POR_HORA * 2 {
        return Err(Dom::novo("CODIGO_LIMITE"));
    }
    let (id, codigo) = (uuid_v4(), sortear_codigo());
    gravar_desafio(e, &id, &email_hash, &[conta.id], &codigo, Some(ip)).await?;
    let html = email::codigo_login(&conta.app_nome, conta.app_logo.as_deref(), Some(&conta.nome), &codigo, CODIGO_TTL_SEGUNDOS / 60);
    if !email::enviar(&conta.email, "Seu código de acesso", &html, Remetente { app_id: conta.app_id, app_nome: Some(conta.app_nome.clone()) }).await {
        eprintln!("[CodigoEmail] e-mail do código (2º fator) não saiu para a conta {}.", conta.id);
    }
    Ok(id)
}

/// Confere o código. `CODIGO_INVALIDO` para QUALQUER falha (desconhecido, vencido, usado, esgotado ou errado) e `AMBIGUOUS_EMAIL` quando o
/// código está certo mas o e-mail existe em mais de um app e nenhum foi escolhido: aí o código NÃO é consumido.
pub async fn verificar(e: &Estado, challenge: &str, codigo: &str, app_id: Option<i32>) -> Result<(i32, Conta), Dom> {
    let invalido = || Dom::novo("CODIGO_INVALIDO");
    let codigo: String = codigo.chars().filter(|c| !c.is_whitespace()).collect();
    let uuid_ok = challenge.len() == 36 && challenge.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    if !uuid_ok || codigo.len() != 6 || !codigo.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalido());
    }
    // Gasta a tentativa ANTES de comparar, atomicamente: duas requisições em paralelo não ganham tentativas extras.
    let linha = sqlx::query(
        "UPDATE login_codigos_email SET tentativas = tentativas + 1
         WHERE id = $1::uuid AND consumido_em IS NULL AND expira_em > (now() AT TIME ZONE 'utc') AND tentativas < max_tentativas
         RETURNING id::text AS id, codigo_hash, usuario_ids",
    )
    .bind(challenge.to_lowercase())
    .fetch_optional(&e.pg)
    .await?
    .ok_or_else(invalido)?;
    let id: String = linha.get("id");
    if !igual_texto(&hash_do_codigo(e, &id, &codigo)?, &linha.get::<String, _>("codigo_hash")) {
        return Err(invalido());
    }
    let candidatas = contas_por_ids(e, &linha.get::<Vec<i32>, _>("usuario_ids"), app_id).await?;
    if candidatas.len() > 1 {
        let apps: Vec<Value> = candidatas.iter().map(|c| json!({ "id": c.app_id.unwrap_or(0).to_string(), "nome": c.app_nome, "logo": c.app_logo })).collect();
        return Err(Dom::com("AMBIGUOUS_EMAIL", json!({ "availableApps": apps })));
    }
    let conta = candidatas.into_iter().next().ok_or_else(invalido)?;
    // Uso único: quem consumir primeiro leva.
    let consumiu = sqlx::query("UPDATE login_codigos_email SET consumido_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND consumido_em IS NULL RETURNING id").bind(&id).fetch_optional(&e.pg).await?;
    if consumiu.is_none() {
        return Err(invalido());
    }
    Ok((conta.id, conta))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn uuid_v4_tem_o_formato_e_a_versao() {
        let u = uuid_v4();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert!(["8", "9", "a", "b"].contains(&&u[19..20]));
    }

    #[test]
    fn codigo_tem_seis_digitos() {
        for _ in 0..50 {
            let c = sortear_codigo();
            assert_eq!(c.len(), 6);
            assert!(c.bytes().all(|b| b.is_ascii_digit()));
        }
    }
}
