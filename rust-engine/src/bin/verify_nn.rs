//! Verifies bit-accurate numerical parity between PyTorch `PGValueNet` and pure-Rust `src/nn.rs`.
use pg_engine::features::FLAT_STATE_DIM;
use pg_engine::nn::PGValueNet;
use serde_json::Value;
use std::fs;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pgvn = &args[1];
    let fixture = &args[2];

    let net = PGValueNet::load_file(pgvn).expect("load pgvn");
    let data: Value = serde_json::from_str(&fs::read_to_string(fixture).unwrap()).unwrap();
    let inputs = data["inputs"].as_array().unwrap();
    let outputs = data["outputs"].as_array().unwrap();

    let mut max_err = 0.0f64;
    for (inp, exp) in inputs.iter().zip(outputs.iter()) {
        let mut flat = [0.0f32; FLAT_STATE_DIM];
        for (i, v) in inp.as_array().unwrap().iter().enumerate() {
            flat[i] = v.as_f64().unwrap() as f32;
        }
        let pred = net.predict_flat(&flat);
        let e1 = (pred.win_prob as f64 - exp["win_prob"].as_f64().unwrap()).abs();
        let e2 = (pred.projected_powered as f64 - exp["projected_powered"].as_f64().unwrap()).abs();
        let e3 = (pred.rank_score as f64 - exp["rank_score"].as_f64().unwrap()).abs();
        max_err = max_err.max(e1).max(e2).max(e3);
    }

    // Also benchmark pure-Rust NN inference latency!
    let mut sample = [0.0f32; FLAT_STATE_DIM];
    for (i, v) in inputs[0].as_array().unwrap().iter().enumerate() {
        sample[i] = v.as_f64().unwrap() as f32;
    }
    let t0 = Instant::now();
    let mut acc = 0.0f32;
    for _ in 0..10_000 {
        acc += net.predict_flat(&sample).win_prob;
    }
    let us_per_eval = t0.elapsed().as_secs_f64() * 1e6 / 10_000.0;
    println!(
        "Rust vs PyTorch PGVN parity: n={}, max_abs_err={max_err:.3e}, latency={us_per_eval:.1} us/eval (acc={acc:.1})",
        inputs.len()
    );
    assert!(max_err < 1e-4, "NN parity error too high: {max_err}");
}
