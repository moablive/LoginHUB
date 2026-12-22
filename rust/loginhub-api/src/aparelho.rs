//! Aparelhos da conta no login (porte de `AparelhoService`): a vaga pelo navegador, o registro de entradas, o
//! soltar de quem estava no mesmo aparelho, a validade da sessão por aparelho e o logout.
//!
//! Conta de e-mail não fica presa a aparelho: o login só entra no registro. A conta de CPF (vagas, liberação, confiança, QR)
//! ainda não foi portada e responde 501 (`Dom::nao_portado`), nunca um acerto silencioso.

use crate::erro::Dom;
use serde_json::Value;
use sqlx::{PgPool, Row};
use std::sync::atomic::{AtomicI64, Ordering};

/// LGPD: o registro de entradas guarda nome do aparelho e IP só por 6 meses; o expurgo roda no máximo uma vez por hora.
const RETENCAO_DIAS: i32 = 180;
static ULTIMO_EXPURGO: AtomicI64 = AtomicI64::new(0);

#[derive(Clone, Debug)]
pub struct AparelhoDoLogin {
    pub id: Option<String>,
    pub nome: Option<String>,
    pub ip: Option<String>,
    pub tipo: String,
}

pub fn eh_conta_de_cpf(email: &str) -> bool {
    email.len() == 11 && email.bytes().all(|b| b.is_ascii_digit())
}

fn palavra_termina(s: &str) -> bool {
    s.chars().next().map(|c| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(true)
}

/// Celular ou computador, pelo navegador que fez o login (`tipoDe`). Sem informação nenhuma: celular, a vaga mais estrita.
pub fn tipo_de(user_agent: Option<&str>, mobile: Option<&str>, nome: Option<&str>) -> &'static str {
    if mobile == Some("?1") {
        return "celular";
    }
    if let Some(n) = nome {
        if ["iPad", "iPhone", "Android"].iter().any(|p| n.strip_prefix(p).map(palavra_termina).unwrap_or(false)) {
            return "celular";
        }
    }
    let ua = user_agent.unwrap_or("");
    let baixa = ua.to_lowercase();
    if ["sulrastreadorapp/", "android", "iphone", "ipad", "ipod", "mobi"].iter().any(|p| baixa.contains(p)) {
        return "celular";
    }
    if mobile == Some("?0") {
        return "computador";
    }
    if ["Windows", "Macintosh", "Mac OS X", "CrOS", "Linux", "X11"].iter().any(|p| ua.contains(p)) {
        "computador"
    } else {
        "celular"
    }
}

