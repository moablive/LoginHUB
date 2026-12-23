# Página de venda do LoginHUB em Rust (Leptos → WebAssembly): o CSS sai do Tailwind (binário standalone, sem Node), o Trunk compila a página
# e o nginx a serve em /assine/ (o nginx do hub repassa `/` e `/assine/` para cá; ver nginx.conf). Contexto: a pasta rust/.
# syntax=docker/dockerfile:1.7
FROM rust:1-bookworm AS construtor
RUN rustup target add wasm32-unknown-unknown \
 && curl -fsSL https://github.com/trunk-rs/trunk/releases/download/v0.21.14/trunk-x86_64-unknown-linux-gnu.tar.gz | tar -xz -C /usr/local/bin \
 && curl -fsSL -o /usr/local/bin/tailwindcss https://github.com/tailwindlabs/tailwindcss/releases/download/v4.1.18/tailwindcss-linux-x64 \
 && chmod +x /usr/local/bin/tailwindcss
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
WORKDIR /src/loginhub-lp
# O Tailwind lê as classes direto dos .rs (@source no estilo-entrada.css) e gera o estilo.css que o index.html aponta.
RUN tailwindcss -i estilo-entrada.css -o estilo.css --minify
# O cache do cargo e do target evita recompilar as dependências a cada mudança na página.
RUN --mount=type=cache,target=/src/target --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/usr/local/cargo/git \
    trunk build --release --public-url /assine/ --dist /dist
# O Trunk deixa um <script type="module"> inline no index.html; a CSP da página (script-src 'self') não o aceita. Vai para um arquivo.
RUN python3 - <<'PY'
import re
p = "/dist/index.html"
h = open(p, encoding="utf-8").read()
m = re.search(r'<script type="module">(.*?)</script>', h, re.S)
assert m, "script de inicialização do Trunk não encontrado"
open("/dist/iniciar.js", "w", encoding="utf-8").write(m.group(1))
h = h[: m.start()] + '<script type="module" src="/assine/iniciar.js"></script>' + h[m.end():]
assert "<script>" not in h and not re.search(r"<script(?![^>]*src=)", h), "sobrou script inline"
open(p, "w", encoding="utf-8").write(h)
PY

FROM nginx:alpine
COPY --from=construtor /dist /usr/share/nginx/html
COPY loginhub-lp/nginx.conf /etc/nginx/conf.d/default.conf
COPY loginhub-lp/nginx.security-headers.conf /etc/nginx/security-headers.conf
EXPOSE 80
