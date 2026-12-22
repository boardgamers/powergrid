# Multi-stage hardened container for BGS Power Grid Bot & AI Review HTTP service.
# Private `.pgvn` neural weights are NEVER committed to Git: mount at runtime via
# PG_MODEL_PATH=/models/value.pgvn (read-only) or inject in private deploy pipeline.
FROM docker.io/library/rust:1.93-bookworm AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY data ./data
COPY src ./src
COPY workbench ./workbench
RUN cargo build --release --bin pg_server

FROM docker.io/library/debian:bookworm-slim
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /build/target/release/pg_server /usr/local/bin/pg_server
USER 65534:65534
ENV BIND_HOST=0.0.0.0 PORT=8080
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/pg_server"]
