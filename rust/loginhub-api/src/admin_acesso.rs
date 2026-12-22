//! Admin do acesso: lista negra do login, aparelhos presos e liberados, pedidos de liberação, foto da conta e o vínculo do celular
//! (link de uso único). Porte do `BloqueioService`, do `AparelhoService` (listar e liberar), do `LiberacaoService` (lado do painel),
//! do `FotoService` e do `VinculoService` (lado do admin), com os controllers `BloqueioController`, `AparelhoController` e `VinculoController`.

use crate::{
    admin::{corpo, erro_interno, guarda_app, guarda_usuario, id_js, iso, js_texto, Escopo},
    aparelho::{self, AparelhoDoLogin},
    erro::{ApiErro, Dom},
    login, vinculo, webauthn, Estado,
};
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::collections::{HashMap, HashSet};

fn resp(status: StatusCode, corpo: Value) -> ApiErro {
    ApiErro::Resposta(status, corpo)
}

fn sem_cache() -> HeaderMap {
    let mut c = HeaderMap::new();
    c.insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    c
}

fn log500(onde: &str, x: &dyn std::fmt::Display) -> ApiErro {
    eprintln!("[{onde}] {x}");
    erro_interno()
}

/// `Number(t)` como inteiro (sem exigir positivo).
fn inteiro(t: &str) -> Option<i32> {
    id_js(t)
}

/// `Number(v)` do corpo/consulta como inteiro de 32 bits; `None` quando dá `NaN` ou não é inteiro.
fn num_do_valor(v: Option<&Value>) -> Option<i32> {
    let f = v.and_then(login::numero_js)?;
    (f.fract() == 0.0 && f.abs() <= i32::MAX as f64).then_some(f as i32)
}

/// O texto limpo de `por`: sem caracteres de controle, aparado, no máximo `max` caracteres.
fn por_limpo(v: Option<&Value>, max: usize) -> String {
    js_texto(v).trim().chars().take(max).collect()
}

/// Quem fez (para o registro): o nome ou o e-mail do admin; o master, `master`.
fn quem_fez(esc: &Escopo) -> String {
    esc.nome.clone().filter(|n| !n.is_empty()).or_else(|| esc.email.clone().filter(|n| !n.is_empty())).unwrap_or_else(|| if esc.master { "master".into() } else { "admin".into() }).chars().take(200).collect()
}

/// Quem decidiu a liberação: o master servidor-a-servidor diz em `por` quem foi (o bot do Telegram já conferiu que é admin).
fn quem_decidiu(esc: &Escopo, c: &Value) -> String {
    let por: String = c.get("por").and_then(|p| p.as_str()).map(|p| p.chars().map(|ch| if (ch as u32) < 0x20 { ' ' } else { ch }).collect::<String>().trim().chars().take(200).collect()).unwrap_or_default();
    if esc.master && !por.is_empty() { por } else { quem_fez(esc) }
}

// ------------------------------------------------------------------ lista negra

fn bloqueio_json(l: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": l.get::<i32, _>("id"), "appId": l.get::<i32, _>("app_id"), "tipo": l.get::<String, _>("tipo"), "alvo": l.get::<String, _>("alvo"),
        "detalhe": l.get::<Option<String>, _>("detalhe"), "origem": l.get::<Option<String>, _>("origem").unwrap_or_else(|| "senha".into()),
        "tentativas": l.get::<i32, _>("tentativas"), "janelaInicio": l.get::<String, _>("janela_inicio"), "ultimaTentativa": l.get::<String, _>("ultima_tentativa"),
        "bloqueadoEm": l.get::<Option<String>, _>("bloqueado_em"), "liberadoEm": l.get::<Option<String>, _>("liberado_em"), "liberadoPor": l.get::<Option<String>, _>("liberado_por"),
    })
}

fn colunas_bloqueio() -> String {
    format!(
        "id, app_id, tipo, alvo, detalhe, origem, tentativas, {} AS janela_inicio, {} AS ultima_tentativa, {} AS bloqueado_em, {} AS liberado_em, liberado_por",
        iso("janela_inicio"), iso("ultima_tentativa"), iso("bloqueado_em"), iso("liberado_em")
    )
}

/// GET /admin/apps/:id/bloqueios
pub async fn listar_bloqueios(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_app(&e.pg, &esc, id_js(&id)).await?;
    let Some(app) = inteiro(&id) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    let l = sqlx::query(&format!(
        "SELECT * FROM (SELECT {} FROM login_bloqueios WHERE app_id = $1 AND (liberado_em IS NULL OR liberado_em > now() - interval '30 days')
                        ORDER BY ultima_tentativa DESC LIMIT 500) t
         ORDER BY CASE WHEN liberado_em IS NOT NULL THEN 2 WHEN bloqueado_em IS NOT NULL THEN 0 ELSE 1 END, ultima_tentativa DESC",
        colunas_bloqueio()
    ))
    .bind(app)
    .fetch_all(&e.pg)
    .await
    .map_err(|x| log500("BloqueioController] listar", &x))?;
    Ok(Json(Value::Array(l.iter().map(bloqueio_json).collect())))
}

/// POST /admin/bloqueios/:id/liberar `{ por?, app_id? }`
pub async fn liberar_bloqueio(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    guarda_app(&e.pg, &esc, num_do_valor(c.get("app_id"))).await?;
    let Some(n) = inteiro(&id) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    let por = { let p = js_texto(c.get("por")); let p = p.trim().to_string(); if p.is_empty() { "admin".to_string() } else { p } };
    let app: Option<i32> = match c.get("app_id") {
        None | Some(Value::Null) => None,
        Some(v) => Some(num_do_valor(Some(v)).ok_or_else(|| log500("BloqueioController] liberar", &"app_id ilegível"))?),
    };
    let l = sqlx::query(&format!(
        "UPDATE login_bloqueios SET liberado_em = (now() AT TIME ZONE 'utc'), liberado_por = $2 WHERE id = $1 AND liberado_em IS NULL AND ($3::int IS NULL OR app_id = $3) RETURNING {}",
        colunas_bloqueio()
    ))
    .bind(n)
    .bind(por.chars().take(255).collect::<String>())
    .bind(app)
    .fetch_optional(&e.pg)
    .await
    .map_err(|x| log500("BloqueioController] liberar", &x))?;
    match l {
        Some(l) => Ok(Json(bloqueio_json(&l))),
        None => Err(resp(StatusCode::NOT_FOUND, json!({ "error": "Não Encontrado", "message": "Bloqueio não encontrado ou já liberado." }))),
    }
}

