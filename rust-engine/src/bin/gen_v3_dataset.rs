//! Multi-threaded V3 dataset generator (`.pgv3data`) for `PGNetV3` (DeepSets Joint Value + Policy).
//!
//! Supports THREE data sources in one unified format (578 f32 = 2,312 bytes/sample):
//!   1. `--human-corpus <dir>`: replays all top-Elo BGS human finished games (weighted by seat Elo!)
//!      producing BOTH exact outcome Value labels AND Behavioral-Cloning Candidate Policy labels!
//!   2. `--games N --gen5-nn <path.pgvn>`: fast multi-threaded self-play with Gen-5 Hybrid SearchBot
//!      producing Set Value + Search-distilled Policy labels across all 28 maps!
//!   3. `--games N --v3-nn <path.pgv3>`: true AlphaZero Determinized Max^n MCTS self-play producing
//!      exact MCTS visit-distribution Policy targets + game-outcome Value targets!

use pg_engine::available_moves::available_moves;
use pg_engine::bot::{Bot, ValueTableBot, eval_position, xorshift64};
use pg_engine::features::{
    CANDIDATE_DIM, FLAT_STATE_DIM, MARKET_PLANT_DIM, MAX_MARKET_SLOTS, MAX_OPP_SLOTS, OPP_SEAT_DIM,
    StateSetEncoding, encode_candidate_move, extract_set_encoding, extract_state_features,
};
use pg_engine::json_bridge::{parse_move_json, parse_options_from_saved_state};
use pg_engine::mcts::{MctsBot, generate_macro_actions};
use pg_engine::nn::{NeuralEvaluator, PGValueNet};
use pg_engine::nn_v3::PGNetV3;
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

const MAX_CANDS: usize = 10;
const RECORD_FLOATS: usize = FLAT_STATE_DIM
    + MAX_MARKET_SLOTS * MARKET_PLANT_DIM
    + 1
    + MAX_OPP_SLOTS * OPP_SEAT_DIM
    + 1
    + MAX_CANDS * CANDIDATE_DIM
    + MAX_CANDS
    + 1
    + 5; // 578 f32

struct PendingSample {
    seat: usize,
    enc: StateSetEncoding,
    cands: Vec<[f32; CANDIDATE_DIM]>,
    cand_probs: Vec<f32>,
    weight: f32,
}

fn emit_game_records(
    samples: Vec<PendingSample>,
    final_g: &pg_engine::state::GameState,
    game_id: u32,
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

    for s in samples {
        out.extend_from_slice(&s.enc.me);
        for k in 0..MAX_MARKET_SLOTS {
            out.extend_from_slice(&s.enc.market[k]);
        }
        out.push(s.enc.market_len as f32);
        for k in 0..MAX_OPP_SLOTS {
            out.extend_from_slice(&s.enc.opps[k]);
        }
        out.push(s.enc.opps_len as f32);

        let clen = s.cands.len().min(MAX_CANDS);
        for k in 0..MAX_CANDS {
            if k < clen {
                out.extend_from_slice(&s.cands[k]);
            } else {
                out.extend_from_slice(&[0.0f32; CANDIDATE_DIM]);
            }
        }
        for k in 0..MAX_CANDS {
            out.push(if k < clen { s.cand_probs[k] } else { 0.0 });
        }
        out.push(clen as f32);

        let ws = if winners.contains(&(s.seat as u8)) {
            win_share
        } else {
            0.0
        };
        out.push(ws);
        out.push(final_g.players[s.seat].cities_powered as f32);
        out.push(rank_score[s.seat]);
        out.push(game_id as f32);
        out.push(s.weight);
    }
}

