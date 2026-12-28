//! Ícones em SVG inline, desenhados à mão (traço de 1,8 px, cantos arredondados, `currentColor`), no estilo dos aplicativos de cofre.
//! Uso: `{icone("cofre")}`. O nome desconhecido devolve um círculo; o SVG é decorativo (`aria-hidden`), o rótulo vem do texto do botão.

use leptos::prelude::*;

fn caminho(nome: &str) -> &'static str {
    match nome {
        "apps" => "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
        "cofre" => "M5 11h14v9H5zM8 11V8a4 4 0 0 1 8 0v3M12 15v2",
        "seguranca" => "M12 3l8 3v5c0 5-3.4 8.4-8 10-4.6-1.6-8-5-8-10V6zM9 12l2 2 4-4",
        "digital" => "M6 9a6 6 0 0 1 12 0v2M9 20c-1-2-1.2-4-1.2-6a4.2 4.2 0 0 1 8.4 0c0 2 .3 3.5 1.2 5M12 12v3c0 2 .4 3.6 1.2 5M4 12c0 2.5.3 4.5 1 6M20 13c0 2-.2 3.5-.6 5",
        "categorias" => "M3 12V4h8l10 10-8 8zM8 8h.01",
        "sair" => "M10 4H5v16h5M16 8l4 4-4 4M20 12H9",
        "todos" => "M4 7l8-4 8 4-8 4zM4 12l8 4 8-4M4 17l8 4 8-4",
        "estrela" => "M12 3l2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1L3.2 9.5l6.1-.9z",
        "login" => "M14 10a4 4 0 1 0-3.2 3.9L11 15l1 1v2h2v2h3v-3l-4.2-4.2c.1-.3.2-.5.2-.8zM8 8h.01",
        "cartao" => "M3 6h18v12H3zM3 10h18M7 15h4",
        "documento" => "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6",
        "compart" => "M9 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM3 20c0-3.3 2.7-6 6-6s6 2.7 6 6M16 5.2a3 3 0 0 1 0 5.6M18 14.4c2 .8 3 2.800 3 5.600",
        "aparelho" => "M4 5h16v11H4zM2 19h20",
        "config" => "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.800 2.800l-.1-.1a1.700 1.700 0 0 0-1.900-.3 1.700 1.700 0 0 0-1 1.500V21a2 2 0 1 1-4 0v-.1a1.700 1.700 0 0 0-1.100-1.500 1.700 1.700 0 0 0-1.900.3l-.1.1A2 2 0 1 1 4.100 17l.1-.1a1.700 1.700 0 0 0 .3-1.900 1.700 1.700 0 0 0-1.500-1H3a2 2 0 1 1 0-4h.1a1.700 1.700 0 0 0 1.500-1.100 1.700 1.700 0 0 0-.3-1.900l-.1-.1A2 2 0 1 1 7 4.100l.1.1a1.700 1.700 0 0 0 1.900.3h.1a1.700 1.700 0 0 0 1-1.500V3a2 2 0 1 1 4 0v.1a1.700 1.700 0 0 0 1 1.500 1.700 1.700 0 0 0 1.900-.3l.1-.1A2 2 0 1 1 19.900 7l-.1.1a1.700 1.700 0 0 0-.3 1.900v.1a1.700 1.700 0 0 0 1.500 1H21a2 2 0 1 1 0 4h-.1a1.700 1.700 0 0 0-1.500 1z",
        "busca" => "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM21 21l-4.800-4.800",
        "mais" => "M12 5v14M5 12h14",
        "ordenar" => "M8 4v16M4 8l4-4 4 4M16 20V4M12 16l4 4 4-4",
        "copiar" => "M9 9h11v11H9zM5 15V4h11",
        "olho" => "M2 12s3.500-7 10-7 10 7 10 7-3.500 7-10 7S2 12 2 12zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
        "editar" => "M4 20h4L19 9l-4-4L4 16zM13.500 6.500l4 4",
        "lixeira" => "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6",
        "voltar" => "M15 5l-7 7 7 7",
        "seta" => "M9 6l6 6-6 6",
        "menu" => "M4 7h16M4 12h16M4 17h16",
        "sinc" => "M20 11a8 8 0 0 0-14.500-3.500L4 9M4 4v5h5M4 13a8 8 0 0 0 14.500 3.500L20 15M20 20v-5h-5",
        "enviar" => "M10 14l10-10M20 4l-6 16-4-6-6-4z",
        "mover" => "M3 6h7l2 2h9v11H3zM9 14h6M13 11l3 3-3 3",
        "fechar" => "M6 6l12 12M18 6L6 18",
        "link" => "M10 14a4 4 0 0 0 5.700 0l3-3a4 4 0 0 0-5.700-5.700l-1 1M14 10a4 4 0 0 0-5.700 0l-3 3a4 4 0 0 0 5.700 5.700l1-1",
        "usuarios" => "M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM2 21c0-4 3-7 7-7s7 3 7 7M17 3.500a4 4 0 0 1 0 7.500M22 21c0-3-1.500-5.500-4-6.500",
        "vendas" => "M4 20V10M10 20V4M16 20v-7M22 20H2",
        "novo" => "M12 3v18M3 12h18",
        "servidor" => "M4 4h16v6H4zM4 14h16v6H4zM8 7h.01M8 17h.01",
        "pasta" => "M3 6h6l2 2h10v11H3z",
        _ => "M12 12m-8 0a8 8 0 1 0 16 0a8 8 0 1 0-16 0",
    }
}

/// Ícone de 20 px (a classe `ic` ajusta o tamanho pelo CSS).
pub fn icone(nome: &'static str) -> impl IntoView {
    view! {
        <svg class="ic" viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
            <path d=caminho(nome) />
        </svg>
    }
}