/// DELETE /admin/bloqueios/:id?app_id=2&por=quem — apaga da lista uma linha já liberada.
pub async fn excluir_bloqueio(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiErro> {
    let app = q.get("app_id").and_then(|v| id_js(v));
    guarda_app(&e.pg, &esc, app).await?;
    let Some(n) = inteiro(&id) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    let Some(app) = app.filter(|a| *a > 0) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "app_id obrigatório." }))) };
    let por: String = q.get("por").map(|p| p.trim().chars().take(200).collect()).unwrap_or_default();
    if por.is_empty() {
        return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "por obrigatório." })));
    }
    let l = sqlx::query("DELETE FROM login_bloqueios WHERE id = $1 AND app_id = $2 AND liberado_em IS NOT NULL RETURNING id, tipo, alvo, liberado_por")
        .bind(n)
        .bind(app)
        .fetch_optional(&e.pg)
        .await
        .map_err(|x| log500("BloqueioController] excluir", &x))?;
    let Some(l) = l else { return Err(resp(StatusCode::NOT_FOUND, json!({ "error": "Não Encontrado", "message": "Só sai da lista o que já foi liberado." }))) };
    // Quem excluiu fica no log da API: a linha some da tabela.
    eprintln!("[bloqueio] excluído #{} (app {app}, {} {}, liberado por {}) por {por}", l.get::<i32, _>("id"), l.get::<String, _>("tipo"), l.get::<String, _>("alvo"), l.get::<Option<String>, _>("liberado_por").unwrap_or_else(|| "?".into()));
    Ok(Json(json!({ "ok": true })))
}

// ------------------------------------------------------------------ aparelhos

/// GET /admin/apps/:id/aparelhos[?usuario=ID] — quem está preso a qual aparelho, os liberados por admin e o registro recente.
pub async fn listar_aparelhos(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiErro> {
    guarda_app(&e.pg, &esc, id_js(&id)).await?;
    let Some(app) = inteiro(&id) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    let usuario = match q.get("usuario") {
        None => None,
        Some(u) => match id_js(u).filter(|n| *n > 0) {
            Some(n) => Some(n),
            None => return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "usuario inválido." }))),
        },
    };
    let falha = |x: sqlx::Error| log500("AparelhoController] listar", &x);
    let limite = aparelho::COMPUTADOR_EXPIRA_HORAS;
    let presos = sqlx::query(&format!(
        "SELECT p.usuario_id, u.nome, u.email AS conta, p.tipo, p.aparelho_id, p.aparelho_nome, p.ip, {} AS desde, {} AS ultimo_acesso, (p.confianca_hash IS NOT NULL) AS confiavel,
                (p.ultimo_acesso < (now() AT TIME ZONE 'utc') - make_interval(hours => {limite}::int)) AS parado
         FROM usuarios_aparelho p JOIN usuarios u ON u.id = p.usuario_id WHERE p.app_id = $1 AND ($2::int IS NULL OR p.usuario_id = $2) ORDER BY u.nome, p.tipo",
        iso("p.desde"),
        iso("p.ultimo_acesso")
    ))
    .bind(app)
    .bind(usuario)
    .fetch_all(&e.pg)
    .await
    .map_err(falha)?;
    let registro = sqlx::query(&format!(
        "SELECT r.id, r.usuario_id, u.nome, coalesce(u.email, r.conta) AS conta, r.evento, r.tipo, r.aparelho_nome, r.ip, r.detalhe, {} AS criado_em
         FROM login_aparelhos r LEFT JOIN usuarios u ON u.id = r.usuario_id WHERE r.app_id = $1 AND ($2::int IS NULL OR r.usuario_id = $2) ORDER BY r.criado_em DESC LIMIT 200",
        iso("r.criado_em")
    ))
    .bind(app)
    .bind(usuario)
    .fetch_all(&e.pg)
    .await
    .map_err(falha)?;
    let liberados = sqlx::query(&format!(
        "SELECT l.id AS liberado_id, l.usuario_id, u.nome, u.email AS conta, l.tipo, l.aparelho_id, l.aparelho_nome, l.ip, {} AS liberado_em, {} AS ultimo_acesso, l.liberado_por,
                floor(extract(epoch FROM coalesce(l.ultimo_acesso, l.liberado_em)) * 1000)::bigint AS acesso_ms
         FROM aparelhos_liberados l JOIN usuarios u ON u.id = l.usuario_id WHERE l.app_id = $1 AND l.removido_em IS NULL AND ($2::int IS NULL OR l.usuario_id = $2)
         ORDER BY u.nome, l.liberado_em DESC",
        iso("l.liberado_em"),
        iso("l.ultimo_acesso")
    ))
    .bind(app)
    .bind(usuario)
    .fetch_all(&e.pg)
    .await
    .map_err(falha)?;
    let chave = |u: i32, a: &str| format!("{u}|{a}");
    let eh_liberado: HashSet<String> = liberados.iter().map(|l| chave(l.get("usuario_id"), &l.get::<String, _>("aparelho_id"))).collect();
    let acesso_da_vaga: HashMap<String, i64> = {
        let mut m = HashMap::new();
        for p in &presos {
            let ms: i64 = sqlx::query_scalar("SELECT floor(extract(epoch FROM ultimo_acesso) * 1000)::bigint FROM usuarios_aparelho WHERE usuario_id = $1 AND aparelho_id = $2 LIMIT 1")
                .bind(p.get::<i32, _>("usuario_id"))
                .bind(p.get::<String, _>("aparelho_id"))
                .fetch_one(&e.pg)
                .await
                .map_err(falha)?;
            m.insert(chave(p.get("usuario_id"), &p.get::<String, _>("aparelho_id")), ms);
        }
        m
    };
    let mut lista: Vec<Value> = presos
        .iter()
        .filter(|p| !eh_liberado.contains(&chave(p.get("usuario_id"), &p.get::<String, _>("aparelho_id"))))
        .map(|p| {
            json!({
                "usuarioId": p.get::<i32, _>("usuario_id"), "nome": p.get::<String, _>("nome"), "conta": p.get::<String, _>("conta"), "tipo": p.get::<String, _>("tipo"),
                "aparelhoNome": p.get::<Option<String>, _>("aparelho_nome"), "ip": p.get::<Option<String>, _>("ip"), "desde": p.get::<String, _>("desde"), "ultimoAcesso": p.get::<String, _>("ultimo_acesso"),
                "expirado": aparelho::vaga_expira(&p.get::<String, _>("tipo")) && p.get::<bool, _>("parado"), "confiavel": p.get::<bool, _>("confiavel"),
            })
        })
        .collect();
    for l in &liberados {
        let acesso = l.get::<i64, _>("acesso_ms").max(*acesso_da_vaga.get(&chave(l.get("usuario_id"), &l.get::<String, _>("aparelho_id"))).unwrap_or(&0));
        let ultimo: String = sqlx::query_scalar("SELECT to_char(to_timestamp($1::double precision / 1000) AT TIME ZONE 'utc', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')").bind(acesso as f64).fetch_one(&e.pg).await.map_err(falha)?;
        lista.push(json!({
            "usuarioId": l.get::<i32, _>("usuario_id"), "nome": l.get::<String, _>("nome"), "conta": l.get::<String, _>("conta"), "tipo": l.get::<String, _>("tipo"),
            "aparelhoNome": l.get::<Option<String>, _>("aparelho_nome"), "ip": l.get::<Option<String>, _>("ip"), "desde": l.get::<String, _>("liberado_em"), "ultimoAcesso": ultimo,
            "expirado": false, "confiavel": true, "liberadoId": l.get::<i32, _>("liberado_id"), "liberadoPor": l.get::<Option<String>, _>("liberado_por"),
        }));
    }
    let reg: Vec<Value> = registro
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i32, _>("id"), "usuarioId": r.get::<Option<i32>, _>("usuario_id"), "nome": r.get::<Option<String>, _>("nome"), "conta": r.get::<Option<String>, _>("conta"),
                "evento": r.get::<String, _>("evento"), "tipo": r.get::<Option<String>, _>("tipo"), "aparelhoNome": r.get::<Option<String>, _>("aparelho_nome"), "ip": r.get::<Option<String>, _>("ip"),
                "detalhe": r.get::<Option<String>, _>("detalhe"), "criadoEm": r.get::<String, _>("criado_em"),
            })
        })
        .collect();
    Ok(Json(json!({ "presos": lista, "registro": reg })))
}

