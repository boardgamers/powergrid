//! Pure-Rust DeepSets Joint Value + Candidate Policy Network (`PGNetV3`, binary format `PGV3`).
//!
//! Zero external runtime dependencies (~380k params ≈ 1.5 MiB, ~280 us/state + ~4 us/candidate):
//!   - Market Plant Set Encoder:   Linear(14 -> 64) + SiLU -> mean+max pool (128)
//!   - Opponent Seat Set Encoder:  Linear(20 -> 64) + SiLU -> mean+max pool (128)
//!   - Shared State Trunk:         concat(me[80], mkt[128], opp[128])=336 -> Linear(336->256) + 2×ResBlock(256) -> z[256]
//!   - Value Head:                 z[256] -> Linear(256->128) + SiLU -> Linear(128->3) [win_logit, proj_powered, rank_logit]
//!   - Candidate Policy Head:      z_pol = SiLU(Linear(256->64)(z)); concat(z_pol[64], cand[24]) -> Linear(88->64) + SiLU -> Linear(64->1)

use crate::features::{
    CANDIDATE_DIM, FLAT_STATE_DIM, MARKET_PLANT_DIM, OPP_SEAT_DIM, StateSetEncoding,
    extract_set_encoding, extract_state_features,
};
use crate::nn::{LinearLayer, ResBlock, SeatPrediction};
use crate::search::Evaluator;
use crate::state::GameState;
use crate::types::{MAX_PLAYERS, Phase};
use std::fs;
use std::path::Path;

const MAGIC: &[u8; 4] = b"PGV3";
const VERSION: u32 = 1;

#[inline]
fn silu(x: f32) -> f32 {
    x / (1.0 + (-x).exp())
}

#[inline]
fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

#[derive(Debug, Clone)]
pub struct PGNetV3 {
    pub set_dim: usize, // 64
    pub hidden: usize,  // 256
    pub mid: usize,     // 128
    pub pol_dim: usize, // 64
    pub me_mean: Vec<f32>,
    pub me_inv_std: Vec<f32>,
    pub plant_enc: LinearLayer, // 14 -> set_dim
    pub opp_enc: LinearLayer,   // 20 -> set_dim
    pub fc_in: LinearLayer,     // (80 + 4*set_dim) -> hidden
    pub res_blocks: Vec<ResBlock>,
    pub val_mid: LinearLayer,  // hidden -> mid
    pub val_head: LinearLayer, // mid -> 3
    pub pol_proj: LinearLayer, // hidden -> pol_dim
    pub pol_mid: LinearLayer,  // (pol_dim + 24) -> pol_dim
    pub pol_head: LinearLayer, // pol_dim -> 1
}

/// Cached trunk embedding for a `(GameState, seat)` so scoring K candidate moves takes only ~4 us each!
pub struct StateEmbedding {
    pub value: SeatPrediction,
    pub z_pol: Vec<f32>,
}

impl PGNetV3 {
    pub fn load_file(path: impl AsRef<Path>) -> Result<Self, String> {
        let bytes = fs::read(path.as_ref()).map_err(|e| format!("read pgv3: {e}"))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 32 || &bytes[0..4] != MAGIC {
            return Err("invalid PGV3 magic".into());
        }
        let mut c = 4usize;
        let read_u32 = |c: &mut usize| -> Result<u32, String> {
            if *c + 4 > bytes.len() {
                return Err("truncated PGV3 header".into());
            }
            let v = u32::from_le_bytes(bytes[*c..*c + 4].try_into().unwrap());
            *c += 4;
            Ok(v)
        };
        let read_f32s = |c: &mut usize, count: usize| -> Result<Vec<f32>, String> {
            let need = count * 4;
            if *c + need > bytes.len() {
                return Err(format!("truncated PGV3 payload at {}", *c));
            }
            let mut out = Vec::with_capacity(count);
            for ch in bytes[*c..*c + need].chunks_exact(4) {
                out.push(f32::from_le_bytes(ch.try_into().unwrap()));
            }
            *c += need;
            Ok(out)
        };

        let ver = read_u32(&mut c)?;
        if ver != VERSION {
            return Err(format!("unsupported PGV3 version {ver}"));
        }
        let in_me = read_u32(&mut c)? as usize;
        let set_dim = read_u32(&mut c)? as usize;
        let hidden = read_u32(&mut c)? as usize;
        let mid = read_u32(&mut c)? as usize;
        let res_count = read_u32(&mut c)? as usize;
        let pol_dim = read_u32(&mut c)? as usize;
        if in_me != FLAT_STATE_DIM {
            return Err(format!("PGV3 me_dim mismatch: {in_me} != {FLAT_STATE_DIM}"));
        }

        let me_mean = read_f32s(&mut c, FLAT_STATE_DIM)?;
        let me_inv_std = read_f32s(&mut c, FLAT_STATE_DIM)?;

        let mut read_linear = |i: usize, o: usize| -> Result<LinearLayer, String> {
            let weight = read_f32s(&mut c, i * o)?;
            let bias = read_f32s(&mut c, o)?;
            Ok(LinearLayer {
                in_dim: i,
                out_dim: o,
                weight,
                bias,
            })
        };

        let plant_enc = read_linear(MARKET_PLANT_DIM, set_dim)?;
        let opp_enc = read_linear(OPP_SEAT_DIM, set_dim)?;
        let trunk_in = FLAT_STATE_DIM + 4 * set_dim;
        let fc_in = read_linear(trunk_in, hidden)?;
        let mut res_blocks = Vec::with_capacity(res_count);
        for _ in 0..res_count {
            let a = read_linear(hidden, hidden)?;
            let b = read_linear(hidden, hidden)?;
            res_blocks.push(ResBlock { a, b });
        }
        let val_mid = read_linear(hidden, mid)?;
        let val_head = read_linear(mid, 3)?;
        let pol_proj = read_linear(hidden, pol_dim)?;
        let pol_mid = read_linear(pol_dim + CANDIDATE_DIM, pol_dim)?;
        let pol_head = read_linear(pol_dim, 1)?;

        Ok(Self {
            set_dim,
            hidden,
            mid,
            pol_dim,
            me_mean,
            me_inv_std,
            plant_enc,
            opp_enc,
            fc_in,
            res_blocks,
            val_mid,
            val_head,
            pol_proj,
            pol_mid,
            pol_head,
        })
    }

