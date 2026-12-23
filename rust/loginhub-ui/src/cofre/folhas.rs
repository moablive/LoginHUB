//! As folhas do cofre: editor de cofre (nome, ícone, cor, imagem, ordem), compartilhar (membros, código de verificação, girar a chave),
//! enviar por link com validade, máquinas do hub-pass aprovadas pelo navegador, digitais e troca da palavra-passe.

use super::estado::{req, Cofre};
use super::pagina::rodar;
use super::util::*;
use crate::{kit::Folha, uteis};
use leptos::{prelude::*, task::spawn_local};
use loginhub_core::{cofre::{self, imagem_do_cofre_valida, ItemAberto}, envio as nucleo_envio, cripto};
use serde_json::{json, Value};

fn ctx() -> Cofre {
    use_context::<Cofre>().expect("Cofre no contexto")
}

fn titulo(s: &'static str) -> Signal<String> {
    Signal::derive(move || s.to_string())
}

// ------------------------------------------------------------------ cofre (nome, aparência, cofre pai, ordem)

/// O quadrado do cofre (prévia grande do editor e da barra): imagem, se houver, ou o emoji do ícone sobre a cor do cofre.
fn quadro_do_cofre(imagem: Option<String>, icone: &str, cor: &str) -> impl IntoView {
    let miolo = match imagem { Some(i) => view! { <img src=i alt="" /> }.into_any(), None => emoji_do_cofre(Some(icone)).into_any() };
    view! { <span class="ed-quadro" style=format!("--c:{}", cor_do_cofre(Some(cor))) aria-hidden="true">{miolo}</span> }
}

