//! `/enrolar-2fa?token=<passe>&retorno=<url>`: tela de enrolamento compartilhada por todos os apps do hub. O passe vale 10 minutos.

use crate::autenticador::Autenticador;
use leptos::prelude::*;
use leptos_router::hooks::use_query_map;

/// Só http(s): `javascript:` no `retorno` viraria XSS no botão de voltar.
fn retorno_seguro(r: Option<String>) -> Option<String> {
    r.filter(|u| {
        let m = u.to_ascii_lowercase();
        m.starts_with("http://") || m.starts_with("https://")
    })
}

#[component]
pub fn Enrolar() -> impl IntoView {
    let consulta = use_query_map();
    let token = consulta.read_untracked().get("token");
    let retorno = retorno_seguro(consulta.read_untracked().get("retorno"));
    view! {
        <div class="centro"><div class="cartao">
            {match token {
                None => view! {
                    <h1>"Link inválido"</h1>
                    <p class="sub">"Este endereço precisa do passe de enrolamento que o seu aplicativo emite ao fazer login. Volte ao app e entre de novo para gerar um novo — ele vale 10 minutos."</p>
                }.into_any(),
                Some(t) => view! {
                    <h1>"Configure a verificação em duas etapas"</h1>
                    <p class="sub">"Esta conta exige um segundo fator. Tenha o celular à mão com o Google Authenticator instalado."</p>
                    <Autenticador token=t />
                    {retorno.map(|r| view! {
                        <div class="rodape">
                            <a class="botao" href=r>"Voltar para o aplicativo"</a>
                            <p class="sub">"Lá você entra com a senha nova e o código do autenticador. Se o código acabou de ser usado, espere o próximo (30s)."</p>
                        </div>
                    })}
                }.into_any(),
            }}
        </div></div>
    }
}
