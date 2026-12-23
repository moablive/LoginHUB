//! A sessão fica no navegador (`localStorage`): o token do hub.

use gloo_storage::{LocalStorage, Storage};

const CHAVE: &str = "loginhub.rs.token";

pub fn ler() -> Option<String> {
    LocalStorage::get::<String>(CHAVE).ok().filter(|t| !t.is_empty())
}

pub fn gravar(token: &str) {
    let _ = LocalStorage::set(CHAVE, token);
}

pub fn limpar() {
    LocalStorage::delete(CHAVE);
}
