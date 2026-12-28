# Extensão do LoginHUB para Chrome, Edge e Brave. Contexto: a pasta do LoginHUB (precisa de rust/loginhub-core e do favicon da tela).
# Gera só os arquivos: docker build -f extensao/Dockerfile --target saida --output type=local,dest=<pasta> .
# syntax=docker/dockerfile:1.7
FROM rust:1-bookworm AS wasm
RUN rustup target add wasm32-unknown-unknown \
 && curl -fsSL https://github.com/rustwasm/wasm-bindgen/releases/download/0.2.130/wasm-bindgen-0.2.130-x86_64-unknown-linux-musl.tar.gz \
  | tar -xz -C /usr/local/bin --strip-components=1 wasm-bindgen-0.2.130-x86_64-unknown-linux-musl/wasm-bindgen
ENV RUSTFLAGS="--cfg getrandom_backend=\"wasm_js\""
WORKDIR /src
COPY rust/Cargo.toml rust/Cargo.lock rust/
COPY rust/loginhub-core rust/loginhub-core
# O núcleo herda a versão do workspace de rust/; os outros membros só precisam existir para o cargo ler o manifesto.
RUN set -e; for m in loginhub-store loginhub-sync loginhub-api hub-pass loginhub-ui loginhub-lp; do mkdir -p rust/$m/src && printf '[package]\nname="%s"\nversion="0.0.0"\nedition="2021"\n' "$m" > rust/$m/Cargo.toml && : > rust/$m/src/lib.rs; done
COPY extensao/wasm extensao/wasm
WORKDIR /src/extensao/wasm
RUN --mount=type=cache,target=/src/extensao/wasm/target --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --release --target wasm32-unknown-unknown \
 && wasm-bindgen --target web --out-dir /pkg --out-name loginhub_ext target/wasm32-unknown-unknown/release/loginhub_ext.wasm

FROM node:22-bookworm AS ext
RUN apt-get update && apt-get install -y --no-install-recommends librsvg2-bin && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY extensao/package.json ./
RUN npm install --no-audit --no-fund
COPY extensao/tsconfig.json extensao/build.mjs ./
COPY extensao/src src
COPY extensao/public public
COPY --from=wasm /pkg src/wasm
COPY rust/loginhub-ui/favicon.svg favicon.svg
RUN mkdir -p public/icons && for t in 16 32 48 128; do rsvg-convert -w $t -h $t favicon.svg -o public/icons/$t.png; done
ARG EXT_VERSAO=0.3.0
ENV EXT_VERSAO=$EXT_VERSAO
RUN npx tsc --noEmit && node build.mjs

FROM scratch AS saida
COPY --from=ext /app/dist /
