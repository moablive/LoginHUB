//! Estado do cofre ABERTO e as operações sobre ele (porte de `useCofre.ts`). As chaves moram só na memória desta aba (nunca no
//! localStorage): trancar, recarregar ou fechar a aba esquece tudo; só a sessão guardada no aparelho (`local.rs`) reabre sem digital.

use super::local;
use super::prf::{self, ErroDigital};
use crate::{api, sessao};
use leptos::prelude::*;
use loginhub_core::{
    cofre::{self, Aberto, CofreAberto, ItemAberto},
    compartilhar::{self, MembroDoGiro, PedidoDeSelo, RegistroPar},
    cripto::{self, b64, de_b64},
    pareamento::{self, Conteudo, Par},
};
use serde_json::{json, Map, Value};

/// Erro de uma operação: `codigo` é o do servidor (`error`) ou o nosso (`TRANCADO`, `CHAVE_ERRADA`…); `status` 0 = sem rede.
#[derive(Clone, Debug, PartialEq)]
pub struct Falha {
    pub codigo: String,
    pub mensagem: String,
    pub status: u16,
}

impl Falha {
    pub fn cod(c: &str) -> Self {
        Falha { codigo: c.into(), mensagem: String::new(), status: 0 }
    }
}

impl From<cripto::Erro> for Falha {
    fn from(e: cripto::Erro) -> Self {
        let c = match &e {
            cripto::Erro::Json(m) if m.chars().all(|c| c.is_ascii_uppercase() || c == '_') => m.clone(),
            otro => otro.to_string(),
        };
        Falha::cod(&c)
    }
}

pub type R<T> = Result<T, Falha>;

/// Espera um quadro: a tela mostra "Abrindo o cofre…" antes de o Argon2id segurar a thread.
pub async fn ceder() {
    let p = js_sys::Promise::new(&mut |ok, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&ok, 60);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(p).await;
}

pub async fn req(metodo: &str, caminho: &str, corpo: &Value) -> R<Value> {
    let t = sessao::ler();
    let r = match metodo {
        "GET" => api::get(caminho, t.as_deref()).await,
        "POST" => api::post(caminho, corpo, t.as_deref()).await,
        m => api::enviar(m, caminho, corpo, t.as_deref()).await,
    };
    match r {
        Ok((s, v)) if (200..300).contains(&s) => Ok(v),
        Ok((s, v)) => Err(Falha { codigo: v.get("error").and_then(|e| e.as_str()).map(String::from).unwrap_or_else(|| format!("HTTP_{s}")), mensagem: api::mensagem(&v, ""), status: s }),
        Err(x) => Err(Falha { codigo: "REDE".into(), mensagem: x, status: 0 }),
    }
}

