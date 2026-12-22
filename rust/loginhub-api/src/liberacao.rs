//! Liberação do aparelho pelo hub (porte do lado do LOGIN do `LiberacaoService`, db/031 a db/033): CPF + senha num aparelho novo
//! abrem um pedido; um admin do app libera ou recusa; o aparelho pergunta em `/auth/qr/estado` e troca o pedido liberado,
//! UMA vez, por sessão e pela chave do aparelho. O lado do admin (listar, liberar, recusar, remover) entra na fase 6, e o aviso
//! por webhook ao app (`LOGIN_LIBERACAO_WEBHOOKS`, só o app 2) sai por `webhook.rs`.

use crate::{
    aparelho::{chave_de_confianca_valida, hash_da_confianca, igual_texto, tipo_da_lista, AparelhoDoLogin},
    erro::Dom,
};
use sqlx::{PgPool, Row};

const PEDIDO_TTL_S: i64 = 24 * 60 * 60;
const MAX_ABERTOS_POR_CONTA: i64 = 5;

pub struct Pedido {
    pub id: String,
    pub liberado: bool,
    pub expires_in: i64,
}

/// CPF + senha certos num aparelho não confiável: devolve o pedido aberto DESTE aparelho (ou um novo) e se já foi liberado.
/// Recusado não volta: o próximo login abre outro.
pub async fn pedir(pg: &PgPool, conta_id: i32, conta_nome: &str, conta_login: &str, app_id: i32, aparelho: &AparelhoDoLogin) -> Result<Pedido, Dom> {
    let Some(aparelho_id) = aparelho.id.as_deref() else { return Err(Dom::novo("APARELHO_DESCONHECIDO")) };
    let aberto = sqlx::query(
        "SELECT id::text AS id, aprovado_em IS NOT NULL AS liberado, GREATEST(1, floor(extract(epoch FROM (expira_em - (now() AT TIME ZONE 'utc'))))::bigint) AS resta
         FROM liberacoes_aparelho WHERE usuario_id = $1 AND app_id = $2 AND aparelho_id = $3 AND tipo = $4
           AND recusado_em IS NULL AND consumido_em IS NULL AND expira_em > (now() AT TIME ZONE 'utc') ORDER BY criado_em DESC LIMIT 1",
    )
    .bind(conta_id)
    .bind(app_id)
    .bind(aparelho_id)
    .bind(&aparelho.tipo)
    .fetch_optional(pg)
    .await?;
    if let Some(a) = aberto {
        return Ok(Pedido { id: a.get("id"), liberado: a.get("liberado"), expires_in: a.get("resta") });
    }
    let abertos: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM liberacoes_aparelho WHERE usuario_id = $1 AND aprovado_em IS NULL AND recusado_em IS NULL AND expira_em > (now() AT TIME ZONE 'utc')",
    )
    .bind(conta_id)
    .fetch_one(pg)
    .await?;
    if abertos >= MAX_ABERTOS_POR_CONTA {
        return Err(Dom::novo("LIBERACAO_LIMITE"));
    }
    let (id, agora_iso): (String, String) = sqlx::query_as(
        "INSERT INTO liberacoes_aparelho (id, usuario_id, app_id, aparelho_id, aparelho_nome, tipo, ip, expira_em)
         VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, (now() AT TIME ZONE 'utc') + make_interval(secs => $7))
         RETURNING id::text, to_char(criado_em, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')",
    )
    .bind(conta_id)
    .bind(app_id)
    .bind(aparelho_id)
    .bind(&aparelho.nome)
    .bind(&aparelho.tipo)
    .bind(&aparelho.ip)
    .bind(PEDIDO_TTL_S as f64)
    .fetch_one(pg)
    .await?;
    // Limpeza fora do caminho: pedido vencido há mais de 90 dias não serve a nada.
    let pg2 = pg.clone();
    tokio::spawn(async move {
        let _ = sqlx::query("DELETE FROM liberacoes_aparelho WHERE expira_em < (now() AT TIME ZONE 'utc') - interval '90 days'").execute(&pg2).await;
    });
    crate::webhook::liberacao(app_id, serde_json::json!({
        "id": id, "appId": app_id, "usuarioId": conta_id, "nome": conta_nome, "login": conta_login, "aparelhoNome": aparelho.nome,
        "tipo": aparelho.tipo, "ip": aparelho.ip, "criadoEm": agora_iso,
    }));
    Ok(Pedido { id, liberado: false, expires_in: PEDIDO_TTL_S })
}