/// Editor do cofre: prévia ao vivo, nome, "Dentro de" (cofre pai, um nível), ícone, cor, imagem (arquivo ou URL), ordem entre irmãos e a zona
/// de perigo. `pai_inicial` preenche o "Dentro de" ao criar um sub-cofre a partir do pai.
#[component]
pub fn EditorDeCofre(id: Option<String>, pai_inicial: Option<String>, ao_fechar: Callback<()>, ao_apagado: Callback<()>) -> impl IntoView {
    let c = ctx();
    let (atual, pai_atual, qtd_filhos) = c.aberto.with_untracked(|a| {
        let atual = id.as_ref().and_then(|i| a.cofres.iter().find(|x| &x.id == i).cloned());
        let pai = atual.as_ref().and_then(|x| cofre::pai_efetivo(&a.cofres, x).map(String::from));
        let filhos = id.as_ref().map(|i| a.cofres.iter().filter(|x| cofre::pai_efetivo(&a.cofres, x) == Some(i.as_str())).count()).unwrap_or(0);
        (atual, pai, filhos)
    });
    let nome = RwSignal::new(atual.as_ref().map(|x| x.nome.clone()).unwrap_or_default());
    let icone = RwSignal::new(atual.as_ref().and_then(|x| x.icone.clone()).unwrap_or_else(|| "carteira".into()));
    let cor = RwSignal::new(atual.as_ref().and_then(|x| x.cor.clone()).unwrap_or_else(|| "roxo".into()));
    let imagem = RwSignal::new(atual.as_ref().and_then(|x| x.imagem.clone()));
    let pai = RwSignal::new(pai_atual.or(pai_inicial).unwrap_or_default());
    let url_imagem = RwSignal::new(String::new());
    let tinha_imagem = imagem.get_untracked().is_some();
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let apagar = RwSignal::new(false);
    let novo = id.is_none();
    let (id_salvar, id_apagar, id_ordem) = (id.clone(), id.clone(), id.clone());
    // Cofres onde este pode ficar: os principais (sem pai) que não são ele mesmo; quem já tem sub-cofres não entra em outro.
    let candidatos = move || { let meu = id.clone(); c.aberto.with(|a| a.cofres.iter().filter(|x| cofre::pai_efetivo(&a.cofres, x).is_none() && Some(&x.id) != meu.as_ref()).map(|x| (x.id.clone(), x.nome.clone())).collect::<Vec<_>>()) };
    let nome_do_pai = move |p: &str| c.aberto.with(|a| a.cofres.iter().find(|x| x.id == p).map(|x| x.nome.clone())).unwrap_or_default();
    let salvar = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let n = nome.get_untracked();
        if n.trim().is_empty() { return erro.set(Some("Dê um nome ao cofre.".into())); }
        let img = match imagem.get_untracked() { Some(i) if imagem_do_cofre_valida(&i) => Some(i), Some(_) => return erro.set(Some("A imagem é grande demais para o cofre. Escolha outra.".into())), None => if tinha_imagem { Some(String::new()) } else { None } };
        let id = id_salvar.clone();
        let p = Some(pai.get_untracked()).filter(|p| !p.is_empty());
        rodar(ocupado, erro, "Não foi possível salvar o cofre.", async move {
            c.salvar_cofre(&n, id.as_deref(), Some((Some(icone.get_untracked()), Some(cor.get_untracked()), img)), Some(p)).await?;
            ao_fechar.run(());
            Ok(())
        });
    };
    let apagar_ok = move |_| {
        let Some(id) = id_apagar.clone() else { return };
        rodar(ocupado, erro, "Não foi possível apagar o cofre.", async move { c.apagar_cofre(&id).await?; ao_apagado.run(()); ao_fechar.run(()); Ok(()) });
    };
    // Ordem entre irmãos (principais entre si, ou os sub-cofres do mesmo pai); a gravação leva a lista inteira.
    let irmaos = Callback::new(move |_: ()| -> Vec<(String, String)> {
        let Some(meu) = id_ordem.clone() else { return vec![] };
        c.aberto.with(|a| {
            let meu_pai = a.cofres.iter().find(|x| x.id == meu).and_then(|x| cofre::pai_efetivo(&a.cofres, x));
            a.cofres.iter().filter(|x| cofre::pai_efetivo(&a.cofres, x) == meu_pai).map(|x| (x.id.clone(), x.nome.clone())).collect()
        })
    });
    let mover = move |id: String, delta: i32| {
        let sib: Vec<String> = irmaos.run(()).into_iter().map(|x| x.0).collect();
        let Some(p) = sib.iter().position(|x| *x == id) else { return };
        let q = p as i32 + delta;
        if q < 0 || q >= sib.len() as i32 { return; }
        let mut ids: Vec<String> = c.aberto.with_untracked(|a| a.cofres.iter().map(|x| x.id.clone()).collect());
        let (i, j) = (ids.iter().position(|x| *x == sib[p]), ids.iter().position(|x| *x == sib[q as usize]));
        let (Some(i), Some(j)) = (i, j) else { return };
        ids.swap(i, j);
        rodar(ocupado, erro, "Não foi possível reordenar.", async move { c.reordenar_cofres(&ids).await });
    };
    let titulo_folha = Signal::derive(move || if novo { if pai.get().is_empty() { "Novo cofre".to_string() } else { "Novo sub-cofre".to_string() } } else { "Editar o cofre".to_string() });
    view! {
        <Folha titulo=titulo_folha ao_fechar=ao_fechar>
            <form class="ed-cofre" on:submit=salvar>
                <div class="ed-topo">
                    {move || quadro_do_cofre(imagem.get(), &icone.get(), &cor.get())}
                    <div class="ed-topo-txt">
                        <p class="ed-nome-previa" id="cf-previa-nome">{move || { let n = nome.get(); if n.trim().is_empty() { "Sem nome".to_string() } else { n } }}</p>
                        <p class="peq" id="cf-previa-pai">{move || { let p = pai.get(); if p.is_empty() { "Cofre principal".to_string() } else { format!("Sub-cofre de {}", nome_do_pai(&p)) } }}</p>
                    </div>
                </div>
                <label for="cf-nome">"Nome"</label>
                <input id="cf-nome" autocomplete="off" placeholder="Ex.: Sul Alimentos" prop:value=move || nome.get() on:input=move |ev| nome.set(event_target_value(&ev)) />
                <label for="cf-pai">"Dentro de"</label>
                <select id="cf-pai" disabled={qtd_filhos > 0} prop:value=move || pai.get() on:change=move |ev| pai.set(event_target_value(&ev))>
                    <option value="" selected=move || pai.get().is_empty()>"Nenhum (cofre principal)"</option>
                    {move || candidatos().into_iter().map(|(i, n)| { let i2 = i.clone(); view! { <option value=i selected=move || pai.get() == i2>{n}</option> } }).collect_view()}
                </select>
                <p class="peq ed-dica">{if qtd_filhos > 0 { format!("Este cofre tem {qtd_filhos} sub-cofre(s), então fica no nível principal. Há só um nível de sub-cofres.") } else { "Escolha um cofre para este ficar dentro dele, como um sub-cofre (ex.: NETWORK dentro de Sul Alimentos).".to_string() }}</p>
                <fieldset class="ed-bloco"><legend>"Ícone"</legend>
                    <div class="ed-grade ed-icones" role="group" aria-label="Ícone do cofre">{ICONES.iter().map(|(i, n, e)| { let i = *i; view! { <button type="button" class="ed-ico" aria-pressed=move || (icone.get() == i).to_string() aria-label=*n title=*n on:click=move |_| icone.set(i.to_string())>{*e}</button> } }).collect_view()}</div>
                </fieldset>
                <fieldset class="ed-bloco"><legend>"Cor"</legend>
                    <div class="ed-grade ed-cores" role="group" aria-label="Cor do cofre">{CORES.iter().map(|(i, n, h)| { let i = *i; view! { <button type="button" class="ed-cor" aria-pressed=move || (cor.get() == i).to_string() aria-label=*n title=*n style=format!("--c:{h}") on:click=move |_| cor.set(i.to_string())></button> } }).collect_view()}</div>
                </fieldset>
                <fieldset class="ed-bloco"><legend>"Imagem no lugar do ícone (opcional)"</legend>
                    <div class="ed-imagem">
                        <input id="cf-arquivo" type="file" accept="image/png,image/jpeg,image/webp" aria-label="Enviar uma imagem" on:change=move |ev| { let input: web_sys::HtmlInputElement = event_target(&ev); crate::kit::quadrado(input, move |r| match r { Ok(u) => { imagem.set(Some(u)); erro.set(None) } Err(m) => erro.set(Some(m)) }); } />
                        <Show when=move || imagem.get().is_some()><button type="button" class="mini sec" id="cf-tirar-imagem" on:click=move |_| imagem.set(None)>"Tirar imagem"</button></Show>
                    </div>
                    <label for="cf-url-imagem">"…ou o endereço de uma imagem (URL)"</label>
                    <div class="linha-form">
                        <input id="cf-url-imagem" type="url" placeholder="https://exemplo.com/logo.png" prop:value=move || url_imagem.get() on:input=move |ev| url_imagem.set(event_target_value(&ev)) />
                        <button type="button" class="mini sec" id="cf-usar-url" on:click=move |_| crate::kit::quadrado_da_url(&url_imagem.get_untracked(), move |r| match r { Ok(u) => { imagem.set(Some(u)); erro.set(None); url_imagem.set(String::new()) } Err(m) => erro.set(Some(m)) })>"Usar"</button>
                    </div>
                    <p class="peq">"A imagem é baixada aqui no navegador, reduzida e guardada cifrada no cofre — o endereço não é guardado."</p>
                </fieldset>
                {(!novo).then(|| view! {
                    <details class="ed-ordem" id="cf-ordem">
                        <summary>"Ordem na lista"</summary>
                        <ul class="cats">{move || irmaos.run(()).into_iter().map(|(i, n)| { let (a, b) = (i.clone(), i.clone()); view! { <li class="cat"><span class="meio">{n}</span>
                            <button type="button" class="mini sec" aria-label="Subir" on:click=move |_| mover(a.clone(), -1)>"▲"</button><button type="button" class="mini sec" aria-label="Descer" on:click=move |_| mover(b.clone(), 1)>"▼"</button></li> } }).collect_view()}</ul>
                    </details>
                    <div class="ed-perigo">
                        <Show when=move || !apagar.get() fallback=move || view! { <p class="aviso">{if qtd_filhos > 0 { format!("Apagar o cofre apaga todos os itens dele. Os {qtd_filhos} sub-cofre(s) dele não são apagados: voltam para a lista principal. Não dá para desfazer.") } else { "Apagar o cofre apaga todos os itens dele. Não dá para desfazer.".to_string() }}</p><button type="button" class="perigo" id="cf-apagar-ok" disabled=move || ocupado.get() on:click=apagar_ok.clone()>"Apagar de vez"</button> }>
                            <button type="button" class="sec perigo-txt" id="cf-apagar" on:click=move |_| apagar.set(true)>"Apagar este cofre"</button>
                        </Show>
                    </div>
                })}
                <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
                <div class="ed-rodape">
                    <button type="button" class="sec" id="cf-cancelar" on:click=move |_| ao_fechar.run(())>"Cancelar"</button>
                    <button type="submit" id="cf-salvar" disabled=move || ocupado.get()>"Salvar"</button>
                </div>
            </form>
        </Folha>
    }
}

