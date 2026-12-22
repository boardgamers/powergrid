//! Single-core throughput benchmark: full Power Grid games from `setup()` to `GameEnd`.
//! Compares directly against the JS engine benchmark (`scripts/bench-js.mjs`).

use pg_engine::available_moves::available_moves;
use pg_engine::setup::setup;
use pg_engine::static_data::static_data;
use pg_engine::step::apply_move;
use pg_engine::types::{DeckMode, GameOptions, MapId, Move, Phase, Variant};
use std::time::Instant;

/// Ultra-fast xorshift64* PRNG for rollout move selection (zero overhead).
#[inline]
fn xorshift(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

fn play_fast_game(
    map_id: MapId,
    num_players: usize,
    seed_idx: u64,
    rng: &mut u64,
) -> (bool, usize) {
    let seed = format!("bench:{seed_idx}");
    let opts = GameOptions {
        map: Some(map_id),
        variant: Variant::Recharged,
        fast_bid: false,
        power_plant_deck: Some(DeckMode::Standard),
        ..Default::default()
    };
    let mut g = setup(num_players, opts, &seed);
    let mut steps = 0usize;

    while g.phase != Phase::GameEnd && steps < 2000 {
        let player = g.current_players[0];
        let legal = available_moves(&g, player);
        let len = legal.len();
        // Prefer non-Pass 80% of the time so games progress briskly to completion
        let chosen = if len > 1 && (xorshift(rng) % 5) != 0 {
            let idx = (xorshift(rng) as usize) % len;
            if matches!(legal[idx], Move::Pass) {
                (idx + 1) % len
            } else {
                idx
            }
        } else {
            (xorshift(rng) as usize) % len
        };
        apply_move(&mut g, legal[chosen].clone(), player);
        steps += 1;
    }

    (g.phase == Phase::GameEnd, steps)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let num_games: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(2000);
    let mode = args.get(2).map(|s| s.as_str()).unwrap_or("germany4p");

    let sd = static_data();
    let all_maps: Vec<MapId> = sd
        .standard_map_order
        .iter()
        .chain(sd.custom_map_order.iter())
        .map(|n| MapId::from_name(n).unwrap())
        .collect();

    let mut rng: u64 = 0xDEAD_BEEF_CAFE_BABE;

    // 1. Full game benchmark (including setup)
    let t0 = Instant::now();
    let mut ended = 0usize;
    let mut total_steps = 0usize;
    for i in 0..num_games {
        let (map_id, players) = if mode == "all28" {
            (all_maps[i % all_maps.len()], 2 + (i % 5))
        } else {
            (MapId::Germany, 4)
        };
        let (ok, steps) = play_fast_game(map_id, players, i as u64, &mut rng);
        if ok {
            ended += 1;
        }
        total_steps += steps;
    }
    let dt = t0.elapsed().as_secs_f64();
    println!(
        "Rust [{mode}] full games (incl setup): {num_games} games ({ended} ended, {total_steps} atomic moves) in {dt:.3}s => {:.1} games/sec, {:.0} moves/sec",
        num_games as f64 / dt,
        total_steps as f64 / dt
    );

    // 2. Rollout-from-clone benchmark (what MCTS / search actually does: clone state & step!)
    let base = setup(
        4,
        GameOptions {
            map: Some(MapId::Germany),
            variant: Variant::Recharged,
            power_plant_deck: Some(DeckMode::Standard),
            ..Default::default()
        },
        "bench:rollout-root",
    );
    let t1 = Instant::now();
    let mut r_ended = 0usize;
    let mut r_steps = 0usize;
    for _ in 0..num_games {
        let mut g = base.clone();
        let mut steps = 0usize;
        while g.phase != Phase::GameEnd && steps < 2000 {
            let player = g.current_players[0];
            let legal = available_moves(&g, player);
            let len = legal.len();
            let chosen = if len > 1 && (xorshift(&mut rng) % 5) != 0 {
                let idx = (xorshift(&mut rng) as usize) % len;
                if matches!(legal[idx], Move::Pass) {
                    (idx + 1) % len
                } else {
                    idx
                }
            } else {
                (xorshift(&mut rng) as usize) % len
            };
            apply_move(&mut g, legal[chosen].clone(), player);
            steps += 1;
        }
        if g.phase == Phase::GameEnd {
            r_ended += 1;
        }
        r_steps += steps;
    }
    let dt1 = t1.elapsed().as_secs_f64();
    println!(
        "Rust [germany4p] cloned rollouts:      {num_games} games ({r_ended} ended, {r_steps} atomic moves) in {dt1:.3}s => {:.1} games/sec, {:.0} moves/sec",
        num_games as f64 / dt1,
        r_steps as f64 / dt1
    );
}
