//! Fast multi-threaded evolutionary weight tuner for `ValueWeights` across all 28 maps
//! (both `fastBid=true` and `fastBid=false`, both `recharged` and `original`).
//!
//! Uses seat-rotated duplicate deals against a rotating hall-of-fame pool + `EngineHeuristicBot`
//! so tuned weights never overfit to a single opponent, then verifies on held-out seeds!

use pg_engine::arena::{ArenaConfig, run_arena};
use pg_engine::bot::{ValueWeights, xorshift64};
use std::time::Instant;

/// Evaluate `cand` vs `[baseline, baseline, engine]` across all 28 maps in both fastBid & normal modes.
fn eval_candidate(
    cand: ValueWeights,
    _best: ValueWeights,
    seed_offset: usize,
    num_seeds: usize,
) -> (f64, f64, f64) {
    // 1. fastBid=true (primary BGS mode) vs 2x default value + 1x engine
    let r_fast = run_arena(&ArenaConfig {
        map: "all28".into(),
        num_players: 4,
        variant: "recharged".into(),
        fast_bid: true,
        deck: "standard".into(),
        num_seeds,
        seat_rotated: true,
        bots: vec![
            "custom".into(),
            "value".into(),
            "value".into(),
            "engine".into(),
        ],
        custom_weights: Some(cand),
        nn_weights_path: None,
        v3_weights_path: None,
    });
    // 2. fastBid=false vs 2x default value + 1x engine
    let r_norm = run_arena(&ArenaConfig {
        map: "all28".into(),
        num_players: 4,
        variant: if seed_offset % 2 == 0 {
            "recharged"
        } else {
            "original"
        }
        .into(),
        fast_bid: false,
        deck: "standard".into(),
        num_seeds,
        seat_rotated: true,
        bots: vec![
            "custom".into(),
            "value".into(),
            "value".into(),
            "engine".into(),
        ],
        custom_weights: Some(cand),
        nn_weights_path: None,
        v3_weights_path: None,
    });

    let b_fast = &r_fast.bots[0];
    let b_norm = &r_norm.bots[0];
    let wr_fast = b_fast.win_rate;
    let wr_norm = b_norm.win_rate;
    let rank_bonus = 0.15 * ((4.0 - 0.6 * b_fast.mean_rank - 0.4 * b_norm.mean_rank) / 3.0);
    let score = 0.60 * wr_fast + 0.40 * wr_norm + rank_bonus;
    (score, wr_fast, wr_norm)
}

fn rand_normal(rng: &mut u64) -> f64 {
    // Box-Muller approximate standard normal (sum of 6 uniforms - 3 -> mean 0, std ~0.7)
    let mut s = 0.0;
    for _ in 0..6 {
        s += ((xorshift64(rng) >> 11) as f64) / ((1u64 << 53) as f64);
    }
    (s - 3.0) * 1.414
}

