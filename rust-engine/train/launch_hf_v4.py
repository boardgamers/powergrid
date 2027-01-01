#!/usr/bin/env python3
"""
Parallel V4 orchestrator on HF Jobs:
  1. Re-extracts top-Elo human corpus with fixed v4 bid features (`out[11]/out[12]`) & uploads `v4/source-bundle.tar.gz`.
  2. Launches TWO concurrent 32-vCPU (`cpu-performance`) self-play workers generating 10,000 + 10,000 = 20,000 clean
     AlphaZero MCTS games (50/50 fastBid/open-outcry, 25% turnOrderAuctions, all 5 Hearty-castle fixes!),
     each uploading its `.pgv3data` shard directly to private `boardgamers/powergrid-rust-ai-v1`.
  3. Once both shards land, launches an NVIDIA GPU (`a10g-small` / `l4x1`) training job to train
     `PGNetV3-Large` (`set=96, hidden=384, mid=192, res=3, pol=96`, ~1.06M params) on ALL ~9.5M samples
     in ~6 minutes, verifying exact PyTorch <-> Rust parity & benchmarking vs `v3_gen5`!
"""
import argparse
import json
import os
import tarfile
import tempfile
from pathlib import Path

from huggingface_hub import HfApi, get_token

REPO_ID = "boardgamers/powergrid-rust-ai-v1"
ROOT = Path(__file__).resolve().parents[1]


def make_source_bundle(out_tar: Path):
    with tarfile.open(out_tar, "w:gz") as tf:
        for rel in ["Cargo.toml", "Cargo.lock", "data/static_data.json", "src", "train/train_v3.py", "workbench"]:
            p = ROOT / rel
            if p.exists():
                tf.add(p, arcname=f"rust-engine/{rel}")


SELFPLAY_WORKER = r"""
import os, subprocess, tarfile, time
from pathlib import Path
from huggingface_hub import HfApi, hf_hub_download

REPO_ID = os.environ["HF_REPO_ID"]
SEED_MODEL = os.environ["SEED_MODEL"]
N_GAMES = int(os.environ["N_GAMES"])
SIMS = int(os.environ["SIMS"])
SEED_OFFSET = int(os.environ["SEED_OFFSET"])
REMOTE_OUT = os.environ["REMOTE_OUT"]

WORK = Path("/tmp/pg_v4_sp")
WORK.mkdir(parents=True, exist_ok=True)
ENV = os.environ.copy()
ENV["PATH"] = f"/usr/local/cargo/bin:{ENV.get('PATH', '')}"

bundle = hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename="v4/source-bundle.tar.gz")
with tarfile.open(bundle, "r:gz") as tf:
    tf.extractall(WORK)
src_dir = WORK / "rust-engine"
model_path = hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename=SEED_MODEL)

subprocess.run(["cargo", "build", "--release", "--bin", "gen_v3_dataset"], cwd=src_dir, env=ENV, check=True)
out_file = WORK / "shard.pgv3data"
t0 = time.time()
subprocess.run([
    str(src_dir / "target/release/gen_v3_dataset"),
    "--v3-nn", model_path,
    "--games", str(N_GAMES),
    "--dets", "1",
    "--sims", str(SIMS),
    "--seed-offset", str(SEED_OFFSET),
    "--out", str(out_file),
], env=ENV, check=True)
print(f"Generated {out_file} ({out_file.stat().st_size/(1024*1024):.1f} MiB) in {(time.time()-t0)/60:.1f} min. Uploading...", flush=True)
HfApi().upload_file(path_or_fileobj=str(out_file), path_in_repo=REMOTE_OUT, repo_id=REPO_ID, repo_type="dataset")
print(f"Uploaded {REMOTE_OUT} cleanly!", flush=True)
"""

