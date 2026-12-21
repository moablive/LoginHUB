//! hub-pass em Rust: CLI do cofre de senhas do LoginHUB (binário único, sem Node). Mesmos comandos, opções e saídas
//! do `hub-pass` em TypeScript; usa o núcleo `loginhub-core` (a mesma criptografia, testada byte a byte contra o TS).

mod api;
mod cofre;
mod comandos;
mod util;

use util::{args, ErroCli};

const AJUDA: &str = "hub-pass-rs — cofre de senhas do LoginHUB (cifrado de ponta a ponta), versão em Rust

  hub-pass-rs login [--api URL] [--nome \"nome da máquina\"]
                                                 mostra um código; aprove no navegador, com o cofre aberto
  hub-pass-rs logout                                revoga esta máquina e apaga a sessão
  hub-pass-rs info
  hub-pass-rs vault list | create <nome>
  hub-pass-rs item list [--vault V]
  hub-pass-rs item view   --vault V --item T [--field password|username|url|notes|totp|title] [--json]
  hub-pass-rs item totp   --vault V --item T
  hub-pass-rs item create --vault V --title T [--username U] [--password P | --generate[=24]] [--url U] [--totp CHAVE] [--note N] [--icone arquivo.png|none]
  hub-pass-rs item update --vault V --item T [os mesmos campos]
  hub-pass-rs item delete --vault V --item T
  hub-pass-rs password generate [--length 24]
  VAR=hub://Cofre/Item/password hub-pass-rs run -- comando

Ainda só no hub-pass em TypeScript: login com e-mail/senha e arquivos de documento (item anexo).
Aceita também os nomes do pass-cli: --vault-name, --item-title.";

fn executar(argv: &[String]) -> Result<i32, ErroCli> {
    let cmd = argv.first().map(String::as_str);
    let sub = argv.get(1).map(String::as_str);
    let resto: Vec<String> = argv.iter().skip(2).cloned().collect();
    match cmd {
        None | Some("help") | Some("--help") | Some("-h") => {
            println!("{AJUDA}");
            return Ok(0);
        }
        Some("--version") | Some("-V") | Some("version") => {
            println!("{}", api::VERSAO);
            return Ok(0);
        }
        Some("run") => {
            let mut r: Vec<String> = sub.map(|s| vec![s.to_string()]).unwrap_or_default();
            r.extend(resto);
            return comandos::run(&r.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>());
        }
        _ => {}
    }
    let sub_e_cmd = sub.filter(|s| !s.starts_with("--"));
    let para_args: Vec<String> = if sub_e_cmd.is_some() { resto.clone() } else { sub.iter().map(|s| s.to_string()).chain(resto.iter().cloned()).filter(|x| !x.is_empty()).collect() };
    let (pos, op) = args(&para_args);
    match cmd {
        Some("login") => comandos::login(&args(&sub.iter().map(|s| s.to_string()).chain(resto.iter().cloned()).filter(|x| !x.is_empty()).collect::<Vec<_>>()).1)?,
        Some("logout") => comandos::logout()?,
        Some("info") => comandos::info()?,
        Some("vault") => comandos::vault(sub_e_cmd, &pos, &op)?,
        Some("item") => comandos::item(sub_e_cmd, &op)?,
        Some("password") => comandos::password(&op)?,
        Some(outro) => return Err(ErroCli { msg: format!("Comando desconhecido: {outro}\n\n{AJUDA}"), codigo: 1 }),
        None => unreachable!(),
    }
    Ok(0)
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match executar(&argv) {
        Ok(0) => {}
        Ok(codigo) => std::process::exit(codigo),
        Err(e) => {
            eprintln!("hub-pass: {}", e.msg);
            std::process::exit(e.codigo);
        }
    }
}