fn id_valido(s: &str) -> bool {
    (16..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Limpa o que veio do cliente: id fora do formato vira nulo (= aparelho desconhecido).
pub fn normalizar(id: Option<&Value>, nome: Option<&Value>, ip: Option<&str>, tipo: &str) -> AparelhoDoLogin {
    let id = id.and_then(|v| v.as_str()).map(str::trim).filter(|s| id_valido(s)).map(str::to_string);
    let nome = nome
        .and_then(|v| v.as_str())
        .map(|n| n.chars().map(|c| if (c as u32) < 0x20 { ' ' } else { c }).collect::<String>())
        .map(|n| n.trim().chars().take(255).collect::<String>())
        .filter(|n| !n.is_empty());
    AparelhoDoLogin { id, nome, ip: ip.map(|i| i.chars().take(64).collect()), tipo: tipo.to_string() }
}

pub struct Evento<'a> {
    pub app_id: i32,
    pub usuario_id: Option<i32>,
    pub conta: Option<&'a str>,
    pub evento: &'a str,
    pub aparelho: Option<&'a AparelhoDoLogin>,
    pub detalhe: Option<&'a str>,
}

/// Uma linha no registro de entradas. Falha só vai para o log: o registro não derruba o login.
pub async fn registrar(pg: &PgPool, e: Evento<'_>) {
    // LGPD (minimização): com usuário conhecido o CPF não se repete aqui; só fica a conta digitada sem usuário.
    let conta = if e.usuario_id.is_none() { e.conta.map(|c| c.chars().take(255).collect::<String>()) } else { None };
    let r = sqlx::query(
        "INSERT INTO login_aparelhos (app_id, usuario_id, conta, evento, aparelho_id, aparelho_nome, tipo, ip, detalhe)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(e.app_id)
    .bind(e.usuario_id)
    .bind(conta)
    .bind(e.evento)
    .bind(e.aparelho.and_then(|a| a.id.clone()))
    .bind(e.aparelho.and_then(|a| a.nome.clone()))
    .bind(e.aparelho.map(|a| a.tipo.clone()))
    .bind(e.aparelho.and_then(|a| a.ip.clone()))
    .bind(e.detalhe.map(|d| d.chars().take(255).collect::<String>()))
    .execute(pg)
    .await;
    if let Err(err) = r {
        eprintln!("[aparelho] falha ao registrar: {}", err.as_database_error().and_then(|d| d.code().map(|c| c.to_string())).unwrap_or_default());
    }
    let agora = crate::jwt::agora_s();
    let antes = ULTIMO_EXPURGO.load(Ordering::Relaxed);
    if agora - antes > 3600 && ULTIMO_EXPURGO.compare_exchange(antes, agora, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        let pg = pg.clone();
        tokio::spawn(async move {
            let _ = sqlx::query("DELETE FROM login_aparelhos WHERE criado_em < (now() AT TIME ZONE 'utc') - make_interval(days => $1)").bind(RETENCAO_DIAS).execute(&pg).await;
        });
    }
}

/// O aparelho da conta de e-mail entra no registro e o navegador passa a ser desta conta: CPF preso a ele sai (`prender`).
/// Devolve o id a pôr no token (`apa`); conta de e-mail nunca tem.
pub async fn prender(pg: &PgPool, user_id: i32, email: &str, app_id: i32, aparelho: &AparelhoDoLogin) -> Result<Option<String>, Dom> {
    if eh_conta_de_cpf(email) {
        return Err(Dom::nao_portado("vagas de aparelho da conta de CPF"));
    }
    registrar(pg, Evento { app_id, usuario_id: Some(user_id), conta: Some(email), evento: "entrou", aparelho: Some(aparelho), detalhe: Some("conta de e-mail (não fica presa)") }).await;
    soltar_outros_no_mesmo_aparelho(pg, user_id, app_id, aparelho).await?;
    Ok(None)
}

/// Aparelho compartilhado: quem conclui o login aqui substituiu a sessão de quem estava antes, no mesmo app e na mesma vaga.
async fn soltar_outros_no_mesmo_aparelho(pg: &PgPool, user_id: i32, app_id: i32, aparelho: &AparelhoDoLogin) -> Result<(), Dom> {
    let Some(id) = aparelho.id.as_deref() else { return Ok(()) };
    let soltos = sqlx::query(
        "DELETE FROM usuarios_aparelho WHERE aparelho_id = $1 AND app_id = $2 AND tipo = $3 AND usuario_id <> $4
         RETURNING usuario_id, app_id, aparelho_id, aparelho_nome, ip, tipo",
    )
    .bind(id)
    .bind(app_id)
    .bind(&aparelho.tipo)
    .bind(user_id)
    .fetch_all(pg)
    .await?;
    for v in soltos {
        let sai = AparelhoDoLogin { id: Some(v.get("aparelho_id")), nome: v.get("aparelho_nome"), ip: v.get("ip"), tipo: v.get("tipo") };
        registrar(pg, Evento { app_id: v.get("app_id"), usuario_id: Some(v.get("usuario_id")), conta: None, evento: "saiu", aparelho: Some(&sai), detalhe: Some("outro CPF entrou neste aparelho") }).await;
    }
    Ok(())
}

/// O aparelho liberado por admin (db/032) e ainda não removido vale como vaga para a sessão.
pub async fn liberado_ativo(pg: &PgPool, usuario_id: i32, aparelho_id: &str) -> Result<bool, Dom> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM aparelhos_liberados WHERE usuario_id = $1 AND aparelho_id = $2 AND removido_em IS NULL)")
        .bind(usuario_id)
        .bind(aparelho_id)
        .fetch_one(pg)
        .await?)
}

/// O token deste aparelho ainda tem vaga, ou o aparelho está liberado? (revogação por aparelho do piso de sessão.)
pub async fn vinculo_existe(pg: &PgPool, usuario_id: i32, aparelho_id: &str) -> Result<bool, Dom> {
    let preso: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM usuarios_aparelho WHERE usuario_id = $1 AND aparelho_id = $2)").bind(usuario_id).bind(aparelho_id).fetch_one(pg).await?;
    Ok(preso || liberado_ativo(pg, usuario_id, aparelho_id).await?)
}

