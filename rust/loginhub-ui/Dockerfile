# Tela do LoginHUB em Rust (Leptos → WebAssembly): compila com o Trunk e serve os arquivos estáticos por nginx.
# Contexto: a pasta rust/. O proxy de /api segue o mesmo desenho da tela atual (apps/ui/nginx.conf).
# syntax=docker/dockerfile:1.7
FROM rust:1-bookworm AS construtor
RUN rustup target add wasm32-unknown-unknown \
 && curl -fsSL https://github.com/trunk-rs/trunk/releases/download/v0.21.14/trunk-x86_64-unknown-linux-gnu.tar.gz | tar -xz -C /usr/local/bin
WORKDIR /src
# getrandom 0.3 no navegador: escolhe o backend wasm_js (crypto.getRandomValues).
ENV RUSTFLAGS="--cfg getrandom_backend=\"wasm_js\""
COPY Cargo.toml Cargo.lock ./
COPY loginhub-core loginhub-core
COPY loginhub-store loginhub-store
COPY loginhub-sync loginhub-sync
COPY loginhub-api loginhub-api
COPY hub-pass hub-pass
COPY loginhub-ui loginhub-ui
COPY loginhub-lp loginhub-lp
WORKDIR /src/loginhub-ui
# O cache do cargo e do target evita recompilar as dependências a cada mudança na tela.
RUN --mount=type=cache,target=/src/target --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/usr/local/cargo/git \
    trunk build --release --dist /dist

FROM nginx:alpine
COPY --from=construtor /dist /usr/share/nginx/html
# Os endereços da API e da página de venda entram por variável (padrão: os containers de produção); o ambiente de teste aponta para os de teste.
ENV API_UPSTREAM=http://server_loginhub_backend:3000 LP_UPSTREAM=http://server_loginhub_lp:80 NGINX_ENVSUBST_FILTER=^(API|LP)_
COPY loginhub-ui/nginx.conf.template /etc/nginx/templates/default.conf.template
EXPOSE 80
