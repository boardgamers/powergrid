//! Multi-threaded binary dataset generator (`.pgdata`) for training `PGValueNet`.
//!
//! Each record is 77 little-endian f32 values (308 bytes):
//!   [0..72]  encode_flat_state(&sf, seat)
//!   [72]     win_share (1/k for winners, 0 otherwise)
//!   [73]     final_powered (exact cities_powered at GameEnd)
//!   [74]     norm_rank (1.0 = 1st, 0.0 = last)
//!   [75]     game_id (unique per game for leak-free train/val splits)
//!   [76]     sample_weight (1.0 self-play, 3.0 BGS human corpus)

use pg_engine::available_moves::available_moves;
use pg_engine::bot::{Bot, EngineHeuristicBot, ValueTableBot, xorshift64};
use pg_engine::features::{FLAT_STATE_DIM, encode_flat_state, extract_state_features};
use pg_engine::json_bridge::{parse_move_json, parse_options_from_saved_state};
use pg_engine::nn::{NeuralEvaluator, PGValueNet};
use pg_engine::search::SearchBot;
use pg_engine::setup::setup;
use pg_engine::static_data::static_data;
use pg_engine::step::{apply_move, players_sorted_by_score};
use pg_engine::types::{DeckMode, GameOptions, MapId, Move, Phase, Variant};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

const RECORD_FLOATS: usize = FLAT_STATE_DIM + 5;

fn push_game_samples(
    snapshots: Vec<(Vec<[f32; FLAT_STATE_DIM]>, usize)>,
    final_g: &pg_engine::state::GameState,
    game_id: u32,
    sample_weight: f32,
    out: &mut Vec<f32>,
) {
    let n = final_g.num_players();
    let order = players_sorted_by_score(final_g);
    let top_key = (
        final_g.players[order[0] as usize].cities_powered,
        final_g.players[order[0] as usize].money,
        final_g.players[order[0] as usize].cities_count,
    );
    let winners: Vec<u8> = order
        .iter()
        .copied()
        .filter(|&id| {
            let p = &final_g.players[id as usize];
            (p.cities_powered, p.money, p.cities_count) == top_key
        })
        .collect();
    let win_share = 1.0f32 / (winners.len() as f32);

    let mut rank_score = vec![0.0f32; n];
    for (rank_idx, &seat_u8) in order.iter().enumerate() {
        rank_score[seat_u8 as usize] = if n <= 1 {
            1.0
        } else {
            1.0 - (rank_idx as f32) / ((n - 1) as f32)
        };
    }

    for (per_seat_feats, _) in snapshots {
        for seat in 0..n {
            out.extend_from_slice(&per_seat_feats[seat]);
            out.push(if winners.contains(&(seat as u8)) {
                win_share
            } else {
                0.0
            });
            out.push(final_g.players[seat].cities_powered as f32);
            out.push(rank_score[seat]);
            out.push(game_id as f32);
            out.push(sample_weight);
        }
    }
}

fn collect_bgs_corpus_samples(start_game_id: u32) -> (Vec<f32>, usize, usize) {
    let manifest_path = Path::new("rust-engine/corpus/manifest.json");
    if !manifest_path.exists() {
        return (Vec::new(), 0, 0);
    }
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(manifest_path).unwrap()).unwrap();
    let games = manifest["games"].as_array().unwrap();
    let mut out = Vec::new();
    let mut ok_games = 0usize;

    for (idx, entry) in games.iter().enumerate() {
        let id = entry["id"].as_str().unwrap();
        let path = format!("rust-engine/corpus/games/{id}.json");
        let Ok(raw_str) = fs::read_to_string(&path) else {
            continue;
        };
        let raw: Value = serde_json::from_str(&raw_str).unwrap();
        let data = &raw["data"];
        let num_players = data["players"].as_array().unwrap().len();
        let seed = data["seed"].as_str().unwrap();
        let opts = parse_options_from_saved_state(data);
        let mut g = setup(num_players, opts, seed);

        let log = data["log"].as_array().unwrap();
        let mut snapshots = Vec::new();
        let mut last_key = (0u16, 255u8);
        let mut valid = true;

        for item in log {
            if item["type"].as_str() != Some("move") {
                continue;
            }
            let pid = item["player"].as_u64().unwrap() as u8;
            let mv_json = &item["move"];
            if mv_json["name"].as_str() == Some("ReopenPowering") {
                continue;
            }
            if !g.current_players.contains(&pid) {
                valid = false;
                break;
            }
            let Ok(mv) = parse_move_json(&g, mv_json) else {
                valid = false;
                break;
            };
            let legal = available_moves(&g, pid);
            let is_legal = match &mv {
                Move::DiscardPowerPlant { plant_x10, .. } => legal.iter().any(|lm| {
                    matches!(lm, Move::DiscardPowerPlant { plant_x10: lp, .. } if lp == plant_x10)
                }),
                other => legal.contains(other),
            };
            if !is_legal {
                valid = false;
                break;
            }

            // Snapshot at start of every (round, phase) transition!
            let key = (g.round, g.phase as u8);
            if key != last_key
                && matches!(
                    g.phase,
                    Phase::Auction | Phase::Resources | Phase::Building | Phase::Bureaucracy
                )
            {
                last_key = key;
                let sf = extract_state_features(&g);
                let per_seat: Vec<[f32; FLAT_STATE_DIM]> = (0..num_players)
                    .map(|s| encode_flat_state(&sf, s))
                    .collect();
                snapshots.push((per_seat, num_players));
            }

            apply_move(&mut g, mv, pid);
        }

        if valid && g.phase == Phase::GameEnd {
            push_game_samples(snapshots, &g, start_game_id + idx as u32, 3.0, &mut out);
            ok_games += 1;
        }
    }

    let sample_count = out.len() / RECORD_FLOATS;
    (out, ok_games, sample_count)
}