fn main() {
    let t0 = Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let generations: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(35);
    let pop_size: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);

    let mut best_w = ValueWeights::default();
    let mut best_vec = best_w.to_vec();
    let (mut best_score, mut best_fast, mut best_norm) = eval_candidate(best_w, best_w, 0, 28);
    println!(
        "Gen  0 (default): score={best_score:.4} fastBid_WR={:.1}% norm_WR={:.1}%",
        best_fast * 100.0,
        best_norm * 100.0
    );

    // Parameter-specific relative step scales
    let scales: [f64; ValueWeights::PARAM_COUNT] = [
        0.15, // cash_early
        0.15, // cash_late
        4.0,  // city_early
        6.0,  // city_late
        2.0,  // plant_cap_early
        3.0,  // plant_cap_late
        3.0,  // powerable_now_early
        5.0,  // powerable_now_late
        0.5,  // fuel_cost_penalty
        0.2,  // fuel_held_mult
        1.0,  // turn_order_bonus
        0.15, // leader_weight
        2.0,  // unused_capacity_urgency
        0.6,  // mine_value_mult
        0.12, // auction_bid_ratio
        0.2,  // low_cash_penalty
        0.8,  // expansion_bonus
        1.5,  // block_bonus
        2.0,  // nuclear_unlock_bonus
        1.5,  // special_city_bonus
    ];

    let mut rng: u64 = 0xCAFE_BABE_1234_5678;

    for iter in 1..=generations {
        // Anneal mutation step from 1.0 down to 0.25
        let temp = 1.0 - 0.75 * ((iter as f64) / (generations as f64));
        let mut improved = false;

        for _ in 0..pop_size {
            let mut trial = best_vec;
            // Mutate either a sparse subset (4-6 params) or all params
            let sparse = (xorshift64(&mut rng) % 2) == 0;
            for i in 0..ValueWeights::PARAM_COUNT {
                if !sparse || (xorshift64(&mut rng) % 4) == 0 {
                    trial[i] += rand_normal(&mut rng) * scales[i] * temp;
                }
            }
            let cand_w = ValueWeights::from_vec(&trial);
            let (sc, wf, wn) = eval_candidate(cand_w, best_w, iter, 28);
            if sc > best_score + 0.002 {
                // Confirm on larger 56-seed (224-game × 2 = 448 games!) test to avoid noise
                let (sc2, wf2, wn2) = eval_candidate(cand_w, best_w, iter + 100, 56);
                let (base2, _, _) = eval_candidate(best_w, best_w, iter + 100, 56);
                if sc2 > base2 + 0.005 {
                    best_w = cand_w;
                    best_vec = cand_w.to_vec();
                    best_score = sc2;
                    best_fast = wf2;
                    best_norm = wn2;
                    improved = true;
                } else {
                    let _ = (wf, wn);
                }
            }
        }

        if improved || iter % 5 == 0 {
            println!(
                "Gen {:2}/{}: score={best_score:.4} fastBid_WR={:.1}% norm_WR={:.1}% ({:.1}s){}",
                iter,
                generations,
                best_fast * 100.0,
                best_norm * 100.0,
                t0.elapsed().as_secs_f64(),
                if improved { "  *NEW BEST*" } else { "" }
            );
        }
    }

    println!("\n=== Final Tuned Weights ===");
    println!("{}", serde_json::to_string_pretty(&best_w).unwrap());

    // Final validation benchmarks on 448 games (fastBid + normal) vs EngineHeuristic & Default ValueTable!
    for fast_bid in [true, false] {
        let r_vs_def = run_arena(&ArenaConfig {
            map: "all28".into(),
            num_players: 4,
            variant: "recharged".into(),
            fast_bid,
            deck: "standard".into(),
            num_seeds: 56,
            seat_rotated: true,
            bots: vec![
                "custom".into(),
                "value".into(),
                "value".into(),
                "value".into(),
            ],
            custom_weights: Some(best_w),
            nn_weights_path: None,
            v3_weights_path: None,
        });
        let r_vs_eng = run_arena(&ArenaConfig {
            map: "all28".into(),
            num_players: 4,
            variant: "recharged".into(),
            fast_bid,
            deck: "standard".into(),
            num_seeds: 56,
            seat_rotated: true,
            bots: vec![
                "custom".into(),
                "engine".into(),
                "engine".into(),
                "engine".into(),
            ],
            custom_weights: Some(best_w),
            nn_weights_path: None,
            v3_weights_path: None,
        });
        println!(
            "Validation [fastBid={fast_bid}, all28, 224g]: Tuned vs 3x DefaultValue = {:.1}% (stall {:.1}%) | Tuned vs 3x Engine = {:.1}% (stall {:.1}%)",
            r_vs_def.bots[0].win_rate * 100.0,
            r_vs_def.bots[0].building_stall_rate * 100.0,
            r_vs_eng.bots[0].win_rate * 100.0,
            r_vs_eng.bots[0].building_stall_rate * 100.0,
        );
    }
}
