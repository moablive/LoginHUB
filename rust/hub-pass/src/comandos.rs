//! Os comandos do `hub-pass` (porte do hub-pass.ts): login por aprovação, logout, info, vault, item, password e run.
//! Anexos de documento e o login antigo com e-mail/senha ficam no `hub-pass` em TypeScript.

use crate::{
    api::{self, Sessao, API_PADRAO},
    cofre::{abrir, abrir_estado, achar_cofre, achar_item, Aberto, CofreAberto, ItemAberto},
    util::{erro, igual, opcao, percent_decode, ErroCli, Opc, Opcoes},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use loginhub_core::{
    cripto::{ad_cofre, ad_item, b64, cifrar_json, gerar_senha, nova_chave, novo_id},
    pareamento::{codigo_do_pedido, formatar_codigo, novo_par},
    totp::{codigo_totp, ler_totp, segundos_restantes},
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{io::IsTerminal, time::{Duration, SystemTime, UNIX_EPOCH}};

type R<T = ()> = Result<T, ErroCli>;

fn agora_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn cred(s: &Sessao) -> String {
    format!("{}.{}", s.aparelho_id, s.token)
}

// ------------------------------------------------------------ campos

const CARTAO: &[(&str, &str)] = &[("number", "numero"), ("numero", "numero"), ("cvv", "cvv"), ("pin", "pin"), ("expiry", "validade"), ("validade", "validade"), ("holder", "titular"), ("titular", "titular"), ("brand", "bandeira"), ("bandeira", "bandeira"), ("bank", "banco"), ("banco", "banco")];
const DOCUMENTO: &[(&str, &str)] = &[("number", "numero"), ("numero", "numero"), ("name", "nome"), ("nome", "nome"), ("expiry", "validade"), ("validade", "validade"), ("category", "categoria"), ("categoria", "categoria"), ("issuer", "orgao"), ("orgao", "orgao"), ("birth", "nascimento"), ("nascimento", "nascimento")];

fn texto_de(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(outro) => outro.to_string(),
    }
}

fn campo_sensivel(item: &ItemAberto, nome: &str) -> Option<String> {
    let n = nome.to_lowercase();
    let (tipo, tabela) = match item.d.get("tipo").and_then(Value::as_str) {
        Some("cartao") => ("cartao", CARTAO),
        Some("documento") => ("documento", DOCUMENTO),
        _ => return None,
    };
    let dest = tabela.iter().find(|(k, _)| *k == n)?.1;
    item.d.get(tipo).and_then(Value::as_object).map(|o| texto_de(o.get(dest)))
}

fn campo(item: &ItemAberto, nome: &str) -> R<String> {
    if let Some(v) = campo_sensivel(item, nome) {
        return Ok(v);
    }
    let alvo = match nome.to_lowercase().as_str() {
        "title" | "titulo" => "titulo",
        "username" | "usuario" | "user" | "email" => "usuario",
        "password" | "senha" => "senha",
        "url" => "url",
        "notes" | "note" | "notas" => "notas",
        "totp" | "codigo" | "code" => "totp-code",
        "totp-secret" => "totp",
        _ => return erro(format!("Campo \"{nome}\" desconhecido. Use: password, username, url, notes, totp, title, totp-secret.")),
    };
    if alvo == "totp-code" {
        let Some(t) = ler_totp(&item.s("totp")) else { return erro(format!("O item \"{}\" não tem 2FA.", item.s("titulo"))) };
        return codigo_totp(&t, agora_ms()).or_else(|e| erro(e.to_string()));
    }
    Ok(item.s(alvo))
}

fn tem_2fa(i: &ItemAberto) -> bool {
    ler_totp(&i.s("totp")).is_some()
}

// ------------------------------------------------------------ gravar

fn salvar_item(s: &Sessao, cofre: &CofreAberto, id: &str, dados: &Map<String, Value>) -> R {
    let envelope = cifrar_json(&cofre.chave, dados, &ad_item(&cofre.id, id)).or_else(|e| erro(e.to_string()))?;
    api::chamar(&s.api, "PUT", &format!("/cofre/itens/{id}"), Some(&json!({ "cofre_id": cofre.id, "dados": envelope })), Some(&cred(s)))?;
    Ok(())
}

fn icone_do_arquivo(caminho: &str) -> R<String> {
    let ext = caminho.rsplit('.').next().unwrap_or("").to_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return erro("Ícone: use um arquivo PNG, JPG ou WebP."),
    };
    let Ok(bytes) = std::fs::read(caminho) else { return erro(format!("Ícone: arquivo \"{caminho}\" não existe.")) };
    if bytes.len() > 64 * 1024 {
        return erro("Ícone: reduza a imagem (até 64 KB; a tela mostra 64 px).");
    }
    Ok(format!("data:{mime};base64,{}", b64(&bytes)))
}

