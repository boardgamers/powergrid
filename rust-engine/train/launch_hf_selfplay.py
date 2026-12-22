#!/usr/bin/env python3
"""
Launcher for 28-map Power Grid iterative self-play (Gen 1 -> Gen 2 -> Gen 3) on HF Jobs.
Dry-run by default; pass `--submit` to upload source+corpus+Gen0 to private HF repo
`coyotte508/powergrid-rust-ai-v1` and submit ONE bounded HF Job.
"""
import argparse
import io
import json
import tarfile
from pathlib import Path

from huggingface_hub import HfApi, get_token

ROOT = Path(__file__).resolve().parents[2]
RUST_DIR = ROOT / "rust-engine"
REPO_ID = "coyotte508/powergrid-rust-ai-v1"
IMAGE = "docker.io/library/rust:1.93-bookworm"


def build_source_tarball() -> bytes:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tf:
        for rel in [
            "Cargo.toml",
            "Cargo.lock",
            "data/static_data.json",
            "workbench/index.html",
            "train/train_value.py",
            "train/hf_selfplay_worker.py",
        ]:
            p = RUST_DIR / rel
            tf.add(p, arcname=f"rust-engine/{rel}")
        for p in sorted((RUST_DIR / "src").rglob("*.rs")):
            rel = p.relative_to(ROOT)
            tf.add(p, arcname=rel.as_posix())
        # Include the local read-only BGS human corpus if present
        corpus_dir = RUST_DIR / "corpus"
        if corpus_dir.exists():
            for p in sorted(corpus_dir.rglob("*.json")):
                rel = p.relative_to(ROOT)
                tf.add(p, arcname=rel.as_posix())
    return buf.getvalue()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--run-prefix", default="selfplay-v1")
    parser.add_argument("--flavor", default="cpu-performance")
    parser.add_argument("--timeout", type=int, default=5400)
    parser.add_argument("--submit", action="store_true")
    args = parser.parse_args()

    gen0 = RUST_DIR / "runs/value_gen0.pgvn"
    assert gen0.is_file(), f"Missing {gen0}; train local Gen-0 first."
    tar_bytes = build_source_tarball()
    print(
        json.dumps(
            {
                "repo": REPO_ID,
                "runPrefix": args.run_prefix,
                "image": IMAGE,
                "flavor": args.flavor,
                "timeoutSeconds": args.timeout,
                "sourceTarBytes": len(tar_bytes),
                "gen0Bytes": gen0.stat().st_size,
                "submit": args.submit,
            },
            indent=2,
        )
    )
    if not args.submit:
        print("Dry run only. Pass --submit to upload bundle and launch HF Job.")
        return

    token = get_token()
    assert token, "HF token not found"
    api = HfApi()
    api.create_repo(repo_id=REPO_ID, repo_type="model", private=True, exist_ok=True)
    api.upload_file(
        path_or_fileobj=tar_bytes,
        path_in_repo=f"{args.run_prefix}/source-bundle.tar.gz",
        repo_id=REPO_ID,
        repo_type="model",
        commit_message=f"Upload source+corpus bundle for {args.run_prefix}",
    )
    api.upload_file(
        path_or_fileobj=str(gen0),
        path_in_repo=f"{args.run_prefix}/value_gen0.pgvn",
        repo_id=REPO_ID,
        repo_type="model",
        commit_message=f"Upload Gen-0 seed weights for {args.run_prefix}",
    )
    api.upload_file(
        path_or_fileobj=str(RUST_DIR / "train/hf_selfplay_worker.py"),
        path_in_repo=f"{args.run_prefix}/hf_selfplay_worker.py",
        repo_id=REPO_ID,
        repo_type="model",
        commit_message=f"Upload worker script for {args.run_prefix}",
    )

    bootstrap = (
        "set -euo pipefail\n"
        "apt-get update -qq && apt-get install -y -qq python3 python3-venv curl > /dev/null\n"
        "curl -LsSf https://astral.sh/uv/install.sh | sh > /dev/null 2>&1\n"
        "export PATH=\"/usr/local/cargo/bin:$HOME/.cargo/bin:$HOME/.local/bin:$PATH\"\n"
        "uv venv /tmp/py && uv pip install --python /tmp/py/bin/python "
        "--index-url https://download.pytorch.org/whl/cpu torch numpy && "
        "uv pip install --python /tmp/py/bin/python huggingface_hub\n"
        "/tmp/py/bin/python -u -c \""
        "from huggingface_hub import hf_hub_download; "
        f"p = hf_hub_download('{REPO_ID}', '{args.run_prefix}/hf_selfplay_worker.py', repo_type='model'); "
        "import runpy; runpy.run_path(p, run_name='__main__')\"\n"
    )

    job = api.run_job(
        image=IMAGE,
        command=["bash", "-lc", bootstrap],
        env={"PG_HF_REPO": REPO_ID, "PG_RUN_PREFIX": args.run_prefix},
        secrets={"HF_TOKEN": token},
        flavor=args.flavor,
        timeout=args.timeout,
        name=f"pg-rust-{args.run_prefix}",
        labels={"project": "powergrid-rust-ai", "run": args.run_prefix},
        expose=None,
        ssh=False,
    )
    receipt = {
        "jobId": job.id,
        "url": job.url,
        "owner": job.owner.name,
        "flavor": args.flavor,
        "timeoutSeconds": args.timeout,
        "repo": REPO_ID,
        "runPrefix": args.run_prefix,
    }
    out = RUST_DIR / f"runs/hf-job-{args.run_prefix}.json"
    out.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