fn collect_human_corpus(corpus_dir: &str, start_game_id: u32) -> (Vec<f32>, usize, usize) {
    let manifest_path = Path::new(corpus_dir).join("manifest.json");
    if !manifest_path.exists() {
        return (Vec::new(), 0, 0);
    }
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let games = manifest["games"].as_array().unwrap();
    let vt_bot = ValueTableBot::default();

    // Parallelize corpus replay across all CPU cores!
    let threads = std::thread::available_parallelism()
        .map(|p| p.get())
        .unwrap_or(4)
        .min(games.len().max(1));
    let chunk = (games.len() + threads - 1) / threads;

    let parts: Vec<(Vec<f32>, usize)> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (ti, slice) in games.chunks(chunk).enumerate() {
            let vt = &vt_bot;
            handles.push(scope.spawn(move || {
                let mut buf = Vec::new();
                let mut ok_games = 0usize;
                for (gi, entry) in slice.iter().enumerate() {
                    let id = entry["id"].as_str().unwrap();
                    let gpath = Path::new(corpus_dir).join("games").join(format!("{id}.json"));
                    let Ok(raw_str) = fs::read_to_string(&gpath) else {
                        continue;
                    };
                    let raw: Value = serde_json::from_str(&raw_str).unwrap();
                    let data = &raw["data"];
                    let num_players = data["players"].as_array().unwrap().len();
                    let seed = data["seed"].as_str().unwrap();
                    let opts = parse_options_from_saved_state(data);
                    let mut g = setup(num_players, opts, seed);

                    // Per-seat Elo weight: master players (Elo 350..450) get 2.0..3.0x weight!
                    let seat_elos: Vec<f32> = entry["seatElos"]
                        .as_array()
                        .map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect())
                        .unwrap_or_else(|| vec![250.0; num_players]);

                    let log = data["log"].as_array().unwrap();
                    let mut samples: Vec<PendingSample> = Vec::new();
                    let mut valid = true;
                    let mut move_idx = 0usize;
                    let mut last_phase_snap = (0u16, 255u8);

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

                        // Emit balanced all-seat Value samples at EVERY (round, phase) transition — INCLUDING Bureaucracy!
                        let pkey = (g.round, g.phase as u8);
                        if pkey != last_phase_snap
                            && matches!(
                                g.phase,
                                Phase::Auction | Phase::Resources | Phase::Building | Phase::Bureaucracy
                            )
                        {
                            last_phase_snap = pkey;
                            let sf = extract_state_features(&g);
                            for s_idx in 0..num_players {
                                let enc = extract_set_encoding(&g, &sf, s_idx);
                                let elo = seat_elos.get(s_idx).copied().unwrap_or(250.0);
                                let w = (1.5 + ((elo - 250.0).max(0.0) / 100.0)).clamp(1.2, 3.5);
                                samples.push(PendingSample {
                                    seat: s_idx,
                                    enc,
                                    cands: Vec::new(),
                                    cand_probs: Vec::new(),
                                    weight: w,
                                });
                            }
                        }

                        // Record behavioral-cloning Policy + Value sample on non-trivial human decisions!
                        if matches!(
                            g.phase,
                            Phase::Auction | Phase::Resources | Phase::Building
                        ) && legal.len() > 1
                        {
                            // Subsample Resources/Building slightly on huge logs to stay balanced, keep all Auction decisions
                            let keep = g.phase == Phase::Auction || (move_idx % 2 == 0);
                            if keep {
                                let sf = extract_state_features(&g);
                                let enc = extract_set_encoding(&g, &sf, pid as usize);
                                let base_vt = eval_position(&g, pid, &vt.weights) as f32;

                                // Build candidate list: human move + up to 9 other diverse macro/legal moves
                                let mut acts = generate_macro_actions(&g, pid, vt, MAX_CANDS - 1);
                                let mut cands = Vec::with_capacity(MAX_CANDS);
                                let mut probs = Vec::with_capacity(MAX_CANDS);

                                // Check if human's exact first move is already in `acts`
                                let mut matched_idx = acts
                                    .iter()
                                    .position(|a| a.first_move == mv);
                                if matched_idx.is_none() {
                                    let mut after_h = g.clone();
                                    apply_move(&mut after_h, mv.clone(), pid);
                                    let dv = eval_position(&after_h, pid, &vt.weights) as f32 - base_vt;
                                    let cf = encode_candidate_move(&g, pid, &mv, dv);
                                    acts.insert(
                                        0,
                                        pg_engine::mcts::MacroAction {
                                            first_move: mv.clone(),
                                            moves: vec![mv.clone()],
                                            after_state: after_h,
                                            cand_features: cf,
                                        },
                                    );
                                    acts.truncate(MAX_CANDS);
                                    matched_idx = Some(0);
                                }
                                if acts.len() >= 2 {
                                    let target_i = matched_idx.unwrap();
                                    for (k, a) in acts.iter().enumerate() {
                                        cands.push(a.cand_features);
                                        probs.push(if k == target_i { 1.0 } else { 0.0 });
                                    }
                                    let elo = seat_elos.get(pid as usize).copied().unwrap_or(250.0);
                                    let w = (1.5 + ((elo - 250.0).max(0.0) / 100.0)).clamp(1.2, 3.5);
                                    samples.push(PendingSample {
                                        seat: pid as usize,
                                        enc,
                                        cands,
                                        cand_probs: probs,
                                        weight: w,
                                    });
                                }
                            }
                        }

                        apply_move(&mut g, mv, pid);
                        move_idx += 1;
                    }

                    if valid && g.phase == Phase::GameEnd {
                        let gid = start_game_id + (ti * chunk + gi) as u32;
                        emit_game_records(samples, &g, gid, &mut buf);
                        ok_games += 1;
                    }
                }
                (buf, ok_games)
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let mut all = Vec::new();
    let mut ok = 0;
    for (b, c) in parts {
        all.extend(b);
        ok += c;
    }
    let sc = all.len() / RECORD_FLOATS;
    (all, ok, sc)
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

    let human_dir = get_arg("--human-corpus");
    let num_games: usize = get_arg("--games").and_then(|s| s.parse().ok()).unwrap_or(0);
    let gen5_nn = get_arg("--gen5-nn");
    let v3_nn = get_arg("--v3-nn");
    let mcts_sims: usize = get_arg("--sims").and_then(|s| s.parse().ok()).unwrap_or(32);
    let mcts_dets: usize = get_arg("--dets").and_then(|s| s.parse().ok()).unwrap_or(1);
    let seed_offset: u64 = get_arg("--seed-offset")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let out_path =
        get_arg("--out").unwrap_or_else(|| "rust-engine/runs/v3_dataset.pgv3data".into());

    if let Some(parent) = Path::new(&out_path).parent() {
        fs::create_dir_all(parent).unwrap();
    }

    let file = File::create(&out_path).expect("create output");
    let mut writer = BufWriter::new(file);
    let mut total_samples = 0usize;

    // 1. Human corpus (if requested)
    if let Some(ref hdir) = human_dir {
        let (hbuf, hgames, hsamples) = collect_human_corpus(hdir, 10_000_000);
        for f in hbuf {
            writer.write_all(&f.to_le_bytes()).unwrap();
        }
        total_samples += hsamples;
        println!(
            "Human corpus [{hdir}]: {hgames} games, {hsamples} Policy+Value samples ({:.1}s)",
            t0.elapsed().as_secs_f64()
        );
    }

    // 2. Self-play games (either AlphaZero MCTS with PGNetV3, OR Gen-5 Hybrid SearchBot!)
    if num_games > 0 {
        let v3_net: Option<Arc<PGNetV3>> = v3_nn
            .as_ref()
            .map(|p| Arc::new(PGNetV3::load_file(p).expect("load --v3-nn")));
        let gen5_bot: Option<Arc<dyn Bot>> = gen5_nn.as_ref().map(|p| {
            let net = PGValueNet::load_file(p).expect("load --gen5-nn");
            let ev = Arc::new(NeuralEvaluator::with_vt_blend(net, 0.20));
            Arc::new(SearchBot::with_evaluator("gen5_hybrid", ev, 1, 1, 8)) as Arc<dyn Bot>
        });
        let strong_bot: Arc<dyn Bot> = Arc::new(SearchBot::strong());

        let sd = static_data();
        let mut all_maps: Vec<MapId> = sd
            .standard_map_order
            .iter()
            .chain(sd.custom_map_order.iter())
            .map(|n| MapId::from_name(n).unwrap())
            .collect();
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
        let chunk = (num_games + threads - 1) / threads;

        let parts: Vec<(Vec<f32>, usize)> = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for tid in 0..threads {
                let start = tid * chunk;
                let end = ((tid + 1) * chunk).min(num_games);
                if start >= end {
                    continue;
                }
                let maps_ref = &all_maps;
                let v3_ref = &v3_net;
                let g5_ref = &gen5_bot;
                let st_ref = &strong_bot;

                handles.push(scope.spawn(move || {
                    let vt_bot = ValueTableBot::default();
                    let mcts_bot = v3_ref
                        .as_ref()
                        .map(|net| MctsBot::new("mcts", net.clone(), mcts_dets, mcts_sims));
                    let mut buf = Vec::new();
                    let mut ended = 0usize;
                    let mut rng = 0x55AA_1234_9876_CAFEu64
                        .wrapping_mul((tid as u64) + 1)
                        .wrapping_add(seed_offset);

                    for gi in start..end {
                        let g_global = (gi as u64) + seed_offset;
                        let map_id = maps_ref[(g_global as usize) % maps_ref.len()];
                        let num_players = 2 + ((g_global as usize / 30) % 5);
                        let variant = if (g_global % 3) == 0 {
                            Variant::Original
                        } else {
                            Variant::Recharged
                        };
                        let fast_bid = (g_global % 2) == 0;
                        let turn_order_auctions = (g_global % 4) == 0;
                        let deck = if (g_global % 5) < 3 {
                            DeckMode::Standard
                        } else {
                            decks[(g_global as usize) % decks.len()]
                        };
                        let seed = format!("v3selfplay:{g_global}");
                        let mut g = setup(
                            num_players,
                            GameOptions {
                                map: Some(map_id),
                                variant,
                                fast_bid,
                                turn_order_auctions,
                                power_plant_deck: Some(deck),
                                ..Default::default()
                            },
                            &seed,
                        );

                        let mut samples: Vec<PendingSample> = Vec::with_capacity(96);
                        let mut steps = 0usize;
                        let mut last_phase_snap = (0u16, 255u8);

                        while g.phase != Phase::GameEnd && steps < 2000 {
                            // Balanced all-seat Value snapshot at EVERY (round, phase) transition — including Bureaucracy!
                            let pkey = (g.round, g.phase as u8);
                            if pkey != last_phase_snap
                                && matches!(
                                    g.phase,
                                    Phase::Auction
                                        | Phase::Resources
                                        | Phase::Building
                                        | Phase::Bureaucracy
                                )
                            {
                                last_phase_snap = pkey;
                                let sf = extract_state_features(&g);
                                for s_idx in 0..num_players {
                                    samples.push(PendingSample {
                                        seat: s_idx,
                                        enc: extract_set_encoding(&g, &sf, s_idx),
                                        cands: Vec::new(),
                                        cand_probs: Vec::new(),
                                        weight: 1.5,
                                    });
                                }
                            }

                            let p = g.current_players[0];
                            let legal = available_moves(&g, p);
                            if legal.is_empty() {
                                break;
                            }

                            if let Some(ref mb) = mcts_bot {
                                if matches!(
                                    g.phase,
                                    Phase::Auction | Phase::Resources | Phase::Building
                                ) && legal.len() > 1
                                {
                                    let ranked = mb.search_root(&g, p, &mut rng);
                                    if !ranked.is_empty() {
                                        if ranked.len() >= 2 {
                                            let sf = extract_state_features(&g);
                                            let enc = extract_set_encoding(&g, &sf, p as usize);
                                            let cands: Vec<_> = ranked
                                                .iter()
                                                .map(|(a, _, _)| a.cand_features)
                                                .collect();
                                            let probs: Vec<_> =
                                                ranked.iter().map(|(_, pr, _)| *pr).collect();
                                            samples.push(PendingSample {
                                                seat: p as usize,
                                                enc,
                                                cands,
                                                cand_probs: probs,
                                                weight: 1.5,
                                            });
                                        }
                                        // Temperature sampling in early rounds (rounds 1-3) for diverse self-play!
                                        let mut pick_idx = 0usize;
                                        if g.round <= 3 && ranked.len() >= 2 {
                                            let u = ((xorshift64(&mut rng) >> 11) as f32)
                                                / ((1u64 << 53) as f32);
                                            let mut acc = 0.0f32;
                                            for (idx, (_, pr, _)) in ranked.iter().enumerate() {
                                                acc += *pr;
                                                if u <= acc {
                                                    pick_idx = idx;
                                                    break;
                                                }
                                            }
                                        }
                                        // Execute Building/Resources macro-turns atomically (3x faster, zero cube-by-cube duplicates);
                                        // in Auction, apply the real atomic move so open-outcry opponents still get to respond!
                                        if g.phase == Phase::Auction {
                                            let fm = ranked[pick_idx].0.first_move.clone();
                                            apply_move(&mut g, fm, p);
                                        } else {
                                            g = ranked[pick_idx].0.after_state.clone();
                                        }
                                        steps += 1;
                                        continue;
                                    }
                                }
                                let mv = vt_bot.choose_move(&g, p, &mut rng);
                                apply_move(&mut g, mv, p);
                                steps += 1;
                                continue;
                            }
                            let chosen_mv = {
                                // Gen-5 Hybrid SearchBot self-play bootstrap
                                let bot_ref = g5_ref.as_ref().unwrap_or(st_ref);
                                let mv = bot_ref.choose_move(&g, p, &mut rng);
                                if matches!(
                                    g.phase,
                                    Phase::Auction | Phase::Resources | Phase::Building
                                ) && legal.len() > 1
                                    && (g.phase == Phase::Auction || steps % 2 == 0)
                                {
                                    let sf = extract_state_features(&g);
                                    let enc = extract_set_encoding(&g, &sf, p as usize);
                                    let base_vt = eval_position(&g, p, &vt_bot.weights) as f32;
                                    let mut acts =
                                        generate_macro_actions(&g, p, &vt_bot, MAX_CANDS - 1);
                                    let mut matched = acts.iter().position(|a| a.first_move == mv);
                                    if matched.is_none() {
                                        let mut after = g.clone();
                                        apply_move(&mut after, mv.clone(), p);
                                        let dv = eval_position(&after, p, &vt_bot.weights) as f32
                                            - base_vt;
                                        let cf = encode_candidate_move(&g, p, &mv, dv);
                                        acts.insert(
                                            0,
                                            pg_engine::mcts::MacroAction {
                                                first_move: mv.clone(),
                                                moves: vec![mv.clone()],
                                                after_state: after,
                                                cand_features: cf,
                                            },
                                        );
                                        acts.truncate(MAX_CANDS);
                                        matched = Some(0);
                                    }
                                    if acts.len() >= 2 {
                                        let ti = matched.unwrap();
                                        let cands: Vec<_> =
                                            acts.iter().map(|a| a.cand_features).collect();
                                        let probs: Vec<_> = (0..acts.len())
                                            .map(|k| if k == ti { 1.0 } else { 0.0 })
                                            .collect();
                                        samples.push(PendingSample {
                                            seat: p as usize,
                                            enc,
                                            cands,
                                            cand_probs: probs,
                                            weight: 1.0,
                                        });
                                    }
                                }
                                mv
                            };

                            apply_move(&mut g, chosen_mv, p);
                            steps += 1;
                        }

                        if g.phase == Phase::GameEnd {
                            emit_game_records(samples, &g, g_global as u32, &mut buf);
                            ended += 1;
                        }
                    }
                    (buf, ended)
                }));
            }
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });

        let mut sp_ended = 0usize;
        let mut sp_samples = 0usize;
        for (b, e) in parts {
            sp_ended += e;
            sp_samples += b.len() / RECORD_FLOATS;
            for f in b {
                writer.write_all(&f.to_le_bytes()).unwrap();
            }
        }
        total_samples += sp_samples;
        println!(
            "Self-play: {sp_ended}/{num_games} games, {sp_samples} Policy+Value samples in {:.1}s",
            t0.elapsed().as_secs_f64()
        );
    }

    writer.flush().unwrap();
    println!(
        "Wrote {out_path}: total_samples={total_samples} ({:.1} MiB)",
        (total_samples * RECORD_FLOATS * 4) as f64 / (1024.0 * 1024.0)
    );
}
