FROM rust:1.82-slim AS builder

WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY core ./core
COPY cli ./cli
COPY wasm ./wasm
COPY scenarios ./scenarios
COPY expected ./expected

RUN cargo build --release --package umpire-cli

FROM debian:bookworm-slim
COPY --from=builder /app/target/release/umpire-cli /usr/local/bin/umpire-cli
ENTRYPOINT ["umpire-cli"]