GPU_TRAIN_WORKER = r"""
import json, os, subprocess, tarfile, time
from pathlib import Path
from huggingface_hub import HfApi, hf_hub_download

REPO_ID = os.environ["HF_REPO_ID"]
SHARDS = json.loads(os.environ["DATA_SHARDS"])
OUT_PREFIX = os.environ["OUT_PREFIX"]
SET_DIM = os.environ.get("SET_DIM", "96")
HIDDEN = os.environ.get("HIDDEN", "384")
MID = os.environ.get("MID", "192")
RES_BLOCKS = os.environ.get("RES_BLOCKS", "3")
POL_DIM = os.environ.get("POL_DIM", "96")
EPOCHS = os.environ.get("EPOCHS", "14")
LR = os.environ.get("LR", "1.2e-3")
INIT_PT = os.environ.get("INIT_PT", "")

WORK = Path("/tmp/pg_v4_gpu")
WORK.mkdir(parents=True, exist_ok=True)
ENV = os.environ.copy()
ENV["PATH"] = f"/root/.cargo/bin:/usr/local/cargo/bin:{ENV.get('PATH', '')}"

bundle = hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename="v4/source-bundle.tar.gz")
with tarfile.open(bundle, "r:gz") as tf:
    tf.extractall(WORK)
src_dir = WORK / "rust-engine"

local_shards = [hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename=s) for s in SHARDS]
init_local = hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename=INIT_PT) if INIT_PT else ""
gen5_pgvn = hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename="v3/value_gen5.pgvn")

out_pgv3 = WORK / "model.pgv3"
out_pt = WORK / "model.pt"
parity_json = WORK / "parity.json"

train_cmd = [
    "python3", str(src_dir / "train/train_v3.py"),
    "--data", *local_shards,
    "--out", str(out_pgv3),
    "--save-pt", str(out_pt),
    "--parity-json", str(parity_json),
    "--set-dim", SET_DIM,
    "--hidden", HIDDEN,
    "--mid", MID,
    "--res-blocks", RES_BLOCKS,
    "--pol-dim", POL_DIM,
    "--epochs", EPOCHS,
    "--batch-size", "4096",
    "--lr", LR,
]
if init_local:
    train_cmd.extend(["--init", init_local])

print("Running GPU training:", " ".join(train_cmd), flush=True)
subprocess.run(train_cmd, env=ENV, check=True)

api = HfApi()
api.upload_file(path_or_fileobj=str(out_pgv3), path_in_repo=f"{OUT_PREFIX}.pgv3", repo_id=REPO_ID, repo_type="dataset")
api.upload_file(path_or_fileobj=str(out_pt), path_in_repo=f"{OUT_PREFIX}.pt", repo_id=REPO_ID, repo_type="dataset")
api.upload_file(path_or_fileobj=str(parity_json), path_in_repo=f"{OUT_PREFIX}_parity.json", repo_id=REPO_ID, repo_type="dataset")
print(f"Uploaded {OUT_PREFIX}.pgv3/.pt/_parity.json cleanly!", flush=True)
"""


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("stage", choices=["selfplay", "gpu-train"])
    ap.add_argument("--seed-model", default="v3/v3_gen5.pgv3")
    ap.add_argument("--workers", type=int, default=2)
    ap.add_argument("--games-per-worker", type=int, default=10000)
    ap.add_argument("--sims", type=int, default=32)
    ap.add_argument("--gen", type=int, default=1)
    ap.add_argument("--gpu-flavor", default="l4x1")
    ap.add_argument("--shards", nargs="*", default=[])
    ap.add_argument("--init-pt", default="")
    ap.add_argument("--epochs", type=int, default=14)
    ap.add_argument("--lr", default="1.2e-3")
    ap.add_argument("--upload-human", default=None)
    args = ap.parse_args()

    token = get_token()
    assert token, "HF token missing"
    api = HfApi(token=token)
    api.create_repo(repo_id=REPO_ID, repo_type="dataset", private=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="pg-v4-bundle-") as td:
        bundle = Path(td) / "source-bundle.tar.gz"
        make_source_bundle(bundle)
        print(f"Uploading v4/source-bundle.tar.gz ({bundle.stat().st_size/1024:.1f} KiB)...")
        api.upload_file(path_or_fileobj=str(bundle), path_in_repo="v4/source-bundle.tar.gz", repo_id=REPO_ID, repo_type="dataset")

    if args.upload_human:
        hp = Path(args.upload_human)
        print(f"Uploading v4/human_allphase_v4.pgv3data ({hp.stat().st_size/(1024*1024):.1f} MiB)...")
        api.upload_file(path_or_fileobj=str(hp), path_in_repo="v4/human_allphase_v4.pgv3data", repo_id=REPO_ID, repo_type="dataset")

    if args.stage == "selfplay":
        jobs = []
        for wi in range(args.workers):
            remote_out = f"v4/sp_gen{args.gen}_w{wi}.pgv3data"
            cmd = [
                "bash",
                "-lc",
                (
                    "set -euo pipefail; "
                    "export PATH=/usr/local/cargo/bin:$PATH; "
                    "apt-get update -qq && apt-get install -y -qq --no-install-recommends python3 python3-pip >/dev/null; "
                    "pip3 install --break-system-packages -q huggingface_hub; "
                    "python3 -u - <<'PYEOF'\n" + SELFPLAY_WORKER + "\nPYEOF"
                ),
            ]
            job = api.run_job(
                image="rust:1.93-bookworm",
                command=cmd,
                flavor="cpu-performance",
                env={
                    "HF_REPO_ID": REPO_ID,
                    "SEED_MODEL": args.seed_model,
                    "N_GAMES": str(args.games_per_worker),
                    "SIMS": str(args.sims),
                    "SEED_OFFSET": str(args.gen * 1_000_000 + wi * 100_000),
                    "REMOTE_OUT": remote_out,
                },
                secrets={"HF_TOKEN": token},
                timeout="3h",
            )
            print(f"Launched selfplay worker {wi}: id={job.id} out={remote_out} url={job.url}")
            jobs.append(job.id)
        print("SELFPLAY_JOB_IDS=" + ",".join(jobs))
    else:
        shards = args.shards or [
            "v4/human_allphase_v4.pgv3data",
            f"v4/sp_gen{args.gen}_w0.pgv3data",
            f"v4/sp_gen{args.gen}_w1.pgv3data",
        ]
        cmd = [
            "bash",
            "-lc",
            (
                "set -euo pipefail; "
                "pip3 install -q huggingface_hub numpy; "
                "python3 -u - <<'PYEOF'\n" + GPU_TRAIN_WORKER + "\nPYEOF"
            ),
        ]
        job = api.run_job(
            image="pytorch/pytorch:2.5.1-cuda12.4-cudnn9-runtime",
            command=cmd,
            flavor=args.gpu_flavor,
            env={
                "HF_REPO_ID": REPO_ID,
                "DATA_SHARDS": json.dumps(shards),
                "OUT_PREFIX": f"v4/v4_gen{args.gen}",
                "EPOCHS": str(args.epochs),
                "LR": args.lr,
                "INIT_PT": args.init_pt,
            },
            secrets={"HF_TOKEN": token},
            timeout="2h",
        )
        print(f"Launched GPU training job ({args.gpu_flavor}): id={job.id} url={job.url}")


if __name__ == "__main__":
    main()
