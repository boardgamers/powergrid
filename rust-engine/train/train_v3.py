#!/usr/bin/env python3
"""
Train `PGNetV3` (DeepSets Market + Opponent Set Encoders + Shared ResNet Trunk
+ Joint Value Head + Candidate Policy Head) on `.pgv3data` shards (top-Elo human
corpus + AlphaZero MCTS self-play) and export exact `PGV3` binary for pure-Rust `src/nn_v3.rs`!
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


class ResBlock(nn.Module):
    def __init__(self, hidden: int, dropout: float):
        super().__init__()
        self.a = nn.Linear(hidden, hidden)
        self.b = nn.Linear(hidden, hidden)
        self.drop = nn.Dropout(dropout)

    def forward(self, h: torch.Tensor) -> torch.Tensor:
        return F.silu(h + self.b(self.drop(F.silu(self.a(h)))))


class PGNetV3(nn.Module):
    def __init__(self, set_dim=64, hidden=256, mid=128, res_blocks=2, pol_dim=64, dropout=0.15):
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
        # x: [B, S, D], lengths: [B]
        B, S, _ = x.shape
        h = F.silu(enc_layer(x))  # [B, S, set_dim]
        mask = (torch.arange(S, device=x.device).unsqueeze(0) < lengths.unsqueeze(1)).unsqueeze(-1)
        h_zero = h * mask
        denom = lengths.clamp(min=1).unsqueeze(-1).float()
        mean_pool = h_zero.sum(dim=1) / denom
        h_neg = h.masked_fill(~mask, -1e9)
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
        z_pol = F.silu(self.pol_proj(h))  # [B, pol_dim]
        z_exp = z_pol.unsqueeze(1).expand(-1, cands.shape[1], -1)
        pol_in = torch.cat([z_exp, cands], dim=-1)  # [B, K, pol_dim + CAND_DIM]
        pol_logits = self.pol_head(self.drop(F.silu(self.pol_mid(pol_in)))).squeeze(-1)  # [B, K]
        return val, pol_logits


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
            f.write(layer.weight.detach().cpu().numpy().astype("<f4").tobytes())
            f.write(layer.bias.detach().cpu().numpy().astype("<f4").tobytes())


def load_shards(paths: list[str]) -> np.ndarray:
    arrs = []
    for p in paths:
        a = np.fromfile(p, dtype="<f4")
        assert a.size % RECORD_FLOATS == 0, f"corrupt shard {p}"
        arrs.append(a.reshape(-1, RECORD_FLOATS))
    return np.concatenate(arrs, axis=0)


def slice_batch(arr: np.ndarray):
    o = 0
    me = arr[:, o : o + FLAT_DIM]; o += FLAT_DIM
    mkt = arr[:, o : o + MAX_MKT * MKT_DIM].reshape(-1, MAX_MKT, MKT_DIM); o += MAX_MKT * MKT_DIM
    mkt_len = arr[:, o].astype(np.int64); o += 1
    opp = arr[:, o : o + MAX_OPP * OPP_DIM].reshape(-1, MAX_OPP, OPP_DIM); o += MAX_OPP * OPP_DIM
    opp_len = arr[:, o].astype(np.int64); o += 1
    cands = arr[:, o : o + MAX_CANDS * CAND_DIM].reshape(-1, MAX_CANDS, CAND_DIM); o += MAX_CANDS * CAND_DIM
    cand_probs = arr[:, o : o + MAX_CANDS]; o += MAX_CANDS
    cand_len = arr[:, o].astype(np.int64); o += 1
    y_win = arr[:, o]; y_pow = arr[:, o + 1]; y_rank = arr[:, o + 2]
    game_ids = arr[:, o + 3].astype(np.int64)
    weights = arr[:, o + 4]
    return me, mkt, mkt_len, opp, opp_len, cands, cand_probs, cand_len, y_win, y_pow, y_rank, game_ids, weights


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--data", nargs="+", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--init", default=None, help="Optional checkpoint .pt to warm-start from")
    parser.add_argument("--save-pt", default=None)
    parser.add_argument("--epochs", type=int, default=16)
    parser.add_argument("--batch-size", type=int, default=1024)
    parser.add_argument("--lr", type=float, default=1.2e-3)
    parser.add_argument("--set-dim", type=int, default=64)
    parser.add_argument("--hidden", type=int, default=256)
    parser.add_argument("--mid", type=int, default=128)
    parser.add_argument("--res-blocks", type=int, default=2)
    parser.add_argument("--pol-dim", type=int, default=64)
    parser.add_argument("--dropout", type=float, default=0.15)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--parity-json", default=None)
    args = parser.parse_args()

    t0 = time.time()
    torch.manual_seed(args.seed)
    np.random.seed(args.seed)
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")

    raw = load_shards(args.data)
    me, mkt, mkt_len, opp, opp_len, cands, cand_probs, cand_len, y_win, y_pow, y_rank, game_ids, weights = slice_batch(raw)

    uniq = np.unique(game_ids)
    rng = np.random.default_rng(args.seed)
    rng.shuffle(uniq)
    n_val = max(1, int(len(uniq) * 0.08))
    val_mask = np.isin(game_ids, uniq[:n_val])
    train_mask = ~val_mask

    mean = me[train_mask].mean(axis=0).astype(np.float32)
    std = me[train_mask].std(axis=0).astype(np.float32)
    inv_std = np.where(std > 1e-5, 1.0 / np.maximum(std, 1e-5), 1.0).astype(np.float32)

    me_norm = np.clip((me - mean) * inv_std, -10.0, 10.0).astype(np.float32)

    print(
        f"PGNetV3: {len(raw):,} samples across {len(uniq):,} games "
        f"(train={train_mask.sum():,}, val={val_mask.sum():,}) on {device}",
        flush=True,
    )

    model = PGNetV3(args.set_dim, args.hidden, args.mid, args.res_blocks, args.pol_dim, args.dropout).to(device)
    if args.init and Path(args.init).is_file():
        ckpt = torch.load(args.init, map_location=device, weights_only=False)
        model.load_state_dict(ckpt["model"])
        mean = np.asarray(ckpt["mean"], dtype=np.float32)
        inv_std = np.asarray(ckpt["inv_std"], dtype=np.float32)
        me_norm = np.clip((me - mean) * inv_std, -10.0, 10.0).astype(np.float32)
        print(f"Warm-started from {args.init}", flush=True)

    n_params = sum(p.numel() for p in model.parameters())
    opt = torch.optim.AdamW(model.parameters(), lr=args.lr, weight_decay=2.5e-3)
    sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, T_max=args.epochs)

    train_idx = np.flatnonzero(train_mask)
    val_idx = np.flatnonzero(val_mask)

    def make_batch(idx_np):
        return (
            torch.from_numpy(me_norm[idx_np]).to(device),
            torch.from_numpy(mkt[idx_np]).to(device),
            torch.from_numpy(mkt_len[idx_np]).to(device),
            torch.from_numpy(opp[idx_np]).to(device),
            torch.from_numpy(opp_len[idx_np]).to(device),
            torch.from_numpy(cands[idx_np]).to(device),
            torch.from_numpy(cand_probs[idx_np]).to(device),
            torch.from_numpy(cand_len[idx_np]).to(device),
            torch.from_numpy(y_win[idx_np]).to(device),
            torch.from_numpy(y_pow[idx_np]).to(device),
            torch.from_numpy(y_rank[idx_np]).to(device),
            torch.from_numpy(weights[idx_np]).to(device),
        )

    def compute_losses(val_out, pol_logits, cp, clen, yw, yp, yr, w, smooth: float = 0.02):
        # Slight label smoothing during training prevents overconfident/jittery win-prob spikes!
        yw_target = yw * (1.0 - smooth) + smooth * 0.25 if smooth > 0.0 else yw
        l_win = F.binary_cross_entropy_with_logits(val_out[:, 0], yw_target, reduction="none")
        l_win_raw = F.binary_cross_entropy_with_logits(val_out[:, 0], yw, reduction="none")
        l_pow = F.smooth_l1_loss(val_out[:, 1], yp, reduction="none") * 0.15
        l_rank = F.binary_cross_entropy_with_logits(val_out[:, 2], yr, reduction="none") * 0.5
        # Masked policy cross-entropy against target distribution `cp`
        K = pol_logits.shape[1]
        cmask = torch.arange(K, device=pol_logits.device).unsqueeze(0) < clen.unsqueeze(1)
        masked_logits = pol_logits.masked_fill(~cmask, -1e9)
        log_p = F.log_softmax(masked_logits, dim=-1)
        l_pol = -(cp * log_p.masked_fill(~cmask, 0.0)).sum(dim=-1)
        has_pol = (clen >= 2).float()
        l_pol_weighted = l_pol * has_pol * 0.70
        total = ((l_win * 1.2 + l_pow + l_rank + l_pol_weighted) * w).mean()
        return total, l_win_raw.mean(), (val_out[:, 1] - yp).abs().mean(), l_pol.sum(), has_pol.sum(), masked_logits

    best_val = float("inf")
    best_state = None

    for epoch in range(1, args.epochs + 1):
        model.train()
        rng.shuffle(train_idx)
        t_loss = 0.0
        nb = 0
        for i in range(0, len(train_idx), args.batch_size):
            b = train_idx[i : i + args.batch_size]
            b_me, b_mkt, b_ml, b_opp, b_ol, b_c, b_cp, b_cl, b_yw, b_yp, b_yr, b_w = make_batch(b)
            vo, pl = model(b_me, b_mkt, b_ml, b_opp, b_ol, b_c)
            loss, _, _, _, _, _ = compute_losses(vo, pl, b_cp, b_cl, b_yw, b_yp, b_yr, b_w, smooth=0.02)
            opt.zero_grad()
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 2.0)
            opt.step()
            t_loss += loss.item()
            nb += 1
        sched.step()

        # Validation (unsmoothed BCE + Brier + Policy CE/Top1 on policy-bearing samples only!)
        model.eval()
        v_bce_sum = v_brier_sum = v_pow_sum = v_pol_sum = v_top1_sum = 0.0
        v_cnt = 0
        v_pol_cnt = 0.0
        with torch.no_grad():
            for i in range(0, len(val_idx), 2048):
                b = val_idx[i : i + 2048]
                b_me, b_mkt, b_ml, b_opp, b_ol, b_c, b_cp, b_cl, b_yw, b_yp, b_yr, b_w = make_batch(b)
                vo, pl = model(b_me, b_mkt, b_ml, b_opp, b_ol, b_c)
                _, lbce, lpow, lpol_sum, has_pol_cnt, mlog = compute_losses(
                    vo, pl, b_cp, b_cl, b_yw, b_yp, b_yr, b_w, smooth=0.0
                )
                prob = torch.sigmoid(vo[:, 0])
                brier = ((prob - b_yw) ** 2).mean()
                has_mask = b_cl >= 2
                bs = len(b)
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
        # Prioritize well-calibrated Value Head + accurate Policy Head
        v_score = 1.5 * v_bce + 0.08 * v_pow + 0.8 * v_pol
        if v_score < best_val:
            best_val = v_score
            best_state = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}
        if epoch == 1 or epoch % 2 == 0 or epoch == args.epochs:
            print(
                f"epoch {epoch:2d}/{args.epochs}: train={t_loss/nb:.4f} | "
                f"val_bce={v_bce:.4f} brier={v_brier:.4f} pow_MAE={v_pow:.2f} pol_ce={v_pol:.4f} pol_top1={v_top1*100:.1f}%",
                flush=True,
            )

    model.load_state_dict(best_state)
    model.eval()

    # Post-hoc temperature scaling on validation set: eliminates overconfident/jittery win-prob spikes!
    val_logits_list, val_yw_list = [], []
    with torch.no_grad():
        for i in range(0, len(val_idx), 2048):
            b = val_idx[i : i + 2048]
            b_me, b_mkt, b_ml, b_opp, b_ol, b_c, _, _, b_yw, _, _, _ = make_batch(b)
            vo, _ = model(b_me, b_mkt, b_ml, b_opp, b_ol, b_c)
            val_logits_list.append(vo[:, 0].cpu())
            val_yw_list.append(b_yw.cpu())
    all_logits = torch.cat(val_logits_list)
    all_yw = torch.cat(val_yw_list)
    best_T = 1.0
    best_cal_bce = F.binary_cross_entropy_with_logits(all_logits, all_yw).item()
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
        best_state = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}
    print(
        f"Temperature calibration: T={best_T:.2f} | val_bce {F.binary_cross_entropy_with_logits(all_logits, all_yw).item():.4f}->{best_cal_bce:.4f} | "
        f"brier {raw_brier:.4f}->{cal_brier:.4f}",
        flush=True,
    )

    out_path = Path(args.out)
    export_pgv3(model, mean, inv_std, out_path)
    if args.save_pt:
        torch.save({"model": best_state, "mean": mean.tolist(), "inv_std": inv_std.tolist()}, args.save_pt)
    print(
        f"Exported {out_path} ({n_params:,} params, {out_path.stat().st_size/1024:.1f} KiB) in {time.time()-t0:.1f}s",
        flush=True,
    )

    if args.parity_json:
        pick = val_idx[:12]
        b_me, b_mkt, b_ml, b_opp, b_ol, b_c, _, b_cl, _, _, _, _ = make_batch(pick)
        with torch.no_grad():
            vo, pl = model(b_me, b_mkt, b_ml, b_opp, b_ol, b_c)
            vo = vo.cpu().numpy()
            pl = pl.cpu().numpy()
        rows = []
        for k, gi in enumerate(pick):
            cl = int(cand_len[gi])
            rows.append({
                "me": me[gi].tolist(),
                "market": mkt[gi].tolist(),
                "marketLen": int(mkt_len[gi]),
                "opps": opp[gi].tolist(),
                "oppsLen": int(opp_len[gi]),
                "cands": cands[gi, :cl].tolist(),
                "winProb": float(1.0 / (1.0 + np.exp(-vo[k, 0]))),
                "projectedPowered": float(np.clip(vo[k, 1], 0.0, 25.0)),
                "rankScore": float(1.0 / (1.0 + np.exp(-vo[k, 2]))),
                "polLogits": pl[k, :cl].tolist(),
            })
        Path(args.parity_json).write_text(json.dumps(rows))


if __name__ == "__main__":
    main()
