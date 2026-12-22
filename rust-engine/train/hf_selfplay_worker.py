#!/usr/bin/env python3
"""
Executed inside an HF Job (`rust:1.93-bookworm`, `cpu-performance` 32 vCPU) to run
3 generations of iterative 28-map Power Grid self-play (Gen 1 -> Gen 2 -> Gen 3),
verify PyTorch <-> Rust parity, benchmark every generation in the 28-map Arena,
and upload checkpoints + reports to private HF repo `coyotte508/powergrid-rust-ai-v1`.
"""
import json
import os
import subprocess
import sys
import tarfile
import time
from pathlib import Path

from huggingface_hub import HfApi

REPO_ID = os.environ.get("PG_HF_REPO", "coyotte508/powergrid-rust-ai-v1")
RUN_PREFIX = os.environ.get("PG_RUN_PREFIX", "selfplay-v1")
WORK = Path("/tmp/pg-selfplay")


def run(cmd, cwd=None, check=True):
    print(f"\n>>> {' '.join(cmd)}", flush=True)
    p = subprocess.run(cmd, cwd=cwd, text=True, capture_output=False)
    if check and p.returncode != 0:
        raise RuntimeError(f"Command failed ({p.returncode}): {' '.join(cmd)}")
    return p.returncode


def run_capture(cmd, cwd=None):
    print(f"\n>>> {' '.join(cmd)}", flush=True)
    p = subprocess.run(cmd, cwd=cwd, text=True, capture_output=True)
    print(p.stdout, flush=True)
    if p.stderr:
        print(p.stderr, file=sys.stderr, flush=True)
    if p.returncode != 0:
        raise RuntimeError(f"Command failed ({p.returncode}): {' '.join(cmd)}")
    return p.stdout


