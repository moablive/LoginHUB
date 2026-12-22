//! Aprovação por QR e biometria da conta de CPF (porte do lado do LOGIN do `VinculoService` e do `configDoApp` do `PasskeyService`).
//! Aqui: se a conta entra pela biometria, a origem de WebAuthn do app, a criação do QR do computador e a troca do QR aprovado por
//! sessão. APROVAR no celular exige conferir a assinatura da biometria (WebAuthn): isso é a fase 5.

use crate::{aparelho::{eh_conta_de_cpf, AparelhoDoLogin}, erro::Dom};
use sqlx::{PgPool, Row};

const QR_TTL_S: i64 = 2 * 60;

/// Esta conta entra pelo fluxo da biometria? Só conta de CPF: ou o app já virou (`biometria_obrigatoria`), ou ela tem um aparelho vinculado.
/// Devolve `(ativa, vinculada)`.
pub async fn biometria_ativa(pg: &PgPool, usuario_id: i32, email: &str, app_id: Option<i32>) -> Result<(bool, bool), Dom> {
    let Some(app_id) = app_id.filter(|a| *a != 0 && eh_conta_de_cpf(email)) else { return Ok((false, false)) };
    let obrigatoria: Option<bool> = sqlx::query_scalar("SELECT biometria_obrigatoria FROM aplicativos WHERE id = $1").bind(app_id).fetch_optional(pg).await?;
    let vinculada: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM usuarios_passkeys WHERE usuario_id = $1 AND revogada_em IS NULL AND vaga IS NOT NULL)").bind(usuario_id).fetch_one(pg).await?;
    Ok((vinculada || obrigatoria.unwrap_or(false), vinculada))
}

pub struct ConfigDoApp {
    pub rp_id: String,
    pub origem: String,
}

/// A configuração de WebAuthn do app: o RP e a origem (`https://<host>`) da página dele. Lança `PASSKEY_INDISPONIVEL` ou `APP_BLOQUEADO`.
pub async fn config_do_app(pg: &PgPool, app_id: i32) -> Result<ConfigDoApp, Dom> {
    let indisponivel = || Dom::novo("PASSKEY_INDISPONIVEL");
    let l = sqlx::query("SELECT status, platform_url, webauthn_rp_id, usa_login_hub FROM aplicativos WHERE id = $1").bind(app_id).fetch_optional(pg).await?;
    let Some(l) = l else { return Err(indisponivel()) };
    let (status, url, rp, usa): (Option<String>, Option<String>, Option<String>, bool) = (l.get("status"), l.get("platform_url"), l.get("webauthn_rp_id"), l.get("usa_login_hub"));
    let (Some(rp), Some(url)) = (rp.filter(|r| !r.is_empty()), url.filter(|u| !u.is_empty())) else { return Err(indisponivel()) };
    if !usa {
        return Err(indisponivel());
    }
    if status.as_deref() != Some("ativo") {
        return Err(Dom::novo("APP_BLOQUEADO"));
    }
    let (esquema, resto) = url.trim().split_once("://").ok_or_else(indisponivel)?;
    let autoridade = resto.split(['/', '?', '#']).next().unwrap_or("");
    let host = autoridade.rsplit_once('@').map(|(_, h)| h).unwrap_or(autoridade);
    let hostname = host.split(':').next().unwrap_or("").to_lowercase();
    let dentro = hostname == rp || hostname.ends_with(&format!(".{rp}"));
    if esquema.to_lowercase() != "https" || hostname.is_empty() || !dentro {
        return Err(indisponivel());
    }
    Ok(ConfigDoApp { rp_id: rp, origem: format!("https://{host}") })
}

pub async fn passkey_disponivel(pg: &PgPool, app_id: Option<i32>) -> bool {
    match app_id {
        Some(id) => config_do_app(pg, id).await.is_ok(),
        None => false,
    }
}

pub struct Aprovacao {
    pub id: String,
    pub numero: i32,
    pub url: String,
    pub expires_in: i64,
}

/// Cria a aprovação que o computador mostra em QR (CPF + senha já conferidos).
pub async fn criar_aprovacao(pg: &PgPool, usuario_id: i32, app_id: i32, aparelho: &AparelhoDoLogin) -> Result<Aprovacao, Dom> {
    let cfg = config_do_app(pg, app_id).await?;
    let mut b = [0u8; 1];
    getrandom::fill(&mut b).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let numero = 10 + (b[0] as i32 % 90);
    let id: String = sqlx::query_scalar(
        "INSERT INTO aprovacoes_qr (id, usuario_id, app_id, numero, aparelho_nome, tipo, ip, expira_em)
         VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, (now() AT TIME ZONE 'utc') + make_interval(secs => $7)) RETURNING id::text",
    )
    .bind(usuario_id)
    .bind(app_id)
    .bind(numero as i16)
    .bind(&aparelho.nome)
    .bind(&aparelho.tipo)
    .bind(&aparelho.ip)
    .bind(QR_TTL_S as f64)
    .fetch_one(pg)
    .await?;
    // Limpeza fora do caminho: aprovação vencida há mais de um dia não serve a nada.
    let pg2 = pg.clone();
    tokio::spawn(async move {
        let _ = sqlx::query("DELETE FROM aprovacoes_qr WHERE expira_em < (now() AT TIME ZONE 'utc') - interval '1 day'").execute(&pg2).await;
    });
    Ok(Aprovacao { url: format!("{}/aprovar?q={id}", cfg.origem), id, numero, expires_in: QR_TTL_S })
}

/// O computador pergunta: aprovado vira sessão UMA vez. Pendente → `QR_PENDENTE`; recusado → `QR_RECUSADO`; vencido ou já usado → `CHALLENGE_INVALIDO`.
pub async fn consumir_aprovacao(pg: &PgPool, qid: Option<&str>, usuario_id: i32) -> Result<(), Dom> {
    let invalido = || Dom::novo("CHALLENGE_INVALIDO");
    let Some(qid) = qid.filter(|q| q.len() == 36 && q.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })) else { return Err(invalido()) };
    let qid = qid.to_lowercase();
    let a = sqlx::query(
        "SELECT usuario_id, consumido_em IS NOT NULL AS consumido,
                CASE WHEN recusado_em IS NOT NULL THEN 'recusado' WHEN aprovado_em IS NOT NULL THEN 'aprovado'
                     WHEN expira_em <= (now() AT TIME ZONE 'utc') THEN 'vencido' ELSE 'pendente' END AS estado
         FROM aprovacoes_qr WHERE id = $1::uuid",
    )
    .bind(&qid)
    .fetch_optional(pg)
    .await?;
    let Some(a) = a else { return Err(invalido()) };
    if a.get::<i32, _>("usuario_id") != usuario_id || a.get::<bool, _>("consumido") {
        return Err(invalido());
    }
    match a.get::<String, _>("estado").as_str() {
        "recusado" => return Err(Dom::novo("QR_RECUSADO")),
        "pendente" => return Err(Dom::novo("QR_PENDENTE")),
        "vencido" => return Err(invalido()),
        _ => {}
    }
    let ok = sqlx::query("UPDATE aprovacoes_qr SET consumido_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND consumido_em IS NULL RETURNING id").bind(&qid).fetch_optional(pg).await?;
    if ok.is_none() {
        return Err(invalido());
    }
    Ok(())
}
