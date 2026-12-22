//! Limitador de tentativas em memória, por processo (porte de `criarRateLimit` do `middlewares`): um balde por
//! `nome:chave`, janela fixa que começa na primeira tentativa. Passou do máximo: 429 com `Retry-After`.
//! Como na Node, o contador zera a cada reinício e não serve para réplicas.

use crate::erro::ApiErro;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Limitador {
    baldes: Mutex<HashMap<String, (u32, Instant)>>,
}

/// Cotas do cofre (nome, janela em segundos, máximo), iguais às da API Node.
pub struct Cota {
    pub nome: &'static str,
    pub janela_s: u64,
    pub max: u32,
}

pub const PASSKEY: Cota = Cota { nome: "passkey", janela_s: 5 * 60, max: 30 };
pub const CONVITE_DONO: Cota = Cota { nome: "cofre-convite-dono", janela_s: 10 * 60, max: 30 };
pub const CONVITE_IP: Cota = Cota { nome: "cofre-convite-ip", janela_s: 10 * 60, max: 60 };
pub const ANEXO_ENVIO: Cota = Cota { nome: "cofre-anexo-envio", janela_s: 60, max: 20 };
pub const ANEXO_BAIXA: Cota = Cota { nome: "cofre-anexo-baixa", janela_s: 60, max: 60 };
pub const ENVIO: Cota = Cota { nome: "cofre-envio", janela_s: 60, max: 30 };
pub const ENVIO_ABRIR: Cota = Cota { nome: "cofre-envio-abrir", janela_s: 10 * 60, max: 40 };
// Login e 2FA (iguais aos de `middlewares`): por conta em disputa, não por IP, porque as APIs dos apps chegam todas pelo mesmo gateway.
pub const LOGIN: Cota = Cota { nome: "login", janela_s: 15 * 60, max: 10 };
pub const VERIFICACAO_2FA: Cota = Cota { nome: "2fa-verify", janela_s: 15 * 60, max: 5 };
pub const GESTAO_2FA: Cota = Cota { nome: "2fa-gestao", janela_s: 15 * 60, max: 10 };
pub const CODIGO_ARTISTA: Cota = Cota { nome: "codigo-artista", janela_s: 15 * 60, max: 30 };
pub const CODIGO_EMAIL_START: Cota = Cota { nome: "codigo-email-start", janela_s: 15 * 60, max: 20 };
pub const CODIGO_EMAIL_VERIFY: Cota = Cota { nome: "codigo-email-verify", janela_s: 15 * 60, max: 15 };
pub const QR_ESTADO: Cota = Cota { nome: "qr-estado", janela_s: 15 * 60, max: 600 };
pub const CHECKOUT: Cota = Cota { nome: "checkout", janela_s: 15 * 60, max: 8 };
pub const VENDA_LEITURA: Cota = Cota { nome: "venda-leitura", janela_s: 60, max: 40 };
pub const STATUS_2FA: Cota = Cota { nome: "2fa-status", janela_s: 15 * 60, max: 60 };

impl Limitador {
    pub fn conferir(&self, c: &Cota, chave: &str) -> Result<(), ApiErro> {
        self.conferir_em(c, chave, Instant::now())
    }

    fn conferir_em(&self, c: &Cota, chave: &str, agora: Instant) -> Result<(), ApiErro> {
        let mut baldes = self.baldes.lock().unwrap_or_else(|e| e.into_inner());
        if baldes.len() > 1000 {
            baldes.retain(|_, (_, expira)| *expira > agora);
        }
        let id = format!("{}:{}", c.nome, chave);
        match baldes.get_mut(&id) {
            Some((contador, expira)) if *expira > agora => {
                *contador += 1;
                if *contador > c.max {
                    let espera = expira.saturating_duration_since(agora).as_secs_f64().ceil() as u64;
                    return Err(ApiErro::MuitasTentativas(espera));
                }
                Ok(())
            }
            _ => {
                baldes.insert(id, (1, agora + Duration::from_secs(c.janela_s)));
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const C: Cota = Cota { nome: "t", janela_s: 60, max: 3 };

    #[test]
    fn passa_ate_o_maximo_e_depois_da_429() {
        let l = Limitador::default();
        let t0 = Instant::now();
        for _ in 0..3 {
            assert!(l.conferir_em(&C, "a", t0).is_ok());
        }
        assert!(matches!(l.conferir_em(&C, "a", t0), Err(ApiErro::MuitasTentativas(60))));
    }

    #[test]
    fn chaves_diferentes_tem_baldes_diferentes() {
        let l = Limitador::default();
        let t0 = Instant::now();
        for _ in 0..3 {
            l.conferir_em(&C, "a", t0).unwrap();
        }
        assert!(l.conferir_em(&C, "b", t0).is_ok());
    }

    #[test]
    fn janela_vencida_zera_o_contador() {
        let l = Limitador::default();
        let t0 = Instant::now();
        for _ in 0..4 {
            let _ = l.conferir_em(&C, "a", t0);
        }
        assert!(l.conferir_em(&C, "a", t0 + Duration::from_secs(61)).is_ok());
    }
}