async fn derrubar_sessoes(pg: &PgPool, usuario: i32) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE usuarios_2fa SET sessoes_validas_desde = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1").bind(usuario).execute(pg).await?;
    Ok(())
}

/// Solta a vaga (por `tipo`) ou todas, e/ou remove um aparelho liberado. `app` amarra: um app não solta conta de outro.
pub async fn liberar_aparelho_da_conta(pg: &PgPool, usuario: i32, app: i32, por: &str, tipo: Option<&str>, liberado_id: Option<i32>, so_vaga: bool) -> Result<(), Dom> {
    let nao_achou = || Dom::novo("APARELHO_NAO_ENCONTRADO");
    let da_vaga: Option<String> = if so_vaga && tipo.is_some() && liberado_id.is_none() {
        let l = sqlx::query("SELECT aparelho_id, app_id FROM usuarios_aparelho WHERE usuario_id = $1 AND tipo = $2 LIMIT 1").bind(usuario).bind(tipo).fetch_optional(pg).await?;
        match l {
            Some(l) if l.get::<i32, _>("app_id") == app => Some(l.get("aparelho_id")),
            _ => return Err(nao_achou()),
        }
    } else {
        None
    };
    // Aparelho liberado (db/032): com `liberado_id`, remove só aquele; sem, os do tipo pedido (celular cobre o segundo celular).
    let tipo_lib: Option<Option<&str>> = tipo.map(|t| match t {
        "cofre" => None,
        "computador" | "telegram" => Some(t),
        _ => Some("celular"),
    });
    let por255: String = por.chars().take(255).collect();
    let removidos = if tipo_lib == Some(None) {
        vec![]
    } else {
        sqlx::query(
            "UPDATE aparelhos_liberados SET removido_em = (now() AT TIME ZONE 'utc'), removido_por = $3
             WHERE usuario_id = $1 AND app_id = $2 AND removido_em IS NULL
               AND ($4::int IS NULL OR id = $4) AND ($5::text IS NULL OR aparelho_id = $5) AND ($6::text IS NULL OR tipo = $6)
             RETURNING id, aparelho_id, aparelho_nome, ip, tipo",
        )
        .bind(usuario)
        .bind(app)
        .bind(&por255)
        .bind(liberado_id)
        .bind(if liberado_id.is_some() { None } else { da_vaga.clone() })
        .bind(if liberado_id.is_some() || da_vaga.is_some() { None } else { tipo_lib.flatten() })
        .fetch_all(pg)
        .await?
    };
    for r in &removidos {
        let aid: String = r.get("aparelho_id");
        // A biometria cadastrada naquele aparelho (db/033) cai junto.
        sqlx::query("UPDATE usuarios_passkeys SET revogada_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND aparelho_id = $2 AND vaga IS NULL AND revogada_em IS NULL").bind(usuario).bind(&aid).execute(pg).await?;
        let ap = AparelhoDoLogin { id: Some(aid), nome: r.get("aparelho_nome"), ip: r.get("ip"), tipo: r.get("tipo") };
        aparelho::registrar(pg, aparelho::Evento { app_id: app, usuario_id: Some(usuario), conta: None, evento: "liberado", aparelho: Some(&ap), detalhe: Some(&format!("aparelho liberado removido por {por}")) }).await;
    }
    if liberado_id.is_some() && removidos.is_empty() {
        return Err(nao_achou());
    }
    let alvo_liberado: Option<String> = if liberado_id.is_some() { removidos.first().map(|r| r.get("aparelho_id")) } else { None };
    let soltos = sqlx::query(
        "DELETE FROM usuarios_aparelho WHERE usuario_id = $1 AND app_id = $2 AND ($3::text IS NULL OR aparelho_id = $3) AND ($4::text IS NULL OR tipo = $4) RETURNING tipo, aparelho_id, aparelho_nome, ip",
    )
    .bind(usuario)
    .bind(app)
    .bind(if liberado_id.is_some() { alvo_liberado } else { da_vaga.clone() })
    .bind(if liberado_id.is_some() || da_vaga.is_some() { None } else { tipo })
    .fetch_all(pg)
    .await?;
    if soltos.is_empty() && removidos.is_empty() {
        return Err(nao_achou());
    }
    if soltos.is_empty() {
        return Ok(());
    }
    // Celular liberado pelo escritório (perdeu, trocou): a biometria vinculada àquela vaga cai junto (db/030).
    let vagas: Vec<String> = soltos.iter().map(|s| s.get::<String, _>("tipo")).filter(|t| t == "celular" || t == "celular2").collect();
    if !vagas.is_empty() {
        sqlx::query("UPDATE usuarios_passkeys SET revogada_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND revogada_em IS NULL AND vaga = ANY($2)").bind(usuario).bind(&vagas).execute(pg).await?;
    }
    let resta: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM usuarios_aparelho WHERE usuario_id = $1)").bind(usuario).fetch_one(pg).await?;
    // O piso derruba a conta inteira: só quando também não resta aparelho liberado.
    let resta_liberado: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM aparelhos_liberados WHERE usuario_id = $1 AND removido_em IS NULL)").bind(usuario).fetch_one(pg).await?;
    if !resta && !resta_liberado {
        derrubar_sessoes(pg, usuario).await?;
    }
    let ja: HashSet<String> = removidos.iter().map(|r| r.get::<String, _>("aparelho_id")).collect();
    for v in &soltos {
        let aid: String = v.get("aparelho_id");
        if ja.contains(&aid) {
            continue;
        }
        let ap = AparelhoDoLogin { id: Some(aid), nome: v.get("aparelho_nome"), ip: v.get("ip"), tipo: v.get("tipo") };
        aparelho::registrar(pg, aparelho::Evento { app_id: app, usuario_id: Some(usuario), conta: None, evento: "liberado", aparelho: Some(&ap), detalhe: Some(&format!("liberado por {por}")) }).await;
    }
    Ok(())
}