    /// Forward pass through DeepSets encoders + shared trunk + Value Head + Policy projection.
    pub fn evaluate_set(&self, enc: &StateSetEncoding) -> StateEmbedding {
        let sd = self.set_dim;

        // 1. Pool market plants (mean + max)
        let mut mkt_mean = vec![0.0f32; sd];
        let mut mkt_max = vec![f32::NEG_INFINITY; sd];
        let mut buf = vec![0.0f32; sd];
        if enc.market_len > 0 {
            for k in 0..enc.market_len {
                self.plant_enc.forward(&enc.market[k], &mut buf);
                for j in 0..sd {
                    let v = silu(buf[j]);
                    mkt_mean[j] += v;
                    if v > mkt_max[j] {
                        mkt_max[j] = v;
                    }
                }
            }
            let inv = 1.0 / (enc.market_len as f32);
            for j in 0..sd {
                mkt_mean[j] *= inv;
            }
        } else {
            mkt_max.fill(0.0);
        }

        // 2. Pool opponent seats (mean + max)
        let mut opp_mean = vec![0.0f32; sd];
        let mut opp_max = vec![f32::NEG_INFINITY; sd];
        if enc.opps_len > 0 {
            for k in 0..enc.opps_len {
                self.opp_enc.forward(&enc.opps[k], &mut buf);
                for j in 0..sd {
                    let v = silu(buf[j]);
                    opp_mean[j] += v;
                    if v > opp_max[j] {
                        opp_max[j] = v;
                    }
                }
            }
            let inv = 1.0 / (enc.opps_len as f32);
            for j in 0..sd {
                opp_mean[j] *= inv;
            }
        } else {
            opp_max.fill(0.0);
        }

        // 3. Concatenate normalized `me[80]` + `mkt_mean` + `mkt_max` + `opp_mean` + `opp_max`
        let mut trunk_in = Vec::with_capacity(FLAT_STATE_DIM + 4 * sd);
        for i in 0..FLAT_STATE_DIM {
            trunk_in.push(((enc.me[i] - self.me_mean[i]) * self.me_inv_std[i]).clamp(-10.0, 10.0));
        }
        trunk_in.extend_from_slice(&mkt_mean);
        trunk_in.extend_from_slice(&mkt_max);
        trunk_in.extend_from_slice(&opp_mean);
        trunk_in.extend_from_slice(&opp_max);

        // 4. Shared residual trunk
        let mut h = vec![0.0f32; self.hidden];
        let mut tmp = vec![0.0f32; self.hidden];
        let mut h2 = vec![0.0f32; self.hidden];
        self.fc_in.forward(&trunk_in, &mut h);
        for v in &mut h {
            *v = silu(*v);
        }
        for rb in &self.res_blocks {
            rb.a.forward(&h, &mut tmp);
            for v in &mut tmp {
                *v = silu(*v);
            }
            rb.b.forward(&tmp, &mut h2);
            for i in 0..self.hidden {
                h[i] = silu(h[i] + h2[i]);
            }
        }

        // 5. Value head
        let mut vm = vec![0.0f32; self.mid];
        let mut vout = [0.0f32; 3];
        self.val_mid.forward(&h, &mut vm);
        for v in &mut vm {
            *v = silu(*v);
        }
        self.val_head.forward(&vm, &mut vout);

        // 6. Policy state projection
        let mut z_pol = vec![0.0f32; self.pol_dim];
        self.pol_proj.forward(&h, &mut z_pol);
        for v in &mut z_pol {
            *v = silu(*v);
        }

        StateEmbedding {
            value: SeatPrediction {
                win_prob: sigmoid(vout[0]),
                projected_powered: vout[1].clamp(0.0, 25.0),
                rank_score: sigmoid(vout[2]),
            },
            z_pol,
        }
    }

