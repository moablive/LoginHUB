//! Aparelhos da conta no login (porte de `AparelhoService`): a vaga pelo navegador, o registro de entradas, o
//! soltar de quem estava no mesmo aparelho, a validade da sessão por aparelho e o logout.
//!
//! Conta de e-mail não fica presa a aparelho: o login só entra no registro. A conta de CPF tem vagas (celular, segundo
//! celular do motorista, computador, Telegram, cofre): quem a ocupa recusa os outros aparelhos do mesmo tipo.

use crate::erro::Dom;
use serde_json::Value;
use sha2::{Digest, Sha256};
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

/// Computador (e cofre) parado por este tempo: a vaga passa para outro aparelho.
pub const COMPUTADOR_EXPIRA_HORAS: i64 = 12;

/// Vaga que expira (computador e cofre do hub) e vaga livre (Telegram: o bot novo assume sem recusa).
pub fn vaga_expira(tipo: &str) -> bool {
    tipo == "computador" || tipo == "cofre"
}

fn vaga_livre(tipo: &str) -> bool {
    tipo == "telegram"
}

fn nome_da_vaga(tipo: &str) -> &'static str {
    match tipo {
        "celular" => "celular",
        "celular2" => "segundo celular",
        "computador" => "computador",
        "telegram" => "Telegram",
        "cofre" => "cofre do LoginHUB",
        _ => "aparelho",
    }
}

/// Vagas que passam pela liberação do admin: celular, segundo celular, computador e o Telegram do bot. O cofre, não.
pub fn tipo_liberavel(tipo: &str) -> bool {
    matches!(tipo, "celular" | "celular2" | "computador" | "telegram")
}

/// Na lista de liberados o segundo celular do motorista é só "celular": não há vaga, há aparelhos.
pub fn tipo_da_lista(tipo: &str) -> &'static str {
    match tipo {
        "computador" => "computador",
        "telegram" => "telegram",
        _ => "celular",
    }
}

pub fn hash_da_confianca(chave: &str) -> String {
    crate::auth::hex(&Sha256::digest(chave.as_bytes()))
}

/// Chave de aparelho confiável: 43 caracteres base64url (32 bytes sorteados).
pub fn chave_de_confianca_valida(c: &str) -> bool {
    c.len() == 43 && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

struct Preso {
    aparelho_id: String,
    aparelho_nome: Option<String>,
    ip: Option<String>,
    confianca_hash: Option<String>,
    parado_ha_s: i64,
}

async fn preso(pg: &PgPool, usuario_id: i32, tipo: &str) -> Result<Option<Preso>, Dom> {
    let l = sqlx::query(
        "SELECT aparelho_id, aparelho_nome, ip, confianca_hash, floor(extract(epoch FROM ((now() AT TIME ZONE 'utc') - ultimo_acesso)))::bigint AS parado
         FROM usuarios_aparelho WHERE usuario_id = $1 AND tipo = $2",
    )
    .bind(usuario_id)
    .bind(tipo)
    .fetch_optional(pg)
    .await?;
    Ok(l.map(|l| Preso { aparelho_id: l.get("aparelho_id"), aparelho_nome: l.get("aparelho_nome"), ip: l.get("ip"), confianca_hash: l.get("confianca_hash"), parado_ha_s: l.get("parado") }))
}

fn expirado(p: &Preso, tipo: &str) -> bool {
    vaga_expira(tipo) && p.parado_ha_s > COMPUTADOR_EXPIRA_HORAS * 3600
}

/// Recusa registrada e erro `APARELHO_EM_USO` com o nome do aparelho que ocupa a vaga.
async fn recusar(pg: &PgPool, u: &ContaDeAparelho<'_>, aparelho: &AparelhoDoLogin, p: Option<&Preso>) -> Dom {
    let onde = p.and_then(|p| p.aparelho_nome.clone()).unwrap_or_else(|| format!("outro {}", nome_da_vaga(&aparelho.tipo)));
    let detalhe = format!("vaga de {} ocupada: {}", nome_da_vaga(&aparelho.tipo), onde);
    registrar(pg, Evento { app_id: u.app_id, usuario_id: Some(u.id), conta: Some(u.email), evento: "recusado", aparelho: Some(aparelho), detalhe: Some(&detalhe) }).await;
    Dom::com("APARELHO_EM_USO", serde_json::json!({ "aparelhoNome": p.and_then(|p| p.aparelho_nome.clone()), "tipo": aparelho.tipo }))
}

/// A conta como os serviços de aparelho a enxergam.
pub struct ContaDeAparelho<'a> {
    pub id: i32,
    pub email: &'a str,
    pub app_id: i32,
}

