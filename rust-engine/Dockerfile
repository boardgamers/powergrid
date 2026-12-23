# Multi-stage hardened container for BGS Power Grid Bot & Post-Game AI Review HTTP service.
# Built from a clean temporary context produced by `build-bgs-image.sh` so the binary compiles
# against Debian Bookworm's exact glibc and private model weights stay ONLY inside the
# private `cr.hf.co/boardgamers/powergrid` image (never committed to Git).
FROM docker.io/library/rust:1.93-bookworm AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY data ./data
COPY src ./src
COPY workbench ./workbench
RUN cargo build --release --bin pg_server

FROM docker.io/library/debian:bookworm-slim
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder --chmod=0555 /build/target/release/pg_server /app/pg_server
COPY --chmod=0444 model.bin /app/model.bin
USER 65534:65534
ARG MODEL_ENV=PG_V3_MODEL_PATH
ARG MODEL_VERSION=pg-rust-v3-gen4
ENV BIND_HOST=0.0.0.0 PORT=8080 PG_MODEL_VERSION=${MODEL_VERSION}
ENV PG_V3_MODEL_PATH=/app/model.bin
EXPOSE 8080
ENTRYPOINT ["/app/pg_server"]