fn dados_das_opcoes(op: &Opcoes, base: Map<String, Value>) -> R<Map<String, Value>> {
    let mut d = base;
    let mut pôr = |k: &str, v: String| {
        d.insert(k.to_string(), Value::String(v));
    };
    if let Some(t) = opcao(op, &["title", "titulo", "item-title"]) { pôr("titulo", t.into()); }
    if let Some(u) = opcao(op, &["username", "usuario", "email"]) { pôr("usuario", u.into()); }
    if let Some(p) = opcao(op, &["password", "senha"]) { pôr("senha", p.into()); }
    if let Some(g) = op.get("generate") {
        let n = match g {
            Opc::Texto(t) => t.trim().parse::<f64>().ok().filter(|n| *n != 0.0).map_or(24, |n| n.clamp(8.0, 128.0) as usize),
            Opc::Flag => 24,
        };
        pôr("senha", gerar_senha(n).or_else(|e| erro(e.to_string()))?);
    }
    if let Some(u) = opcao(op, &["url"]) { pôr("url", u.into()); }
    if let Some(t) = opcao(op, &["totp", "totp-secret"]) {
        if !t.is_empty() && ler_totp(t).is_none() {
            return erro("Chave de 2FA inválida (base32 ou otpauth://).");
        }
        pôr("totp", t.into());
    }
    if let Some(n) = opcao(op, &["note", "notes", "notas"]) { pôr("notas", n.into()); }
    if let Some(ic) = opcao(op, &["icon", "icone"]) {
        if ic.is_empty() || ic == "none" {
            d.remove("icone");
        } else {
            let uri = icone_do_arquivo(ic)?;
            d.insert("icone".into(), Value::String(uri));
        }
    }
    Ok(d)
}

// ------------------------------------------------------------ login e sessão

fn nome_da_maquina() -> String {
    let host = std::env::var("HOSTNAME").ok().filter(|h| !h.is_empty()).or_else(|| std::process::Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())).unwrap_or_else(|| "maquina".into());
    let usuario = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "?".into());
    format!("{host} ({usuario})")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn login(op: &Opcoes) -> R {
    if opcao(op, &["email"]).is_some() {
        return erro("O login com e-mail e senha (forma antiga) só existe no hub-pass em TypeScript. Aqui a aprovação é pelo navegador: rode hub-pass-rs login sem --email.");
    }
    let api_url = opcao(op, &["api"]).map(str::to_string).or_else(|| std::env::var("HUB_PASS_API").ok().filter(|v| !v.is_empty())).unwrap_or_else(|| API_PADRAO.to_string());
    let anterior = api::sessao_anterior();
    let id = novo_id();
    let nome = opcao(op, &["nome", "name"]).map(str::to_string).unwrap_or_else(nome_da_maquina);
    let par = novo_par().or_else(|e| erro(e.to_string()))?;
    let token = URL_SAFE_NO_PAD.encode(loginhub_core::cripto::aleatorio(32).or_else(|e| erro(e.to_string()))?);
    let cred_novo = format!("{id}.{token}");
    let resp = api::chamar(&api_url, "POST", "/cofre/aparelhos/pedidos", Some(&json!({ "id": id, "nome": nome, "chave_publica": par.publica, "token_hash": hex(&Sha256::digest(token.as_bytes())) })), None)?;
    let codigo = resp.get("codigo").and_then(Value::as_str).unwrap_or("").to_string();
    // O código é a mesma conta do hub; se ele devolvesse outro, alguém mexeu no pedido.
    if codigo != codigo_do_pedido(&id, &par.publica) {
        return erro("O servidor devolveu um código que não é o desta máquina. Não aprove nada.");
    }
    let ui = api_url.trim_end_matches('/').trim_end_matches("/api").to_string();
    let visivel = formatar_codigo(&codigo);
    eprintln!(
        "\nPedido de aprovação de \"{nome}\".\n\n    Código:  {visivel}\n\nAbra o cofre no navegador (pela digital ou pela palavra-passe), toque no ícone do terminal e digite o código:\n    {ui}/cofre?aprovar={visivel}\n    (conta de aplicativo: {ui}/meu-cofre?aprovar={visivel})\n\nEsperando a aprovação (vale 10 minutos; Ctrl+C desiste)…"
    );
    let fim = std::time::Instant::now() + Duration::from_secs(600);
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let estado = match api::chamar(&api_url, "GET", "/cofre", None, Some(&cred_novo)) {
            Ok(v) => v,
            Err(f) => {
                // 401 = ainda não aprovado. Qualquer outra coisa (rede, 5xx) também espera, até o prazo.
                if std::time::Instant::now() > fim {
                    return erro(if f.status() == Some(401) { "O pedido venceu sem aprovação. Rode hub-pass login de novo.".to_string() } else { "Sem resposta do servidor.".to_string() });
                }
                continue;
            }
        };
        let dono = estado.get("dono").and_then(Value::as_str).unwrap_or("").to_string();
        let s = Sessao { api: api_url.clone(), aparelho_id: id.clone(), token: token.clone(), chave: None, publica: Some(par.publica.clone()), privada: Some(par.privada.clone()), dono: dono.clone(), conta: dono.clone(), nome: nome.clone() };
        let (_, cofres, _) = abrir_estado(&s, &estado)?;
        api::gravar_sessao(&s)?;
        if let Some(a) = anterior.filter(|a| a.aparelho_id != id) {
            let _ = api::chamar(&a.api, "DELETE", &format!("/cofre/aparelhos/{}", a.aparelho_id), None, Some(&cred(&a)));
        }
        let alcance = if estado.get("aparelho").and_then(|a| a.get("cofres")).is_some_and(|c| !c.is_null()) {
            format!("{} cofre(s): {}", cofres.len(), cofres.iter().map(|c| c.nome.as_str()).collect::<Vec<_>>().join(", "))
        } else {
            "todos os cofres (a conta inteira)".to_string()
        };
        eprintln!("Máquina aprovada: {nome}, pelo cofre de {dono}. Abre {alcance}. Sessão em {} (600).", api::arquivo().display());
        return Ok(());
    }
}

