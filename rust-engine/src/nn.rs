//! Pure-Rust Neural Value Network (`PGValueNet-v1`) + `NeuralEvaluator`.
//!
//! Zero external runtime dependencies (no ONNX Runtime, no 50 MiB `.so`!).
//! Loads a compact ~400 KB `.pgvn` binary file containing:
//!   - Input standardization (`mean[72]`, `inv_std[72]`)
//!   - `fc_in`:  Linear(72 -> H) + SiLU
//!   - `res1`:   Linear(H -> H) + SiLU + Linear(H -> H) + residual skip + SiLU
//!   - `fc_mid`: Linear(H -> H/2) + SiLU
//!   - `head`:   Linear(H/2 -> 3):
//!       - `out[0]`: win logit (`sigmoid` -> predicted win share in 0..1)
//!       - `out[1]`: projected final powered cities (directly powers BGS AI Review!)
//!       - `out[2]`: predicted normalized rank score (`1.0` = 1st, `0.0` = last)

use crate::features::{FLAT_STATE_DIM, encode_flat_state, extract_state_features};
use crate::search::Evaluator;
use crate::state::GameState;
use crate::types::{MAX_PLAYERS, Phase};
use std::fs;
use std::path::Path;

const MAGIC: &[u8; 4] = b"PGVN";
const VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub struct LinearLayer {
    pub in_dim: usize,
    pub out_dim: usize,
    /// Row-major weights `[out_dim][in_dim]`.
    pub weight: Vec<f32>,
    pub bias: Vec<f32>,
}

impl LinearLayer {
    #[inline]
    pub fn forward(&self, input: &[f32], out: &mut [f32]) {
        debug_assert_eq!(input.len(), self.in_dim);
        debug_assert_eq!(out.len(), self.out_dim);
        let in_dim = self.in_dim;
        for o in 0..self.out_dim {
            let row = &self.weight[o * in_dim..(o + 1) * in_dim];
            let mut acc = self.bias[o];
            for i in 0..in_dim {
                acc += row[i] * input[i];
            }
            out[o] = acc;
        }
    }
}

#[inline]
fn silu(x: f32) -> f32 {
    x / (1.0 + (-x).exp())
}

#[inline]
fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

#[derive(Debug, Clone)]
pub struct PGValueNet {
    pub in_dim: usize,
    pub hidden: usize,
    pub mid: usize,
    pub mean: Vec<f32>,
    pub inv_std: Vec<f32>,
    pub fc_in: LinearLayer,
    pub res1_a: LinearLayer,
    pub res1_b: LinearLayer,
    pub fc_mid: LinearLayer,
    pub head: LinearLayer,
}

#[derive(Debug, Clone, Copy)]
pub struct SeatPrediction {
    pub win_prob: f32,
    pub projected_powered: f32,
    pub rank_score: f32,
}

