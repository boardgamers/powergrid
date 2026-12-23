#!/usr/bin/env python3
"""
HF Jobs worker for AlphaZero V3 (`PGNetV3` DeepSets Value+Policy + Determinized Max^n MCTS).
Runs inside `rust:1.93-bookworm` on `cpu-performance` (32 vCPU):
  1. Downloads source bundle + human-pretrained `v3_human.pgv3/.pt/.pgv3data` + Gen-5 baseline from private HF repo.
  2. Compiles `gen_v3_dataset`, `verify_v3`, and `arena` in `--release`.
  3. Runs iterative AlphaZero MCTS self-play generations (Gen 1 -> Gen 2 -> Gen 3),
     always keeping the 1,003 top-Elo BGS human games in the replay buffer!
  4. Verifies exact PyTorch <-> Rust parity AND benchmarks against Gen-5 Expert & Human-V3 after every gen,
     uploading every checkpoint to the private HF repo.
"""
import json
import os
import subprocess
import tarfile
import time
from pathlib import Path

from huggingface_hub import HfApi, hf_hub_download

REPO_ID = os.environ["HF_REPO_ID"]
GEN_SCHEDULE = json.loads(os.environ.get("GEN_SCHEDULE", '[[1, 4000, 32, 16], [2, 5000, 32, 16], [3, 6000, 36, 18]]'))
WORK = Path("/tmp/pg_v3_work")
WORK.mkdir(parents=True, exist_ok=True)
ENV = os.environ.copy()
ENV["PATH"] = f"/usr/local/cargo/bin:{ENV.get('PATH', '')}"


def run(cmd: list[str], cwd: Path | None = None, capture: bool = False):
    print(f"$ {' '.join(cmd)}", flush=True)
    if capture:
        res = subprocess.run(cmd, cwd=cwd, env=ENV, check=True, text=True, capture_output=True)
        print(res.stdout, flush=True)
        return res.stdout
    subprocess.run(cmd, cwd=cwd, env=ENV, check=True)
    return ""


def main():
    t_start = time.time()
    api = HfApi()

    # 1. Download source bundle + seed artifacts from private HF repo
    bundle = hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename="v3/source-bundle.tar.gz")
    src_dir = WORK / "rust-engine"
    with tarfile.open(bundle, "r:gz") as tf:
        tf.extractall(WORK)

    human_file = os.environ.get("HUMAN_DATA_FILE", "v3/v3_human_allphase.pgv3data")
    seed_pgv3_file = os.environ.get("SEED_PGV3_FILE", "v3/v3_gen3.pgv3")
    seed_pt_file = os.environ.get("SEED_PT_FILE", "v3/v3_gen3.pt")
    human_data = Path(hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename=human_file))
    cur_pgv3 = Path(hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename=seed_pgv3_file))
    cur_pt = Path(hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename=seed_pt_file))
    gen5_pgvn = Path(hf_hub_download(repo_id=REPO_ID, repo_type="dataset", filename="v3/value_gen5.pgvn"))

    # 2. Build Rust release binaries on this 32-vCPU host
    run(["cargo", "build", "--release", "--bin", "gen_v3_dataset", "--bin", "verify_v3", "--bin", "arena"], cwd=src_dir)
    gen_bin = src_dir / "target/release/gen_v3_dataset"
    ver_bin = src_dir / "target/release/verify_v3"
    arena_bin = src_dir / "target/release/arena"

    data_shards = [str(human_data)]
    out_dir = WORK / "runs"
    out_dir.mkdir(exist_ok=True)

    # 3. AlphaZero MCTS Self-Play loop!
    for gen, n_games, sims, epochs in GEN_SCHEDULE:
        g_t0 = time.time()
        print(f"\n================ V3 ALPHAZERO GEN {gen}: {n_games} MCTS games (sims={sims}) ================", flush=True)
        shard = out_dir / f"v3_sp_gen{gen}.pgv3data"
        run([
            str(gen_bin),
            "--v3-nn", str(cur_pgv3),
            "--games", str(n_games),
            "--dets", "1",
            "--sims", str(sims),
            "--seed-offset", str(gen * 100_000),
            "--out", str(shard),
        ])
        data_shards.append(str(shard))

        # Keep human shard + last 3 self-play shards
        active_shards = [str(human_data)] + data_shards[-3:] if len(data_shards) > 4 else list(data_shards)
        next_pgv3 = out_dir / f"v3_gen{gen}.pgv3"
        next_pt = out_dir / f"v3_gen{gen}.pt"
        parity_json = out_dir / f"v3_gen{gen}_parity.json"

        run([
            "python3", str(src_dir / "train/train_v3.py"),
            "--data", *active_shards,
            "--init", str(cur_pt),
            "--out", str(next_pgv3),
            "--save-pt", str(next_pt),
            "--parity-json", str(parity_json),
            "--epochs", str(epochs),
            "--batch-size", "1024",
            "--lr", "5e-4" if gen >= 4 else ("8e-4" if gen >= 2 else "1e-3"),
            "--seed", str(40 + gen),
        ])

        parity_out = run([str(ver_bin), str(next_pgv3), str(parity_json)], capture=True)

        # Benchmark on all 28 maps against Gen-5 Expert & Strong!
        bench_mcts = run([
            str(arena_bin), "--fastbid",
            "--nn", str(gen5_pgvn),
            "--v3", str(next_pgv3),
            "all28", "28", "v3_mcts", "v3_policy", "nn_expert", "strong",
        ], capture=True)

        # Upload checkpoint + metrics immediately to private HF repo
        for local_f, remote_f in [
            (next_pgv3, f"v3/v3_gen{gen}.pgv3"),
            (next_pt, f"v3/v3_gen{gen}.pt"),
        ]:
            api.upload_file(path_or_fileobj=str(local_f), path_in_repo=remote_f, repo_id=REPO_ID, repo_type="dataset")

        metrics = {
            "gen": gen,
            "games": n_games,
            "sims": sims,
            "elapsed_sec": round(time.time() - g_t0, 1),
            "parity": parity_out.strip(),
            "arena": bench_mcts.strip(),
        }
        mpath = out_dir / f"metrics_gen{gen}.json"
        mpath.write_text(json.dumps(metrics, indent=2))
        api.upload_file(path_or_fileobj=str(mpath), path_in_repo=f"v3/metrics_gen{gen}.json", repo_id=REPO_ID, repo_type="dataset")

        cur_pgv3 = next_pgv3
        cur_pt = next_pt

    print(f"\nALL V3 ALPHAZERO GENERATIONS COMPLETE in {(time.time()-t_start)/60:.1f} min!", flush=True)


if __name__ == "__main__":
    main()