// ------------------------------------------------------------------ compartilhar

#[component]
pub fn Compartilhar(cofre_id: String, ao_fechar: Callback<()>) -> impl IntoView {
    let c = ctx();
    let proprio = c.aberto.with_untracked(|a| a.cofres.iter().any(|x| x.id == cofre_id));
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let email = RwSignal::new(String::new());
    let convidado = RwSignal::new(None::<(String, String, String)>);
    let confere = RwSignal::new(false);
    let papel = RwSignal::new("leitura".to_string());
    let girar_confirma = RwSignal::new(false);
    let id = StoredValue::new(cofre_id.clone());
    let membros = move || { id.with_value(|i| c.bruto.track()).clone(); c.membros_de(&id.get_value()) };
    let buscar = move |_| rodar(ocupado, erro, "Não encontrei uma conta com cofre para esse e-mail.", async move {
        convidado.set(Some(c.buscar_convidado(&email.get_untracked()).await?));
        confere.set(false);
        Ok(())
    });
    let convidar = move |_| {
        let Some((d, p, _)) = convidado.get_untracked() else { return };
        rodar(ocupado, erro, "Não foi possível convidar.", async move { c.convidar(&id.get_value(), &d, &p, &papel.get_untracked()).await?; convidado.set(None); email.set(String::new()); Ok(()) });
    };
    view! {
        <Folha titulo=Signal::derive(move || if proprio { "Compartilhar o cofre".to_string() } else { "Sobre este cofre".to_string() }) ao_fechar=ao_fechar>
            {if proprio { view! {
                <Show when=move || c.pode_compartilhar() fallback=|| view! { <p class="aviso">"Esta conta ainda não tem as chaves de compartilhamento (ou está sem internet). Sincronize o cofre e tente de novo."</p> }>
                    <p class="sub texto-quebra">"O seu código de verificação (quem convida você confere com este):"</p>
                    <p class="mono grande" id="meu-codigo">{move || c.meu_codigo().unwrap_or_default()}</p>
                    <h3>"Quem tem este cofre"</h3>
                    <div class="lista" id="membros">
                        <Show when=move || membros().is_empty()><p class="sub" style="padding:12px">"Só você."</p></Show>
                        {move || membros().into_iter().map(|m| { let mb = t(&m, "membro"); let (mb2, mb3) = (mb.clone(), mb.clone()); let pp = t(&m, "papel"); view! {
                            <div class="linha"><div class="meio"><p>{{ let n = t(&m, "nome"); if n.is_empty() { mb.clone() } else { n } }}</p><p class="peq">{pp.clone()}</p></div>
                                <select on:change=move |ev| { let (v, mb) = (event_target_value(&ev), mb2.clone()); rodar(ocupado, erro, "Não foi possível mudar o papel.", async move { c.mudar_papel(&id.get_value(), &mb, &v).await }); }>
                                    <option value="leitura" selected={pp == "leitura"}>"leitura"</option><option value="escrita" selected={pp == "escrita"}>"escrita"</option></select>
                                <button type="button" class="mini perigo-txt" on:click=move |_| { let mb = mb3.clone(); rodar(ocupado, erro, "Não foi possível remover.", async move { c.girar(&id.get_value(), Some(&mb)).await }); }>"Remover"</button></div> } }).collect_view()}
                    </div>
                    <h3>"Convidar"</h3>
                    <label for="cp-email">"E-mail da conta (que já tem cofre)"</label>
                    <div class="linha-form"><input id="cp-email" type="email" autocapitalize="none" prop:value=move || email.get() on:input=move |ev| { email.set(event_target_value(&ev)); convidado.set(None); } /><button type="button" class="mini" id="cp-buscar" disabled=move || ocupado.get() on:click=buscar>"Buscar"</button></div>
                    {move || convidado.get().map(|(_, _, cod)| view! {
                        <div class="aviso"><p>"Código dessa conta — confira com a pessoa por OUTRO canal (telefone, pessoalmente) antes de convidar:"</p><p class="mono grande" id="cp-codigo">{cod}</p>
                            <label class="marca"><input type="checkbox" id="cp-confere" prop:checked=move || confere.get() on:change=move |ev| confere.set(event_target_checked(&ev)) /><span>"O código confere."</span></label></div>
                        <label for="cp-papel">"Papel"</label>
                        <select id="cp-papel" on:change=move |ev| papel.set(event_target_value(&ev))><option value="leitura">"leitura (só vê)"</option><option value="escrita">"escrita (vê e altera)"</option></select>
                        <button type="button" id="cp-convidar" disabled=move || ocupado.get() || !confere.get() on:click=convidar>"Convidar"</button>
                    })}
                    <h3>"Girar a chave"</h3>
                    <p class="peq">"Cria uma chave nova para o cofre e recifra tudo; quem já copiou uma senha antes continua com ela."</p>
                    <Show when=move || girar_confirma.get() fallback=move || view! { <button type="button" class="sec" id="cp-girar" on:click=move |_| girar_confirma.set(true)>"Girar a chave"</button> }>
                        <button type="button" class="perigo" id="cp-girar-ok" disabled=move || ocupado.get() on:click=move |_| { girar_confirma.set(false); rodar(ocupado, erro, "Não foi possível girar a chave.", async move { c.girar(&id.get_value(), None).await }); }>"Confirmar: girar agora"</button>
                    </Show>
                </Show>
            }.into_any() } else {
                let info = c.aberto.with_untracked(|a| a.compartilhados.iter().find(|x| x.base.id == cofre_id).cloned());
                view! { {info.map(|i| view! {
                    <p class="sub texto-quebra">{format!("Cofre de {}. Seu papel: {}.", i.dono_nome.clone().unwrap_or_else(|| "outra conta".into()), i.papel)}</p>
                    <p class="peq">"Código de verificação do dono (fixado na primeira abertura):"</p><p class="mono grande">{i.dono_codigo.clone()}</p>
                    <button type="button" class="perigo" id="cp-sair" disabled=move || ocupado.get() on:click=move |_| { rodar(ocupado, erro, "Não foi possível sair do cofre.", async move { c.sair_do_cofre(&id.get_value()).await?; ao_fechar.run(()); Ok(()) }); }>"Sair deste cofre"</button>
                })} }.into_any()
            }}
            <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
        </Folha>
    }
}

