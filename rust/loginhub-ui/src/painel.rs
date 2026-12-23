//! Painel do admin (`/`): os aplicativos do hub agrupados por categoria — busca, ordem, status, exclusão e os atalhos para usuários,
//! vendas, cofre e novo aplicativo. O master vê tudo; o admin de organização vê só as organizações dele.

use crate::{admins::AdminsOrganizacao, api, categorias::Categorias, digital::DigitalMaster, editarapp::EditarApp, sessao};
use leptos::{prelude::*, task::spawn_local};
use leptos_router::{hooks::use_navigate, NavigateOptions};
use serde_json::{json, Value};

/// Apps que vendem assinatura pelo hub (a mesma lista do painel antigo: o app 4, Não Te Esquece).
const APPS_DE_VENDA: [i64; 1] = [4];
/// O logo do app 2 (Sul Alimentos) é branco com contorno e precisa de fundo escuro.
const APPS_FUNDO_ESCURO: [i64; 1] = [2];

#[derive(Clone, PartialEq)]
struct AppLinha {
    id: i64,
    nome: String,
    email: String,
    documento: String,
    logo: Option<String>,
    status: String,
    categoria: Option<i64>,
    usuarios: i64,
    cadastro: String,
    bruto: Value,
}

#[derive(Clone, PartialEq)]
struct Categoria {
    id: i64,
    nome: String,
    admins: i64,
}