/// POST /admin/aparelhos/:usuarioId/liberar `{ por, app_id, tipo?, liberado_id?, so_vaga? }`
pub async fn liberar_aparelho(State(e): State<Estado>, esc: Escopo, Path(usuario): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    guarda_app(&e.pg, &esc, num_do_valor(c.get("app_id"))).await?;
    let Some(u) = inteiro(&usuario) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    let por = { let p = por_limpo(c.get("por"), 200); if p.is_empty() { "admin".to_string() } else { p } };
    let Some(app) = num_do_valor(c.get("app_id")).filter(|a| *a > 0) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "app_id obrigatório." }))) };
    let tipo = match c.get("tipo") {
        None | Some(Value::Null) => None,
        Some(Value::String(t)) if matches!(t.as_str(), "celular" | "celular2" | "computador" | "telegram" | "cofre") => Some(t.as_str()),
        _ => return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "tipo deve ser celular, celular2, computador, telegram ou cofre." }))),
    };
    let liberado = num_do_valor(c.get("liberado_id")).filter(|i| *i > 0);
    match liberar_aparelho_da_conta(&e.pg, u, app, &por, tipo, liberado, c.get("so_vaga") == Some(&Value::Bool(true))).await {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(d) if d.codigo == "APARELHO_NAO_ENCONTRADO" => Err(resp(StatusCode::NOT_FOUND, json!({ "error": "Não Encontrado", "message": "Esta conta não está presa a nenhum aparelho." }))),
        Err(d) => Err(log500("AparelhoController] liberar", &d.codigo)),
    }
}

// ------------------------------------------------------------------ pedidos de liberação

fn responder_liberacao(d: &Dom, acao: &str) -> ApiErro {
    use StatusCode as S;
    match d.codigo {
        "LIBERACAO_NAO_ENCONTRADA" => resp(S::NOT_FOUND, json!({ "error": d.codigo, "message": "Pedido de liberação não encontrado." })),
        "LIBERACAO_DECIDIDA" => resp(S::CONFLICT, json!({ "error": d.codigo, "message": "Este pedido já foi decidido ou venceu." })),
        _ => log500(&format!("VinculoController] {acao}"), &d.codigo),
    }
}

fn estado_sql() -> &'static str {
    "CASE WHEN recusado_em IS NOT NULL THEN 'recusado' WHEN aprovado_em IS NOT NULL THEN 'liberado' WHEN expira_em <= (now() AT TIME ZONE 'utc') THEN 'vencido' ELSE 'pendente' END"
}