pub fn logout() -> R {
    if !api::arquivo().exists() {
        eprintln!("Não há sessão.");
        return Ok(());
    }
    let s = api::ler_sessao()?;
    let _ = api::chamar(&s.api, "DELETE", &format!("/cofre/aparelhos/{}", s.aparelho_id), None, Some(&cred(&s)));
    api::apagar_sessao();
    eprintln!("Máquina revogada e sessão apagada.");
    Ok(())
}

pub fn info() -> R {
    let Aberto { s, conta, cofres, itens } = abrir()?;
    println!("conta:    {} ({})", s.conta, s.dono);
    println!("máquina:  {} ({})", s.nome, s.aparelho_id);
    println!("servidor: {}", s.api);
    println!("alcance:  {}", if conta.is_some() { "todos os cofres (a conta inteira)" } else { "só os cofres escolhidos na aprovação" });
    println!("cofres:   {} · itens: {}", cofres.len(), itens.len());
    Ok(())
}

// ------------------------------------------------------------ vault e item

pub fn vault(sub: Option<&str>, pos: &[String], op: &Opcoes) -> R {
    let Aberto { s, conta, cofres, itens } = abrir()?;
    match sub {
        None | Some("list") => {
            let n = |c: &CofreAberto| itens.iter().filter(|i| i.cofre_id == c.id).count();
            if op.contains_key("json") {
                println!("{}", Value::Array(cofres.iter().map(|c| json!({ "id": c.id, "nome": c.nome, "itens": n(c) })).collect()));
                return Ok(());
            }
            for c in &cofres {
                println!("{}\t{} itens\t{}", c.nome, n(c), c.id);
            }
            Ok(())
        }
        Some("create") => {
            let nome = pos.first().map(String::as_str).or_else(|| opcao(op, &["name", "nome", "vault-name"])).unwrap_or("").trim().to_string();
            if nome.is_empty() {
                return erro("Uso: hub-pass vault create <nome>");
            }
            let Some(conta) = conta else { return erro("Esta máquina só tem acesso a cofres escolhidos: crie o cofre no navegador e libere-o para ela (Cofre → ícone do terminal → Cofres).") };
            if cofres.iter().any(|c| igual(&c.nome, &nome)) {
                return erro(format!("Já existe o cofre \"{nome}\"."));
            }
            let id = novo_id();
            let dados = cifrar_json(&conta, &json!({ "nome": nome, "chave": b64(&nova_chave().or_else(|e| erro(e.to_string()))?) }), &ad_cofre(&s.dono, &id)).or_else(|e| erro(e.to_string()))?;
            api::chamar(&s.api, "PUT", &format!("/cofre/cofres/{id}"), Some(&json!({ "dados": dados })), Some(&cred(&s)))?;
            eprintln!("Cofre \"{nome}\" criado.");
            Ok(())
        }
        Some(_) => erro("Uso: hub-pass vault list | create <nome>"),
    }
}