def main():
    t0 = time.time()
    api = HfApi()
    WORK.mkdir(parents=True, exist_ok=True)

    # 1. Download source bundle + BGS human corpus + Gen-0 checkpoint from private HF repo
    bundle_path = api.hf_hub_download(
        repo_id=REPO_ID,
        filename=f"{RUN_PREFIX}/source-bundle.tar.gz",
        repo_type="model",
        local_dir=str(WORK),
    )
    with tarfile.open(bundle_path, "r:gz") as tf:
        for m in tf.getmembers():
            assert not m.name.startswith("/") and ".." not in Path(m.name).parts
        tf.extractall(WORK)

    repo_root = WORK
    rust_dir = repo_root / "rust-engine"
    runs_dir = rust_dir / "runs"
    runs_dir.mkdir(parents=True, exist_ok=True)

    gen0_path = Path(
        api.hf_hub_download(
            repo_id=REPO_ID,
            filename=f"{RUN_PREFIX}/value_gen0.pgvn",
            repo_type="model",
            local_dir=str(runs_dir),
        )
    )
    # Copy to canonical local name
    current_nn = runs_dir / "value_gen0.pgvn"
    if gen0_path.resolve() != current_nn.resolve():
        current_nn.write_bytes(gen0_path.read_bytes())

    # 2. Build Rust binaries in release mode
    run(
        [
            "cargo",
            "build",
            "--release",
            "--manifest-path",
            str(rust_dir / "Cargo.toml"),
            "--bin",
            "gen_dataset",
            "--bin",
            "verify_nn",
            "--bin",
            "arena",
        ],
        cwd=repo_root,
    )
    bin_dir = rust_dir / "target/release"

    # 3. Iterative self-play: Gen 1 -> Gen 2 -> Gen 3
    # Keep a sliding replay buffer of the last 2 generations' datasets so training generalizes smoothly!
    plan = [
        # (gen_idx, num_games, seed_offset, hidden, mid, epochs, dropout)
        (1, 8000, 100_000, 192, 96, 20, 0.15),
        (2, 10000, 200_000, 256, 128, 20, 0.15),
        (3, 12000, 300_000, 256, 128, 22, 0.15),
    ]
    data_shards: list[str] = []
    summary = {"runPrefix": RUN_PREFIX, "repo": REPO_ID, "generations": []}

    for gen_idx, num_games, seed_offset, hidden, mid, epochs, dropout in plan:
        g_t0 = time.time()
        shard = runs_dir / f"gen{gen_idx}_dataset.pgdata"
        out_nn = runs_dir / f"value_gen{gen_idx}.pgvn"
        parity_json = runs_dir / f"parity_gen{gen_idx}.json"

        # Generate self-play games across all 28 maps + include BGS human corpus
        gen_out = run_capture(
            [
                str(bin_dir / "gen_dataset"),
                "--games",
                str(num_games),
                "--bot",
                "mixed",
                "--nn-weights",
                str(current_nn),
                "--include-corpus",
                "--seed-offset",
                str(seed_offset),
                "--out",
                str(shard),
            ],
            cwd=repo_root,
        )
        data_shards.append(str(shard))
        train_shards = data_shards[-2:]  # Replay window of latest 2 generations (~2M-3.5M samples)

        # Train PGValueNet
        train_out = run_capture(
            [
                sys.executable,
                str(rust_dir / "train/train_value.py"),
                "--data",
                *train_shards,
                "--out",
                str(out_nn),
                "--epochs",
                str(epochs),
                "--batch-size",
                "2048",
                "--lr",
                "1.5e-3",
                "--hidden",
                str(hidden),
                "--mid",
                str(mid),
                "--dropout",
                str(dropout),
                "--weight-decay",
                "1.5e-3",
                "--seed",
                str(40 + gen_idx),
                "--parity-json",
                str(parity_json),
            ],
            cwd=repo_root,
        )

        # Verify pure-Rust <-> PyTorch parity
        parity_out = run_capture(
            [str(bin_dir / "verify_nn"), str(out_nn), str(parity_json)],
            cwd=repo_root,
        )

        # Benchmark in 28-map Arena (fastBid=true & fastBid=false)
        bench_4way_fast = run_capture(
            [
                str(bin_dir / "arena"),
                "--fastbid",
                "--nn",
                str(out_nn),
                "all28",
                "56",
                "nn_strong",
                "strong",
                "value",
                "engine",
            ],
            cwd=repo_root,
        )
        bench_1v3_strong = run_capture(
            [
                str(bin_dir / "arena"),
                "--fastbid",
                "--nn",
                str(out_nn),
                "all28",
                "56",
                "nn_strong",
                "strong",
                "strong",
                "strong",
            ],
            cwd=repo_root,
        )
        bench_norm = run_capture(
            [
                str(bin_dir / "arena"),
                "--nn",
                str(out_nn),
                "all28",
                "28",
                "nn_strong",
                "strong",
                "value",
                "engine",
            ],
            cwd=repo_root,
        )

        gen_report = {
            "generation": gen_idx,
            "numGames": num_games,
            "hidden": hidden,
            "mid": mid,
            "elapsedSecs": round(time.time() - g_t0, 1),
            "pgvnBytes": out_nn.stat().st_size,
            "genLog": gen_out.strip(),
            "trainLog": train_out.strip(),
            "parityLog": parity_out.strip(),
            "bench4wayFastBid": bench_4way_fast.strip(),
            "bench1v3StrongFastBid": bench_1v3_strong.strip(),
            "bench4wayNormal": bench_norm.strip(),
        }
        report_path = runs_dir / f"gen{gen_idx}_report.json"
        report_path.write_text(json.dumps(gen_report, indent=2) + "\n")
        summary["generations"].append(gen_report)

        # Upload checkpoint + report immediately after each generation completes!
        api.upload_file(
            path_or_fileobj=str(out_nn),
            path_in_repo=f"{RUN_PREFIX}/value_gen{gen_idx}.pgvn",
            repo_id=REPO_ID,
            repo_type="model",
            commit_message=f"Upload {RUN_PREFIX} Gen-{gen_idx} PGVN checkpoint",
        )
        api.upload_file(
            path_or_fileobj=str(report_path),
            path_in_repo=f"{RUN_PREFIX}/gen{gen_idx}_report.json",
            repo_id=REPO_ID,
            repo_type="model",
            commit_message=f"Upload {RUN_PREFIX} Gen-{gen_idx} report",
        )
        current_nn = out_nn

    # Final 4-tier ladder benchmark with Gen-3 (`nn_expert` vs `nn_strong` vs `value` vs `engine`)!
    ladder_out = run_capture(
        [
            str(bin_dir / "arena"),
            "--fastbid",
            "--nn",
            str(current_nn),
            "all28",
            "28",
            "nn_expert",
            "nn_strong",
            "value",
            "engine",
        ],
        cwd=repo_root,
    )
    summary["finalLadderFastBid"] = ladder_out.strip()
    summary["totalElapsedSecs"] = round(time.time() - t0, 1)
    summary_path = runs_dir / "summary.json"
    summary_path.write_text(json.dumps(summary, indent=2) + "\n")
    api.upload_file(
        path_or_fileobj=str(summary_path),
        path_in_repo=f"{RUN_PREFIX}/summary.json",
        repo_id=REPO_ID,
        repo_type="model",
        commit_message=f"Upload {RUN_PREFIX} complete Gen 1-3 summary",
    )
    print(f"\n=== ALL 3 GENERATIONS COMPLETE in {summary['totalElapsedSecs']}s ===", flush=True)


if __name__ == "__main__":
    main()