fn main() {
    let t0 = Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let get_arg = |flag: &str| -> Option<String> {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };

    let num_games: usize = get_arg("--games")
        .and_then(|s| s.parse().ok())
        .unwrap_or(600);
    let bot_mode = get_arg("--bot").unwrap_or_else(|| "mixed".to_string());
    let nn_path = get_arg("--nn-weights");
    let include_corpus = args.iter().any(|a| a == "--include-corpus");
    let seed_offset: u64 = get_arg("--seed-offset")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let out_path =
        get_arg("--out").unwrap_or_else(|| "rust-engine/runs/gen0_dataset.pgdata".to_string());

    if let Some(parent) = Path::new(&out_path).parent() {
        fs::create_dir_all(parent).unwrap();
    }

    let nn_eval: Option<Arc<NeuralEvaluator>> = nn_path.as_ref().map(|p| {
        let net = PGValueNet::load_file(p).expect("load --nn-weights");
        Arc::new(NeuralEvaluator::new(net))
    });

    let sd = static_data();
    let mut all_maps: Vec<MapId> = sd
        .standard_map_order
        .iter()
        .chain(sd.custom_map_order.iter())
        .map(|n| MapId::from_name(n).unwrap())
        .collect();
    // Slightly upsample Manhattan & Japan (their unique no-Step-3 / free-jump dynamics benefit from extra coverage)
    all_maps.push(MapId::Manhattan);
    all_maps.push(MapId::Japan);
    let decks = [
        DeckMode::Standard,
        DeckMode::Deck1,
        DeckMode::Deck2,
        DeckMode::Shuffled,
        DeckMode::ShuffledUnique,
    ];

    let threads = std::thread::available_parallelism()
        .map(|p| p.get())
        .unwrap_or(4)
        .min(num_games.max(1));

    let strong_bot: Arc<dyn Bot> = Arc::new(SearchBot::strong());
    let value_bot: Arc<dyn Bot> = Arc::new(ValueTableBot::default());
    let engine_bot: Arc<dyn Bot> = Arc::new(EngineHeuristicBot);
    let nn_bot: Option<Arc<dyn Bot>> = nn_eval.as_ref().map(|ev| {
        Arc::new(SearchBot::with_evaluator("nn_strong", ev.clone(), 1, 1, 8)) as Arc<dyn Bot>
    });

    let chunk_size = (num_games + threads - 1) / threads;
    let partials: Vec<(Vec<f32>, usize)> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for tid in 0..threads {
            let start = tid * chunk_size;
            let end = ((tid + 1) * chunk_size).min(num_games);
            if start >= end {
                continue;
            }
            let maps_ref = &all_maps;
            let strong_ref = &strong_bot;
            let value_ref = &value_bot;
            let engine_ref = &engine_bot;
            let nn_ref = &nn_bot;
            let mode_ref = &bot_mode;

            handles.push(scope.spawn(move || {
                let mut buf: Vec<f32> = Vec::with_capacity((end - start) * 140 * RECORD_FLOATS);
                let mut ended = 0usize;
                let mut rng = 0xD1B5_4A32_D192_ED03u64
                    .wrapping_mul((tid as u64) + 1)
                    .wrapping_add(seed_offset);

                for gi in start..end {
                    let g_global = (gi as u64) + seed_offset;
                    let map_id = maps_ref[(g_global as usize) % maps_ref.len()];
                    let num_players = 2 + ((g_global as usize / 28) % 5);
                    let variant = if (g_global % 3) == 0 {
                        Variant::Original
                    } else {
                        Variant::Recharged
                    };
                    let fast_bid = (g_global % 10) < 7; // 70% fastBid (main BGS mode), 30% normal
                    let deck = if (g_global % 5) < 3 {
                        DeckMode::Standard
                    } else {
                        decks[(g_global as usize) % decks.len()]
                    };
                    let seed = format!("gendata:{mode_ref}:{g_global}");
                    let mut g = setup(
                        num_players,
                        GameOptions {
                            map: Some(map_id),
                            variant,
                            fast_bid,
                            power_plant_deck: Some(deck),
                            ..Default::default()
                        },
                        &seed,
                    );

                    // Pick seat lineup for diverse, realistic play (no degenerate symmetric stalling!)
                    let seat_bots: Vec<&Arc<dyn Bot>> = (0..num_players)
                        .map(|seat| match mode_ref.as_str() {
                            "strong" => strong_ref,
                            "value" => value_ref,
                            "nn_strong" => nn_ref.as_ref().unwrap_or(strong_ref),
                            _ => {
                                // "mixed": mixes Strong (or NN-Strong), ValueTable, and occasional EngineHeuristic
                                // to cover diverse skill levels, openings, and endgames cleanly!
                                let r = (g_global as usize + seat) % 4;
                                if let Some(nb) = nn_ref {
                                    match r {
                                        0 | 1 => nb,
                                        2 => strong_ref,
                                        _ => value_ref,
                                    }
                                } else {
                                    match r {
                                        0 | 1 => strong_ref,
                                        2 => value_ref,
                                        _ => engine_ref,
                                    }
                                }
                            }
                        })
                        .collect();

                    let mut snapshots = Vec::with_capacity(48);
                    let mut last_key = (0u16, 255u8);
                    let mut steps = 0usize;

                    while g.phase != Phase::GameEnd && steps < 2200 {
                        let key = (g.round, g.phase as u8);
                        if key != last_key
                            && matches!(
                                g.phase,
                                Phase::Auction
                                    | Phase::Resources
                                    | Phase::Building
                                    | Phase::Bureaucracy
                            )
                        {
                            last_key = key;
                            let sf = extract_state_features(&g);
                            let per_seat: Vec<[f32; FLAT_STATE_DIM]> = (0..num_players)
                                .map(|s| encode_flat_state(&sf, s))
                                .collect();
                            snapshots.push((per_seat, num_players));
                        }

                        let p = g.current_players[0];
                        let legal_now = available_moves(&g, p);
                        if legal_now.is_empty() {
                            break; // Rare degenerate shuffled-deck Round-1 nuclear-ban deal
                        }
                        // Small 4% epsilon exploration on non-critical moves for richer state coverage
                        let mv = if (xorshift64(&mut rng) % 25) == 0
                            && g.phase != Phase::Bureaucracy
                        {
                            let legal = available_moves(&g, p);
                            let non_high: Vec<Move> = legal
                                .into_iter()
                                .filter(|m| !matches!(m, Move::Bid(b) if *b > g.minimum_bid + 10))
                                .collect();
                            if !non_high.is_empty() {
                                non_high[(xorshift64(&mut rng) as usize) % non_high.len()].clone()
                            } else {
                                seat_bots[p as usize].choose_move(&g, p, &mut rng)
                            }
                        } else {
                            seat_bots[p as usize].choose_move(&g, p, &mut rng)
                        };
                        apply_move(&mut g, mv, p);
                        steps += 1;
                    }

                    if g.phase == Phase::GameEnd {
                        push_game_samples(snapshots, &g, g_global as u32, 1.0, &mut buf);
                        ended += 1;
                    }
                }
                (buf, ended)
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let mut total_ended = 0usize;
    let mut total_samples = 0usize;
    let file = File::create(&out_path).expect("create output pgdata");
    let mut writer = BufWriter::new(file);

    for (buf, ended) in partials {
        total_ended += ended;
        total_samples += buf.len() / RECORD_FLOATS;
        for f in buf {
            writer.write_all(&f.to_le_bytes()).unwrap();
        }
    }

    let mut corpus_games = 0usize;
    let mut corpus_samples = 0usize;
    if include_corpus {
        let (cbuf, cg, cs) = collect_bgs_corpus_samples(1_000_000);
        corpus_games = cg;
        corpus_samples = cs;
        total_samples += cs;
        for f in cbuf {
            writer.write_all(&f.to_le_bytes()).unwrap();
        }
    }
    writer.flush().unwrap();

    let dt = t0.elapsed().as_secs_f64();
    println!(
        "Generated {out_path}: self_play={total_ended}/{num_games} games, bgs_human={corpus_games} games ({corpus_samples} samples), total_samples={total_samples} ({:.1} MiB) in {dt:.2}s ({:.1} games/sec)",
        (total_samples * RECORD_FLOATS * 4) as f64 / (1024.0 * 1024.0),
        (total_ended as f64) / dt.max(1e-9)
    );
}