fn marca(i: &ItemAberto) -> &'static str {
    match i.d.get("tipo").and_then(Value::as_str) {
        Some("cartao") => "[cartão]",
        Some("documento") => "[documento]",
        _ if tem_2fa(i) => "[2FA]",
        _ => "",
    }
}

pub fn item(sub: Option<&str>, op: &Opcoes) -> R {
    let Aberto { s, cofres, itens, .. } = abrir()?;
    let nome_cofre = opcao(op, &["vault", "vault-name", "cofre"]);
    let nome_item = opcao(op, &["item", "item-title", "title", "titulo"]);
    let cofre_de = |id: &str| cofres.iter().find(|c| c.id == id).map(|c| c.nome.clone()).unwrap_or_default();

    if sub == Some("list") {
        let filtro = match nome_cofre {
            Some(n) => Some(achar_cofre(&cofres, Some(n))?.id.clone()),
            None => None,
        };
        let lista: Vec<&ItemAberto> = itens.iter().filter(|i| filtro.as_ref().is_none_or(|f| &i.cofre_id == f)).collect();
        if op.contains_key("json") {
            let linhas = lista.iter().map(|i| json!({ "id": i.id, "cofre": cofre_de(&i.cofre_id), "tipo": i.d.get("tipo").and_then(Value::as_str).unwrap_or("login"), "titulo": i.s("titulo"), "usuario": i.s("usuario"), "url": i.s("url"), "tem_2fa": tem_2fa(i) }));
            println!("{}", Value::Array(linhas.collect()));
            return Ok(());
        }
        for i in lista {
            let m = marca(i);
            println!("{}\t{}\t{}{}", cofre_de(&i.cofre_id), i.s("titulo"), i.s("usuario"), if m.is_empty() { String::new() } else { format!("\t{m}") });
        }
        return Ok(());
    }

    if sub == Some("create") {
        let cofre = achar_cofre(&cofres, nome_cofre)?;
        let mut base = Map::new();
        for k in ["titulo", "usuario", "senha", "url", "totp", "notas"] {
            base.insert(k.into(), Value::String(String::new()));
        }
        let dados = dados_das_opcoes(op, base)?;
        let titulo = texto_de(dados.get("titulo"));
        if titulo.trim().is_empty() {
            return erro("Informe --title <título>.");
        }
        salvar_item(&s, cofre, &novo_id(), &dados)?;
        eprintln!("Item \"{titulo}\" criado em {}.", cofre.nome);
        if op.contains_key("generate") {
            println!("{}", texto_de(dados.get("senha")));
        }
        return Ok(());
    }

    let cofre = achar_cofre(&cofres, nome_cofre)?;
    let alvo = achar_item(&itens, cofre, nome_item)?;
    match sub {
        Some("view") => view(alvo, cofre, op),
        Some("totp") => {
            println!("{}", campo(alvo, "totp")?);
            Ok(())
        }
        Some("anexo") => erro("Arquivos de documento (item anexo) ainda só existem no hub-pass em TypeScript."),
        Some("update") => {
            let dados = dados_das_opcoes(op, alvo.d.clone())?;
            salvar_item(&s, cofre, &alvo.id, &dados)?;
            eprintln!("Item \"{}\" atualizado.", texto_de(dados.get("titulo")));
            if op.contains_key("generate") {
                println!("{}", texto_de(dados.get("senha")));
            }
            Ok(())
        }
        Some("delete") => {
            api::chamar(&s.api, "DELETE", &format!("/cofre/itens/{}", alvo.id), None, Some(&cred(&s)))?;
            eprintln!("Item \"{}\" apagado.", alvo.s("titulo"));
            Ok(())
        }
        _ => erro("Uso: hub-pass item list|view|totp|anexo|create|update|delete --vault <cofre> --item <título>"),
    }
}

