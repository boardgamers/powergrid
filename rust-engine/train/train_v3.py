#!/usr/bin/env python3
"""
High-throughput GPU / CPU trainer for `PGNetV3` (supports both Standard 407k and Large 1.05M configs).
Uses zero-copy `np.memmap` over multi-gigabyte `.pgv3data` shards so 10M–20M+ samples train in < 2 GiB RAM
on CUDA GPUs (`a10g-small` / `l4x1`) with BF16 autocast, label smoothing, game-grouped validation,
and post-hoc temperature calibration baked directly into `val_head` for pure-Rust `src/nn_v3.rs`!
"""
import argparse
import json
import struct
import time
from pathlib import Path

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

FLAT_DIM = 80
MAX_MKT = 10
MKT_DIM = 14
MAX_OPP = 5
OPP_DIM = 20
MAX_CANDS = 10
CAND_DIM = 24
RECORD_FLOATS = (
    FLAT_DIM
    + MAX_MKT * MKT_DIM
    + 1
    + MAX_OPP * OPP_DIM
    + 1
    + MAX_CANDS * CAND_DIM
    + MAX_CANDS
    + 1
    + 5
)  # 578

# Column offsets inside each 578-float record
O_ME = 0
O_MKT = O_ME + FLAT_DIM
O_MKTL = O_MKT + MAX_MKT * MKT_DIM
O_OPP = O_MKTL + 1
O_OPPL = O_OPP + MAX_OPP * OPP_DIM
O_CAND = O_OPPL + 1
O_CP = O_CAND + MAX_CANDS * CAND_DIM
O_CL = O_CP + MAX_CANDS
O_YW = O_CL + 1
O_YP = O_YW + 1
O_YR = O_YP + 1
O_GID = O_YR + 1
O_W = O_GID + 1


class ResBlock(nn.Module):
    def __init__(self, hidden: int, dropout: float):
        super().__init__()
        self.a = nn.Linear(hidden, hidden)
        self.b = nn.Linear(hidden, hidden)
        self.drop = nn.Dropout(dropout)

    def forward(self, h: torch.Tensor) -> torch.Tensor:
        return F.silu(h + self.b(self.drop(F.silu(self.a(h)))))


class PGNetV3(nn.Module):
    def __init__(self, set_dim=96, hidden=384, mid=192, res_blocks=3, pol_dim=96, dropout=0.12):
        super().__init__()
        self.set_dim = set_dim
        self.hidden = hidden
        self.mid = mid
        self.res_count = res_blocks
        self.pol_dim = pol_dim
        self.drop = nn.Dropout(dropout)

        self.plant_enc = nn.Linear(MKT_DIM, set_dim)
        self.opp_enc = nn.Linear(OPP_DIM, set_dim)
        self.fc_in = nn.Linear(FLAT_DIM + 4 * set_dim, hidden)
        self.res_blocks = nn.ModuleList([ResBlock(hidden, dropout) for _ in range(res_blocks)])
        self.val_mid = nn.Linear(hidden, mid)
        self.val_head = nn.Linear(mid, 3)
        self.pol_proj = nn.Linear(hidden, pol_dim)
        self.pol_mid = nn.Linear(pol_dim + CAND_DIM, pol_dim)
        self.pol_head = nn.Linear(pol_dim, 1)

    def pool_set(self, enc_layer: nn.Linear, x: torch.Tensor, lengths: torch.Tensor):
        B, S, _ = x.shape
        h = F.silu(enc_layer(x))
        mask = (torch.arange(S, device=x.device).unsqueeze(0) < lengths.unsqueeze(1)).unsqueeze(-1)
        h_zero = h * mask
        denom = lengths.clamp(min=1).unsqueeze(-1).float()
        mean_pool = h_zero.sum(dim=1) / denom
        h_neg = h.masked_fill(~mask, -1e4)
        max_pool = h_neg.max(dim=1).values
        empty = (lengths == 0).unsqueeze(-1)
        max_pool = torch.where(empty, torch.zeros_like(max_pool), max_pool)
        return mean_pool, max_pool

    def forward(self, me, mkt, mkt_len, opp, opp_len, cands):
        mm, mx = self.pool_set(self.plant_enc, mkt, mkt_len)
        om, ox = self.pool_set(self.opp_enc, opp, opp_len)
        trunk_in = torch.cat([me, mm, mx, om, ox], dim=-1)
        h = self.drop(F.silu(self.fc_in(trunk_in)))
        for rb in self.res_blocks:
            h = rb(h)
        val = self.val_head(self.drop(F.silu(self.val_mid(h))))
        z_pol = F.silu(self.pol_proj(h))
        z_exp = z_pol.unsqueeze(1).expand(-1, cands.shape[1], -1)
        pol_in = torch.cat([z_exp, cands], dim=-1)
        pol_logits = self.pol_head(self.drop(F.silu(self.pol_mid(pol_in)))).squeeze(-1)
        return val, pol_logits


