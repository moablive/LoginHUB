//! Lista negra do login (porte de `BloqueioService`): 3 falhas do mesmo IP ou 10 da mesma conta em 1 h bloqueiam, por app.
//! O bloqueio não expira: sai só pelo "Liberar" do app. A contagem sem bloqueio zera no acerto e depois de 1 h parada.
//! O app dono é avisado por webhook (`webhook.rs`).

use crate::{erro::Dom, jwt, webhook, Estado};
use sqlx::{PgPool, Row};

pub const LIMITE_POR_IP: i32 = 3;
pub const LIMITE_POR_CONTA: i32 = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tipo {
    Ip,
    Conta,
}

impl Tipo {
    fn nome(self) -> &'static str {
        match self {
            Tipo::Ip => "ip",
            Tipo::Conta => "conta",
        }
    }

    fn limite(self) -> i32 {
        match self {
            Tipo::Ip => LIMITE_POR_IP,
            Tipo::Conta => LIMITE_POR_CONTA,
        }
    }
}

fn normalizar_conta(email: Option<&str>) -> Option<String> {
    let v = email.unwrap_or("").trim().to_lowercase();
    if v.is_empty() {
        None
    } else {
        Some(v.chars().take(255).collect())
    }
}

struct Aberta {
    id: i32,
    bloqueada: bool,
    janela_vencida: bool,
}

/// Linha aberta (não liberada) de um alvo, bloqueada ou só em contagem.
async fn aberta(pg: &PgPool, app_id: i32, tipo: Tipo, alvo: &str) -> Result<Option<Aberta>, Dom> {
    let l = sqlx::query(
        "SELECT id, bloqueado_em IS NOT NULL AS bloqueada, ((now() AT TIME ZONE 'utc') - janela_inicio) > interval '1 hour' AS vencida
         FROM login_bloqueios WHERE app_id = $1 AND tipo = $2 AND alvo = $3 AND liberado_em IS NULL ORDER BY id DESC LIMIT 1",
    )
    .bind(app_id)
    .bind(tipo.nome())
    .bind(alvo)
    .fetch_optional(pg)
    .await?;
    Ok(l.map(|l| Aberta { id: l.get("id"), bloqueada: l.get("bloqueada"), janela_vencida: l.get("vencida") }))
}

