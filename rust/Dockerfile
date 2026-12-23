# API do LoginHUB em Rust (loginhub-api). Contexto: a pasta rust/ (o compose da raiz aponta para cá).
FROM rust:1-alpine AS construtor
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY loginhub-core loginhub-core
COPY loginhub-store loginhub-store
COPY loginhub-sync loginhub-sync
COPY loginhub-api loginhub-api
COPY hub-pass hub-pass
# Membros do workspace que a API não usa, mas o Cargo precisa achar os manifestos.
COPY loginhub-ui loginhub-ui
COPY loginhub-lp loginhub-lp
RUN cargo build --release -p loginhub-api

FROM alpine:3.22
RUN apk add --no-cache ca-certificates tzdata && adduser -D -u 10001 app
COPY --from=construtor /src/target/release/loginhub-api /usr/local/bin/loginhub-api
USER app
EXPOSE 3000
CMD ["loginhub-api"]