fn view(alvo: &ItemAberto, cofre: &CofreAberto, op: &Opcoes) -> R {
    if let Some(f) = opcao(op, &["field", "campo"]) {
        let v = campo(alvo, f)?;
        print!("{v}{}", if std::io::stdout().is_terminal() { "\n" } else { "" });
        return Ok(());
    }
    let tipo = alvo.d.get("tipo").and_then(Value::as_str).unwrap_or("login");
    if tipo == "cartao" || tipo == "documento" {
        // Cartão e documento: sem --field só aparece o que não é segredo; número, CVV e PIN só com --field explícito.
        if op.contains_key("json") {
            println!("{}", json!({ "id": alvo.id, "cofre": cofre.nome, "tipo": tipo, "titulo": alvo.s("titulo") }));
        } else {
            println!("título:   {}\ntipo:     {tipo}\n(os dados sensíveis só saem com --field; veja: hub-pass view completo no hub-pass em TypeScript)", alvo.s("titulo"));
        }
        return Ok(());
    }
    let t = ler_totp(&alvo.s("totp"));
    let codigo = match &t {
        Some(t) => Some(codigo_totp(t, agora_ms()).or_else(|e| erro(e.to_string()))?),
        None => None,
    };
    if op.contains_key("json") {
        println!("{}", json!({ "id": alvo.id, "cofre": cofre.nome, "titulo": alvo.s("titulo"), "usuario": alvo.s("usuario"), "senha": alvo.s("senha"), "url": alvo.s("url"), "notas": alvo.s("notas"), "codigo_2fa": codigo }));
        return Ok(());
    }
    println!("título:   {}", alvo.s("titulo"));
    for (rotulo, k) in [("usuário:  ", "usuario"), ("senha:    ", "senha"), ("url:      ", "url")] {
        if !alvo.s(k).is_empty() {
            println!("{rotulo}{}", alvo.s(k));
        }
    }
    if let (Some(t), Some(c)) = (&t, &codigo) {
        println!("2FA:      {c} ({}s)", segundos_restantes(t, agora_ms()));
    }
    if !alvo.s("notas").is_empty() {
        println!("notas:    {}", alvo.s("notas"));
    }
    Ok(())
}

pub fn password(op: &Opcoes) -> R {
    let n = opcao(op, &["length", "tamanho"]).and_then(|t| t.trim().parse::<f64>().ok()).filter(|n| *n != 0.0).map_or(24, |n| n.clamp(8.0, 128.0) as usize);
    println!("{}", gerar_senha(n).or_else(|e| erro(e.to_string()))?);
    Ok(())
}

/// `hub-pass run -- comando`: variáveis com valor `hub://Cofre/Item/campo` viram o segredo antes de rodar o comando.
pub fn run(resto: &[String]) -> R<i32> {
    let cmd: Vec<&String> = if resto.first().is_some_and(|a| a == "--") { resto[1..].iter().collect() } else { resto.iter().collect() };
    if cmd.is_empty() {
        return erro("Uso: VAR=hub://Cofre/Item/password hub-pass run -- comando [args]");
    }
    let mut env: Vec<(String, String)> = Vec::new();
    let refs: Vec<(String, String)> = std::env::vars().filter(|(_, v)| v.starts_with("hub://")).collect();
    if !refs.is_empty() {
        let Aberto { cofres, itens, .. } = abrir()?;
        for (k, v) in refs {
            let corpo = &v["hub://".len()..];
            let (Some(i1), Some(i2)) = (corpo.find('/'), corpo.rfind('/')) else { return erro(format!("{k}: referência inválida (hub://Cofre/Item/campo).")) };
            if i1 == i2 || i1 == 0 || i2 + 1 >= corpo.len() {
                return erro(format!("{k}: referência inválida (hub://Cofre/Item/campo)."));
            }
            let cofre = achar_cofre(&cofres, Some(&percent_decode(&corpo[..i1])))?;
            let alvo = achar_item(&itens, cofre, Some(&percent_decode(&corpo[i1 + 1..i2])))?;
            env.push((k, campo(alvo, &corpo[i2 + 1..])?));
        }
    }
    let status = std::process::Command::new(cmd[0]).args(&cmd[1..]).envs(env).status().or_else(|e| erro(format!("{}: {e}", cmd[0])))?;
    Ok(status.code().unwrap_or(1))
}
