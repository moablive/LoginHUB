//! Avisos do hub ao app dono por webhook (porte de `avisarApp` do `BloqueioService` e do `LiberacaoService`): quando nasce um bloqueio de
//! login e quando um aparelho novo pede liberação. A URL de cada app vem de `LOGIN_BLOQUEIO_WEBHOOKS` / `LOGIN_LIBERACAO_WEBHOOKS`
//! (`"2=https://...;3=https://..."`) e a chave, em `x-api-key`, de `LOGIN_BLOQUEIO_WEBHOOK_KEY`. Sem a variável, ninguém é avisado.
//! Fire-and-forget: o app fora do ar nunca trava o login.

use serde_json::Value;
use std::time::Duration;

/// A URL do app na lista `id=url;id=url`.
fn url_do_app(lista: &str, app_id: i32) -> Option<String> {
    lista.split(';').find_map(|par| {
        let (id, url) = par.split_once('=')?;
        (id.trim().parse::<i32>().ok()? == app_id && !url.trim().is_empty()).then(|| url.trim().to_string())
    })
}

fn avisar(variavel: &str, rotulo: &'static str, app_id: i32, corpo: Value) {
    let Some(url) = url_do_app(&std::env::var(variavel).unwrap_or_default(), app_id) else { return };
    let Some(chave) = std::env::var("LOGIN_BLOQUEIO_WEBHOOK_KEY").ok().filter(|c| !c.is_empty()) else { return };
    tokio::task::spawn_blocking(move || {
        let r = ureq::AgentBuilder::new().timeout(Duration::from_secs(5)).build().post(&url).set("x-api-key", &chave).send_json(corpo);
        match r {
            Ok(_) => {}
            Err(ureq::Error::Status(c, _)) => eprintln!("[{rotulo}] webhook do app {app_id} respondeu {c}."),
            Err(e) => eprintln!("[{rotulo}] webhook do app {app_id} falhou: {}", e.kind()),
        }
    });
}

pub fn bloqueio(app_id: i32, corpo: Value) {
    avisar("LOGIN_BLOQUEIO_WEBHOOKS", "bloqueio", app_id, corpo);
}

pub fn liberacao(app_id: i32, corpo: Value) {
    avisar("LOGIN_LIBERACAO_WEBHOOKS", "liberacao", app_id, corpo);
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acha_a_url_do_app() {
        let l = "2=https://a.exemplo/x?y=1; 3 = https://b.exemplo/z ;4=";
        assert_eq!(url_do_app(l, 2).as_deref(), Some("https://a.exemplo/x?y=1"));
        assert_eq!(url_do_app(l, 3).as_deref(), Some("https://b.exemplo/z"));
        assert_eq!(url_do_app(l, 4), None);
        assert_eq!(url_do_app(l, 9), None);
    }
}
