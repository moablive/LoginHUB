//! Sessão da máquina (`sessao.json`, 600) e chamadas HTTP à API do LoginHUB (a Node e a Rust falam igual).

use crate::util::{erro, ErroCli};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

pub const VERSAO: &str = "1.1.0-rs";
pub const API_PADRAO: &str = "https://loginhub.astralwavelabel.com/api";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sessao {
    pub api: String,
    pub aparelho_id: String,
    pub token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chave: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publica: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privada: Option<String>,
    pub dono: String,
    pub conta: String,
    pub nome: String,
}

pub fn dir() -> PathBuf {
    std::env::var_os("HUB_PASS_CONFIG").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config").join("hub-pass"))
}

pub fn arquivo() -> PathBuf {
    dir().join("sessao.json")
}

pub fn ler_sessao() -> Result<Sessao, ErroCli> {
    let texto = fs::read_to_string(arquivo()).or_else(|_| erro("Sem sessão. Rode: hub-pass login"))?;
    serde_json::from_str(&texto).or_else(|e| erro(format!("sessao.json ilegível: {e}")))
}

pub fn sessao_anterior() -> Option<Sessao> {
    serde_json::from_str(&fs::read_to_string(arquivo()).ok()?).ok()
}

pub fn gravar_sessao(s: &Sessao) -> Result<(), ErroCli> {
    let falha = |e: std::io::Error| ErroCli { msg: format!("Não gravei a sessão: {e}"), codigo: 1 };
    fs::create_dir_all(dir()).map_err(falha)?;
    fs::set_permissions(dir(), fs::Permissions::from_mode(0o700)).map_err(falha)?;
    let tmp = dir().join("sessao.json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(s).unwrap_or_default()).map_err(falha)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).map_err(falha)?;
    fs::rename(&tmp, arquivo()).map_err(falha)
}

pub fn apagar_sessao() {
    let _ = fs::remove_file(arquivo());
}

/// Resposta de erro da API: status e corpo (para o chamador decidir, por exemplo 401 = ainda não aprovado).
#[derive(Debug)]
pub struct RespostaErro {
    pub status: u16,
    pub mensagem: String,
}

pub enum FalhaHttp {
    SemConexao(String),
    Api(RespostaErro),
}

impl FalhaHttp {
    pub fn status(&self) -> Option<u16> {
        if let FalhaHttp::Api(r) = self { Some(r.status) } else { None }
    }
}

impl From<FalhaHttp> for ErroCli {
    fn from(f: FalhaHttp) -> ErroCli {
        match f {
            FalhaHttp::SemConexao(api) => ErroCli { msg: format!("Sem conexão com {api}."), codigo: 1 },
            FalhaHttp::Api(r) => ErroCli { msg: r.mensagem, codigo: 1 },
        }
    }
}

pub fn chamar(api: &str, metodo: &str, caminho: &str, corpo: Option<&Value>, aparelho: Option<&str>) -> Result<Value, FalhaHttp> {
    let url = format!("{}{}", api.trim_end_matches('/'), caminho);
    let mut req = ureq::request(metodo, &url).set("User-Agent", &format!("hub-pass/{VERSAO}")).timeout(std::time::Duration::from_secs(30));
    if let Some(a) = aparelho {
        req = req.set("x-cofre-aparelho", a);
    }
    let resp = match corpo {
        Some(c) => req.set("Content-Type", "application/json").send_json(c),
        None => req.set("Content-Type", "application/json").call(),
    };
    match resp {
        Ok(r) => Ok(r.into_json::<Value>().unwrap_or(Value::Null)),
        Err(ureq::Error::Status(status, r)) => {
            let dados = r.into_json::<Value>().unwrap_or(Value::Null);
            let mensagem = dados.get("message").or_else(|| dados.get("error")).and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("HTTP {status}"));
            Err(FalhaHttp::Api(RespostaErro { status, mensagem }))
        }
        Err(_) => Err(FalhaHttp::SemConexao(api.to_string())),
    }
}