    /// Score a single candidate move feature vector against a cached `StateEmbedding` (~4 us!).
    pub fn score_candidate(&self, emb: &StateEmbedding, cand: &[f32; CANDIDATE_DIM]) -> f32 {
        let mut inp = Vec::with_capacity(self.pol_dim + CANDIDATE_DIM);
        inp.extend_from_slice(&emb.z_pol);
        inp.extend_from_slice(cand);
        let mut mid = vec![0.0f32; self.pol_dim];
        let mut out = [0.0f32; 1];
        self.pol_mid.forward(&inp, &mut mid);
        for v in &mut mid {
            *v = silu(*v);
        }
        self.pol_head.forward(&mid, &mut out);
        out[0]
    }

    /// Predict normalized win probabilities & projected powered cities for all active seats.
    pub fn predict_all_seats(&self, g: &GameState) -> [SeatPrediction; MAX_PLAYERS] {
        let sf = extract_state_features(g);
        let n = g.num_players();
        let zero = SeatPrediction {
            win_prob: 0.0,
            projected_powered: 0.0,
            rank_score: 0.0,
        };
        let mut preds = [zero; MAX_PLAYERS];
        let mut wp_sum = 0.0f32;
        for pid in 0..n {
            let enc = extract_set_encoding(g, &sf, pid);
            preds[pid] = self.evaluate_set(&enc).value;
            wp_sum += preds[pid].win_prob;
        }
        if wp_sum > 1e-6 {
            for pid in 0..n {
                preds[pid].win_prob /= wp_sum;
            }
        }
        preds
    }
}

/// Hybrid `Evaluator` backed by `PGNetV3` + optional small ValueTable leaf anchor (`vt_blend = 0.15`).
#[derive(Debug, Clone)]
pub struct NeuralV3Evaluator {
    pub net: PGNetV3,
    pub vt_blend: f64,
    pub vt_weights: crate::bot::ValueWeights,
}

impl NeuralV3Evaluator {
    pub fn new(net: PGNetV3, vt_blend: f64) -> Self {
        Self {
            net,
            vt_blend,
            vt_weights: crate::bot::ValueWeights::default(),
        }
    }
}

impl Evaluator for NeuralV3Evaluator {
    fn eval_all(&self, g: &GameState) -> [f64; MAX_PLAYERS] {
        let preds = self.net.predict_all_seats(g);
        let mut out = [0.0f64; MAX_PLAYERS];
        for i in 0..g.num_players() {
            out[i] = (preds[i].win_prob as f64) * 100.0
                + (preds[i].rank_score as f64) * 15.0
                + (preds[i].projected_powered as f64) * 1.5;
        }
        out
    }

    fn eval_relative(&self, g: &GameState, pid: u8) -> f64 {
        let me = pid as usize;
        if g.phase == Phase::GameEnd {
            let my_p = g.players[me].cities_powered as i32;
            let my_m = g.players[me].money;
            let my_c = g.players[me].cities_count as i32;
            let my_key = (my_p, my_m, my_c);
            let mut best_opp = (-1i32, i32::MIN, -1i32);
            let mut max_all = my_key;
            for (i, pl) in g.players.iter().enumerate() {
                let key = (pl.cities_powered as i32, pl.money, pl.cities_count as i32);
                if key > max_all {
                    max_all = key;
                }
                if i != me && key > best_opp {
                    best_opp = key;
                }
            }
            let num_tied = g
                .players
                .iter()
                .filter(|pl| {
                    (pl.cities_powered as i32, pl.money, pl.cities_count as i32) == max_all
                })
                .count() as f64;
            let outcome = if my_key == max_all {
                10_000.0 / num_tied
            } else {
                -10_000.0
            };
            let margin = ((my_p - best_opp.0) as f64) * 200.0
                + ((my_m - best_opp.1) as f64) * 1.0
                + ((my_c - best_opp.2) as f64) * 2.0;
            return outcome + margin;
        }
        let vals = self.eval_all(g);
        let my_v = vals[me];
        let mut best_opp = f64::NEG_INFINITY;
        let mut sum_opp = 0.0;
        let mut cnt = 0.0;
        for i in 0..g.num_players() {
            if i == me {
                continue;
            }
            if vals[i] > best_opp {
                best_opp = vals[i];
            }
            sum_opp += vals[i];
            cnt += 1.0;
        }
        let mean_opp = if cnt > 0.0 { sum_opp / cnt } else { 0.0 };
        let nn_rel = my_v - (0.65 * best_opp + 0.35 * mean_opp);
        if self.vt_blend > 0.0 {
            nn_rel + self.vt_blend * crate::bot::eval_position(g, pid, &self.vt_weights)
        } else {
            nn_rel
        }
    }
}