/// Segundo celular do motorista: com o 1º ocupado por OUTRO aparelho, o celular novo cai na vaga `celular2` se ela estiver livre ou for dele.
async fn escolher_vaga_do_celular(pg: &PgPool, u: &ContaDeAparelho<'_>, aparelho: &mut AparelhoDoLogin) -> Result<(), Dom> {
    let Some(id) = aparelho.id.clone().filter(|_| aparelho.tipo == "celular" && eh_conta_de_cpf(u.email)) else { return Ok(()) };
    let Some(primeiro) = preso(pg, u.id, "celular").await? else { return Ok(()) };
    if primeiro.aparelho_id == id {
        return Ok(());
    }
    let nivel: Option<String> = sqlx::query_scalar("SELECT n.nome FROM usuarios x JOIN niveis_acesso n ON n.id = x.nivel_acesso_id WHERE x.id = $1").bind(u.id).fetch_optional(pg).await?;
    if nivel.map(|n| n.to_lowercase() != "motorista").unwrap_or(true) {
        return Ok(());
    }
    let segundo = preso(pg, u.id, "celular2").await?;
    if segundo.map(|s| s.aparelho_id == id).unwrap_or(true) {
        aparelho.tipo = "celular2".into();
    }
    Ok(())
}

/// Pode este aparelho entrar nesta conta? `APARELHO_EM_USO` (com o nome de quem ocupa) ou `APARELHO_DESCONHECIDO` (app velho, sem id).
/// Conta de e-mail passa sempre. Pode trocar a vaga do celular para `celular2`.
pub async fn conferir(pg: &PgPool, u: &ContaDeAparelho<'_>, aparelho: &mut AparelhoDoLogin) -> Result<(), Dom> {
    if !eh_conta_de_cpf(u.email) {
        return Ok(());
    }
    if aparelho.id.is_none() {
        registrar(pg, Evento { app_id: u.app_id, usuario_id: Some(u.id), conta: Some(u.email), evento: "recusado", aparelho: Some(aparelho), detalhe: Some("app sem id de aparelho") }).await;
        return Err(Dom::novo("APARELHO_DESCONHECIDO"));
    }
    escolher_vaga_do_celular(pg, u, aparelho).await?;
    let p = preso(pg, u.id, &aparelho.tipo).await?;
    if let Some(p) = &p {
        if Some(&p.aparelho_id) != aparelho.id.as_ref() && !expirado(p, &aparelho.tipo) && !vaga_livre(&aparelho.tipo) {
            return Err(recusar(pg, u, aparelho, Some(p)).await);
        }
    }
    Ok(())
}