/// O IP ou a conta estão na lista negra deste app?
pub async fn esta_bloqueado(pg: &PgPool, app_id: i32, ip: &str, email: Option<&str>) -> Result<bool, Dom> {
    if aberta(pg, app_id, Tipo::Ip, ip).await?.map(|a| a.bloqueada).unwrap_or(false) {
        return Ok(true);
    }
    if let Some(conta) = normalizar_conta(email) {
        if aberta(pg, app_id, Tipo::Conta, &conta).await?.map(|a| a.bloqueada).unwrap_or(false) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Soma uma falha no IP e na conta. Devolve quantos bloqueios NASCERAM agora (para a rota responder 423 já nesta tentativa).
pub async fn registrar_falha(pg: &PgPool, app_id: i32, ip: &str, email: Option<&str>, origem: &str) -> Result<usize, Dom> {
    let conta = normalizar_conta(email);
    let mut alvos: Vec<(Tipo, String, Option<String>)> = vec![(Tipo::Ip, ip.to_string(), conta.clone())];
    if let Some(c) = &conta {
        alvos.push((Tipo::Conta, c.clone(), Some(ip.to_string())));
    }
    let mut novos = 0;
    for (tipo, alvo, detalhe) in alvos {
        let atual = aberta(pg, app_id, tipo, &alvo).await?;
        if atual.as_ref().map(|a| a.bloqueada).unwrap_or(false) {
            continue; // já barrado: nada a somar
        }
        if atual.as_ref().map(|a| a.janela_vencida).unwrap_or(true) {
            // Janela nova (primeira falha, ou a contagem antiga ficou 1 h parada).
            match atual {
                Some(a) => {
                    sqlx::query("UPDATE login_bloqueios SET tentativas = 1, janela_inicio = (now() AT TIME ZONE 'utc'), ultima_tentativa = (now() AT TIME ZONE 'utc'), detalhe = $2, origem = $3 WHERE id = $1")
                        .bind(a.id)
                        .bind(&detalhe)
                        .bind(origem)
                        .execute(pg)
                        .await?;
                }
                None => {
                    sqlx::query("INSERT INTO login_bloqueios (app_id, tipo, alvo, detalhe, origem, tentativas, janela_inicio, ultima_tentativa) VALUES ($1, $2, $3, $4, $5, 1, (now() AT TIME ZONE 'utc'), (now() AT TIME ZONE 'utc'))")
                        .bind(app_id)
                        .bind(tipo.nome())
                        .bind(&alvo)
                        .bind(&detalhe)
                        .bind(origem)
                        .execute(pg)
                        .await?;
                }
            }
            if tipo.limite() > 1 {
                continue;
            }
        }
        let linha = sqlx::query(
            "UPDATE login_bloqueios SET tentativas = tentativas + 1, ultima_tentativa = (now() AT TIME ZONE 'utc'), detalhe = $4, origem = $5,
                    bloqueado_em = CASE WHEN tentativas + 1 >= $6 THEN (now() AT TIME ZONE 'utc') ELSE NULL END
             WHERE app_id = $1 AND tipo = $2 AND alvo = $3 AND liberado_em IS NULL AND bloqueado_em IS NULL
             RETURNING id, tentativas, detalhe, origem, bloqueado_em IS NOT NULL AS bloqueou,
                       to_char(janela_inicio, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS janela, to_char(ultima_tentativa, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS ultima,
                       to_char(bloqueado_em, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS bloqueado, to_char(liberado_em, 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS liberado, liberado_por",
        )
        .bind(app_id)
        .bind(tipo.nome())
        .bind(&alvo)
        .bind(&detalhe)
        .bind(origem)
        .bind(tipo.limite())
        .fetch_optional(pg)
        .await?;
        if let Some(l) = linha {
            if l.get::<bool, _>("bloqueou") {
                novos += 1;
                eprintln!("[bloqueio] app {app_id}: {} {alvo} bloqueado após {} falhas ({origem}).", tipo.nome(), l.get::<i32, _>("tentativas"));
                webhook::bloqueio(app_id, serde_json::json!({
                    "id": l.get::<i32, _>("id"), "appId": app_id, "tipo": tipo.nome(), "alvo": alvo, "detalhe": l.get::<Option<String>, _>("detalhe"),
                    "origem": l.get::<String, _>("origem"), "tentativas": l.get::<i32, _>("tentativas"), "janelaInicio": l.get::<Option<String>, _>("janela"),
                    "ultimaTentativa": l.get::<Option<String>, _>("ultima"), "bloqueadoEm": l.get::<Option<String>, _>("bloqueado"),
                    "liberadoEm": l.get::<Option<String>, _>("liberado"), "liberadoPor": l.get::<Option<String>, _>("liberado_por"),
                }));
            }
        }
    }
    Ok(novos)
}

/// Acertou: a contagem do IP e da conta volta a zero (bloqueio de verdade não sai daqui).
pub async fn registrar_sucesso(pg: &PgPool, app_id: i32, ip: &str, email: Option<&str>) -> Result<(), Dom> {
    let mut alvos = vec![(Tipo::Ip, ip.to_string())];
    if let Some(c) = normalizar_conta(email) {
        alvos.push((Tipo::Conta, c));
    }
    for (tipo, alvo) in alvos {
        sqlx::query("DELETE FROM login_bloqueios WHERE app_id = $1 AND tipo = $2 AND alvo = $3 AND liberado_em IS NULL AND bloqueado_em IS NULL")
            .bind(app_id)
            .bind(tipo.nome())
            .bind(&alvo)
            .execute(pg)
            .await?;
    }
    Ok(())
}

/// De quem é o desafio de 2FA: app e conta, para a falha do código somar no mesmo balde da senha. Token ilegível → `None`.
pub async fn conta_do_desafio(e: &Estado, desafio: &str) -> Result<Option<(i32, String)>, Dom> {
    let Some(segredo) = &e.jwt_secret else { return Ok(None) };
    let Ok(claims) = jwt::ler(segredo, desafio, true) else { return Ok(None) };
    let Some(sub) = claims.get("sub").and_then(|s| s.as_str()).and_then(|s| s.parse::<i32>().ok()) else { return Ok(None) };
    let u = sqlx::query("SELECT app_id, email FROM usuarios WHERE id = $1").bind(sub).fetch_optional(&e.pg).await?;
    Ok(u.map(|u| (u.get::<Option<i32>, _>("app_id").unwrap_or(0), u.get("email"))))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn conta_normalizada_ou_nenhuma() {
        assert_eq!(normalizar_conta(Some("  Ana@Exemplo.COM ")).as_deref(), Some("ana@exemplo.com"));
        assert_eq!(normalizar_conta(Some("   ")), None);
        assert_eq!(normalizar_conta(None), None);
    }
}
