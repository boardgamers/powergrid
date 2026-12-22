use pg_engine::available_moves::available_moves;
use pg_engine::json_bridge::{parse_move_json, parse_options_from_saved_state};
use pg_engine::setup::setup;
use pg_engine::step::{apply_move, scores};
use pg_engine::types::{Move, Phase};
use serde_json::Value;
use std::fs;
use std::path::Path;

fn main() {
    let manifest_path = Path::new("rust-engine/corpus/manifest.json");
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(manifest_path).expect("corpus manifest")).unwrap();
    let games = manifest["games"].as_array().unwrap();

    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut total_moves = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for entry in games {
        let id = entry["id"].as_str().unwrap();
        let map_name = entry["map"].as_str().unwrap();
        let game_path = format!("rust-engine/corpus/games/{id}.json");
        let raw: Value = serde_json::from_str(&fs::read_to_string(&game_path).unwrap()).unwrap();
        let data = &raw["data"];

        let num_players = data["players"].as_array().unwrap().len();
        let seed = data["seed"].as_str().unwrap();
        let options = parse_options_from_saved_state(data);
        let mut g = setup(num_players, options, seed);

        // If saved state had chooseColors with setupPlayerColors, note it if mismatch occurs.
        let log = data["log"].as_array().unwrap();
        let mut err: Option<String> = None;

        for (log_idx, item) in log.iter().enumerate() {
            if item["type"].as_str() != Some("move") {
                continue;
            }
            let player_id = item["player"].as_u64().unwrap() as u8;
            let mv_json = &item["move"];

            // Skip ReopenPowering revision moves if any appear (wrapper-only)
            if mv_json["name"].as_str() == Some("ReopenPowering") {
                continue;
            }

            if !g.current_players.contains(&player_id) {
                err = Some(format!(
                    "log[{log_idx}] ({map_name}): player {player_id} not in current_players {:?} (phase={:?}, round={}, step={})",
                    g.current_players, g.phase, g.round, g.step
                ));
                break;
            }

            let mv = match parse_move_json(&g, mv_json) {
                Ok(m) => m,
                Err(e) => {
                    err = Some(format!(
                        "log[{log_idx}] ({map_name}): parse_move_json failed: {e}"
                    ));
                    break;
                }
            };

            let legal = available_moves(&g, player_id);
            let is_legal = match &mv {
                // DiscardPowerPlant with `extra` matches on plant_x10
                Move::DiscardPowerPlant { plant_x10, .. } => legal.iter().any(|lm| {
                    matches!(lm, Move::DiscardPowerPlant { plant_x10: lp, .. } if lp == plant_x10)
                }),
                other => legal.contains(other),
            };
            if !is_legal {
                err = Some(format!(
                    "log[{log_idx}] ({map_name}): move {:?} by p{player_id} NOT in Rust available_moves (phase={:?}, round={}, step={}, money={}, legal_len={})",
                    mv,
                    g.phase,
                    g.round,
                    g.step,
                    g.players[player_id as usize].money,
                    legal.len()
                ));
                break;
            }

            apply_move(&mut g, mv, player_id);
            total_moves += 1;
        }

        if err.is_none() {
            // Check final state against saved BGS state!
            if g.phase != Phase::GameEnd {
                err = Some(format!(
                    "({map_name}): did not reach GameEnd (phase={:?}, round={})",
                    g.phase, g.round
                ));
            } else {
                let expected_scores: Vec<u8> = entry["scores"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap() as u8)
                    .collect();
                let actual_scores = scores(&g);
                if actual_scores != expected_scores {
                    err = Some(format!(
                        "({map_name}): scores mismatch rust={actual_scores:?} vs bgs={expected_scores:?}"
                    ));
                } else {
                    // Check every player's final money and city count!
                    let saved_players = data["players"].as_array().unwrap();
                    for (i, sp) in saved_players.iter().enumerate() {
                        let smoney = sp["money"].as_i64().unwrap() as i32;
                        let scities = sp["cities"].as_array().unwrap().len() as u8;
                        if g.players[i].money != smoney || g.players[i].cities_count != scities {
                            err = Some(format!(
                                "({map_name}): p{i} final mismatch rust=(money={},cities={}) vs bgs=(money={},cities={})",
                                g.players[i].money, g.players[i].cities_count, smoney, scities
                            ));
                            break;
                        }
                    }
                }
            }
        }

        match err {
            None => passed += 1,
            Some(msg) => {
                failed += 1;
                failures.push(format!("{id}: {msg}"));
            }
        }
    }

    println!(
        "Real BGS Corpus Replay: passed={passed}/{}, failed={failed}, total_moves_verified={total_moves}",
        games.len()
    );
    for f in failures.iter().take(25) {
        println!("  FAIL {f}");
    }
}