/// GET /admin/apps/:id/liberacoes[?usuario=] — os pedidos abertos primeiro, depois os decididos.
pub async fn listar_liberacoes(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    guarda_app(&e.pg, &esc, id_js(&id)).await?;
    let Some(app) = inteiro(&id).filter(|a| *a > 0) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "APP_INVALIDO" }))) };
    let usuario = q.get("usuario").and_then(|u| id_js(u)).filter(|n| *n > 0);
    let falha = |x: sqlx::Error| log500("VinculoController] listarLiberacoes", &x);
    let linhas = sqlx::query(&format!(
        "SELECT l.id::text AS id, l.usuario_id, u.nome, u.email AS login, l.aparelho_id, l.aparelho_nome, l.tipo, l.ip, {} AS criado_em, {} AS expira_em, {} AS estado,
                coalesce(l.recusado_por, l.aprovado_por) AS decidido_por, {} AS decidido_em, (l.aprovado_em IS NOT NULL AND l.recusado_em IS NOT NULL) AS cancelado,
                (l.consumido_em IS NOT NULL) AS consumido, (l.expira_em > (now() AT TIME ZONE 'utc')) AS aberta
         FROM liberacoes_aparelho l JOIN usuarios u ON u.id = l.usuario_id WHERE l.app_id = $1 AND ($2::int IS NULL OR l.usuario_id = $2) ORDER BY l.criado_em DESC LIMIT 100",
        iso("l.criado_em"),
        iso("l.expira_em"),
        estado_sql().replace("recusado_em", "l.recusado_em").replace("aprovado_em", "l.aprovado_em").replace("expira_em", "l.expira_em"),
        iso("coalesce(l.recusado_em, l.aprovado_em)")
    ))
    .bind(app)
    .bind(usuario)
    .fetch_all(&e.pg)
    .await
    .map_err(falha)?;
    // Quais desses aparelhos continuam liberados hoje (o Remover pode ter sido pela ficha ou pelo app).
    let contas: Vec<i32> = linhas.iter().map(|l| l.get::<i32, _>("usuario_id")).collect::<HashSet<_>>().into_iter().collect();
    let ativos: HashSet<String> = if contas.is_empty() {
        HashSet::new()
    } else {
        sqlx::query("SELECT usuario_id, aparelho_id FROM aparelhos_liberados WHERE app_id = $1 AND usuario_id = ANY($2) AND removido_em IS NULL")
            .bind(app)
            .bind(&contas)
            .fetch_all(&e.pg)
            .await
            .map_err(falha)?
            .iter()
            .map(|r| format!("{}|{}", r.get::<i32, _>("usuario_id"), r.get::<String, _>("aparelho_id")))
            .collect()
    };
    let mut vistos: HashSet<String> = HashSet::new();
    let mut lista: Vec<Value> = Vec::new();
    for l in &linhas {
        let estado_bruto: String = l.get("estado");
        // Liberado e depois cancelado pelo Remover (sem ter sido usado): é remoção, não recusa. Só a última liberação de cada aparelho vale.
        let situacao: Option<&str> = if l.get::<bool, _>("cancelado") {
            Some("removido")
        } else if estado_bruto != "liberado" {
            None
        } else {
            let chave = format!("{}|{}", l.get::<i32, _>("usuario_id"), l.get::<String, _>("aparelho_id"));
            if !vistos.insert(chave.clone()) {
                Some("removido")
            } else if ativos.contains(&chave) {
                Some("ativo")
            } else if !l.get::<bool, _>("consumido") && l.get::<bool, _>("aberta") {
                Some("sem_uso")
            } else {
                Some("removido")
            }
        };
        let estado = if situacao == Some("removido") { "liberado".to_string() } else { estado_bruto };
        let mut v = json!({
            "id": l.get::<String, _>("id"), "usuario_id": l.get::<i32, _>("usuario_id"), "nome": l.get::<String, _>("nome"), "login": l.get::<String, _>("login"),
            "aparelho_nome": l.get::<Option<String>, _>("aparelho_nome"), "tipo": l.get::<Option<String>, _>("tipo"), "ip": l.get::<Option<String>, _>("ip"),
            "criado_em": l.get::<String, _>("criado_em"), "expira_em": l.get::<String, _>("expira_em"), "estado": estado,
            "decidido_por": l.get::<Option<String>, _>("decidido_por"), "decidido_em": l.get::<Option<String>, _>("decidido_em"),
        });
        if let Some(s) = situacao {
            v["situacao"] = json!(s);
        }
        lista.push(v);
    }
    let (abertos, resto): (Vec<Value>, Vec<Value>) = lista.into_iter().partition(|x| x["estado"] == "pendente");
    Ok((sem_cache(), Json(Value::Array(abertos.into_iter().chain(resto).collect()))))
}

struct Pedido {
    id: String,
    usuario: i32,
    app: i32,
    aparelho_id: String,
    aparelho_nome: Option<String>,
    estado: String,
}

async fn pedido_por_id(pg: &PgPool, id: &str, app: i32) -> Result<Pedido, Dom> {
    let nao = || Dom::novo("LIBERACAO_NAO_ENCONTRADA");
    let valido = id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() });
    if !valido {
        return Err(nao());
    }
    let l = sqlx::query(&format!("SELECT id::text AS id, usuario_id, app_id, aparelho_id, aparelho_nome, {} AS estado FROM liberacoes_aparelho WHERE id = $1::uuid", estado_sql())).bind(id).fetch_optional(pg).await?;
    let Some(l) = l.filter(|l| l.get::<i32, _>("app_id") == app) else { return Err(nao()) };
    Ok(Pedido { id: l.get("id"), usuario: l.get("usuario_id"), app, aparelho_id: l.get("aparelho_id"), aparelho_nome: l.get("aparelho_nome"), estado: l.get("estado") })
}

/// POST /admin/liberacoes/:lid/liberar `{ app_id }`
pub async fn liberar_pedido(State(e): State<Estado>, esc: Escopo, Path(lid): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    guarda_app(&e.pg, &esc, num_do_valor(c.get("app_id"))).await?;
    let por = quem_decidiu(&esc, &c);
    let r: Result<(), Dom> = async {
        let app = num_do_valor(c.get("app_id")).unwrap_or(-1);
        let p = pedido_por_id(&e.pg, &lid, app).await?;
        if p.estado != "pendente" {
            return Err(Dom::novo("LIBERACAO_DECIDIDA"));
        }
        let ok = sqlx::query("UPDATE liberacoes_aparelho SET aprovado_em = (now() AT TIME ZONE 'utc'), aprovado_por = $2 WHERE id = $1::uuid AND aprovado_em IS NULL AND recusado_em IS NULL AND expira_em > (now() AT TIME ZONE 'utc') RETURNING id")
            .bind(&p.id)
            .bind(por.chars().take(255).collect::<String>())
            .fetch_optional(&e.pg)
            .await?;
        if ok.is_none() {
            return Err(Dom::novo("LIBERACAO_DECIDIDA"));
        }
        Ok(())
    }
    .await;
    r.map(|_| Json(json!({ "ok": true }))).map_err(|d| responder_liberacao(&d, "liberarAparelho"))
}