/// O aparelho troca o pedido liberado por sessão, UMA vez. Pendente → `LIBERACAO_PENDENTE`; recusado → `LIBERACAO_RECUSADA`;
/// vencido, já usado ou de outro aparelho → `CHALLENGE_INVALIDO`. Devolve quem liberou.
pub async fn consumir(pg: &PgPool, id: Option<&str>, usuario_id: i32, aparelho_id: Option<&str>) -> Result<Option<String>, Dom> {
    let invalido = || Dom::novo("CHALLENGE_INVALIDO");
    let Some(id) = id.filter(|i| uuid_valido(i)) else { return Err(invalido()) };
    let l = sqlx::query(
        "SELECT usuario_id, aparelho_id, consumido_em IS NOT NULL AS consumido, aprovado_por,
                CASE WHEN recusado_em IS NOT NULL THEN 'recusado' WHEN aprovado_em IS NOT NULL THEN 'liberado'
                     WHEN expira_em <= (now() AT TIME ZONE 'utc') THEN 'vencido' ELSE 'pendente' END AS estado
         FROM liberacoes_aparelho WHERE id = $1::uuid",
    )
    .bind(id.to_lowercase())
    .fetch_optional(pg)
    .await?;
    let Some(l) = l else { return Err(invalido()) };
    let (dono, dele, consumido): (i32, String, bool) = (l.get("usuario_id"), l.get("aparelho_id"), l.get("consumido"));
    if dono != usuario_id || consumido || aparelho_id != Some(dele.as_str()) {
        return Err(invalido());
    }
    match l.get::<String, _>("estado").as_str() {
        "recusado" => return Err(Dom::novo("LIBERACAO_RECUSADA")),
        "pendente" => return Err(Dom::novo("LIBERACAO_PENDENTE")),
        "vencido" => return Err(invalido()),
        _ => {}
    }
    let ok = sqlx::query("UPDATE liberacoes_aparelho SET consumido_em = (now() AT TIME ZONE 'utc') WHERE id = $1::uuid AND consumido_em IS NULL RETURNING id").bind(id.to_lowercase()).fetch_optional(pg).await?;
    if ok.is_none() {
        return Err(invalido());
    }
    Ok(l.get("aprovado_por"))
}

fn uuid_valido(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
}

/// Este aparelho foi liberado para a conta e apresenta a chave dele? Marca o acesso. O Telegram não guarda chave por conversa:
/// quem garante o id `telegram-chat-<id>` é a chave do próprio bot, conferida antes de o tipo virar `telegram`.
pub async fn liberado(pg: &PgPool, conta_id: i32, aparelho: &AparelhoDoLogin, chave: Option<&str>) -> Result<bool, Dom> {
    let Some(id) = aparelho.id.as_deref() else { return Ok(false) };
    let pelo_bot = aparelho.tipo == "telegram";
    if !pelo_bot && !chave.map(chave_de_confianca_valida).unwrap_or(false) {
        return Ok(false);
    }
    let l = sqlx::query("SELECT id, tipo, confianca_hash FROM aparelhos_liberados WHERE usuario_id = $1 AND aparelho_id = $2 AND removido_em IS NULL LIMIT 1")
        .bind(conta_id)
        .bind(id)
        .fetch_optional(pg)
        .await?;
    let Some(l) = l else { return Ok(false) };
    let tipo: String = l.get("tipo");
    if pelo_bot {
        if tipo != "telegram" {
            return Ok(false);
        }
    } else {
        let h: Option<String> = l.get("confianca_hash");
        match h.filter(|h| h.len() == 64) {
            Some(h) if tipo != "telegram" && igual_texto(&hash_da_confianca(chave.unwrap_or("")), &h) => {}
            _ => return Ok(false),
        }
    }
    sqlx::query("UPDATE aparelhos_liberados SET ultimo_acesso = (now() AT TIME ZONE 'utc'), ip = COALESCE($2, ip), aparelho_nome = COALESCE($3, aparelho_nome) WHERE id = $1")
        .bind(l.get::<i32, _>("id"))
        .bind(&aparelho.ip)
        .bind(&aparelho.nome)
        .execute(pg)
        .await?;
    Ok(true)
}

