# Tela do LoginHUB em Rust (Leptos → WebAssembly): compila com o Trunk e serve os arquivos estáticos por nginx.
# Contexto: a pasta rust/. O proxy de /api segue o mesmo desenho da tela atual (apps/ui/nginx.conf).
FROM rust:1-bookworm AS construtor
RUN rustup target add wasm32-unknown-unknown \
 && curl -fsSL https://github.com/trunk-rs/trunk/releases/download/v0.21.14/trunk-x86_64-unknown-linux-gnu.tar.gz | tar -xz -C /usr/local/bin
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY loginhub-core loginhub-core
COPY loginhub-store loginhub-store
COPY loginhub-sync loginhub-sync
COPY loginhub-api loginhub-api
COPY hub-pass hub-pass
COPY loginhub-ui loginhub-ui
WORKDIR /src/loginhub-ui
RUN trunk build --release --dist /dist

FROM nginx:alpine
COPY --from=construtor /dist /usr/share/nginx/html
COPY loginhub-ui/nginx.conf /etc/nginx/conf.d/default.conf
EXPOSE 80