// ------------------------------------------------------------------ enviar por link

const DURACOES: [(&str, &str, &str); 4] = [("30m", "30 min", "vale por 30 minutos"), ("24h", "24 horas", "vale por 24 horas"), ("7d", "7 dias", "vale por 7 dias"), ("unico", "Uma vez", "abre uma única vez (se ninguém abrir, vence em 7 dias)")];

#[component]
pub fn Enviar(item: ItemAberto, ao_fechar: Callback<()>) -> impl IntoView {
    let duracao = RwSignal::new("24h".to_string());
    let link = RwSignal::new(None::<String>);
    let expira = RwSignal::new(None::<String>);
    let envios = RwSignal::new(Vec::<Value>::new());
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let copiado = RwSignal::new(false);
    let item_id = item.id.clone();
    let carregar = { let id = item_id.clone(); Callback::new(move |_: ()| { let id = id.clone(); spawn_local(async move { envios.set(req("GET", &format!("/cofre/envios?item={id}"), &Value::Null).await.ok().and_then(|v| v.get("envios").and_then(|e| e.as_array()).cloned()).unwrap_or_default()); }); }) };
    carregar.run(());
    let d = item.dados.clone();
    let cofre_id = item.cofre_id.clone();
    let titulo_item = item.texto("titulo");
    let gerar = { move |_| {
        let conteudo = nucleo_envio::ConteudoEnvio { v: 1, titulo: t(&d, "titulo"), usuario: t(&d, "usuario"), senha: t(&d, "senha"), url: t(&d, "url"), totp: Some(t(&d, "totp")).filter(|s| !s.is_empty()), icone: Some(t(&d, "icone")).filter(|s| !s.is_empty()) };
        let origem = web_sys::window().and_then(|w| w.location().origin().ok()).unwrap_or_default();
        let (cid, iid) = (cofre_id.clone(), item_id.clone());
        rodar(ocupado, erro, "Não foi possível gerar o link. Tente de novo.", async move {
            let m = nucleo_envio::montar_envio(&conteudo, &origem)?;
            let r = req("POST", "/cofre/envios", &json!({ "id": m.id, "cofre_id": cid, "item_id": iid, "cifra": m.cifra, "duracao": duracao.get_untracked() })).await?;
            link.set(Some(m.link));
            expira.set(r.get("expira_em").and_then(|e| e.as_str()).map(String::from));
            copiado.set(false);
            carregar.run(());
            Ok(())
        });
    } };
    let texto_dur = move || DURACOES.iter().find(|x| x.0 == duracao.get()).map(|x| x.2).unwrap_or("");
    let wa = move || link.get().map(|l| format!("https://wa.me/?text={}", js_sys::encode_uri_component(&format!("Acesso a \"{}\" (link seguro{}):\n{l}", titulo_item.clone(), expira.get().map(|e| format!(", vence em {}", uteis::data_hora(&e))).unwrap_or_default())).as_string().unwrap_or_default()));
    view! {
        <Folha titulo=titulo("Compartilhar senha") subtitulo=item.texto("titulo") ao_fechar=ao_fechar>
            <p class="sub texto-quebra">"Gera um link com usuário, senha, site e o 2FA (ao vivo) deste item. Quem tiver o link vê esses dados, sem conta, até o prazo acabar. O conteúdo é cifrado aqui no seu navegador: o servidor não consegue ler."</p>
            <label>"Validade do link"</label>
            <div class="acoes esq-acoes">{DURACOES.iter().map(|(v, r, _)| { let v = *v; view! { <button type="button" id=format!("dur-{v}") class=move || if duracao.get() == v { "chip ativo" } else { "chip" } on:click=move |_| duracao.set(v.to_string())>{*r}</button> } }).collect_view()}</div>
            <p class="peq">"O link "{texto_dur}"."</p>
            {move || link.get().map(|l| view! {
                <div class="aviso"><b>"Link pronto"</b>
                    <input id="envio-link" readonly prop:value=l.clone() on:focus=move |ev| { let i: web_sys::HtmlInputElement = event_target(&ev); i.select(); } />
                    <div class="acoes esq-acoes"><button type="button" class="mini" id="envio-copiar" on:click=move |_| { let l = l.clone(); copiar_e_limpar(l, move || copiado.set(true)); }>{move || if copiado.get() { "Copiado" } else { "Copiar link" }}</button>
                        {wa().map(|u| view! { <a class="botao pequeno" href=u target="_blank" rel="noopener noreferrer">"WhatsApp"</a> })}
                        {move || expira.get().map(|e| view! { <span class="peq">"vence em "{uteis::data_hora(&e)}</span> })}</div>
                    <p class="peq">"Copie agora: por segurança o link completo não fica guardado em lugar nenhum e não dá para vê-lo de novo."</p></div>
            })}
            <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
            <button type="button" id="envio-gerar" disabled=move || ocupado.get() on:click=gerar>{move || if link.get().is_some() { "Gerar outro link" } else { "Gerar link" }}</button>
            <Show when=move || !envios.get().is_empty()>
                <h3>"Links deste item"</h3>
                <div class="lista" id="envios">{move || envios.get().into_iter().map(|e| { let (id, estado) = (t(&e, "id"), t(&e, "estado")); let ativo = estado == "ativo"; view! {
                    <div class="linha"><div class="meio"><p>{if e.get("uso_unico") == Some(&Value::Bool(true)) { "Visualização única" } else { "Com prazo" }}" "<span class="selo">{match estado.as_str() { "ativo" => "ativo", "aberto" => "já aberto", "expirado" => "vencido", _ => "revogado" }}</span></p>
                        <p class="peq">"criado "{uteis::data_hora(&t(&e, "criado_em"))}" · vence "{uteis::data_hora(&t(&e, "expira_em"))}" · "{uteis::num(&e, "aberturas")}" abertura(s)"</p></div>
                        {ativo.then(|| view! { <button type="button" class="mini perigo-txt" on:click=move |_| { let id = id.clone(); spawn_local(async move { let _ = req("DELETE", &format!("/cofre/envios/{id}"), &Value::Null).await; carregar.run(()); }); }>"Revogar"</button> })}</div> } }).collect_view()}</div>
            </Show>
        </Folha>
    }
}

