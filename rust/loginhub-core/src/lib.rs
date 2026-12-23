//! Núcleo do LoginHUB em Rust.
//!
//! A criptografia do cofre é a mesma do `cripto.ts` (envelope `v1`, Argon2id, HKDF-SHA256, XChaCha20-Poly1305,
//! TOTP RFC 6238), reproduzida byte a byte: `tests/vetores.json` é gerado pelo código TypeScript e o Rust tem de
//! bater com ele, para os cofres que já existem continuarem abrindo.

pub mod anexos;
pub mod cofre;
pub mod compartilhar;
pub mod cripto;
pub mod envio;
pub mod marcas;
pub mod pareamento;
pub mod totp;

pub use cripto::Erro;
