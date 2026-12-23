//! Verifies exact numerical parity between PyTorch `PGNetV3` and pure-Rust `src/nn_v3.rs`
//! (BOTH Value Head AND Candidate Policy Head) + benchmarks latency!
use pg_engine::features::{
    CANDIDATE_DIM, FLAT_STATE_DIM, MARKET_PLANT_DIM, MAX_MARKET_SLOTS, MAX_OPP_SLOTS, OPP_SEAT_DIM,
    StateSetEncoding,
};
use pg_engine::nn_v3::PGNetV3;
use serde_json::Value;
use std::fs;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let net = PGNetV3::load_file(&args[1]).expect("load pgv3");
    let rows: Vec<Value> = serde_json::from_str(&fs::read_to_string(&args[2]).unwrap()).unwrap();

    let mut max_val_err = 0.0f64;
    let mut max_pol_err = 0.0f64;
    let mut sample_enc = None;
    let mut sample_cand = [0.0f32; CANDIDATE_DIM];

    for row in &rows {
        let mut me = [0.0f32; FLAT_STATE_DIM];
        for (i, v) in row["me"].as_array().unwrap().iter().enumerate() {
            me[i] = v.as_f64().unwrap() as f32;
        }
        let mut market = [[0.0f32; MARKET_PLANT_DIM]; MAX_MARKET_SLOTS];
        for (k, r) in row["market"].as_array().unwrap().iter().enumerate() {
            for (j, v) in r.as_array().unwrap().iter().enumerate() {
                market[k][j] = v.as_f64().unwrap() as f32;
            }
        }
        let mut opps = [[0.0f32; OPP_SEAT_DIM]; MAX_OPP_SLOTS];
        for (k, r) in row["opps"].as_array().unwrap().iter().enumerate() {
            for (j, v) in r.as_array().unwrap().iter().enumerate() {
                opps[k][j] = v.as_f64().unwrap() as f32;
            }
        }
        let enc = StateSetEncoding {
            me,
            market,
            market_len: row["marketLen"].as_u64().unwrap() as usize,
            opps,
            opps_len: row["oppsLen"].as_u64().unwrap() as usize,
        };
        let emb = net.evaluate_set(&enc);
        let e1 = (emb.value.win_prob as f64 - row["winProb"].as_f64().unwrap()).abs();
        let e2 =
            (emb.value.projected_powered as f64 - row["projectedPowered"].as_f64().unwrap()).abs();
        let e3 = (emb.value.rank_score as f64 - row["rankScore"].as_f64().unwrap()).abs();
        max_val_err = max_val_err.max(e1).max(e2).max(e3);

        let cands = row["cands"].as_array().unwrap();
        let exp_logits = row["polLogits"].as_array().unwrap();
        for (k, (c, el)) in cands.iter().zip(exp_logits.iter()).enumerate() {
            let mut cf = [0.0f32; CANDIDATE_DIM];
            for (j, v) in c.as_array().unwrap().iter().enumerate() {
                cf[j] = v.as_f64().unwrap() as f32;
            }
            let got = net.score_candidate(&emb, &cf) as f64;
            max_pol_err = max_pol_err.max((got - el.as_f64().unwrap()).abs());
            if k == 0 && sample_enc.is_none() {
                sample_cand = cf;
            }
        }
        if sample_enc.is_none() {
            sample_enc = Some(enc);
        }
    }

    let enc = sample_enc.unwrap();
    let t0 = Instant::now();
    let mut acc = 0.0f32;
    for _ in 0..2000 {
        let emb = net.evaluate_set(&enc);
        acc += emb.value.win_prob + net.score_candidate(&emb, &sample_cand);
    }
    let us = t0.elapsed().as_secs_f64() * 1e6 / 2000.0;
    println!(
        "PGNetV3 parity: n={}, max_val_err={max_val_err:.3e}, max_pol_err={max_pol_err:.3e}, latency={us:.1} us/eval (acc={acc:.1})",
        rows.len()
    );
    assert!(max_val_err < 1e-4 && max_pol_err < 1e-4);
}