// ------------------------------------------------------------------ máquinas do hub-pass

#[component]
pub fn Aparelhos(codigo: String, ao_fechar: Callback<()>) -> impl IntoView {
    let c = ctx();
    let lista = RwSignal::new(Vec::<Value>::new());
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let cod = RwSignal::new(codigo);
    let pedido = RwSignal::new(None::<Value>);
    let todos = RwSignal::new(true);
    let escolhidos = RwSignal::new(Vec::<String>::new());
    let alterando = RwSignal::new(None::<Value>);
    let carregar = move || spawn_local(async move { lista.set(req("GET", "/cofre/aparelhos", &Value::Null).await.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default()); });
    carregar();
    let meus_cofres = move || c.aberto.with(|a| a.cofres.iter().map(|x| (x.id.clone(), x.nome.clone())).collect::<Vec<_>>());
    let buscar = move |_| rodar(ocupado, erro, "Não encontrei esse pedido.", async move { pedido.set(Some(c.buscar_pedido_de_aparelho(&cod.get_untracked()).await?)); Ok(()) });
    let seletor = move || view! {
        <label class="marca"><input type="checkbox" id="ap-todos" prop:checked=move || todos.get() on:change=move |ev| todos.set(event_target_checked(&ev)) /><span>"A conta inteira (todos os cofres, inclusive os futuros)"</span></label>
        <Show when=move || !todos.get()>{move || meus_cofres().into_iter().map(|(i, n)| { let (a, b) = (i.clone(), i.clone()); view! { <label class="marca"><input type="checkbox" prop:checked=move || escolhidos.get().contains(&a) on:change=move |ev| { let on = event_target_checked(&ev); let b = b.clone(); escolhidos.update(|l| { l.retain(|x| *x != b); if on { l.push(b); } }); } /><span>{n}</span></label> } }).collect_view()}</Show>
    };
    let aprovar = move |_| {
        let Some(p) = pedido.get_untracked() else { return };
        let ids = escolhidos.get_untracked();
        let t_ = todos.get_untracked();
        rodar(ocupado, erro, "Não foi possível aprovar.", async move { c.aprovar_aparelho(&p, if t_ { None } else { Some(&ids) }).await?; pedido.set(None); cod.set(String::new()); carregar(); Ok(()) });
    };
    let salvar_acesso = move |_| {
        let Some(a) = alterando.get_untracked() else { return };
        let ids = escolhidos.get_untracked();
        let t_ = todos.get_untracked();
        rodar(ocupado, erro, "Não foi possível alterar o acesso.", async move { c.alterar_acesso_do_aparelho(&a, if t_ { None } else { Some(&ids) }).await?; alterando.set(None); carregar(); Ok(()) });
    };
    view! {
        <Folha titulo=titulo("Máquinas do hub-pass") ao_fechar=ao_fechar>
            <p class="sub texto-quebra">"Aprove aqui uma máquina que rodou `hub-pass login`: o cofre é aberto neste navegador e só a chave selada para a máquina sai daqui."</p>
            <label for="ap-codigo">"Código que a máquina mostrou"</label>
            <div class="linha-form"><input id="ap-codigo" autocapitalize="characters" prop:value=move || cod.get() on:input=move |ev| cod.set(event_target_value(&ev)) /><button type="button" class="mini" id="ap-buscar" disabled=move || ocupado.get() on:click=buscar>"Buscar"</button></div>
            {move || pedido.get().map(|p| view! {
                <div class="aviso"><p>"Máquina: "<b>{t(&p, "nome")}</b>{{ let ip = t(&p, "ip"); if ip.is_empty() { String::new() } else { format!(" · {ip}") } }}</p>
                    <p class="peq">"Código conferido com a chave pública: "<span class="mono">{pareamento_formatado(&p)}</span></p>{seletor()}
                    <button type="button" id="ap-aprovar" disabled=move || ocupado.get() on:click=aprovar>"Aprovar esta máquina"</button></div> })}
            <h3>"Aprovadas"</h3>
            <div class="lista" id="aparelhos">{move || lista.get().into_iter().map(|a| { let id = t(&a, "id"); let revogado = a.get("revogado") == Some(&Value::Bool(true)); let (a2, id2) = (a.clone(), id.clone()); view! {
                <div class="linha"><div class="meio"><p class=if revogado { "riscado" } else { "" }>{t(&a, "nome")}</p><p class="peq">{match a.get("cofres").and_then(|c| c.as_array()) { Some(l) => format!("{} cofre(s)", l.len()), None => "conta inteira".into() }}" · último uso "{{ let u = t(&a, "ultimo_uso"); if u.is_empty() { "nunca".to_string() } else { uteis::quando(&u, uteis::Formato::Hora) } }}</p></div>
                    {(!revogado && !t(&a, "chave_publica").is_empty()).then(|| view! { <button type="button" class="mini" on:click=move |_| { let ids = a2.get("cofres").and_then(|c| c.as_array()).map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>()); todos.set(ids.is_none()); escolhidos.set(ids.unwrap_or_default()); alterando.set(Some(a2.clone())); }>"Cofres"</button> })}
                    {(!revogado).then(|| view! { <button type="button" class="mini perigo-txt" on:click=move |_| { let id = id2.clone(); spawn_local(async move { let _ = req("DELETE", &format!("/cofre/aparelhos/{id}"), &Value::Null).await; carregar(); }); }>"Revogar"</button> })}</div> } }).collect_view()}</div>
            {move || alterando.get().map(|a| view! { <div class="aviso"><p>"Cofres que "<b>{t(&a, "nome")}</b>" abre:"</p>{seletor()}<button type="button" id="ap-salvar-acesso" disabled=move || ocupado.get() on:click=salvar_acesso>"Salvar o acesso"</button></div> })}
            <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
        </Folha>
    }
}