/// Login completo: ocupa a vaga (ou renova a do mesmo aparelho) e registra. Devolve o id a pôr no token (`apa`); conta de e-mail não tem.
pub async fn prender(pg: &PgPool, u: &ContaDeAparelho<'_>, aparelho: &AparelhoDoLogin) -> Result<Option<String>, Dom> {
    if !eh_conta_de_cpf(u.email) {
        // Conta de e-mail não fica presa, mas o login entra no registro; o navegador agora é desta conta: CPF preso a ele sai.
        registrar(pg, Evento { app_id: u.app_id, usuario_id: Some(u.id), conta: Some(u.email), evento: "entrou", aparelho: Some(aparelho), detalhe: Some("conta de e-mail (não fica presa)") }).await;
        soltar_outros_no_mesmo_aparelho(pg, u.id, u.app_id, aparelho).await?;
        return Ok(None);
    }
    let Some(id) = aparelho.id.as_deref() else { return Ok(None) };
    let anterior = preso(pg, u.id, &aparelho.tipo).await?;
    // O próprio insert decide: RETURNING vazio ⟺ vaga de outro aparelho (ou computador não expirado) ⟹ recusa, sem janela entre gravar e conferir.
    let condicao = if vaga_livre(&aparelho.tipo) {
        String::new()
    } else if vaga_expira(&aparelho.tipo) {
        format!(" WHERE usuarios_aparelho.aparelho_id = $5 OR usuarios_aparelho.ultimo_acesso < (now() AT TIME ZONE 'utc') - make_interval(hours => {COMPUTADOR_EXPIRA_HORAS}::int)")
    } else {
        " WHERE usuarios_aparelho.aparelho_id = $5".to_string()
    };
    let sql = format!(
        "INSERT INTO usuarios_aparelho (usuario_id, tipo, app_id, aparelho_id, aparelho_nome, ip, desde, ultimo_acesso)
         VALUES ($1, $2, $3, $5, $4, $6, (now() AT TIME ZONE 'utc'), (now() AT TIME ZONE 'utc'))
         ON CONFLICT (usuario_id, tipo) DO UPDATE SET app_id = $3, aparelho_id = $5, aparelho_nome = $4, ip = $6, ultimo_acesso = (now() AT TIME ZONE 'utc'),
           desde = CASE WHEN usuarios_aparelho.aparelho_id = excluded.aparelho_id THEN usuarios_aparelho.desde ELSE excluded.desde END,
           confianca_hash = CASE WHEN usuarios_aparelho.aparelho_id = excluded.aparelho_id THEN usuarios_aparelho.confianca_hash ELSE NULL END{condicao}
         RETURNING aparelho_id"
    );
    let gravou = sqlx::query(&sql).bind(u.id).bind(&aparelho.tipo).bind(u.app_id).bind(&aparelho.nome).bind(id).bind(&aparelho.ip).fetch_optional(pg).await?;
    if gravou.is_none() {
        let atual = preso(pg, u.id, &aparelho.tipo).await?;
        return Err(recusar(pg, u, aparelho, atual.as_ref()).await);
    }
    if let Some(a) = anterior.as_ref().filter(|a| a.aparelho_id != id) {
        let nome = aparelho.nome.clone().unwrap_or_else(|| "outro aparelho".into());
        let detalhe = if vaga_livre(&aparelho.tipo) {
            format!("{} trocado — vaga passou para {}", nome_da_vaga(&aparelho.tipo), aparelho.nome.clone().unwrap_or_else(|| "outro Telegram".into()))
        } else {
            format!("{} parado há mais de {COMPUTADOR_EXPIRA_HORAS} h — vaga passou para {nome}", nome_da_vaga(&aparelho.tipo))
        };
        let saiu = AparelhoDoLogin { id: Some(a.aparelho_id.clone()), nome: a.aparelho_nome.clone(), ip: a.ip.clone(), tipo: aparelho.tipo.clone() };
        registrar(pg, Evento { app_id: u.app_id, usuario_id: Some(u.id), conta: Some(u.email), evento: "saiu", aparelho: Some(&saiu), detalhe: Some(&detalhe) }).await;
    }
    // Mesmo aparelho preso na OUTRA vaga desta conta: sai, senão ele ocupa as duas e o celular de verdade é recusado.
    sqlx::query("DELETE FROM usuarios_aparelho WHERE usuario_id = $1 AND aparelho_id = $2 AND tipo <> $3").bind(u.id).bind(id).bind(&aparelho.tipo).execute(pg).await?;
    registrar(pg, Evento { app_id: u.app_id, usuario_id: Some(u.id), conta: Some(u.email), evento: "entrou", aparelho: Some(aparelho), detalhe: None }).await;
    soltar_outros_no_mesmo_aparelho(pg, u.id, u.app_id, aparelho).await?;
    Ok(Some(id.to_string()))
}

/// Aparelho confiável (db/021): já concluiu um login completo nesta conta, ocupa a vaga dela e apresenta a chave que o hub lhe deu.
pub async fn confiavel(pg: &PgPool, u: &ContaDeAparelho<'_>, aparelho: &AparelhoDoLogin, chave: Option<&str>) -> Result<bool, Dom> {
    let (Some(id), Some(chave)) = (aparelho.id.as_deref(), chave) else { return Ok(false) };
    if !eh_conta_de_cpf(u.email) || vaga_livre(&aparelho.tipo) || !chave_de_confianca_valida(chave) {
        return Ok(false);
    }
    let Some(p) = preso(pg, u.id, &aparelho.tipo).await? else { return Ok(false) };
    let Some(h) = p.confianca_hash.filter(|h| h.len() == 64) else { return Ok(false) };
    Ok(p.aparelho_id == id && igual_texto(&hash_da_confianca(chave), &h))
}

/// Registra o aparelho como confiável logo depois do login completo e devolve a chave, que sai UMA vez (aqui fica só o hash).
pub async fn confiar(pg: &PgPool, u: &ContaDeAparelho<'_>, aparelho: &AparelhoDoLogin) -> Result<Option<String>, Dom> {
    let Some(id) = aparelho.id.as_deref() else { return Ok(None) };
    if !eh_conta_de_cpf(u.email) || vaga_livre(&aparelho.tipo) {
        return Ok(None);
    }
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let chave = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, b);
    let marcou = sqlx::query("UPDATE usuarios_aparelho SET confianca_hash = $4 WHERE usuario_id = $1 AND tipo = $2 AND aparelho_id = $3 RETURNING usuario_id")
        .bind(u.id)
        .bind(&aparelho.tipo)
        .bind(id)
        .bind(hash_da_confianca(&chave))
        .fetch_optional(pg)
        .await?;
    Ok(marcou.map(|_| chave))
}

pub fn igual_texto(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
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