impl PGValueNet {
    pub fn load_file(path: impl AsRef<Path>) -> Result<Self, String> {
        let bytes = fs::read(path.as_ref()).map_err(|e| format!("read pgvn: {e}"))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 20 || &bytes[0..4] != MAGIC {
            return Err("invalid PGVN magic".into());
        }
        let mut cursor = 4usize;
        let read_u32 = |c: &mut usize| -> Result<u32, String> {
            if *c + 4 > bytes.len() {
                return Err("truncated PGVN header".into());
            }
            let v = u32::from_le_bytes(bytes[*c..*c + 4].try_into().unwrap());
            *c += 4;
            Ok(v)
        };
        let read_f32s = |c: &mut usize, count: usize| -> Result<Vec<f32>, String> {
            let need = count * 4;
            if *c + need > bytes.len() {
                return Err(format!(
                    "truncated PGVN payload: need {need} bytes at {}",
                    *c
                ));
            }
            let mut out = Vec::with_capacity(count);
            for chunk in bytes[*c..*c + need].chunks_exact(4) {
                out.push(f32::from_le_bytes(chunk.try_into().unwrap()));
            }
            *c += need;
            Ok(out)
        };

        let ver = read_u32(&mut cursor)?;
        if ver != VERSION {
            return Err(format!("unsupported PGVN version {ver}"));
        }
        let in_dim = read_u32(&mut cursor)? as usize;
        let hidden = read_u32(&mut cursor)? as usize;
        let mid = read_u32(&mut cursor)? as usize;
        if in_dim != FLAT_STATE_DIM {
            return Err(format!(
                "PGVN in_dim mismatch: file has {in_dim}, engine expects {FLAT_STATE_DIM}"
            ));
        }

        let mean = read_f32s(&mut cursor, in_dim)?;
        let inv_std = read_f32s(&mut cursor, in_dim)?;

        let mut read_linear = |i: usize, o: usize| -> Result<LinearLayer, String> {
            let weight = read_f32s(&mut cursor, i * o)?;
            let bias = read_f32s(&mut cursor, o)?;
            Ok(LinearLayer {
                in_dim: i,
                out_dim: o,
                weight,
                bias,
            })
        };

        let fc_in = read_linear(in_dim, hidden)?;
        let res1_a = read_linear(hidden, hidden)?;
        let res1_b = read_linear(hidden, hidden)?;
        let fc_mid = read_linear(hidden, mid)?;
        let head = read_linear(mid, 3)?;

        Ok(Self {
            in_dim,
            hidden,
            mid,
            mean,
            inv_std,
            fc_in,
            res1_a,
            res1_b,
            fc_mid,
            head,
        })
    }

    /// Run forward pass on one 72-dim flat feature vector.
    pub fn predict_flat(&self, raw: &[f32; FLAT_STATE_DIM]) -> SeatPrediction {
        let mut x = [0.0f32; FLAT_STATE_DIM];
        for i in 0..FLAT_STATE_DIM {
            x[i] = ((raw[i] - self.mean[i]) * self.inv_std[i]).clamp(-10.0, 10.0);
        }

        let mut h = vec![0.0f32; self.hidden];
        let mut tmp = vec![0.0f32; self.hidden];
        let mut m = vec![0.0f32; self.mid];
        let mut out = [0.0f32; 3];

        self.fc_in.forward(&x, &mut h);
        for v in &mut h {
            *v = silu(*v);
        }

        self.res1_a.forward(&h, &mut tmp);
        for v in &mut tmp {
            *v = silu(*v);
        }
        let mut h2 = vec![0.0f32; self.hidden];
        self.res1_b.forward(&tmp, &mut h2);
        for i in 0..self.hidden {
            h[i] = silu(h[i] + h2[i]);
        }

        self.fc_mid.forward(&h, &mut m);
        for v in &mut m {
            *v = silu(*v);
        }

        self.head.forward(&m, &mut out);
        SeatPrediction {
            win_prob: sigmoid(out[0]),
            projected_powered: out[1].clamp(0.0, 25.0),
            rank_score: sigmoid(out[2]),
        }
    }

    /// Predict normalized win probabilities (summing to 1.0) and projected powered cities for all active seats.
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
            let flat = encode_flat_state(&sf, pid);
            preds[pid] = self.predict_flat(&flat);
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

/// Pure-Rust `Evaluator` powered by `PGValueNet`.
/// Plugs directly into `SearchBot` (Strong / Expert) with zero search-engine changes!
#[derive(Debug, Clone)]
pub struct NeuralEvaluator {
    pub net: PGValueNet,
}

impl NeuralEvaluator {
    pub fn new(net: PGValueNet) -> Self {
        Self { net }
    }
}

impl Evaluator for NeuralEvaluator {
    fn eval_all(&self, g: &GameState) -> [f64; MAX_PLAYERS] {
        let preds = self.net.predict_all_seats(g);
        let mut out = [0.0f64; MAX_PLAYERS];
        for i in 0..g.num_players() {
            // Combined value in win-percentage-equivalent scale (0..100 + projected powered tiebreak)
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
        my_v - (0.65 * best_opp + 0.35 * mean_opp)
    }
}
