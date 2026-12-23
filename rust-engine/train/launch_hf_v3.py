#!/usr/bin/env python3
"""
Uploads V3 source bundle + human-pretrained `v3_human` seed artifacts to the private
HF dataset repo `coyotte508/powergrid-rust-ai-v1` and launches the 3-generation
AlphaZero MCTS Self-Play job on HF Jobs (`cpu-performance`, 32 vCPU).
"""
import json
import os
import tarfile
import tempfile
from pathlib import Path

from huggingface_hub import HfApi, get_token

REPO_ID = "coyotte508/powergrid-rust-ai-v1"
ROOT = Path(__file__).resolve().parents[1]  # rust-engine/


def make_source_bundle(out_tar: Path):
    with tarfile.open(out_tar, "w:gz") as tf:
        for rel in ["Cargo.toml", "Cargo.lock", "data/static_data.json", "src", "train/train_v3.py", "train/hf_v3_worker.py", "workbench"]:
            p = ROOT / rel
            if p.exists():
                tf.add(p, arcname=f"rust-engine/{rel}")


def main():
    token = get_token()
    assert token, "HF token missing"
    api = HfApi(token=token)
    api.create_repo(repo_id=REPO_ID, repo_type="dataset", private=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="pg-v3-bundle-") as td:
        bundle = Path(td) / "source-bundle.tar.gz"
        make_source_bundle(bundle)
        print(f"Uploading source bundle ({bundle.stat().st_size/1024:.1f} KiB)...")
        api.upload_file(path_or_fileobj=str(bundle), path_in_repo="v3/source-bundle.tar.gz", repo_id=REPO_ID, repo_type="dataset")

    for name in ["value_gen5.pgvn", "v3_human.pgv3", "v3_human.pt", "v3_human.pgv3data"]:
        p = ROOT / "runs" / name
        assert p.is_file(), f"Missing {p}"
        if name == "v3_human.pgv3data" and os.environ.get("SKIP_HUMAN_DATA_UPLOAD") == "1":
            continue
        print(f"Uploading {name} ({p.stat().st_size/(1024*1024):.1f} MiB)...")
        api.upload_file(path_or_fileobj=str(p), path_in_repo=f"v3/{name}", repo_id=REPO_ID, repo_type="dataset")

    worker_script = (ROOT / "train/hf_v3_worker.py").read_text()
    cmd = [
        "bash",
        "-lc",
        (
            "set -euo pipefail; "
            "export PATH=/usr/local/cargo/bin:$PATH; "
            "apt-get update -qq && apt-get install -y -qq --no-install-recommends python3 python3-pip >/dev/null; "
            "pip3 install --break-system-packages -q --extra-index-url https://download.pytorch.org/whl/cpu torch numpy huggingface_hub; "
            "python3 -u - <<'PYEOF'\n" + worker_script + "\nPYEOF"
        ),
    ]

    job = api.run_job(
        image="rust:1.93-bookworm",
        command=cmd,
        flavor="cpu-performance",
        env={
            "HF_REPO_ID": REPO_ID,
            "GEN_SCHEDULE": json.dumps([[1, 3000, 28, 12], [2, 4000, 32, 12], [3, 5000, 36, 14]]),
        },
        secrets={"HF_TOKEN": token},
        timeout="4h",
    )
    print(f"Launched HF Job: id={job.id} url={job.url}")


if __name__ == "__main__":
    main()