fn t(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

/// O cofre (próprio ou compartilhado comigo) com o papel: `dono`, `leitura` ou `escrita`.
#[derive(Clone, Debug)]
pub struct CofreComPapel {
    pub cofre: CofreAberto,
    pub papel: String,
    pub selo: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Cofre {
    pub bruto: RwSignal<Option<Value>>,
    pub conta: RwSignal<Option<Vec<u8>>>,
    pub aberto: RwSignal<Aberto>,
    pub offline: RwSignal<bool>,
    pub copia_em: RwSignal<Option<String>>,
    pub sincronizando: RwSignal<bool>,
    pub digitais: RwSignal<Vec<Value>>,
    /// Digital criada e ainda não confirmada: (credencial, sal, nome).
    pub digital_pendente: RwSignal<Option<(String, Vec<u8>, String)>>,
    pub tranca_min: RwSignal<u32>,
    pub ultimo_uso: StoredValue<f64>,
    pub tentou_par: StoredValue<bool>,
    pub geracao_abertura: StoredValue<u32>,
    /// Painel do master (digital nova também vira digital do master).
    pub painel: StoredValue<bool>,
}

impl Cofre {
    pub fn novo() -> Self {
        Cofre {
            bruto: RwSignal::new(None),
            conta: RwSignal::new(None),
            aberto: RwSignal::new(Aberto::default()),
            offline: RwSignal::new(false),
            copia_em: RwSignal::new(None),
            sincronizando: RwSignal::new(false),
            digitais: RwSignal::new(vec![]),
            digital_pendente: RwSignal::new(None),
            tranca_min: RwSignal::new(local::tempo_tranca()),
            ultimo_uso: StoredValue::new(js_sys::Date::now()),
            tentou_par: StoredValue::new(false),
            geracao_abertura: StoredValue::new(0),
            painel: StoredValue::new(false),
        }
    }

    pub fn dono(&self) -> R<String> {
        self.bruto.get_untracked().as_ref().map(|b| t(b, "dono")).filter(|d| !d.is_empty()).ok_or_else(|| Falha::cod("SEM_DONO"))
    }

    pub fn esta_aberto(&self) -> bool {
        self.conta.with(|c| c.is_some())
    }

    pub fn existe(&self) -> bool {
        self.bruto.with(|b| b.as_ref().and_then(|b| b.get("conta")).is_some_and(|c| !c.is_null()))
    }

    pub fn tem_digital(&self) -> bool {
        self.bruto.with(|b| b.as_ref().and_then(|b| b.get("digitais")).and_then(|d| d.as_array()).is_some_and(|d| !d.is_empty()))
    }

    fn digitais_do_estado(&self) -> Vec<Value> {
        self.bruto.get_untracked().and_then(|b| b.get("digitais").and_then(|d| d.as_array()).cloned()).unwrap_or_default()
    }

    pub fn marcar_uso(&self) {
        self.ultimo_uso.set_value(js_sys::Date::now());
    }

    pub fn exige_rede(&self) -> R<()> {
        if self.offline.get_untracked() { Err(Falha::cod("OFFLINE")) } else { Ok(()) }
    }

    fn conta_aberta(&self) -> R<Vec<u8>> {
        self.conta.get_untracked().ok_or_else(|| Falha::cod("TRANCADO"))
    }

    // ------------------------------------------------ carregar e sincronizar

    /// `GET /cofre`; sem rede abre a cópia que ficou no aparelho (só leitura).
    pub async fn carregar(&self) -> R<()> {
        match req("GET", "/cofre", &Value::Null).await {
            Ok(estado) => {
                self.bruto.set(Some(estado.clone()));
                self.offline.set(false);
                self.copia_em.set(js_sys::Date::new_0().to_iso_string().as_string());
                local::guardar_copia(&estado).await;
                Ok(())
            }
            Err(e) => {
                let copia = if local::sem_servidor(e.status) { match local::ultimo_dono() { Some(d) => local::ler_copia(&d).await, None => None } } else { None };
                let Some((estado, em)) = copia else { return Err(e) };
                self.bruto.set(Some(estado));
                self.offline.set(true);
                self.copia_em.set(Some(em));
                Ok(())
            }
        }
    }

    pub async fn sincronizar(&self) -> R<()> {
        if self.sincronizando.get_untracked() {
            return Ok(());
        }
        self.sincronizando.set(true);
        let r = async {
            self.carregar().await?;
            if self.offline.get_untracked() {
                return Err(Falha::cod("OFFLINE"));
            }
            if self.esta_aberto() { self.abrir_tudo().await?; }
            Ok(())
        }
        .await;
        self.sincronizando.set(false);
        r
    }

    /// Reabre com a chave guardada no aparelho, se ainda estiver dentro do tempo escolhido (sem pedir a digital).
    pub async fn restaurar_sessao(&self) -> R<bool> {
        if self.esta_aberto() || !self.existe() {
            return Ok(false);
        }
        let Some(chave) = local::ler_sessao(&self.dono()?, self.tranca_min.get_untracked() as f64 * 60_000.0).await else { return Ok(false) };
        self.conta.set(Some(chave));
        self.abrir_tudo().await?;
        Ok(self.esta_aberto())
    }

    pub async fn abrir_tudo(&self) -> R<()> {
        let (Some(conta), Some(estado)) = (self.conta.get_untracked(), self.bruto.get_untracked()) else { return Ok(()) };
        let dono = self.dono()?;
        self.geracao_abertura.update_value(|g| *g += 1);
        let a = cofre::abrir_tudo(&conta, &estado, &|d| local::codigo_fixado(&dono, d));
        if self.conta.get_untracked().as_deref() != Some(&conta[..]) {
            return Ok(());
        }
        for (d, c) in &a.a_fixar {
            local::fixar_codigo(&dono, d, c);
        }
        let (sem_par, regravar) = (estado.get("pessoa").is_none_or(|p| p.is_null()), a.regravar_par.clone());
        self.aberto.set(a);
        local::persistir();
        local::guardar_sessao(&dono, &conta).await;
        if sem_par && !self.offline.get_untracked() && !self.tentou_par.get_value() {
            let c = *self;
            leptos::task::spawn_local(async move { let _ = c.garantir_par().await; });
        }
        if let Some(r) = regravar.filter(|_| !self.offline.get_untracked()) {
            let c = *self;
            leptos::task::spawn_local(async move {
                if req("PUT", "/cofre/pessoa", &json!({ "chave_publica": r.chave_publica, "chave_privada": r.chave_privada })).await.is_ok() {
                    let _ = c.carregar().await;
                }
            });
        }
        Ok(())
    }

    /// Gera e guarda o par X25519 desta conta (a privada cifrada com a chave da conta).
    async fn garantir_par(&self) -> R<()> {
        let conta = self.conta_aberta()?;
        if self.tentou_par.get_value() {
            return Ok(());
        }
        self.tentou_par.set_value(true);
        let reg = compartilhar::proteger_par(&conta, &self.dono()?, &compartilhar::novo_par_da_pessoa()?)?;
        match req("PUT", "/cofre/pessoa", &json!({ "chave_publica": reg.chave_publica, "chave_privada": reg.chave_privada })).await {
            Ok(_) => {}
            Err(e) if e.status == 409 => {}
            Err(_) => return Ok(()),
        }
        self.carregar().await?;
        self.abrir_tudo().await
    }

    // ------------------------------------------------ criar e abrir

    /// Cria o cofre; devolve o kit de recuperação, que a tela mostra UMA vez.
    pub async fn criar(&self, palavra: &str) -> R<String> {
        if self.bruto.get_untracked().is_none() { self.carregar().await?; }
        ceder().await;
        let (corpo, kit, conta) = cofre::nova_conta(palavra, &self.dono()?)?;
        req("POST", "/cofre/conta", &corpo).await?;
        self.carregar().await?;
        self.conta.set(Some(conta));
        self.salvar_cofre("Geral", None, None, None).await?;
        Ok(kit)
    }

    fn conta_do_estado(&self) -> R<Value> {
        self.bruto.get_untracked().and_then(|b| b.get("conta").filter(|c| !c.is_null()).cloned()).ok_or_else(|| Falha::cod("SEM_COFRE"))
    }

    pub async fn abrir_com_senha(&self, palavra: &str) -> R<()> {
        self.carregar().await?;
        if self.offline.get_untracked() { return Err(Falha::cod("OFFLINE_SEM_SENHA")); }
        let conta = self.conta_do_estado()?;
        ceder().await;
        self.conta.set(Some(cofre::abrir_conta_com_senha(palavra, &conta, &self.dono()?)?));
        self.abrir_tudo().await
    }

    /// Confere a palavra-passe SEM mexer no cofre aberto (apagar item pede a palavra-passe).
    pub async fn conferir_senha(&self, palavra: &str) -> R<()> {
        let conta = self.conta_do_estado()?;
        ceder().await;
        cofre::abrir_conta_com_senha(palavra, &conta, &self.dono()?).map(|_| ()).map_err(Into::into)
    }

    pub async fn abrir_com_kit(&self, kit: &str) -> R<()> {
        self.carregar().await?;
        if self.offline.get_untracked() { return Err(Falha::cod("OFFLINE_SEM_SENHA")); }
        let conta = self.conta_do_estado()?;
        self.conta.set(Some(cofre::abrir_conta_com_kit(kit, &conta, &self.dono()?)?));
        self.abrir_tudo().await
    }

    pub async fn trocar_senha(&self, nova: &str) -> R<()> {
        self.exige_rede()?;
        let conta = self.conta_aberta()?;
        ceder().await;
        req("PUT", "/cofre/conta", &cofre::trocar_senha(nova, &conta, &self.dono()?)?).await?;
        self.carregar().await
    }

    // ------------------------------------------------ digital

    fn candidatas(&self) -> Vec<(Value, (String, Vec<u8>))> {
        let lista = self.digitais_do_estado();
        let daqui = local::digital_local().and_then(|id| lista.iter().find(|d| t(d, "credencial_id") == id).cloned());
        let alvo = daqui.map(|d| vec![d]).unwrap_or(lista);
        alvo.into_iter().filter_map(|d| de_b64(&t(&d, "prf_sal")).ok().map(|sal| (d.clone(), (t(&d, "credencial_id"), sal)))).collect()
    }

    async fn segredo_das_digitais(&self) -> R<(Value, Vec<u8>)> {
        let c = self.candidatas();
        let pares: Vec<(String, Vec<u8>)> = c.iter().map(|(_, p)| p.clone()).collect();
        let (id, seg) = prf::pedir_segredo(&pares).await.map_err(erro_digital)?;
        let todas = self.digitais_do_estado();
        match todas.into_iter().find(|d| t(d, "credencial_id") == id) {
            Some(d) => Ok((d, seg)),
            None => Err(Falha::cod("DIGITAL_NAO_ABRE")),
        }
    }

    pub async fn abrir_com_digital(&self) -> R<()> {
        self.carregar().await?;
        if !self.existe() || !self.tem_digital() { return Err(Falha::cod("SEM_DIGITAL")); }
        let (d, seg) = self.segredo_das_digitais().await?;
        self.abrir_com_par(d, &seg).await
    }

    /// Abre com o segredo PRF que a biometria do login master já entregou (sem pedir a digital outra vez). `Ok(false)` se não serve.
    pub async fn abrir_com_segredo(&self, credencial: &str, seg: &[u8]) -> R<bool> {
        if self.esta_aberto() || !self.existe() { return Ok(false); }
        let Some(d) = self.digitais_do_estado().into_iter().find(|d| t(d, "credencial_id") == credencial) else { return Ok(false) };
        self.abrir_com_par(d, seg).await.map(|_| true)
    }

    async fn abrir_com_par(&self, d: Value, seg: &[u8]) -> R<()> {
        match cofre::abrir_conta_com_prf(seg, &d, &self.dono()?) {
            Ok(c) => self.conta.set(Some(c)),
            Err(_) => {
                local::esquecer_digital_local(Some(&t(&d, "credencial_id")));
                return Err(Falha::cod("DIGITAL_NAO_ABRE"));
            }
        }
        local::lembrar_digital_local(&t(&d, "credencial_id"));
        self.abrir_tudo().await?;
        let _ = req("POST", &format!("/cofre/digitais/{}/uso", t(&d, "id")), &json!({})).await;
        Ok(())
    }

    /// Prova que quem está na frente da tela é a pessoa, sem mexer no cofre aberto.
    pub async fn provar_presenca_com_digital(&self) -> R<()> {
        if !self.esta_aberto() || !self.tem_digital() { return Err(Falha::cod("SEM_DIGITAL")); }
        let (d, seg) = self.segredo_das_digitais().await?;
        cofre::abrir_conta_com_prf(&seg, &d, &self.dono()?).map(|_| ()).map_err(|_| Falha::cod("DIGITAL_NAO_ABRE"))
    }

    /// Cadastra a digital deste aparelho (só com o cofre aberto): dois toques, criar a passkey e LER a digital.
    pub async fn ativar_digital(&self, nome: &str) -> R<()> {
        self.exige_rede()?;
        self.conta_aberta()?;
        let sal = cripto::aleatorio(32)?;
        // No painel do master a passkey nasce já cadastrada como digital do master: a mesma biometria entra e abre o cofre.
        let id = if self.painel.get_value() {
            match self.criar_digital_do_master(nome, &sal).await {
                Err(e) if e.status == 401 || e.status == 403 => prf::criar_digital(&self.dono()?, nome, &sal).await.map_err(erro_digital)?,
                outro => outro?,
            }
        } else {
            prf::criar_digital(&self.dono()?, nome, &sal).await.map_err(erro_digital)?
        };
        let nome: String = nome.trim().chars().take(120).collect();
        self.digital_pendente.set(Some((id, sal, if nome.is_empty() { "Aparelho".into() } else { nome })));
        self.concluir_digital().await
    }

    /// Cria a passkey pelo registro do master (PRF junto) e a cadastra como digital do master; devolve o id da credencial.
    async fn criar_digital_do_master(&self, nome: &str, sal: &[u8]) -> R<String> {
        let o = req("POST", "/admin/master-passkeys/registro/opcoes", &json!({})).await?;
        let resposta = crate::webauthn::criar_prf(o.get("opcoes").unwrap_or(&Value::Null), Some(sal)).await.map_err(|e| erro_digital(prf::ErroDigital::from(e)))?;
        let id = resposta.get("id").and_then(|i| i.as_str()).unwrap_or_default().to_string();
        let nome: String = nome.trim().chars().take(120).collect();
        req("POST", "/admin/master-passkeys/registro/verificar", &json!({ "challengeToken": o.get("challengeToken"), "resposta": resposta, "nome": if nome.is_empty() { "Aparelho".to_string() } else { nome } })).await?;
        Ok(id)
    }

    pub async fn concluir_digital(&self) -> R<()> {
        let conta = self.conta_aberta()?;
        let (cred, sal, nome) = self.digital_pendente.get_untracked().ok_or_else(|| Falha::cod("SEM_DIGITAL"))?;
        let (id, seg) = prf::pedir_segredo(&[(cred.clone(), sal.clone())]).await.map_err(erro_digital)?;
        if id != cred { return Err(Falha::cod("DIGITAL_NAO_ABRE")); }
        let chave = cripto::chave_do_prf(&seg);
        req("POST", "/cofre/digitais", &json!({
            "id": cripto::novo_id(), "nome": nome, "credencial_id": cred, "prf_sal": b64(&sal),
            "chave_por_digital": cripto::cifrar(&chave, &conta, &cripto::ad_conta_prf(&self.dono()?, &cred))?,
        })).await?;
        local::lembrar_digital_local(&cred);
        self.digital_pendente.set(None);
        self.carregar().await?;
        self.listar_digitais().await
    }

    pub async fn listar_digitais(&self) -> R<()> {
        let v = req("GET", "/cofre/digitais", &Value::Null).await?;
        self.digitais.set(v.as_array().cloned().unwrap_or_default());
        Ok(())
    }

    pub async fn revogar_digital(&self, id: &str) -> R<()> {
        self.exige_rede()?;
        req("DELETE", &format!("/cofre/digitais/{id}"), &Value::Null).await?;
        let cred = self.digitais_do_estado().into_iter().find(|d| t(d, "id") == id).map(|d| t(&d, "credencial_id"));
        local::esquecer_digital_local(Some(cred.as_deref().unwrap_or("-")));
        self.carregar().await?;
        self.listar_digitais().await
    }

    // ------------------------------------------------ trancar

    pub fn trancar(&self) {
        leptos::task::spawn_local(local::apagar_sessao());
        self.digital_pendente.set(None);
        self.conta.set(None);
        self.aberto.set(Aberto::default());
        self.tentou_par.set_value(false);
    }

    // ------------------------------------------------ cofres e itens

    pub fn achar_cofre(&self, id: &str) -> Option<CofreComPapel> {
        self.aberto.with_untracked(|a| {
            a.cofres.iter().find(|c| c.id == id).map(|c| CofreComPapel { cofre: c.clone(), papel: "dono".into(), selo: None })
                .or_else(|| a.compartilhados.iter().find(|c| c.base.id == id).map(|c| CofreComPapel { cofre: c.base.clone(), papel: c.papel.clone(), selo: Some(c.selo.clone()) }))
        })
    }

    async fn recarregar(&self) -> R<()> {
        self.carregar().await?;
        self.abrir_tudo().await
    }

    /// Cria (sem `id`) ou regrava um cofre e devolve o id. `aparencia`: (ícone, cor, imagem — `Some("")` tira a que havia).
    pub async fn salvar_cofre(&self, nome: &str, id: Option<&str>, aparencia: Option<(Option<String>, Option<String>, Option<String>)>, pai: Option<Option<String>>) -> R<String> {
        self.exige_rede()?;
        let conta = self.conta_aberta()?;
        let dono = self.dono()?;
        if id.is_some_and(|i| self.aberto.with_untracked(|a| a.compartilhados.iter().any(|c| c.base.id == i))) {
            return Err(Falha::cod("SO_O_DONO"));
        }
        let existente = id.and_then(|i| self.aberto.with_untracked(|a| a.cofres.iter().find(|c| c.id == i).cloned()));
        let (icone, cor, imagem) = match &aparencia {
            Some((i, c, m)) => (i.clone().or(existente.as_ref().and_then(|e| e.icone.clone())), c.clone().or(existente.as_ref().and_then(|e| e.cor.clone())), match m { Some(m) if m.is_empty() => None, Some(m) => Some(m.clone()), None => existente.as_ref().and_then(|e| e.imagem.clone()) }),
            None => existente.as_ref().map(|e| (e.icone.clone(), e.cor.clone(), e.imagem.clone())).unwrap_or_default(),
        };
        let ordens: Vec<f64> = self.aberto.with_untracked(|a| a.cofres.iter().filter_map(|c| c.ordem).collect());
        let ordem = match &existente { Some(e) => e.ordem, None => ordens.iter().cloned().reduce(f64::max).map(|m| m + 1.0) };
        // `pai`: `None` mantém o que havia; `Some(None)` volta para cofre principal; `Some(Some(id))` põe dentro de outro cofre (um nível só).
        let proprios = self.aberto.with_untracked(|a| a.cofres.clone());
        let pai = match pai { Some(p) => p, None => existente.as_ref().and_then(|e| cofre::pai_efetivo(&proprios, e)).map(String::from) };
        cofre::validar_pai(&proprios, id, pai.as_deref()).map_err(Falha::cod)?;
        let novo = CofreAberto { id: existente.as_ref().map(|e| e.id.clone()).unwrap_or_else(cripto::novo_id), nome: nome.trim().to_string(), chave: match &existente { Some(e) => e.chave.clone(), None => cripto::nova_chave()? }, icone: icone.clone(), cor: cor.clone(), imagem, ordem, geracao: None, pai };
        req("PUT", &format!("/cofre/cofres/{}", novo.id), &json!({ "dados": cofre::cifrar_cofre(&conta, &dono, &novo)? })).await?;
        self.recarregar().await?;
        if let Some(e) = existente.filter(|e| e.nome != novo.nome || e.icone != icone || e.cor != cor) {
            self.atualizar_selos(&e.id).await?;
        }
        Ok(novo.id)
    }

    /// Grava a ordem dos cofres: `ids` na ordem nova, com todos os cofres; só regrava os que mudaram de posição.
    pub async fn reordenar_cofres(&self, ids: &[String]) -> R<()> {
        self.exige_rede()?;
        let conta = self.conta_aberta()?;
        let dono = self.dono()?;
        let atuais = self.aberto.get_untracked().cofres;
        if ids.len() != atuais.len() || ids.iter().any(|i| !atuais.iter().any(|c| &c.id == i)) {
            return Err(Falha::cod("ORDEM_INVALIDA"));
        }
        let mut r = Ok(());
        for (n, id) in ids.iter().enumerate() {
            let Some(c) = atuais.iter().find(|c| &c.id == id) else { continue };
            if c.ordem == Some(n as f64) { continue; }
            let mut novo = c.clone();
            novo.ordem = Some(n as f64);
            if let Err(e) = req("PUT", &format!("/cofre/cofres/{id}"), &json!({ "dados": cofre::cifrar_cofre(&conta, &dono, &novo)? })).await { r = Err(e); break; }
        }
        self.recarregar().await?;
        r.map(|_| ())
    }

    /// Sobe (`delta` = -1) ou desce (+1) um cofre entre os irmãos dele (principais entre si, ou os sub-cofres do mesmo pai) e grava a lista inteira.
    pub async fn mover_cofre(&self, id: &str, delta: i32) -> R<()> {
        let ids: Vec<String> = self.aberto.with_untracked(|a| {
            let meu_pai = a.cofres.iter().find(|x| x.id == id).and_then(|x| cofre::pai_efetivo(&a.cofres, x));
            let sib: Vec<&str> = a.cofres.iter().filter(|x| cofre::pai_efetivo(&a.cofres, x) == meu_pai).map(|x| x.id.as_str()).collect();
            let mut todos: Vec<String> = a.cofres.iter().map(|x| x.id.clone()).collect();
            let Some(p) = sib.iter().position(|x| *x == id) else { return vec![] };
            let q = p as i32 + delta;
            if q < 0 || q >= sib.len() as i32 { return vec![]; }
            let (Some(i), Some(j)) = (todos.iter().position(|x| x == sib[p]), todos.iter().position(|x| x == sib[q as usize])) else { return vec![] };
            todos.swap(i, j);
            todos
        });
        if ids.is_empty() { return Ok(()); }
        self.reordenar_cofres(&ids).await
    }

    pub async fn apagar_cofre(&self, id: &str) -> R<()> {
        self.exige_rede()?;
        if self.aberto.with_untracked(|a| a.compartilhados.iter().any(|c| c.base.id == id)) { return Err(Falha::cod("SO_O_DONO")); }
        // Os sub-cofres de um cofre apagado sobem para a raiz (só o registro cifrado deles muda; os itens ficam onde estão).
        let conta = self.conta_aberta()?;
        let dono = self.dono()?;
        let filhos: Vec<CofreAberto> = self.aberto.with_untracked(|a| a.cofres.iter().filter(|c| c.pai.as_deref() == Some(id)).cloned().collect());
        for mut f in filhos {
            f.pai = None;
            req("PUT", &format!("/cofre/cofres/{}", f.id), &json!({ "dados": cofre::cifrar_cofre(&conta, &dono, &f)? })).await?;
        }
        req("DELETE", &format!("/cofre/cofres/{id}"), &Value::Null).await?;
        self.recarregar().await
    }

    /// Cria (sem `id`) ou regrava um item. `anexos` (db/026): ids dos arquivos que o item cita; `None` = não mexe nos anexos.
    pub async fn salvar_item(&self, cofre_id: &str, dados: &Value, id: Option<&str>, anexos: Option<Vec<String>>) -> R<String> {
        self.exige_rede()?;
        let c = self.achar_cofre(cofre_id).ok_or_else(|| Falha::cod("COFRE_NAO_ENCONTRADO"))?;
        if c.papel == "leitura" { return Err(Falha::cod("SOMENTE_LEITURA")); }
        let item_id = id.map(String::from).unwrap_or_else(cripto::novo_id);
        let origem = id.and_then(|i| self.aberto.with_untracked(|a| a.itens.iter().find(|x| x.id == i).map(|x| x.cofre_id.clone()))).filter(|o| o != cofre_id).and_then(|o| self.achar_cofre(&o));
        if origem.as_ref().is_some_and(|o| o.papel == "leitura") { return Err(Falha::cod("SOMENTE_LEITURA")); }
        let mut corpo = Map::new();
        corpo.insert("cofre_id".into(), json!(cofre_id));
        corpo.insert("dados".into(), json!(cofre::cifrar_item(&c.cofre.chave, cofre_id, &item_id, dados)?));
        if let Some(a) = anexos { corpo.insert("anexos".into(), json!(a)); }
        if c.papel == "escrita" { if let Some(s) = &c.selo { corpo.insert("selo".into(), json!(s)); } }
        if let Some(g) = c.cofre.geracao { corpo.insert("geracao".into(), json!(g)); }
        if let Some(o) = &origem {
            if o.papel == "escrita" { if let Some(s) = &o.selo { corpo.insert("origem_selo".into(), json!(s)); } }
            if let Some(g) = o.cofre.geracao { corpo.insert("origem_geracao".into(), json!(g)); }
        }
        if let Err(e) = req("PUT", &format!("/cofre/itens/{item_id}"), &Value::Object(corpo)).await {
            return Err(self.apos_chave_girada(e).await);
        }
        self.recarregar().await?;
        Ok(item_id)
    }

    /// 409 `CHAVE_GIRADA`: o dono girou a chave; baixa o estado novo e avisa.
    async fn apos_chave_girada(&self, e: Falha) -> Falha {
        if e.status == 409 && e.codigo == "CHAVE_GIRADA" {
            let _ = self.sincronizar().await;
            return Falha::cod("CHAVE_GIRADA");
        }
        e
    }

    pub async fn apagar_item(&self, id: &str) -> R<()> {
        self.exige_rede()?;
        let item = self.aberto.with_untracked(|a| a.itens.iter().find(|i| i.id == id).cloned());
        if let Some(i) = &item {
            if self.achar_cofre(&i.cofre_id).is_some_and(|c| c.papel == "leitura") { return Err(Falha::cod("SOMENTE_LEITURA")); }
            if let Some(e) = i.dados.get("entrada").filter(|e| e.is_object()) {
                if let Err(x) = req("DELETE", &format!("/cofre/entradas/{}", t(e, "id")), &Value::Null).await { if x.status != 404 { return Err(x); } }
            }
        }
        req("DELETE", &format!("/cofre/itens/{id}"), &Value::Null).await?;
        self.recarregar().await
    }

    // ------------------------------------------------ máquinas do CLI aprovadas pelo navegador (db/017)

    /// Busca o pedido que o `hub-pass login` deixou e CONFERE o código com a chave pública entregue (`PEDIDO_ADULTERADO`).
    pub async fn buscar_pedido_de_aparelho(&self, digitado: &str) -> R<Value> {
        let codigo = pareamento::limpar_codigo(digitado);
        let p = req("GET", &format!("/cofre/aparelhos/pedidos/{codigo}"), &Value::Null).await?;
        if pareamento::codigo_do_pedido(&t(&p, "id"), &t(&p, "chave_publica")) != codigo { return Err(Falha::cod("PEDIDO_ADULTERADO")); }
        Ok(p)
    }

    fn acesso_para(&self, aparelho_id: &str, chave_publica: &str, cofre_ids: Option<&[String]>) -> R<Value> {
        let conta = self.conta_aberta()?;
        let ad = pareamento::ad_selo(&self.dono()?, aparelho_id);
        match cofre_ids {
            None => Ok(json!({ "selo": pareamento::selar(chave_publica, &Conteudo::Conta { chave: b64(&conta) }, &ad)?, "cofres": null })),
            Some(ids) => {
                let mut escolhidos = vec![];
                for id in ids {
                    let c = self.aberto.with_untracked(|a| a.cofres.iter().find(|c| &c.id == id).cloned()).ok_or_else(|| Falha::cod("COFRE_NAO_ENCONTRADO"))?;
                    escolhidos.push(pareamento::CofreSelado { id: c.id, nome: c.nome, chave: b64(&c.chave) });
                }
                Ok(json!({ "selo": pareamento::selar(chave_publica, &Conteudo::Cofres { cofres: escolhidos }, &ad)?, "cofres": ids }))
            }
        }
    }

    pub async fn aprovar_aparelho(&self, pedido: &Value, cofre_ids: Option<&[String]>) -> R<()> {
        self.exige_rede()?;
        let conta = self.conta_aberta()?;
        let (id, pubk) = (t(pedido, "id"), t(pedido, "chave_publica"));
        let mut acesso = self.acesso_para(&id, &pubk, cofre_ids)?;
        acesso["prova"] = json!(pareamento::prova_do_aparelho(&conta, &self.dono()?, &id, &pubk));
        req("POST", &format!("/cofre/aparelhos/pedidos/{id}/aprovar"), &acesso).await.map(|_| ())
    }

    pub async fn alterar_acesso_do_aparelho(&self, aparelho: &Value, cofre_ids: Option<&[String]>) -> R<()> {
        let conta = self.conta_aberta()?;
        let (id, pubk) = (t(aparelho, "id"), t(aparelho, "chave_publica"));
        if pubk.is_empty() { return Err(Falha::cod("APARELHO_ANTIGO")); }
        if t(aparelho, "prova") != pareamento::prova_do_aparelho(&conta, &self.dono()?, &id, &pubk) { return Err(Falha::cod("APARELHO_ADULTERADO")); }
        req("PUT", &format!("/cofre/aparelhos/{id}/acesso"), &self.acesso_para(&id, &pubk, cofre_ids)?).await.map(|_| ())
    }

    // ------------------------------------------------ cofre compartilhado (db/022)

    fn par(&self) -> R<Par> {
        self.aberto.with_untracked(|a| a.par.clone()).ok_or_else(|| Falha::cod("SEM_PAR"))
    }

    pub fn membros_de(&self, cofre_id: &str) -> Vec<Value> {
        self.bruto.with_untracked(|b| b.as_ref().and_then(|b| b.get("membros")).and_then(|m| m.as_array()).map(|m| m.iter().filter(|x| t(x, "cofre_id") == cofre_id).cloned().collect()).unwrap_or_default())
    }

    pub fn meu_codigo(&self) -> Option<String> {
        self.aberto.with(|a| a.par.as_ref().map(|p| compartilhar::codigo_da_chave(&p.publica)))
    }

    pub fn pode_compartilhar(&self) -> bool {
        self.aberto.with(|a| a.par.is_some()) && !self.offline.get()
    }

    /// Procura a conta pelo e-mail; devolve (dono, chave pública, código de verificação).
    pub async fn buscar_convidado(&self, email: &str) -> R<(String, String, String)> {
        self.exige_rede()?;
        self.conta_aberta()?;
        let e: String = email.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || "@.-_".contains(c) { c.to_string() } else { format!("%{:02X}", c as u32 & 0xff) }).collect();
        let p = req("GET", &format!("/cofre/pessoas?email={e}"), &Value::Null).await?;
        let (dono, pubk) = (t(&p, "dono"), t(&p, "chave_publica"));
        if dono == self.dono()? { return Err(Falha::cod("SOU_EU")); }
        Ok((dono, pubk.clone(), compartilhar::codigo_da_chave(&pubk)))
    }

    fn pedido_de_selo<'a>(&self, par: &'a Par, dono: &'a str, c: &'a CofreAberto, membro: &'a str, pub_membro: &'a str, chave_b64: &'a str) -> PedidoDeSelo<'a> {
        PedidoDeSelo { par_do_dono: par, dono, membro, publica_do_membro: pub_membro, cofre_id: &c.id, chave: chave_b64, nome: &c.nome, icone: c.icone.as_deref(), cor: c.cor.as_deref() }
    }

    pub async fn convidar(&self, cofre_id: &str, dono_convidado: &str, pub_convidado: &str, papel: &str) -> R<()> {
        self.exige_rede()?;
        let conta = self.conta_aberta()?;
        let c = self.aberto.with_untracked(|a| a.cofres.iter().find(|x| x.id == cofre_id).cloned()).ok_or_else(|| Falha::cod("SO_O_DONO"))?;
        let (par, dono) = (self.par()?, self.dono()?);
        let chave = b64(&c.chave);
        let selo = compartilhar::selar_cofre(&self.pedido_de_selo(&par, &dono, &c, dono_convidado, pub_convidado, &chave))?;
        req("POST", &format!("/cofre/cofres/{cofre_id}/membros"), &json!({
            "membro": dono_convidado, "chave_publica": pub_convidado, "chave_selada": selo, "papel": papel,
            "prova": compartilhar::prova_do_membro(&conta, &dono, cofre_id, dono_convidado, pub_convidado),
        })).await?;
        self.recarregar().await
    }

    pub async fn mudar_papel(&self, cofre_id: &str, membro: &str, novo: &str) -> R<()> {
        self.exige_rede()?;
        if !self.aberto.with_untracked(|a| a.cofres.iter().any(|x| x.id == cofre_id)) { return Err(Falha::cod("SO_O_DONO")); }
        req("PUT", &format!("/cofre/cofres/{cofre_id}/membros/{}", enc(membro)), &json!({ "papel": novo })).await?;
        self.recarregar().await
    }

    /// Gira a chave do cofre (itens recifrados e selo novo para quem fica, numa transação); `remover` tira essa pessoa no mesmo golpe.
    pub async fn girar(&self, cofre_id: &str, remover: Option<&str>) -> R<()> {
        self.exige_rede()?;
        let conta = self.conta_aberta()?;
        self.recarregar().await?;
        if self.offline.get_untracked() { return Err(Falha::cod("OFFLINE")); }
        let c = self.aberto.with_untracked(|a| a.cofres.iter().find(|x| x.id == cofre_id).cloned()).ok_or_else(|| Falha::cod("SO_O_DONO"))?;
        let brutos: Vec<Value> = self.bruto.get_untracked().and_then(|b| b.get("itens").and_then(|i| i.as_array()).cloned()).unwrap_or_default().into_iter().filter(|i| t(i, "cofre_id") == cofre_id).collect();
        if self.aberto.with_untracked(|a| a.itens.iter().filter(|i| i.cofre_id == cofre_id).count()) != brutos.len() { return Err(Falha::cod("ITENS_ILEGIVEIS")); }
        let mut registro = cofre::dados_do_cofre(&c);
        registro.remove("chave");
        let par = self.par()?;
        let dono = self.dono()?;
        let membros = self.membros_de(cofre_id).iter().map(|m| MembroDoGiro { membro: t(m, "membro"), chave_publica: t(m, "chave_publica"), prova: m.get("prova").and_then(|p| p.as_str()).map(String::from) }).collect();
        let (_nova, giro) = compartilhar::preparar_giro(&compartilhar::EntradaDoGiro {
            dono: &dono, par_do_dono: &par, chave_da_conta: &conta, cofre_id, chave_antiga: &c.chave, registro,
            itens: brutos.iter().map(|i| (t(i, "id"), t(i, "dados"), i.get("atualizado_em").map(|a| a.as_str().map(String::from).unwrap_or_else(|| a.to_string())).unwrap_or_default())).collect(),
            membros, remover,
        })?;
        req("POST", &format!("/cofre/cofres/{cofre_id}/girar-chave"), &giro).await?;
        self.recarregar().await
    }

    pub async fn confiar_no_codigo_novo(&self, dono_do_cofre: &str) -> R<()> {
        let novo = self.aberto.with_untracked(|a| a.nao_verificados.iter().find(|x| x.dono == dono_do_cofre && x.motivo == "codigo").and_then(|x| x.codigo_novo.clone()));
        let Some(c) = novo else { return Ok(()) };
        local::fixar_codigo(&self.dono()?, dono_do_cofre, &c);
        self.abrir_tudo().await
    }

    pub async fn sair_do_cofre(&self, cofre_id: &str) -> R<()> {
        self.exige_rede()?;
        if !self.aberto.with_untracked(|a| a.compartilhados.iter().any(|x| x.base.id == cofre_id)) { return Err(Falha::cod("COFRE_NAO_ENCONTRADO")); }
        req("DELETE", &format!("/cofre/cofres/{cofre_id}/membros/eu"), &Value::Null).await?;
        self.recarregar().await
    }

    /// O dono renomeou o cofre (ou mudou ícone/cor): o selo de cada membro leva esse texto, então é refeito.
    pub async fn atualizar_selos(&self, cofre_id: &str) -> R<()> {
        let conta = self.conta_aberta()?;
        let Some(c) = self.aberto.with_untracked(|a| a.cofres.iter().find(|x| x.id == cofre_id).cloned()) else { return Ok(()) };
        let membros = self.membros_de(cofre_id);
        if membros.is_empty() { return Ok(()); }
        let (par, dono) = (self.par()?, self.dono()?);
        let chave = b64(&c.chave);
        let mut falhou = false;
        for m in &membros {
            let (mb, pb) = (t(m, "membro"), t(m, "chave_publica"));
            let r: R<()> = async {
                if t(m, "prova") != compartilhar::prova_do_membro(&conta, &dono, cofre_id, &mb, &pb) { return Err(Falha::cod("MEMBRO_ADULTERADO")); }
                let selo = compartilhar::selar_cofre(&self.pedido_de_selo(&par, &dono, &c, &mb, &pb, &chave))?;
                req("PUT", &format!("/cofre/cofres/{cofre_id}/membros/{}", enc(&mb)), &json!({ "papel": t(m, "papel"), "chave_publica": pb, "chave_selada": selo, "prova": t(m, "prova") })).await.map(|_| ())
            }.await;
            falhou |= r.is_err();
        }
        self.recarregar().await?;
        if falhou { Err(Falha::cod("SELOS_NAO_ATUALIZADOS")) } else { Ok(()) }
    }

    // ------------------------------------------------ entrada pelo cofre (db/016)

    pub fn entradas_do_app(&self, app_id: i64) -> Vec<ItemAberto> {
        self.aberto.with_untracked(|a| a.itens.iter().filter(|i| i.dados.get("entrada").and_then(|e| e.get("app_id")).and_then(|x| x.as_i64()) == Some(app_id)).cloned().collect())
    }

    /// Guarda no cofre a chave de entrada da conta do pedido: gera o par, prova ao hub que tem a privada e grava a privada como item.
    pub async fn guardar_entrada(&self, passe: &str, pedido: &Value, nome: &str) -> R<()> {
        self.conta_aberta()?;
        let conta = pedido.get("conta").filter(|c| c.is_object()).ok_or_else(|| Falha::cod("PASSE_INVALIDO"))?;
        if t(pedido, "acao") != "cadastro" { return Err(Falha::cod("PASSE_INVALIDO")); }
        let app = &pedido["app"];
        let (app_id, usuario_id) = (app["id"].as_i64().unwrap_or(0), conta["id"].as_i64().unwrap_or(0));
        if self.entradas_do_app(app_id).iter().any(|i| i.dados["entrada"]["usuario_id"].as_i64() == Some(usuario_id)) { return Ok(()); }
        if self.aberto.with_untracked(|a| a.cofres.is_empty()) { self.salvar_cofre("Geral", None, None, None).await?; }
        let alvo = self.aberto.with_untracked(|a| a.cofres.first().map(|c| c.id.clone())).ok_or_else(|| Falha::cod("COFRE_NAO_ENCONTRADO"))?;
        let (publica, privada) = compartilhar::nova_chave_de_entrada()?;
        let id = cripto::novo_id();
        let assinatura = compartilhar::assinar_entrada(&privada, &compartilhar::mensagem_da_entrada("cadastro", app_id, usuario_id, &compartilhar::desafio_do_passe(passe)?))?;
        let nome: String = nome.trim().chars().take(120).collect();
        req("POST", "/cofre/entradas", &json!({ "id": id, "passe": passe, "nome": if nome.is_empty() { "Cofre do LoginHUB".into() } else { nome }, "chave_publica": publica, "assinatura": assinatura })).await?;
        let app_nome = t(app, "nome");
        let dados = json!({
            "titulo": format!("{app_nome} · entrada pelo cofre"), "usuario": t(conta, "email"), "senha": "", "url": t(app, "origem"), "totp": "",
            "notas": format!("Chave de entrada do {app_nome}: o botão \"Entrar pelo cofre\" do app abre este cofre e ela assina a entrada. Apagar este item tira a entrada."),
            "entrada": { "id": id, "app_id": app_id, "app_nome": app_nome, "origem": t(app, "origem"), "usuario_id": usuario_id, "conta": t(conta, "email"), "privada": privada },
        });
        if let Err(e) = self.salvar_item(&alvo, &dados, None, None).await {
            let _ = req("DELETE", &format!("/cofre/entradas/{id}"), &Value::Null).await;
            return Err(e);
        }
        Ok(())
    }

    /// Assina a entrada pedida pelo passe com a chave do item: (entrada_id, assinatura).
    pub fn assinar_para_entrar(&self, item: &ItemAberto, passe: &str) -> R<(String, String)> {
        let e = item.dados.get("entrada").filter(|e| e.is_object()).ok_or_else(|| Falha::cod("SEM_ENTRADA"))?;
        let m = compartilhar::mensagem_da_entrada("entrar", e["app_id"].as_i64().unwrap_or(0), e["usuario_id"].as_i64().unwrap_or(0), &compartilhar::desafio_do_passe(passe)?);
        Ok((t(e, "id"), compartilhar::assinar_entrada(&t(e, "privada"), &m)?))
    }
}

fn enc(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.~".contains(c) { c.to_string() } else { c.to_string().bytes().map(|b| format!("%{b:02X}")).collect() }).collect()
}

fn erro_digital(e: ErroDigital) -> Falha {
    match e {
        ErroDigital::Cancelado(d) => Falha { codigo: "DIGITAL_CANCELADA".into(), mensagem: d.unwrap_or_default(), status: 0 },
        ErroDigital::SemPrf => Falha::cod("DIGITAL_SEM_PRF"),
        ErroDigital::SemSuporte(d) => Falha { codigo: "DIGITAL_SEM_SUPORTE".into(), mensagem: d.unwrap_or_default(), status: 0 },
    }
}

#[allow(dead_code)]
fn _usa(_: RegistroPar) {}
