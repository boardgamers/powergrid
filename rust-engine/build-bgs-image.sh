#!/usr/bin/env bash
# Builds a hardened linux/amd64 container image (`cr.hf.co/boardgamers/powergrid:latest`)
# compiling inside rust:1.93-bookworm (exact Bookworm glibc) from an allowlisted temporary context
# containing ONLY Rust sources + static_data.json + the private `.pgvn` model weights.
set -euo pipefail
cd "$(dirname "$0")"

MODEL="${MODEL:-runs/value_gen5.pgvn}"
IMAGE="${IMAGE:-cr.hf.co/boardgamers/powergrid:latest}"
MODEL_VERSION="${MODEL_VERSION:-pg-rust-gen5-v2}"

if [[ ! -f "$MODEL" ]]; then
    echo "Missing private model file: $MODEL" >&2
    exit 1
fi

ctx="$(mktemp -d /tmp/pg-bgs-image.XXXXXX)"
trap 'rm -rf "$ctx"' EXIT

cp Cargo.toml Cargo.lock Dockerfile "$ctx/"
cp -a data src workbench "$ctx/"
cp "$MODEL" "$ctx/value.pgvn"

docker build --platform linux/amd64 \
    --build-arg "MODEL_VERSION=$MODEL_VERSION" \
    -t "$IMAGE" "$ctx"

echo "Built $IMAGE ($(docker image inspect "$IMAGE" --format '{{.Size}}' | awk '{printf "%.1f MiB", $1/1048576}'))"