/// POST /admin/liberacoes/:lid/recusar `{ app_id }` — "não reconheço este aparelho".
pub async fn recusar_pedido(State(e): State<Estado>, esc: Escopo, Path(lid): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    guarda_app(&e.pg, &esc, num_do_valor(c.get("app_id"))).await?;
    let por = quem_decidiu(&esc, &c);
    let r: Result<(), Dom> = async {
        let app = num_do_valor(c.get("app_id")).unwrap_or(-1);
        let p = pedido_por_id(&e.pg, &lid, app).await?;
        if p.estado != "pendente" {
            return Err(Dom::novo("LIBERACAO_DECIDIDA"));
        }
        let ok = sqlx::query("UPDATE liberacoes_aparelho SET recusado_em = (now() AT TIME ZONE 'utc'), recusado_por = $2 WHERE id = $1::uuid AND aprovado_em IS NULL AND recusado_em IS NULL RETURNING id")
            .bind(&p.id)
            .bind(por.chars().take(255).collect::<String>())
            .fetch_optional(&e.pg)
            .await?;
        if ok.is_none() {
            return Err(Dom::novo("LIBERACAO_DECIDIDA"));
        }
        let ap = AparelhoDoLogin { id: None, nome: None, ip: None, tipo: String::new() };
        let _ = ap;
        let onde = p.aparelho_nome.clone().unwrap_or_else(|| "celular".into());
        aparelho::registrar(&e.pg, aparelho::Evento { app_id: p.app, usuario_id: Some(p.usuario), conta: None, evento: "recusado", aparelho: None, detalhe: Some(&format!("liberação do aparelho recusada por {por} ({onde})")) }).await;
        Ok(())
    }
    .await;
    r.map(|_| Json(json!({ "ok": true }))).map_err(|d| responder_liberacao(&d, "recusarAparelho"))
}

/// POST /admin/liberacoes/:lid/remover `{ app_id }` — o aparelho deste pedido deixa de entrar (sessão e biometria caem junto).
pub async fn remover_pedido(State(e): State<Estado>, esc: Escopo, Path(lid): Path<String>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    let c = corpo(&b);
    guarda_app(&e.pg, &esc, num_do_valor(c.get("app_id"))).await?;
    let por = quem_decidiu(&esc, &c);
    let r: Result<(), Dom> = async {
        let app = num_do_valor(c.get("app_id")).unwrap_or(-1);
        let p = pedido_por_id(&e.pg, &lid, app).await?;
        if p.estado != "liberado" {
            return Err(Dom::novo("LIBERACAO_DECIDIDA"));
        }
        // Primeiro a liberação sem uso (de qualquer pedido deste aparelho), para ele não entrar no meio do caminho.
        let cancelados = sqlx::query(
            "UPDATE liberacoes_aparelho SET recusado_em = (now() AT TIME ZONE 'utc'), recusado_por = $4
             WHERE usuario_id = $1 AND app_id = $2 AND aparelho_id = $3 AND aprovado_em IS NOT NULL AND recusado_em IS NULL AND consumido_em IS NULL RETURNING id",
        )
        .bind(p.usuario)
        .bind(app)
        .bind(&p.aparelho_id)
        .bind(por.chars().take(255).collect::<String>())
        .fetch_all(&e.pg)
        .await?;
        let ativo: Option<i32> = sqlx::query_scalar("SELECT id FROM aparelhos_liberados WHERE usuario_id = $1 AND app_id = $2 AND aparelho_id = $3 AND removido_em IS NULL LIMIT 1").bind(p.usuario).bind(app).bind(&p.aparelho_id).fetch_optional(&e.pg).await?;
        match ativo {
            Some(id) => liberar_aparelho_da_conta(&e.pg, p.usuario, app, &por, None, Some(id), false).await?,
            None if cancelados.is_empty() => return Err(Dom::novo("LIBERACAO_DECIDIDA")),
            None => {}
        }
        Ok(())
    }
    .await;
    r.map(|_| Json(json!({ "ok": true }))).map_err(|d| responder_liberacao(&d, "removerAparelho"))
}

// ------------------------------------------------------------------ foto da conta (a do RH do app, pelo CPF)

fn foto_url(app: i32) -> Option<String> {
    for par in std::env::var("LOGIN_FOTOS_URLS").unwrap_or_default().split(';') {
        let mut p = par.splitn(2, '=');
        let (id, url) = (p.next().unwrap_or("").trim(), p.next().unwrap_or("").trim().trim_end_matches('/'));
        if id.parse::<i32>().ok() == Some(app) && (url.starts_with("http://") || url.starts_with("https://")) {
            return Some(url.to_string());
        }
    }
    None
}

fn chave_do_app() -> Option<String> {
    std::env::var("LOGIN_BLOQUEIO_WEBHOOK_KEY").ok().filter(|c| !c.is_empty())
}

fn eh_cpf(t: &str) -> bool {
    t.len() == 11 && t.bytes().all(|b| b.is_ascii_digit())
}

/// GET /admin/apps/:id/fotos — `{ suportado, fotos: { [usuarioId]: url } }`.
pub async fn listar_fotos(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<(HeaderMap, Json<Value>), ApiErro> {
    guarda_app(&e.pg, &esc, id_js(&id)).await?;
    let Some(app) = inteiro(&id).filter(|a| *a > 0) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "APP_INVALIDO" }))) };
    let (Some(url), Some(chave)) = (foto_url(app), chave_do_app()) else { return Ok((sem_cache(), Json(json!({ "suportado": false, "fotos": {} })))) };
    let por_cpf: HashMap<String, String> = tokio::task::spawn_blocking(move || {
        let r = ureq::get(&format!("{url}/fotos")).set("x-api-key", &chave).timeout(std::time::Duration::from_secs(8)).call().map_err(|x| x.to_string())?;
        let v: Value = r.into_json().map_err(|x| x.to_string())?;
        let mut m = HashMap::new();
        for f in v.get("fotos").and_then(|f| f.as_array()).cloned().unwrap_or_default() {
            if let (Some(c), Some(foto)) = (f.get("cpf").and_then(|c| c.as_str()), f.get("foto").and_then(|c| c.as_str())) {
                if eh_cpf(c) && foto.starts_with("https://") {
                    m.insert(c.to_string(), foto.to_string());
                }
            }
        }
        Ok::<_, String>(m)
    })
    .await
    .unwrap_or_else(|x| Err(x.to_string()))
    .unwrap_or_else(|x| {
        eprintln!("[fotos] app {app}: {x}");
        HashMap::new()
    });
    let contas = sqlx::query("SELECT id, email FROM usuarios WHERE app_id = $1").bind(app).fetch_all(&e.pg).await.map_err(|x| log500("VinculoController] listarFotos", &x))?;
    let mut fotos = serde_json::Map::new();
    for c in contas {
        if let Some(f) = por_cpf.get(&c.get::<String, _>("email")) {
            fotos.insert(c.get::<i32, _>("id").to_string(), json!(f));
        }
    }
    Ok((sem_cache(), Json(json!({ "suportado": true, "fotos": fotos }))))
}