/// Refresh: a sessão renova se o aparelho do token ainda tem vaga (e a vaga registra o toque). Conta de e-mail sem `apa` sempre renova.
pub async fn sessao_valida(pg: &PgPool, usuario_id: i32, email: &str, apa: Option<&str>, ip: Option<&str>) -> Result<bool, Dom> {
    let Some(apa) = apa.filter(|a| !a.is_empty()) else {
        if !eh_conta_de_cpf(email) {
            return Ok(true);
        }
        // Token de CPF sem aparelho (anterior a 04/11/2026): renova só enquanto a conta não tem nenhuma vaga nem aparelho liberado.
        let algum: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM usuarios_aparelho WHERE usuario_id = $1)").bind(usuario_id).fetch_one(pg).await?;
        let liberado: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM aparelhos_liberados WHERE usuario_id = $1 AND removido_em IS NULL)").bind(usuario_id).fetch_one(pg).await?;
        return Ok(!algum && !liberado);
    };
    let tocou = sqlx::query("UPDATE usuarios_aparelho SET ultimo_acesso = (now() AT TIME ZONE 'utc'), ip = COALESCE($3, ip) WHERE usuario_id = $1 AND aparelho_id = $2 RETURNING usuario_id")
        .bind(usuario_id)
        .bind(apa)
        .bind(ip)
        .fetch_optional(pg)
        .await?;
    if tocou.is_some() {
        return Ok(true);
    }
    let liberado = sqlx::query(
        "UPDATE aparelhos_liberados SET ultimo_acesso = (now() AT TIME ZONE 'utc'), ip = COALESCE($3, ip)
         WHERE usuario_id = $1 AND aparelho_id = $2 AND removido_em IS NULL RETURNING id",
    )
    .bind(usuario_id)
    .bind(apa)
    .bind(ip)
    .fetch_all(pg)
    .await?;
    Ok(!liberado.is_empty())
}

/// Logout feito num aparelho preso: solta só a vaga dele; se era a última, carimba o piso da conta.
pub async fn sair(pg: &PgPool, usuario_id: i32, apa: &str, ip: Option<&str>) -> Result<(), Dom> {
    let soltos = sqlx::query("DELETE FROM usuarios_aparelho WHERE usuario_id = $1 AND aparelho_id = $2 RETURNING app_id, aparelho_nome, tipo")
        .bind(usuario_id)
        .bind(apa)
        .fetch_all(pg)
        .await?;
    if soltos.is_empty() {
        return Ok(());
    }
    let resta: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM usuarios_aparelho WHERE usuario_id = $1)").bind(usuario_id).fetch_one(pg).await?;
    if !resta {
        sqlx::query("UPDATE usuarios_2fa SET sessoes_validas_desde = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1").bind(usuario_id).execute(pg).await?;
    }
    for v in soltos {
        let ap = AparelhoDoLogin { id: Some(apa.to_string()), nome: v.get("aparelho_nome"), ip: ip.map(str::to_string), tipo: v.get("tipo") };
        registrar(pg, Evento { app_id: v.get("app_id"), usuario_id: Some(usuario_id), conta: None, evento: "saiu", aparelho: Some(&ap), detalhe: None }).await;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn cpf_so_com_onze_digitos() {
        assert!(eh_conta_de_cpf("12345678901"));
        assert!(!eh_conta_de_cpf("1234567890"));
        assert!(!eh_conta_de_cpf("ana@exemplo.com"));
    }

    #[test]
    fn vaga_pelo_navegador() {
        assert_eq!(tipo_de(Some("Mozilla/5.0 (Windows NT 10.0)"), None, None), "computador");
        assert_eq!(tipo_de(Some("Mozilla/5.0 (iPhone)"), None, None), "celular");
        assert_eq!(tipo_de(Some("Mozilla/5.0 (X11; Linux)"), Some("?1"), None), "celular");
        assert_eq!(tipo_de(None, Some("?0"), None), "computador");
        assert_eq!(tipo_de(Some("Macintosh"), None, Some("iPad do Ana")), "celular");
        assert_eq!(tipo_de(Some("Macintosh"), None, Some("iPadX")), "computador");
        assert_eq!(tipo_de(None, None, None), "celular");
    }

    #[test]
    fn normaliza_id_e_nome() {
        let a = normalizar(Some(&json!("  abcdefabcdefabcdef  ")), Some(&json!("  Meu\u{1}PC  ")), Some("1.2.3.4"), "computador");
        assert_eq!(a.id.as_deref(), Some("abcdefabcdefabcdef"));
        assert_eq!(a.nome.as_deref(), Some("Meu PC"));
        assert!(normalizar(Some(&json!("curto")), None, None, "celular").id.is_none());
    }
}