fn texto(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

fn ler_app(v: &Value) -> AppLinha {
    AppLinha {
        id: v.get("id").and_then(|i| i.as_i64()).unwrap_or_default(),
        nome: texto(v, "nome"),
        email: texto(v, "email"),
        documento: texto(v, "documento"),
        logo: v.get("logo").and_then(|l| l.as_str()).filter(|l| l.starts_with("data:image/") || l.starts_with("http")).map(str::to_string),
        status: texto(v, "status"),
        categoria: v.get("categoria_id").and_then(|i| i.as_i64()),
        usuarios: v.get("total_usuarios").and_then(|i| i.as_i64()).unwrap_or(0),
        cadastro: texto(v, "data_cadastro"),
        bruto: v.clone(),
    }
}

/// "2026-02-07T22:07…" → "07/02/2026".
fn data_br(iso: &str) -> String {
    match (iso.get(0..4), iso.get(5..7), iso.get(8..10)) {
        (Some(a), Some(m), Some(d)) => format!("{d}/{m}/{a}"),
        _ => "—".into(),
    }
}

#[component]
pub fn Painel() -> impl IntoView {
    let navegar = use_navigate();
    let Some(token) = sessao::ler() else {
        navegar("/login", NavigateOptions { replace: true, ..Default::default() });
        return ().into_any();
    };
    let apps = RwSignal::new(Vec::<AppLinha>::new());
    let categorias = RwSignal::new(Vec::<Categoria>::new());
    let busca = RwSignal::new(String::new());
    let carregando = RwSignal::new(true);
    let master = RwSignal::new(false);
    let quem = RwSignal::new(String::new());
    let erro = RwSignal::new(None::<String>);
    let excluir = RwSignal::new(None::<AppLinha>);
    let editar = RwSignal::new(None::<AppLinha>);
    let ver_categorias = RwSignal::new(false);
    // Admins da organização: `Some(Some(id))` abre presa à organização, `Some(None)` abre sem organização escolhida.
    let admins_de = RwSignal::new(None::<Option<i64>>);
    let ver_digital = RwSignal::new(false);
    let organizacoes = RwSignal::new(Vec::<(i64, String)>::new());
    let meu_email = RwSignal::new(String::new());
    let ocupado = RwSignal::new(false);

    let carregar = {
        let (token, navegar) = (token.clone(), navegar.clone());
        Callback::new(move |_: ()| {
            let (token, navegar) = (token.clone(), navegar.clone());
            spawn_local(async move {
                let (a, c, e) = (api::get("/admin/apps", Some(&token)).await, api::get("/admin/categorias", Some(&token)).await, api::get("/admin/eu", Some(&token)).await);
                match a {
                    Ok((200, Value::Array(l))) => apps.set(l.iter().map(ler_app).collect()),
                    Ok((401 | 403, _)) => {
                        sessao::limpar();
                        return navegar("/login", NavigateOptions { replace: true, ..Default::default() });
                    }
                    Ok((_, d)) => erro.set(Some(api::mensagem(&d, "Não consegui ler os aplicativos."))),
                    Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
                }
                if let Ok((200, Value::Array(l))) = c {
                    categorias.set(l.iter().map(|c| Categoria { id: c.get("id").and_then(|i| i.as_i64()).unwrap_or_default(), nome: texto(c, "nome"), admins: c.get("total_admins").and_then(|i| i.as_i64()).unwrap_or(0) }).collect());
                }
                if let Ok((200, eu)) = e {
                    master.set(eu.get("master") == Some(&Value::Bool(true)));
                    organizacoes.set(eu.get("organizacoes").and_then(|o| o.as_array()).map(|o| o.iter().map(|x| (x.get("id").and_then(|i| i.as_i64()).unwrap_or_default(), texto(x, "nome"))).collect()).unwrap_or_default());
                    meu_email.set(texto(&eu, "email"));
                    let orgs: Vec<String> = eu.get("organizacoes").and_then(|o| o.as_array()).map(|o| o.iter().map(|x| texto(x, "nome")).collect()).unwrap_or_default();
                    quem.set(if master.get_untracked() { String::new() } else { format!("{} · {}", texto(&eu, "nome"), orgs.join(", ")) });
                }
                carregando.set(false);
            });
        })
    };
    carregar.run(());

    let chamar = {
        let token = token.clone();
        move |metodo: &'static str, caminho: String, corpo: Value, depois: Callback<()>| {
            let token = token.clone();
            erro.set(None);
            spawn_local(async move {
                match api::enviar(metodo, &caminho, &corpo, Some(&token)).await {
                    Ok((200..=299, _)) => depois.run(()),
                    Ok((_, d)) => erro.set(Some(api::mensagem(&d, "Não foi possível concluir."))),
                    Err(x) => erro.set(Some(format!("Sem conexão com o servidor ({x})."))),
                }
                ocupado.set(false);
            });
        }
    };
    let alternar = {
        let chamar = chamar.clone();
        Callback::new(move |a: AppLinha| {
            let novo = if a.status == "ativo" { "inativo" } else { "ativo" };
            chamar("PATCH", format!("/admin/apps/{}/status", a.id), json!({ "status": novo }), Callback::new(move |_| apps.update(|l| l.iter_mut().filter(|x| x.id == a.id).for_each(|x| x.status = novo.to_string()))));
        })
    };
    let mover = {
        let chamar = chamar.clone();
        Callback::new(move |(id, direcao): (i64, &'static str)| {
            if ocupado.get_untracked() { return }
            ocupado.set(true);
            chamar("PATCH", format!("/admin/apps/{id}/mover"), json!({ "direcao": direcao }), carregar);
        })
    };
    let confirmar_exclusao = {
        let chamar = chamar.clone();
        Callback::new(move |_: ()| {
            let Some(a) = excluir.get_untracked() else { return };
            ocupado.set(true);
            chamar("DELETE", format!("/admin/apps/{}", a.id), json!({}), Callback::new(move |_| { excluir.set(None); apps.update(|l| l.retain(|x| x.id != a.id)); }));
        })
    };
    let sair = {
        let navegar = navegar.clone();
        move |_| {
            sessao::limpar();
            navegar("/login", NavigateOptions::default());
        }
    };

    let filtrados = Memo::new(move |_| {
        let t = busca.get().to_lowercase();
        apps.get().into_iter().filter(|a| a.nome.to_lowercase().contains(&t) || a.email.to_lowercase().contains(&t) || a.documento.contains(&t)).collect::<Vec<_>>()
    });
    // Grupos na ordem das categorias, "Sem categoria" por último (só o master); categoria vazia aparece, menos durante uma busca.
    let grupos = Memo::new(move |_| {
        let buscando = !busca.get().trim().is_empty();
        let lista = filtrados.get();
        let mut g: Vec<(Option<i64>, String, i64, Vec<AppLinha>)> = vec![];
        for c in categorias.get() {
            let a: Vec<AppLinha> = lista.iter().filter(|x| x.categoria == Some(c.id)).cloned().collect();
            if !a.is_empty() || !buscando { g.push((Some(c.id), c.nome, c.admins, a)); }
        }
        let sem: Vec<AppLinha> = lista.iter().filter(|x| x.categoria.is_none()).cloned().collect();
        if master.get() && (!sem.is_empty() || (!buscando && !categorias.get().is_empty())) { g.push((None, "Sem categoria".into(), 0, sem)); }
        g
    });
    let ativos = move || apps.get().iter().filter(|a| a.status == "ativo").count();

    view! {
        <div class="painel">
            <div class="topo">
                <div><h1>"Aplicativos"</h1>
                    <p class="peq">{move || if quem.get().is_empty() { "LoginHub · gestão centralizada de aplicativos e infraestrutura".to_string() } else { format!("LoginHub · {}", quem.get()) }}</p></div>
                <div class="acoes">
                    <Show when=move || master.get()><button type="button" class="mini sec" id="abrir-categorias" on:click=move |_| ver_categorias.set(true)>"Categorias"</button><a class="botao pequeno" href="/cofre">"Cofre"</a><button type="button" class="mini sec" id="abrir-digital" title="Entrar no painel com a digital (Touch ID, Face ID)" on:click=move |_| ver_digital.set(true)>"Digital do master"</button><a class="botao pequeno" href="/apps/new" id="novo-app">"Novo aplicativo"</a></Show>
                    <Show when=move || !master.get()><a class="botao pequeno" href="/seguranca">"Segurança"</a></Show>
                    <button class="perigo mini" on:click=sair>"Sair"</button>
                </div>
            </div>
            <div class="resumo">
                <div class="tile"><p class="peq">"Ativos"</p><b id="n-ativos">{move || ativos()}</b></div>
                <div class="tile"><p class="peq">"Cadastrados"</p><b id="n-cadastrados">{move || apps.get().len()}</b></div>
            </div>
            <input id="busca" class="busca" placeholder="Buscar por nome, e-mail ou CNPJ" prop:value=move || busca.get() on:input=move |ev| busca.set(event_target_value(&ev)) />
            <Show when=move || erro.get().is_some()><p class="erro">{move || erro.get().unwrap_or_default()}</p></Show>
            <Show when=move || carregando.get()><p class="sub">"Carregando…"</p></Show>
            <Show when=move || !carregando.get() && filtrados.get().is_empty()>
                <p class="sub">{move || if busca.get().trim().is_empty() { "Nenhum aplicativo cadastrado." } else { "Nenhum resultado encontrado." }}</p>
            </Show>
            {move || grupos.get().into_iter().map(|(id, nome, admins, lista)| {
                let total = lista.len();
                let tem_cat = !categorias.get().is_empty();
                view! {
                    <section class="grupo">
                        {tem_cat.then(|| view! { <h2 class="grupo-nome">{nome.clone()}<span class="selo">{total}</span>{id.map(|cid| view! { <button type="button" class="mini sec admins-grupo" data-cat=cid.to_string() title="Admins desta organização: convidar e remover" on:click=move |_| admins_de.set(Some(Some(cid)))>"Admins "<span class="selo">{admins}</span></button> })}</h2> })}
                        {lista.is_empty().then(|| view! { <p class="sub esq">"Nenhum aplicativo nesta categoria."</p> })}
                        {lista.into_iter().enumerate().map(|(i, a)| {
                            let a2 = a.clone();
                            let a3 = a.clone();
                            let aid = a.id;
                            let escuro = APPS_FUNDO_ESCURO.contains(&a.id);
                            let inicial: String = a.nome.chars().take(2).collect::<String>().to_uppercase();
                            let ativo = a.status == "ativo";
                            view! {
                                <div class="linha-app" data-app=a.id.to_string()>
                                    {match a.logo.clone() { Some(l) => view! { <img class=if escuro { "logo-app escuro" } else { "logo-app" } src=l alt=a.nome.clone() /> }.into_any(), None => view! { <div class="logo-app inicial">{inicial}</div> }.into_any() }}
                                    <div class="meio"><b>{a.nome.clone()}</b><p class="peq">{a.email.clone()}</p><p class="peq mono">{crate::kit::mascara_cpf_cnpj(&a.documento)}</p></div>
                                    <span class="selo" title="usuários">{format!("{} usuários", a.usuarios)}</span>
                                    {if master.get() { view! { <button type="button" class=if ativo { "mini ok-bt" } else { "mini" } on:click=move |_| alternar.run(a2.clone())>{if ativo { "ativo" } else { "inativo" }}</button> }.into_any() } else { view! { <span class="selo">{a.status.clone()}</span> }.into_any() }}
                                    <span class="peq">{data_br(&a.cadastro)}</span>
                                    <div class="acoes">
                                        <Show when=move || master.get() && !busca.get().trim().is_empty() == false>
                                            <button type="button" class="mini" disabled=move || i == 0 || ocupado.get() aria-label="Subir" on:click=move |_| mover.run((aid, "cima"))>"↑"</button>
                                            <button type="button" class="mini" disabled=move || i + 1 == total || ocupado.get() aria-label="Descer" on:click=move |_| mover.run((aid, "baixo"))>"↓"</button>
                                        </Show>
                                        <a class="botao pequeno" href=format!("/apps/{}/users", a.id)>"Usuários"</a>
                                        {a.categoria.map(|cid| view! { <button type="button" class="mini sec admins-app" title="Admins da organização do app: convidar, resetar senha e tirar" on:click=move |_| admins_de.set(Some(Some(cid)))>"Admins"</button> })}
                                        {(master.get() && APPS_DE_VENDA.contains(&a.id)).then(|| view! { <a class="botao pequeno" href=format!("/apps/{}/vendas", a.id)>"Vendas"</a> })}
                                        {master.get().then(|| { let a4 = a.clone(); view! { <button type="button" class="mini sec" aria-label="Editar" on:click=move |_| editar.set(Some(a4.clone()))>"Editar"</button> } })}
                                        {master.get().then(|| view! { <button type="button" class="mini perigo" aria-label="Excluir" on:click=move |_| excluir.set(Some(a3.clone()))>"Excluir"</button> })}
                                    </div>
                                </div>
                            }
                        }).collect_view()}
                    </section>
                }
            }).collect_view()}
            {
                let token = token.clone();
                move || editar.get().map(|a| {
                    let cats: Vec<(i64, String)> = categorias.get().into_iter().map(|c| (c.id, c.nome)).collect();
                    view! { <EditarApp token=token.clone() app=a.bruto categorias=cats ao_fechar=Callback::new(move |_| editar.set(None)) ao_salvar=Callback::new(move |_| { editar.set(None); carregar.run(()); }) /> }
                })
            }
            {
                let token = token.clone();
                move || ver_categorias.get().then(|| view! { <Categorias token=token.clone() ao_fechar=Callback::new(move |_| { ver_categorias.set(false); carregar.run(()); }) /> })
            }
            {
                let token = token.clone();
                move || admins_de.get().map(|inicial| view! { <AdminsOrganizacao token=token.clone() organizacoes=organizacoes.get_untracked() inicial=inicial meu_email=meu_email.get_untracked() ao_fechar=Callback::new(move |_| { admins_de.set(None); carregar.run(()); }) /> })
            }
            {
                let token = token.clone();
                move || ver_digital.get().then(|| view! { <DigitalMaster token=token.clone() ao_fechar=Callback::new(move |_| ver_digital.set(false)) /> })
            }
            <Show when=move || excluir.get().is_some()>
                <div class="veu"><div class="cartao">
                    <h2>"Excluir aplicativo?"</h2>
                    <p class="sub">{move || format!("“{}” e todos os dados dele serão apagados. Isso não pode ser desfeito.", excluir.get().map(|a| a.nome).unwrap_or_default())}</p>
                    <button type="button" class="perigo" id="confirmar-exclusao" disabled=move || ocupado.get() on:click=move |_| confirmar_exclusao.run(())>"Excluir"</button>
                    <button type="button" class="sec" on:click=move |_| excluir.set(None)>"Cancelar"</button>
                </div></div>
            </Show>
        </div>
    }
    .into_any()
}