fn pareamento_formatado(p: &Value) -> String {
    loginhub_core::pareamento::formatar_codigo(&loginhub_core::pareamento::codigo_do_pedido(&t(p, "id"), &t(p, "chave_publica")))
}

// ------------------------------------------------------------------ digitais

#[component]
pub fn Digitais(ao_fechar: Callback<()>) -> impl IntoView {
    let c = ctx();
    let erro = RwSignal::new(None::<String>);
    let aviso = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let nome = RwSignal::new(nome_do_aparelho());
    spawn_local(async move { let _ = c.listar_digitais().await; });
    let ativar = move |_| rodar(ocupado, erro, "Não foi possível cadastrar a digital.", async move {
        aviso.set(None);
        match c.ativar_digital(&nome.get_untracked()).await {
            Ok(()) => { aviso.set(Some("Pronto: da próxima vez, o cofre trancado abre com a digital neste aparelho.".into())); Ok(()) }
            Err(e) if c.digital_pendente.get_untracked().is_some() && e.codigo == "DIGITAL_CANCELADA" => Ok(()),
            Err(e) => Err(e),
        }
    });
    let confirmar = move |_| rodar(ocupado, erro, "A digital não foi lida. Toque em Confirmar a digital de novo.", async move { c.concluir_digital().await?; aviso.set(Some("Pronto: da próxima vez, o cofre trancado abre com a digital neste aparelho.".into())); Ok(()) });
    view! {
        <Folha titulo=titulo("Digitais deste cofre") ao_fechar=ao_fechar>
            <p class="sub texto-quebra">"A digital (ou o Face ID) abre o cofre sem a palavra-passe. O segredo da digital nunca sai do aparelho; o hub só guarda a chave da conta embrulhada por ele."</p>
            <Show when=move || !super::prf::suportada()><p class="aviso">"Este navegador não tem passkey (ou a página não é https)."</p></Show>
            <div class="lista" id="digitais">
                <Show when=move || c.digitais.get().is_empty()><p class="sub" style="padding:12px">"Nenhuma digital ainda."</p></Show>
                {move || c.digitais.get().into_iter().map(|d| { let id = t(&d, "id"); view! {
                    <div class="linha"><div class="meio"><p>{t(&d, "nome")}</p><p class="peq">"criada "{uteis::data_hora(&t(&d, "criado_em"))}" · último uso "{{ let u = t(&d, "ultimo_uso"); if u.is_empty() { "nunca".to_string() } else { uteis::quando(&u, uteis::Formato::Hora) } }}</p></div>
                        <button type="button" class="mini perigo-txt" on:click=move |_| { let id = id.clone(); rodar(ocupado, erro, "Não foi possível tirar a digital.", async move { c.revogar_digital(&id).await }); }>"Tirar"</button></div> } }).collect_view()}
            </div>
            <Show when=move || c.digital_pendente.get().is_some() fallback=move || view! {
                <label for="dg-nome">"Nome deste aparelho"</label>
                <input id="dg-nome" prop:value=move || nome.get() on:input=move |ev| nome.set(event_target_value(&ev)) />
                <button type="button" id="dg-ativar" disabled=move || ocupado.get() || !super::prf::suportada() || c.offline.get() on:click=ativar>"Ativar a digital neste aparelho"</button>
            }>
                <p class="aviso">"A passkey foi criada, mas falta ler a digital uma vez para fechar o cadastro."</p>
                <button type="button" id="dg-confirmar" disabled=move || ocupado.get() on:click=confirmar>"Confirmar a digital"</button>
                <button type="button" class="sec" on:click=move |_| c.digital_pendente.set(None)>"Desistir"</button>
            </Show>
            <Show when=move || aviso.get().is_some()><p class="ok-txt" id="dg-aviso">{move || aviso.get().unwrap_or_default()}</p></Show>
            <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
        </Folha>
    }
}