/// PUT /admin/apps/:id/usuarios/:usuarioId/foto `{ foto: data URL | null }` — grava no RH do app.
pub async fn trocar_foto(State(e): State<Estado>, esc: Escopo, Path((id, usuario)): Path<(String, String)>, b: Bytes) -> Result<Json<Value>, ApiErro> {
    guarda_app(&e.pg, &esc, id_js(&id)).await?;
    let (Some(app), Some(u)) = (inteiro(&id).filter(|a| *a > 0), inteiro(&usuario).filter(|u| *u > 0)) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "PARAMETRO_INVALIDO" }))) };
    let c = corpo(&b);
    let foto = c.get("foto").cloned().unwrap_or(Value::Null);
    let por = quem_fez(&esc);
    let r: Result<(), &'static str> = async {
        let (Some(url), Some(chave)) = (foto_url(app), chave_do_app()) else { return Err("FOTO_NAO_SUPORTADA") };
        if !foto.is_null() {
            let ok = foto.as_str().map(|f| f.len() <= 80_000 && foto_valida(f)).unwrap_or(false);
            if !ok {
                return Err("FOTO_INVALIDA");
            }
        }
        let login: Option<String> = sqlx::query_scalar("SELECT email FROM usuarios WHERE id = $1 AND app_id = $2").bind(u).bind(app).fetch_optional(&e.pg).await.map_err(|_| "ERRO")?;
        let Some(login) = login else { return Err("USUARIO_NAO_ENCONTRADO") };
        if !eh_cpf(&login) {
            return Err("FOTO_SO_CPF");
        }
        let corpo_http = json!({ "foto": foto, "por": por.chars().take(120).collect::<String>() });
        let status = tokio::task::spawn_blocking(move || {
            match ureq::put(&format!("{url}/fotos/{login}")).set("x-api-key", &chave).timeout(std::time::Duration::from_secs(10)).send_json(corpo_http) {
                Ok(r) => r.status(),
                Err(ureq::Error::Status(s, _)) => s,
                Err(_) => 0,
            }
        })
        .await
        .unwrap_or(0);
        match status {
            404 => Err("SEM_FICHA_NO_APP"),
            400 => Err("FOTO_INVALIDA"),
            200..=299 => Ok(()),
            _ => Err("APP_FORA_DO_AR"),
        }
    }
    .await;
    match r {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(c) => Err(responder_foto(c)),
    }
}

