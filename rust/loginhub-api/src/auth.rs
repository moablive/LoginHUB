//! Autenticação do aparelho aprovado (`x-cofre-aparelho: <id>.<token>`), igual ao `cofreAuth` da API Node (caminho 1).
//! Master e usuário de app (JWT) ainda não existem aqui: quem chega sem o cabeçalho recebe 401.

use crate::{erro::ApiErro, validar, Estado};
use axum::{extract::FromRequestParts, http::request::Parts};
use sha2::{Digest, Sha256};
use sqlx::Row;

pub struct Aparelho {
    pub dono: String,
    pub id: String,
    /// Cofres que a máquina alcança (aprovação pelo navegador, com selo); `None` = a conta inteira.
    pub permitidos: Option<Vec<String>>,
}

fn igual_em_tempo_constante(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// IP do cliente: o cabeçalho da Cloudflare, o `x-forwarded-for` ou, sem proxy, o do próprio socket (como o `req.ip` do Express).
pub fn ip_de(h: &axum::http::HeaderMap, peer: std::net::SocketAddr) -> Option<String> {
    let cab = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
    cab("cf-connecting-ip").or_else(|| cab("x-forwarded-for").and_then(|v| v.split(',').next().map(|s| s.trim().to_string()))).or_else(|| Some(peer.ip().to_string())).map(|i| i.chars().take(64).collect())
}

fn ip_do_cliente(p: &Parts) -> Option<String> {
    let peer = p.extensions.get::<axum::extract::ConnectInfo<std::net::SocketAddr>>().map(|c| c.0)?;
    ip_de(&p.headers, peer)
}

impl FromRequestParts<Estado> for Aparelho {
    type Rejection = ApiErro;

    async fn from_request_parts(parts: &mut Parts, estado: &Estado) -> Result<Self, ApiErro> {
        let bruto = parts.headers.get("x-cofre-aparelho").and_then(|v| v.to_str().ok()).ok_or(ApiErro::SemCredencial)?;
        let (id, token) = bruto.split_once('.').ok_or(ApiErro::SemCredencial)?;
        let id = validar::uuid(Some(id), "id").map_err(|_| ApiErro::SemCredencial)?;
        if token.len() < 20 {
            return Err(ApiErro::SemCredencial);
        }
        let linha = sqlx::query("SELECT dono, token_hash, selo, cofres::text AS cofres FROM cofre_aparelhos WHERE id = $1::uuid AND revogado_em IS NULL")
            .bind(&id)
            .fetch_optional(&estado.pg)
            .await?
            .ok_or(ApiErro::AparelhoRevogado)?;
        let guardado: String = linha.get("token_hash");
        let calculado = hex(&Sha256::digest(token.as_bytes()));
        if guardado.len() != 64 || !igual_em_tempo_constante(calculado.as_bytes(), guardado.as_bytes()) {
            return Err(ApiErro::AparelhoRevogado);
        }
        // Registro do último uso: não segura a resposta nem derruba o pedido se falhar.
        let (pg, ip, id_uso) = (estado.pg.clone(), ip_do_cliente(parts), id.clone());
        tokio::spawn(async move {
            let _ = sqlx::query("UPDATE cofre_aparelhos SET ultimo_uso = (now() AT TIME ZONE 'utc'), ip = $2 WHERE id = $1::uuid")
                .bind(id_uso)
                .bind(ip.map(|i| i.chars().take(64).collect::<String>()))
                .execute(&pg)
                .await;
        });
        // O alcance só vale junto do selo (aprovação pelo navegador); a antiga é sempre a conta inteira.
        let selo: Option<String> = linha.get("selo");
        let cofres: Option<String> = linha.get("cofres");
        let permitidos = match (selo.filter(|s| !s.is_empty()), cofres) {
            (Some(_), Some(c)) => serde_json::from_str::<Vec<String>>(&c).ok(),
            _ => None,
        };
        Ok(Aparelho { dono: linha.get("dono"), id, permitidos })
    }
}