// ------------------------------------------------------------------ palavra-passe

#[component]
pub fn NovaSenha(ao_fechar: Callback<()>) -> impl IntoView {
    let c = ctx();
    let (atual, nova, rep) = (RwSignal::new(String::new()), RwSignal::new(String::new()), RwSignal::new(String::new()));
    let erro = RwSignal::new(None::<String>);
    let ocupado = RwSignal::new(false);
    let feito = RwSignal::new(false);
    let trocar = move |_| {
        if nova.get_untracked().chars().count() < 12 { return erro.set(Some("Use pelo menos 12 caracteres.".into())); }
        if nova.get_untracked() != rep.get_untracked() { return erro.set(Some("As duas palavras-passe não são iguais.".into())); }
        rodar(ocupado, erro, "Não foi possível trocar a palavra-passe.", async move {
            c.conferir_senha(&atual.get_untracked()).await?;
            c.trocar_senha(&nova.get_untracked()).await?;
            feito.set(true);
            Ok(())
        });
    };
    let _ = cripto::novo_id;
    view! {
        <Folha titulo=titulo("Trocar a palavra-passe") ao_fechar=ao_fechar>
            <label for="ns-atual">"Palavra-passe atual"</label><input id="ns-atual" type="password" autocomplete="current-password" prop:value=move || atual.get() on:input=move |ev| atual.set(event_target_value(&ev)) />
            <label for="ns-nova">"Palavra-passe nova (mínimo 12 caracteres)"</label><input id="ns-nova" type="password" autocomplete="new-password" prop:value=move || nova.get() on:input=move |ev| nova.set(event_target_value(&ev)) />
            <label for="ns-rep">"Repita"</label><input id="ns-rep" type="password" autocomplete="new-password" prop:value=move || rep.get() on:input=move |ev| rep.set(event_target_value(&ev)) />
            <Show when=move || feito.get()><p class="ok-txt" id="ns-ok">"Palavra-passe trocada."</p></Show>
            <Show when=move || erro.get().is_some()><p class="erro" role="alert">{move || erro.get().unwrap_or_default()}</p></Show>
            <button type="button" id="ns-trocar" disabled=move || ocupado.get() on:click=trocar>"Trocar"</button>
        </Folha>
    }
}