/// `^data:image\/(webp|jpeg|png);base64,[A-Za-z0-9+/=]+$`
fn foto_valida(f: &str) -> bool {
    ["data:image/webp;base64,", "data:image/jpeg;base64,", "data:image/png;base64,"].iter().any(|p| f.strip_prefix(p).map(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')).unwrap_or(false))
}

fn responder_foto(c: &str) -> ApiErro {
    use StatusCode as S;
    let m = |s: S, msg: &str| resp(s, json!({ "error": c, "message": msg }));
    match c {
        "FOTO_NAO_SUPORTADA" => m(S::NOT_FOUND, "Este app não tem foto de conta."),
        "FOTO_INVALIDA" => m(S::BAD_REQUEST, "Foto inválida ou grande demais. Escolha outra imagem."),
        "FOTO_SO_CPF" => m(S::BAD_REQUEST, "A foto vale para as contas de CPF (a ficha do RH é ligada pelo CPF)."),
        "SEM_FICHA_NO_APP" => m(S::NOT_FOUND, "Este CPF não tem ficha no RH do app. Cadastre a pessoa no RH primeiro."),
        "APP_FORA_DO_AR" => m(S::BAD_GATEWAY, "O app não respondeu. Tente de novo em instantes."),
        "USUARIO_NAO_ENCONTRADO" => m(S::NOT_FOUND, "Usuário não encontrado neste app."),
        _ => erro_interno(),
    }
}

// ------------------------------------------------------------------ vincular dispositivo (lado do admin)

fn responder_vinculo(d: &Dom, acao: &str) -> ApiErro {
    use StatusCode as S;
    let m = |s: S, msg: &str| resp(s, json!({ "error": d.codigo, "message": msg }));
    match d.codigo {
        "VAGA_INVALIDA" => m(S::BAD_REQUEST, "Só a conta de motorista tem segundo celular."),
        "USUARIO_INVALIDO" => m(S::NOT_FOUND, "Conta não encontrada."),
        "PASSKEY_INDISPONIVEL" => m(S::NOT_FOUND, "A biometria não está disponível para este aplicativo."),
        "USUARIO_BLOQUEADO" | "APP_BLOQUEADO" | "APP_NAO_AUTENTICA_NO_HUB" => m(S::FORBIDDEN, "Acesso bloqueado. Fale com o escritório."),
        _ => log500(&format!("VinculoController] {acao}"), &d.codigo),
    }
}

fn id_positivo(t: &str) -> Option<i32> {
    id_js(t).filter(|n| *n > 0)
}

struct ContaVinculo {
    id: i32,
    app: i32,
    status: Option<String>,
    dois_celulares: bool,
}

async fn conta_do_vinculo(pg: &PgPool, id: i32) -> Result<ContaVinculo, Dom> {
    let l = sqlx::query("SELECT u.id, u.app_id, u.status, n.nome AS nivel FROM usuarios u LEFT JOIN niveis_acesso n ON n.id = u.nivel_acesso_id WHERE u.id = $1").bind(id).fetch_optional(pg).await?;
    let Some(l) = l else { return Err(Dom::novo("USUARIO_INVALIDO")) };
    let Some(app) = l.get::<Option<i32>, _>("app_id").filter(|a| *a != 0) else { return Err(Dom::novo("USUARIO_INVALIDO")) };
    Ok(ContaVinculo { id: l.get("id"), app, status: l.get("status"), dois_celulares: l.get::<Option<String>, _>("nivel").map(|n| n.to_lowercase() == "motorista").unwrap_or(false) })
}

/// GET /admin/users/:id/vinculo — o convite aberto e os aparelhos vinculados.
pub async fn vinculo_da_conta(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let Some(n) = id_positivo(&id) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    let r: Result<Value, Dom> = async {
        let c = conta_do_vinculo(&e.pg, n).await?;
        let conv = sqlx::query(&format!(
            "SELECT id::text AS id, vaga, {} AS criado_em, {} AS expira_em, criado_por FROM convites_aparelho
             WHERE usuario_id = $1 AND usado_em IS NULL AND cancelado_em IS NULL AND expira_em > now() AND tentativas < 5 ORDER BY criado_em DESC LIMIT 1",
            iso("criado_em"),
            iso("expira_em")
        ))
        .bind(n)
        .fetch_optional(&e.pg)
        .await?;
        let pks = sqlx::query(&format!(
            "SELECT id, nome, vaga, {} AS criado_em, {} AS ultimo_uso FROM usuarios_passkeys WHERE usuario_id = $1 AND revogada_em IS NULL AND vaga IS NOT NULL ORDER BY criado_em DESC",
            iso("criado_em"),
            iso("ultimo_uso")
        ))
        .bind(n)
        .fetch_all(&e.pg)
        .await?;
        let obrigatoria: Option<bool> = sqlx::query_scalar("SELECT biometria_obrigatoria FROM aplicativos WHERE id = $1").bind(c.app).fetch_optional(&e.pg).await?;
        Ok(json!({
            "convite": conv.map(|c| json!({ "id": c.get::<String, _>("id"), "vaga": c.get::<String, _>("vaga"), "criado_em": c.get::<String, _>("criado_em"), "expira_em": c.get::<String, _>("expira_em"), "criado_por": c.get::<Option<String>, _>("criado_por") })),
            "aparelhos": pks.iter().map(|p| json!({ "id": p.get::<i32, _>("id"), "nome": p.get::<String, _>("nome"), "vaga": p.get::<Option<String>, _>("vaga"), "criado_em": p.get::<Option<String>, _>("criado_em"), "ultimo_uso": p.get::<Option<String>, _>("ultimo_uso") })).collect::<Vec<_>>(),
            "biometria_obrigatoria": obrigatoria.unwrap_or(false),
            "dois_celulares": c.dois_celulares,
        }))
    }
    .await;
    r.map(Json).map_err(|d| responder_vinculo(&d, "daConta"))
}

/// POST /admin/users/:id/vinculo `{ vaga? }` — gera o link (sai uma vez só).
pub async fn criar_convite(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, b: Bytes) -> Result<(StatusCode, HeaderMap, Json<Value>), ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let Some(n) = id_positivo(&id) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    let c = corpo(&b);
    let por = quem_fez(&esc);
    let r: Result<Value, Dom> = async {
        let u = conta_do_vinculo(&e.pg, n).await?;
        if u.status.as_deref() != Some("ativo") {
            return Err(Dom::novo("USUARIO_BLOQUEADO"));
        }
        let vaga = if c.get("vaga").and_then(|v| v.as_str()) == Some("celular2") { "celular2" } else { "celular" };
        if vaga == "celular2" && !u.dois_celulares {
            return Err(Dom::novo("VAGA_INVALIDA"));
        }
        let cfg = vinculo::config_do_app(&e.pg, u.app).await?;
        let mut t = [0u8; 24];
        getrandom::fill(&mut t).map_err(|_| Dom::novo("ERRO_INTERNO"))?;
        let token = webauthn::b64(&t);
        let hash = crate::auth::hex(&Sha256::digest(token.as_bytes()));
        let mut tx = e.pg.begin().await?;
        sqlx::query("UPDATE convites_aparelho SET cancelado_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND usado_em IS NULL AND cancelado_em IS NULL").bind(u.id).execute(&mut *tx).await?;
        let l = sqlx::query(&format!(
            "INSERT INTO convites_aparelho (id, usuario_id, app_id, vaga, token_hash, criado_por, criado_em, expira_em)
             VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, (now() AT TIME ZONE 'utc'), (now() AT TIME ZONE 'utc') + interval '24 hours') RETURNING id::text AS id, {} AS expira_em",
            iso("expira_em")
        ))
        .bind(u.id)
        .bind(u.app)
        .bind(vaga)
        .bind(hash)
        .bind(por.chars().take(255).collect::<String>())
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(json!({ "id": l.get::<String, _>("id"), "url": format!("{}/ativar?c={token}", cfg.origem), "vaga": vaga, "expira_em": l.get::<String, _>("expira_em") }))
    }
    .await;
    r.map(|v| (StatusCode::CREATED, sem_cache(), Json(v))).map_err(|d| responder_vinculo(&d, "criarConvite"))
}

/// DELETE /admin/users/:id/vinculo/convite — cancela o link aberto.
pub async fn cancelar_convite(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let Some(n) = id_positivo(&id) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    sqlx::query("UPDATE convites_aparelho SET cancelado_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND usado_em IS NULL AND cancelado_em IS NULL").bind(n).execute(&e.pg).await.map_err(|x| log500("VinculoController] cancelarConvite", &x))?;
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /admin/users/:id/vinculo?vaga=celular|celular2 — tira o aparelho vinculado (perdeu o celular).
pub async fn desvincular(State(e): State<Estado>, esc: Escopo, Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, ApiErro> {
    guarda_usuario(&e.pg, &esc, id_js(&id)).await?;
    let Some(n) = id_positivo(&id) else { return Err(resp(StatusCode::BAD_REQUEST, json!({ "error": "ID inválido." }))) };
    let por = quem_fez(&esc);
    let r: Result<u64, Dom> = async {
        let c = conta_do_vinculo(&e.pg, n).await?;
        let vagas: Vec<String> = match q.get("vaga").map(|s| s.as_str()) {
            Some(v @ ("celular" | "celular2")) => vec![v.to_string()],
            _ => vec!["celular".into(), "celular2".into()],
        };
        let rev = sqlx::query("UPDATE usuarios_passkeys SET revogada_em = (now() AT TIME ZONE 'utc') WHERE usuario_id = $1 AND revogada_em IS NULL AND vaga = ANY($2) RETURNING id").bind(n).bind(&vagas).fetch_all(&e.pg).await?;
        let tipo = if vagas.len() == 1 { Some(vagas[0].as_str()) } else { None };
        let _ = liberar_aparelho_da_conta(&e.pg, n, c.app, &por, tipo, None, false).await;
        Ok(rev.len() as u64)
    }
    .await;
    r.map(|n| Json(json!({ "ok": true, "revogadas": n }))).map_err(|d| responder_vinculo(&d, "desvincular"))
}