/// Este aparelho liberado já tem biometria cadastrada (db/033)? Aí a senha sozinha não entra nele.
pub async fn tem_biometria(pg: &PgPool, usuario_id: i32, aparelho_id: Option<&str>) -> Result<bool, Dom> {
    let Some(id) = aparelho_id else { return Ok(false) };
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM usuarios_passkeys WHERE usuario_id = $1 AND aparelho_id = $2 AND vaga IS NULL AND revogada_em IS NULL)").bind(usuario_id).bind(id).fetch_one(pg).await?)
}

/// A biometria deste aparelho deixa de valer: liberação nova (cadastra outra) ou aparelho removido.
async fn revogar_biometria(pg: &PgPool, usuario_id: i32, aparelho_id: &str) -> Result<(), Dom> {
    sqlx::query("UPDATE usuarios_passkeys SET revogada_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND aparelho_id = $2 AND vaga IS NULL AND revogada_em IS NULL")
        .bind(usuario_id)
        .bind(aparelho_id)
        .execute(pg)
        .await?;
    Ok(())
}

/// Pedido liberado virou sessão: o aparelho entra na lista (ou ganha chave nova, se já estava) e a chave sai UMA vez; aqui fica só o hash.
pub async fn registrar_liberado(pg: &PgPool, conta_id: i32, app_id: i32, aparelho: &AparelhoDoLogin, por: Option<&str>) -> Result<String, Dom> {
    let Some(id) = aparelho.id.as_deref() else { return Err(Dom::novo("APARELHO_DESCONHECIDO")) };
    // Liberação nova no mesmo aparelho (perdeu a biometria, limpou os dados): a passkey antiga cai junto.
    revogar_biometria(pg, conta_id, id).await?;
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
    let chave = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, b);
    let por = por.map(|p| p.chars().take(255).collect::<String>());
    let atualizou = sqlx::query(
        "UPDATE aparelhos_liberados SET confianca_hash = $3, aparelho_nome = $4, ip = $5, ultimo_acesso = (now() AT TIME ZONE 'utc'),
                liberado_em = (now() AT TIME ZONE 'utc'), liberado_por = $6
         WHERE usuario_id = $1 AND aparelho_id = $2 AND removido_em IS NULL RETURNING id",
    )
    .bind(conta_id)
    .bind(id)
    .bind(hash_da_confianca(&chave))
    .bind(&aparelho.nome)
    .bind(&aparelho.ip)
    .bind(&por)
    .fetch_all(pg)
    .await?;
    if atualizou.is_empty() {
        sqlx::query(
            "INSERT INTO aparelhos_liberados (usuario_id, app_id, aparelho_id, aparelho_nome, tipo, ip, confianca_hash, liberado_em, liberado_por, ultimo_acesso)
             VALUES ($1, $2, $3, $4, $5, $6, $7, (now() AT TIME ZONE 'utc'), $8, (now() AT TIME ZONE 'utc'))",
        )
        .bind(conta_id)
        .bind(app_id)
        .bind(id)
        .bind(&aparelho.nome)
        .bind(tipo_da_lista(&aparelho.tipo))
        .bind(&aparelho.ip)
        .bind(hash_da_confianca(&chave))
        .bind(&por)
        .execute(pg)
        .await?;
    }
    Ok(chave)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn uuid_so_no_formato_certo() {
        assert!(uuid_valido("123e4567-e89b-12d3-a456-426614174000"));
        assert!(!uuid_valido("123e4567e89b12d3a456426614174000"));
        assert!(!uuid_valido("lixo"));
        assert!(!uuid_valido("123e4567-e89b-12d3-a456-42661417400z"));
    }
}