class MemmapShards:
    """Zero-copy indexed reader across multiple `.pgv3data` memmap shards."""

    def __init__(self, paths: list[str]):
        self.shards = []
        self.offsets = [0]
        for p in paths:
            n_floats = Path(p).stat().st_size // 4
            assert n_floats % RECORD_FLOATS == 0, f"corrupt shard {p}"
            n_rows = n_floats // RECORD_FLOATS
            mm = np.memmap(p, dtype="<f4", mode="r", shape=(n_rows, RECORD_FLOATS))
            self.shards.append(mm)
            self.offsets.append(self.offsets[-1] + n_rows)
        self.total = self.offsets[-1]

    def gather(self, global_idx: np.ndarray) -> np.ndarray:
        out = np.empty((len(global_idx), RECORD_FLOATS), dtype=np.float32)
        for s_i, mm in enumerate(self.shards):
            lo, hi = self.offsets[s_i], self.offsets[s_i + 1]
            mask = (global_idx >= lo) & (global_idx < hi)
            if np.any(mask):
                out[mask] = mm[global_idx[mask] - lo]
        return out


def export_pgv3(model: PGNetV3, mean: np.ndarray, inv_std: np.ndarray, out_path: Path):
    out_path.parent.mkdir(parents=True, exist_ok=True)
    with out_path.open("wb") as f:
        f.write(b"PGV3")
        f.write(
            struct.pack(
                "<IIIIIII",
                1,
                FLAT_DIM,
                model.set_dim,
                model.hidden,
                model.mid,
                model.res_count,
                model.pol_dim,
            )
        )
        f.write(mean.astype("<f4").tobytes())
        f.write(inv_std.astype("<f4").tobytes())
        layers = [model.plant_enc, model.opp_enc, model.fc_in]
        for rb in model.res_blocks:
            layers.extend([rb.a, rb.b])
        layers.extend([model.val_mid, model.val_head, model.pol_proj, model.pol_mid, model.pol_head])
        for layer in layers:
            f.write(layer.weight.detach().cpu().float().numpy().astype("<f4").tobytes())
            f.write(layer.bias.detach().cpu().float().numpy().astype("<f4").tobytes())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--data", nargs="+", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--init", default=None)
    parser.add_argument("--save-pt", default=None)
    parser.add_argument("--epochs", type=int, default=14)
    parser.add_argument("--batch-size", type=int, default=4096)
    parser.add_argument("--lr", type=float, default=1.2e-3)
    parser.add_argument("--set-dim", type=int, default=96)
    parser.add_argument("--hidden", type=int, default=384)
    parser.add_argument("--mid", type=int, default=192)
    parser.add_argument("--res-blocks", type=int, default=3)
    parser.add_argument("--pol-dim", type=int, default=96)
    parser.add_argument("--dropout", type=float, default=0.20)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--parity-json", default=None)
    args = parser.parse_args()

    t0 = time.time()
    torch.manual_seed(args.seed)
    np.random.seed(args.seed)
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    use_amp = device.type == "cuda"
    amp_dtype = torch.bfloat16 if (use_amp and torch.cuda.is_bf16_supported()) else torch.float16

    ds = MemmapShards(args.data)
    # Read only game_ids column across shards (tiny ~36 MiB even for 9M rows) for clean game-grouped split!
    gid_chunks = []
    for s_i, mm in enumerate(ds.shards):
        # Namespace game_ids per shard so independent generator workers never collide!
        gid_chunks.append(mm[:, O_GID].astype(np.int64) + s_i * 100_000_000)
    game_ids = np.concatenate(gid_chunks)
    uniq = np.unique(game_ids)
    rng = np.random.default_rng(args.seed)
    rng.shuffle(uniq)
    n_val = max(1, int(len(uniq) * 0.06))
    val_mask = np.isin(game_ids, uniq[:n_val])
    train_idx = np.flatnonzero(~val_mask)
    val_idx = np.flatnonzero(val_mask)
    # Cap val_idx at 400k rows for crisp, fast validation passes
    if len(val_idx) > 400_000:
        val_idx = rng.choice(val_idx, size=400_000, replace=False)
        val_idx.sort()

    # Estimate exact mean/std of `me[80]` from 300k random training samples
    stat_pick = rng.choice(train_idx, size=min(300_000, len(train_idx)), replace=False)
    stat_me = ds.gather(stat_pick)[:, O_ME : O_ME + FLAT_DIM]
    mean = stat_me.mean(axis=0).astype(np.float32)
    std = stat_me.std(axis=0).astype(np.float32)
    inv_std = np.where(std > 1e-5, 1.0 / np.maximum(std, 1e-5), 1.0).astype(np.float32)

    print(
        f"PGNetV3-Large: {ds.total:,} samples across {len(uniq):,} games "
        f"(train={len(train_idx):,}, val={len(val_idx):,}) on {device} "
        f"(arch: set={args.set_dim}, hid={args.hidden}, res={args.res_blocks}, pol={args.pol_dim})",
        flush=True,
    )

    model = PGNetV3(args.set_dim, args.hidden, args.mid, args.res_blocks, args.pol_dim, args.dropout).to(device)
    if args.init and Path(args.init).is_file():
        ckpt = torch.load(args.init, map_location=device, weights_only=False)
        model.load_state_dict(ckpt["model"])
        mean = np.asarray(ckpt["mean"], dtype=np.float32)
        inv_std = np.asarray(ckpt["inv_std"], dtype=np.float32)
        print(f"Warm-started from {args.init}", flush=True)

    n_params = sum(p.numel() for p in model.parameters())
    print(f"Parameters: {n_params:,} ({n_params * 4 / (1024 * 1024):.2f} MiB)", flush=True)
    opt = torch.optim.AdamW(model.parameters(), lr=args.lr, weight_decay=5e-3)
    sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, T_max=args.epochs)
    mean_t = torch.from_numpy(mean).to(device)
    inv_std_t = torch.from_numpy(inv_std).to(device)

    def unpack_to_device(arr: np.ndarray):
        t = torch.from_numpy(arr).to(device, non_blocking=True)
        me = torch.clamp((t[:, O_ME : O_ME + FLAT_DIM] - mean_t) * inv_std_t, -10.0, 10.0)
        mkt = t[:, O_MKT : O_MKT + MAX_MKT * MKT_DIM].view(-1, MAX_MKT, MKT_DIM)
        ml = t[:, O_MKTL].long()
        opp = t[:, O_OPP : O_OPP + MAX_OPP * OPP_DIM].view(-1, MAX_OPP, OPP_DIM)
        ol = t[:, O_OPPL].long()
        cands = t[:, O_CAND : O_CAND + MAX_CANDS * CAND_DIM].view(-1, MAX_CANDS, CAND_DIM)
        cp = t[:, O_CP : O_CP + MAX_CANDS]
        cl = t[:, O_CL].long()
        yw = t[:, O_YW]
        yp = t[:, O_YP]
        yr = t[:, O_YR]
        w = t[:, O_W]
        return me, mkt, ml, opp, ol, cands, cp, cl, yw, yp, yr, w

    def compute_losses(val_out, pol_logits, cp, clen, yw, yp, yr, w, smooth: float = 0.02):
        val_out = val_out.float()
        pol_logits = pol_logits.float()
        yw_target = yw * (1.0 - smooth) + smooth * 0.25 if smooth > 0.0 else yw
        l_win = F.binary_cross_entropy_with_logits(val_out[:, 0], yw_target, reduction="none")
        l_win_raw = F.binary_cross_entropy_with_logits(val_out[:, 0], yw, reduction="none")
        l_pow = F.smooth_l1_loss(val_out[:, 1], yp, reduction="none") * 0.15
        l_rank = F.binary_cross_entropy_with_logits(val_out[:, 2], yr, reduction="none") * 0.5
        K = pol_logits.shape[1]
        cmask = torch.arange(K, device=pol_logits.device).unsqueeze(0) < clen.unsqueeze(1)
        masked_logits = pol_logits.masked_fill(~cmask, -1e9)
        log_p = F.log_softmax(masked_logits, dim=-1)
        l_pol = -(cp * log_p.masked_fill(~cmask, 0.0)).sum(dim=-1)
        has_pol = (clen >= 2).float()
        total = ((l_win * 1.2 + l_pow + l_rank + l_pol * has_pol * 0.70) * w).mean()
        return total, l_win_raw.mean(), (val_out[:, 1] - yp).abs().mean(), (l_pol * has_pol).sum(), has_pol.sum(), masked_logits

    # Process in 512k-row shuffled chunks from disk so memmap reads stay sequential & super fast!
    CHUNK = 524_288
    best_val = float("inf")
    best_state = None

    for epoch in range(1, args.epochs + 1):
        ep_t0 = time.time()
        model.train()
        rng.shuffle(train_idx)
        t_loss = 0.0
        nb = 0
        for cs in range(0, len(train_idx), CHUNK):
            cidx = train_idx[cs : cs + CHUNK]
            # Sort indices within chunk for fast sequential OS page cache hits, then shuffle in RAM!
            order = np.argsort(cidx)
            chunk_arr = ds.gather(cidx[order])
            perm = rng.permutation(len(chunk_arr))
            chunk_arr = chunk_arr[perm]
            for i in range(0, len(chunk_arr), args.batch_size):
                batch_np = chunk_arr[i : i + args.batch_size]
                b_me, b_mkt, b_ml, b_opp, b_ol, b_c, b_cp, b_cl, b_yw, b_yp, b_yr, b_w = unpack_to_device(batch_np)
                with torch.amp.autocast(device_type=device.type, dtype=amp_dtype, enabled=use_amp):
                    vo, pl = model(b_me, b_mkt, b_ml, b_opp, b_ol, b_c)
                    loss, _, _, _, _, _ = compute_losses(vo, pl, b_cp, b_cl, b_yw, b_yp, b_yr, b_w, smooth=0.02)
                opt.zero_grad(set_to_none=True)
                loss.backward()
                torch.nn.utils.clip_grad_norm_(model.parameters(), 2.0)
                opt.step()
                t_loss += loss.item()
                nb += 1
        sched.step()

        model.eval()
        v_bce_sum = v_brier_sum = v_pow_sum = v_pol_sum = v_top1_sum = 0.0
        v_cnt = 0
        v_pol_cnt = 0.0
        with torch.no_grad():
            for i in range(0, len(val_idx), 8192):
                batch_np = ds.gather(val_idx[i : i + 8192])
                b_me, b_mkt, b_ml, b_opp, b_ol, b_c, b_cp, b_cl, b_yw, b_yp, b_yr, b_w = unpack_to_device(batch_np)
                with torch.amp.autocast(device_type=device.type, dtype=amp_dtype, enabled=use_amp):
                    vo, pl = model(b_me, b_mkt, b_ml, b_opp, b_ol, b_c)
                _, lbce, lpow, lpol_sum, has_pol_cnt, mlog = compute_losses(
                    vo, pl, b_cp, b_cl, b_yw, b_yp, b_yr, b_w, smooth=0.0
                )
                prob = torch.sigmoid(vo[:, 0].float())
                brier = ((prob - b_yw) ** 2).mean()
                has_mask = b_cl >= 2
                bs = len(batch_np)
                v_bce_sum += lbce.item() * bs
                v_brier_sum += brier.item() * bs
                v_pow_sum += lpow.item() * bs
                v_pol_sum += lpol_sum.item()
                if has_mask.any():
                    v_top1_sum += (mlog[has_mask].argmax(dim=-1) == b_cp[has_mask].argmax(dim=-1)).float().sum().item()
                v_pol_cnt += has_pol_cnt.item()
                v_cnt += bs
        v_bce = v_bce_sum / v_cnt
        v_brier = v_brier_sum / v_cnt
        v_pow = v_pow_sum / v_cnt
        v_pol = v_pol_sum / max(1.0, v_pol_cnt)
        v_top1 = v_top1_sum / max(1.0, v_pol_cnt)
        v_score = 1.5 * v_bce + 0.08 * v_pow + 0.8 * v_pol
        if v_score < best_val:
            best_val = v_score
            best_state = {k: v.detach().cpu().float().clone() for k, v in model.state_dict().items()}
        print(
            f"epoch {epoch:2d}/{args.epochs} ({time.time()-ep_t0:.1f}s): train={t_loss/nb:.4f} | "
            f"val_bce={v_bce:.4f} brier={v_brier:.4f} pow_MAE={v_pow:.2f} pol_ce={v_pol:.4f} pol_top1={v_top1*100:.1f}%",
            flush=True,
        )

    model.load_state_dict(best_state)
    model.eval()

    # Post-hoc temperature scaling on validation set (strict FP32)
    val_logits_list, val_yw_list = [], []
    with torch.no_grad():
        for i in range(0, len(val_idx), 8192):
            batch_np = ds.gather(val_idx[i : i + 8192])
            b_me, b_mkt, b_ml, b_opp, b_ol, b_c, _, _, b_yw, _, _, _ = unpack_to_device(batch_np)
            vo, _ = model(b_me, b_mkt, b_ml, b_opp, b_ol, b_c)
            val_logits_list.append(vo[:, 0].cpu().float())
            val_yw_list.append(b_yw.cpu().float())
    all_logits = torch.cat(val_logits_list)
    all_yw = torch.cat(val_yw_list)
    best_T = 1.0
    raw_bce = F.binary_cross_entropy_with_logits(all_logits, all_yw).item()
    best_cal_bce = raw_bce
    for t_cand in np.linspace(0.7, 3.5, 57):
        bce_t = F.binary_cross_entropy_with_logits(all_logits / float(t_cand), all_yw).item()
        if bce_t < best_cal_bce:
            best_cal_bce = bce_t
            best_T = float(t_cand)
    raw_brier = ((torch.sigmoid(all_logits) - all_yw) ** 2).mean().item()
    cal_brier = ((torch.sigmoid(all_logits / best_T) - all_yw) ** 2).mean().item()
    if abs(best_T - 1.0) > 0.02:
        with torch.no_grad():
            model.val_head.weight[0] /= best_T
            model.val_head.bias[0] /= best_T
        best_state = {k: v.detach().cpu().float().clone() for k, v in model.state_dict().items()}
    print(
        f"Temperature calibration: T={best_T:.2f} | val_bce {raw_bce:.4f}->{best_cal_bce:.4f} | "
        f"brier {raw_brier:.4f}->{cal_brier:.4f}",
        flush=True,
    )

    out_path = Path(args.out)
    export_pgv3(model, mean, inv_std, out_path)
    if args.save_pt:
        torch.save(
            {
                "model": best_state,
                "mean": mean.tolist(),
                "inv_std": inv_std.tolist(),
                "arch": {
                    "set_dim": args.set_dim,
                    "hidden": args.hidden,
                    "mid": args.mid,
                    "res_blocks": args.res_blocks,
                    "pol_dim": args.pol_dim,
                },
            },
            args.save_pt,
        )
    print(
        f"Exported {out_path} ({n_params:,} params, {out_path.stat().st_size/1024:.1f} KiB) in {time.time()-t0:.1f}s",
        flush=True,
    )

    if args.parity_json:
        pick_arr = ds.gather(val_idx[:12])
        b_me, b_mkt, b_ml, b_opp, b_ol, b_c, _, b_cl, _, _, _, _ = unpack_to_device(pick_arr)
        with torch.no_grad():
            vo, pl = model(b_me, b_mkt, b_ml, b_opp, b_ol, b_c)
            vo = vo.cpu().float().numpy()
            pl = pl.cpu().float().numpy()
        rows = []
        for k in range(len(pick_arr)):
            cl = int(pick_arr[k, O_CL])
            rows.append(
                {
                    "me": pick_arr[k, O_ME : O_ME + FLAT_DIM].tolist(),
                    "market": pick_arr[k, O_MKT : O_MKT + MAX_MKT * MKT_DIM].reshape(MAX_MKT, MKT_DIM).tolist(),
                    "marketLen": int(pick_arr[k, O_MKTL]),
                    "opps": pick_arr[k, O_OPP : O_OPP + MAX_OPP * OPP_DIM].reshape(MAX_OPP, OPP_DIM).tolist(),
                    "oppsLen": int(pick_arr[k, O_OPPL]),
                    "cands": pick_arr[k, O_CAND : O_CAND + MAX_CANDS * CAND_DIM]
                    .reshape(MAX_CANDS, CAND_DIM)[:cl]
                    .tolist(),
                    "winProb": float(1.0 / (1.0 + np.exp(-vo[k, 0]))),
                    "projectedPowered": float(np.clip(vo[k, 1], 0.0, 25.0)),
                    "rankScore": float(1.0 / (1.0 + np.exp(-vo[k, 2]))),
                    "polLogits": pl[k, :cl].tolist(),
                }
            )
        Path(args.parity_json).write_text(json.dumps(rows))


if __name__ == "__main__":
    main()
