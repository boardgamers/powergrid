//! Multi-threaded, seat-rotated Power Grid Arena with rich diagnostic telemetry
//! (win rates, mean rank, powered cities, cash, building-stall anomalies, round curves).

use crate::available_moves::available_moves;
use crate::bot::{
    Bot, EngineHeuristicBot, LookaheadBot, RandomBot, ValueTableBot, ValueWeights, eval_player,
};
use crate::mcts::{MctsBot, PolicyV3Bot};
use crate::nn::{NeuralEvaluator, PGValueNet};
use crate::nn_v3::{NeuralV3Evaluator, PGNetV3};
use crate::search::SearchBot;
use crate::setup::setup;
use crate::static_data::static_data;
use crate::step::{apply_move, players_sorted_by_score};
use crate::types::{DeckMode, GameOptions, MapId, Move, Phase, Variant};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArenaConfig {
    /// Specific map name or `"all28"` to cycle all 28 maps.
    pub map: String,
    pub num_players: usize,
    pub variant: String,
    pub fast_bid: bool,
    pub deck: String,
    /// Number of unique seeds; each seed is played `num_players` times with rotated seats
    /// when `seat_rotated` is true (so total games = `num_seeds * num_players`).
    pub num_seeds: usize,
    pub seat_rotated: bool,
    /// Bot spec per seat slot (length == `num_players`): `"random"`, `"engine"`, `"value"`, `"lookahead"`, `"custom"`.
    pub bots: Vec<String>,
    pub custom_weights: Option<ValueWeights>,
    #[serde(default)]
    pub nn_weights_path: Option<String>,
    #[serde(default)]
    pub v3_weights_path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotStats {
    pub slot: usize,
    pub name: String,
    pub games: usize,
    pub wins: f64,
    pub rank_sum: f64,
    pub powered_sum: f64,
    pub cities_sum: f64,
    pub money_sum: f64,
    pub total_building_turns: usize,
    /// Count of Building turns where the bot passed with >=1 affordable Build move while below end-game city target.
    pub building_stall_turns: usize,
    /// Per-round average [round 1..=20] of cities, money, and value estimate.
    pub round_samples: Vec<usize>,
    pub round_cities_sum: Vec<f64>,
    pub round_money_sum: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArenaReport {
    pub total_games: usize,
    pub ended_games: usize,
    pub total_moves: usize,
    pub elapsed_secs: f64,
    pub games_per_sec: f64,
    pub map: String,
    pub num_players: usize,
    pub variant: String,
    pub fast_bid: bool,
    pub bots: Vec<BotStatsSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotStatsSummary {
    pub slot: usize,
    pub name: String,
    pub games: usize,
    pub win_rate: f64,
    pub mean_rank: f64,
    pub mean_powered: f64,
    pub mean_cities: f64,
    pub mean_money: f64,
    pub building_stall_rate: f64,
    pub round_curve: Vec<RoundPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundPoint {
    pub round: usize,
    pub mean_cities: f64,
    pub mean_money: f64,
}

pub fn make_bot_with_v3(
    spec: &str,
    custom_weights: Option<ValueWeights>,
    nn_eval: Option<Arc<NeuralEvaluator>>,
    v3_net: Option<Arc<PGNetV3>>,
) -> Arc<dyn Bot> {
    match spec {
        "v3_policy" => {
            if let Some(net) = v3_net {
                return Arc::new(PolicyV3Bot::new("v3_policy(0-search)", net));
            }
            return make_bot(spec, custom_weights);
        }
        "v3_search" => {
            if let Some(net) = v3_net {
                let ev = Arc::new(NeuralV3Evaluator::new((*net).clone(), 0.20));
                return Arc::new(SearchBot::with_evaluator("v3_search(d=1,r=1)", ev, 1, 1, 8));
            }
            return make_bot(spec, custom_weights);
        }
        "v3_search_expert" => {
            if let Some(net) = v3_net {
                let ev = Arc::new(NeuralV3Evaluator::new((*net).clone(), 0.20));
                return Arc::new(SearchBot::with_evaluator(
                    "v3_search(d=4,r=1)",
                    ev,
                    4,
                    1,
                    12,
                ));
            }
            return make_bot(spec, custom_weights);
        }
        "v3_mcts" => {
            if let Some(net) = v3_net {
                return Arc::new(MctsBot::new("v3_mcts(d=2,s=40)", net, 2, 40));
            }
            return make_bot(spec, custom_weights);
        }
        "v3_mcts_deep" => {
            if let Some(net) = v3_net {
                return Arc::new(MctsBot::new("v3_mcts(d=4,s=60)", net, 4, 60));
            }
            return make_bot(spec, custom_weights);
        }
        _ => make_bot_with_nn(spec, custom_weights, nn_eval),
    }
}

pub fn make_bot_with_nn(
    spec: &str,
    custom_weights: Option<ValueWeights>,
    nn_eval: Option<Arc<NeuralEvaluator>>,
) -> Arc<dyn Bot> {
    match spec {
        "nn_strong" => {
            if let Some(ev) = nn_eval {
                return Arc::new(SearchBot::with_evaluator("nn_strong(d=1,r=1)", ev, 1, 1, 8));
            }
            return Arc::new(SearchBot::strong());
        }
        "nn_hybrid_015" | "nn_hybrid_030" | "nn_hybrid_050" => {
            if let Some(ev) = nn_eval {
                let b = match spec {
                    "nn_hybrid_015" => 0.15,
                    "nn_hybrid_030" => 0.30,
                    _ => 0.50,
                };
                let hybrid = Arc::new(NeuralEvaluator::with_vt_blend(ev.net.clone(), b));
                return Arc::new(SearchBot::with_evaluator(spec, hybrid, 1, 1, 8));
            }
            return Arc::new(SearchBot::strong());
        }
        "nn_expert" => {
            if let Some(ev) = nn_eval {
                return Arc::new(SearchBot::with_evaluator(
                    "nn_expert(d=4,r=1)",
                    ev,
                    4,
                    1,
                    12,
                ));
            }
            return Arc::new(SearchBot::expert());
        }
        _ => make_bot(spec, custom_weights),
    }
}

pub fn make_bot(spec: &str, custom_weights: Option<ValueWeights>) -> Arc<dyn Bot> {
    match spec {
        "random" => Arc::new(RandomBot),
        "engine" | "engine_heuristic" => Arc::new(EngineHeuristicBot),
        "value" | "value_table" => Arc::new(ValueTableBot::default()),
        "lookahead" | "lookahead1" => Arc::new(LookaheadBot::new(
            "lookahead(b=5,r=1)",
            ValueWeights::default(),
            5,
            1,
        )),
        "lookahead2" => Arc::new(LookaheadBot::new(
            "lookahead(b=4,r=2)",
            ValueWeights::default(),
            4,
            2,
        )),
        "custom" => Arc::new(ValueTableBot::with_weights(
            "custom_value",
            custom_weights.unwrap_or_default(),
        )),
        "custom_lookahead" => Arc::new(LookaheadBot::new(
            "custom_lookahead",
            custom_weights.unwrap_or_default(),
            5,
            1,
        )),
        "strong" => Arc::new(SearchBot::strong()),
        "expert" => Arc::new(SearchBot::expert()),
        "custom_strong" => Arc::new(SearchBot::custom(
            "custom_strong",
            custom_weights.unwrap_or_default(),
            1,
            1,
            8,
        )),
        _ => Arc::new(ValueTableBot::default()),
    }
}

/// Record one full game (round snapshots + step-by-step trace) for visual Workbench inspection.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedFrame {
    pub step_index: usize,
    pub round: u16,
    pub step: u8,
    pub phase: String,
    pub actor: Option<u8>,
    pub move_label: String,
    pub cities: Vec<u8>,
    pub money: Vec<i32>,
    pub plants: Vec<Vec<u16>>,
    pub fuel: Vec<[u8; 4]>,
    pub values: Vec<f64>,
    pub actual_market: Vec<u16>,
    pub future_market: Vec<u16>,
    pub resource_markets: [u8; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedGame {
    pub map: String,
    pub variant: String,
    pub fast_bid: bool,
    pub num_players: usize,
    pub seed: String,
    pub bot_names: Vec<String>,
    pub scores: Vec<u8>,
    pub final_money: Vec<i32>,
    pub final_cities: Vec<u8>,
    pub ended: bool,
    pub frames: Vec<RecordedFrame>,
}

pub fn format_move_label(g: &crate::state::GameState, mv: &Move) -> String {
    match mv {
        Move::ChoosePowerPlant(n) => format!("Nominate #{}", (*n as f64) / 10.0),
        Move::Bid(b) => format!("Bid ${b}"),
        Move::DiscardPowerPlant { plant_x10, .. } => {
            format!("Discard #{}", (*plant_x10 as f64) / 10.0)
        }
        Move::DiscardResources(r) => format!("Discard {}", r.as_str()),
        Move::BuyResource {
            resource,
            side,
            from_storage,
        } => {
            let mut s = format!("Buy {}", resource.as_str());
            if let Some(sd) = side {
                s.push_str(match sd {
                    crate::types::MarketSide::North => " (North)",
                    crate::types::MarketSide::South => " (South)",
                });
            }
            if *from_storage {
                s.push_str(" (storage)");
            }
            s
        }
        Move::Build {
            city_id,
            price,
            free_jump,
        } => {
            let cname = &g.board.cities[*city_id as usize].name;
            if *free_jump {
                format!("Build {cname} (${price}, free jump)")
            } else {
                format!("Build {cname} (${price})")
            }
        }
        Move::UsePowerPlant {
            plant_x10,
            cities_powered,
            ..
        } => format!(
            "Fire #{} (+{cities_powered} cities)",
            (*plant_x10 as f64) / 10.0
        ),
        Move::ChooseRegion(idx) => format!("Region #{idx}"),
        Move::ChooseColor(idx) => format!("Color #{idx}"),
        Move::Pass => "Pass".to_string(),
        Move::ReopenPowering(s) => format!("Reopen p{s}"),
    }
}

pub fn record_single_game(
    map_id: MapId,
    num_players: usize,
    variant: Variant,
    fast_bid: bool,
    deck: DeckMode,
    seed: &str,
    bots: &[Arc<dyn Bot>],
    eval_weights: &ValueWeights,
) -> RecordedGame {
    let mut g = setup(
        num_players,
        GameOptions {
            map: Some(map_id),
            variant,
            fast_bid,
            power_plant_deck: Some(deck),
            ..Default::default()
        },
        seed,
    );
    let mut rng: u64 = 0x517C_C1B7_2722_0A95;
    let mut frames = Vec::with_capacity(600);

    let snapshot_frame = |g: &crate::state::GameState,
                          step_index: usize,
                          actor: Option<u8>,
                          move_label: String|
     -> RecordedFrame {
        let values: Vec<f64> = (0..g.num_players())
            .map(|i| (eval_player(g, i, eval_weights) * 10.0).round() / 10.0)
            .collect();
        RecordedFrame {
            step_index,
            round: g.round,
            step: g.step,
            phase: g.phase.as_str().to_string(),
            actor,
            move_label,
            cities: g.players.iter().map(|p| p.cities_count).collect(),
            money: g.players.iter().map(|p| p.money).collect(),
            plants: g
                .players
                .iter()
                .map(|p| {
                    p.power_plants
                        .iter()
                        .map(|pp| pp.printed_number())
                        .collect()
                })
                .collect(),
            fuel: g
                .players
                .iter()
                .map(|p| [p.coal_left, p.oil_left, p.garbage_left, p.uranium_left])
                .collect(),
            values,
            actual_market: g.actual_market.iter().map(|p| p.printed_number()).collect(),
            future_market: g.future_market.iter().map(|p| p.printed_number()).collect(),
            resource_markets: [
                g.coal_market,
                g.oil_market,
                g.garbage_market,
                g.uranium_market,
            ],
        }
    };

    frames.push(snapshot_frame(&g, 0, None, "Game Start".to_string()));

    let mut step_idx = 0usize;
    while g.phase != Phase::GameEnd && step_idx < 2500 {
        let p = g.current_players[0];
        let mv = bots[p as usize].choose_move(&g, p, &mut rng);
        let label = format_move_label(&g, &mv);
        apply_move(&mut g, mv, p);
        step_idx += 1;
        frames.push(snapshot_frame(&g, step_idx, Some(p), label));
    }

    RecordedGame {
        map: map_id.name().to_string(),
        variant: variant.as_str().to_string(),
        fast_bid,
        num_players,
        seed: seed.to_string(),
        bot_names: bots.iter().map(|b| b.name().to_string()).collect(),
        scores: crate::step::scores(&g),
        final_money: g.players.iter().map(|p| p.money).collect(),
        final_cities: g.players.iter().map(|p| p.cities_count).collect(),
        ended: g.phase == Phase::GameEnd,
        frames,
    }
}

pub fn run_arena(cfg: &ArenaConfig) -> ArenaReport {
    let t0 = Instant::now();
    let n = cfg.num_players;
    assert!((2..=6).contains(&n) && cfg.bots.len() == n);

    let sd = static_data();
    let all_maps: Vec<MapId> = sd
        .standard_map_order
        .iter()
        .chain(sd.custom_map_order.iter())
        .map(|name| MapId::from_name(name).unwrap())
        .collect();

    let single_map = if cfg.map == "all28" {
        None
    } else {
        Some(MapId::from_name(&cfg.map).unwrap_or(MapId::Germany))
    };
    let variant = Variant::from_str(&cfg.variant);
    let deck = DeckMode::from_str(&cfg.deck).unwrap_or(DeckMode::Standard);

    let nn_eval: Option<Arc<NeuralEvaluator>> = cfg.nn_weights_path.as_ref().and_then(|p| {
        PGValueNet::load_file(p)
            .ok()
            .map(|net| Arc::new(NeuralEvaluator::new(net)))
    });
    let v3_net: Option<Arc<PGNetV3>> = cfg
        .v3_weights_path
        .as_ref()
        .and_then(|p| PGNetV3::load_file(p).ok().map(Arc::new));
    let bot_impls: Vec<Arc<dyn Bot>> = cfg
        .bots
        .iter()
        .map(|s| make_bot_with_v3(s, cfg.custom_weights, nn_eval.clone(), v3_net.clone()))
        .collect();

    // Build job list: (seed_idx, rotation)
    let mut jobs: Vec<(usize, usize)> = Vec::new();
    let rotations = if cfg.seat_rotated { n } else { 1 };
    for s in 0..cfg.num_seeds {
        for rot in 0..rotations {
            jobs.push((s, rot));
        }
    }

    let threads = std::thread::available_parallelism()
        .map(|p| p.get())
        .unwrap_or(4)
        .min(jobs.len().max(1));

    let chunk_size = (jobs.len() + threads - 1) / threads;
    let partial_results: Vec<(Vec<BotStats>, usize, usize)> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (tid, chunk) in jobs.chunks(chunk_size).enumerate() {
            let bots_ref = &bot_impls;
            let maps_ref = &all_maps;
            handles.push(scope.spawn(move || {
                let mut stats: Vec<BotStats> = (0..n)
                    .map(|slot| BotStats {
                        slot,
                        name: bots_ref[slot].name().to_string(),
                        round_samples: vec![0; 25],
                        round_cities_sum: vec![0.0; 25],
                        round_money_sum: vec![0.0; 25],
                        ..Default::default()
                    })
                    .collect();
                let mut ended_count = 0usize;
                let mut moves_count = 0usize;
                let mut rng: u64 = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul((tid as u64) + 1);

                for &(seed_idx, rot) in chunk {
                    let map_id = single_map.unwrap_or_else(|| maps_ref[seed_idx % maps_ref.len()]);
                    let seed = format!("arena:{}:{}:{seed_idx}", map_id.name(), cfg.variant);
                    let mut g = setup(
                        n,
                        GameOptions {
                            map: Some(map_id),
                            variant,
                            fast_bid: cfg.fast_bid,
                            power_plant_deck: Some(deck),
                            ..Default::default()
                        },
                        &seed,
                    );

                    let mut last_recorded_round = 0u16;
                    let mut steps = 0usize;
                    let mut built_this_turn = vec![false; n];
                    let mut last_phase = g.phase;

                    while g.phase != Phase::GameEnd && steps < 2500 {
                        if g.round != last_recorded_round {
                            last_recorded_round = g.round;
                            let r_idx = (g.round as usize).saturating_sub(1);
                            if r_idx < 25 {
                                for seat in 0..n {
                                    let slot = (seat + rot) % n;
                                    stats[slot].round_samples[r_idx] += 1;
                                    stats[slot].round_cities_sum[r_idx] +=
                                        g.players[seat].cities_count as f64;
                                    stats[slot].round_money_sum[r_idx] +=
                                        g.players[seat].money as f64;
                                }
                            }
                        }
                        if g.phase != last_phase {
                            if g.phase == Phase::Building {
                                built_this_turn.fill(false);
                            }
                            last_phase = g.phase;
                        }

                        let seat = g.current_players[0] as usize;
                        let slot = (seat + rot) % n;
                        let mv = bots_ref[slot].choose_move(&g, seat as u8, &mut rng);

                        // Track building stall anomaly: passed Building without building ANY house
                        // while holding cash for an affordable Build and below end-game target.
                        if g.phase == Phase::Building {
                            match mv {
                                Move::Build { .. } => built_this_turn[seat] = true,
                                Move::Pass => {
                                    stats[slot].total_building_turns += 1;
                                    if !built_this_turn[seat]
                                        && g.players[seat].cities_count < g.cities_to_end_game
                                    {
                                        let legal = available_moves(&g, seat as u8);
                                        if legal.iter().any(|m| matches!(m, Move::Build { .. })) {
                                            stats[slot].building_stall_turns += 1;
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }

                        apply_move(&mut g, mv, seat as u8);
                        steps += 1;
                    }

                    moves_count += steps;
                    if g.phase == Phase::GameEnd {
                        ended_count += 1;
                        let order = players_sorted_by_score(&g);
                        let top_key = (
                            g.players[order[0] as usize].cities_powered,
                            g.players[order[0] as usize].money,
                            g.players[order[0] as usize].cities_count,
                        );
                        let winners: Vec<u8> = order
                            .iter()
                            .copied()
                            .filter(|&id| {
                                let p = &g.players[id as usize];
                                (p.cities_powered, p.money, p.cities_count) == top_key
                            })
                            .collect();
                        let win_share = 1.0 / (winners.len() as f64);

                        for (rank_idx, &seat_u8) in order.iter().enumerate() {
                            let seat = seat_u8 as usize;
                            let slot = (seat + rot) % n;
                            let st = &mut stats[slot];
                            st.games += 1;
                            if winners.contains(&seat_u8) {
                                st.wins += win_share;
                            }
                            st.rank_sum += (rank_idx + 1) as f64;
                            st.powered_sum += g.players[seat].cities_powered as f64;
                            st.cities_sum += g.players[seat].cities_count as f64;
                            st.money_sum += g.players[seat].money as f64;
                        }
                    }
                }
                (stats, ended_count, moves_count)
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    // Merge per-thread stats
    let mut merged: Vec<BotStats> = (0..n)
        .map(|slot| BotStats {
            slot,
            name: bot_impls[slot].name().to_string(),
            round_samples: vec![0; 25],
            round_cities_sum: vec![0.0; 25],
            round_money_sum: vec![0.0; 25],
            ..Default::default()
        })
        .collect();
    let mut total_ended = 0usize;
    let mut total_moves = 0usize;
    for (part, ended, moves) in partial_results {
        total_ended += ended;
        total_moves += moves;
        for (m, p) in merged.iter_mut().zip(part.into_iter()) {
            m.games += p.games;
            m.wins += p.wins;
            m.rank_sum += p.rank_sum;
            m.powered_sum += p.powered_sum;
            m.cities_sum += p.cities_sum;
            m.money_sum += p.money_sum;
            m.total_building_turns += p.total_building_turns;
            m.building_stall_turns += p.building_stall_turns;
            for r in 0..25 {
                m.round_samples[r] += p.round_samples[r];
                m.round_cities_sum[r] += p.round_cities_sum[r];
                m.round_money_sum[r] += p.round_money_sum[r];
            }
        }
    }

    let elapsed_secs = t0.elapsed().as_secs_f64();
    let total_games = jobs.len();
    let summaries = merged
        .into_iter()
        .map(|m| {
            let g = (m.games as f64).max(1.0);
            let bt = (m.total_building_turns as f64).max(1.0);
            let mut curve = Vec::new();
            for r in 0..25 {
                if m.round_samples[r] >= (total_games / 5).max(1) {
                    let s = m.round_samples[r] as f64;
                    curve.push(RoundPoint {
                        round: r + 1,
                        mean_cities: (m.round_cities_sum[r] / s * 100.0).round() / 100.0,
                        mean_money: (m.round_money_sum[r] / s * 10.0).round() / 10.0,
                    });
                }
            }
            BotStatsSummary {
                slot: m.slot,
                name: m.name,
                games: m.games,
                win_rate: m.wins / g,
                mean_rank: m.rank_sum / g,
                mean_powered: m.powered_sum / g,
                mean_cities: m.cities_sum / g,
                mean_money: m.money_sum / g,
                building_stall_rate: (m.building_stall_turns as f64) / bt,
                round_curve: curve,
            }
        })
        .collect();

    ArenaReport {
        total_games,
        ended_games: total_ended,
        total_moves,
        elapsed_secs,
        games_per_sec: (total_games as f64) / elapsed_secs.max(1e-9),
        map: cfg.map.clone(),
        num_players: n,
        variant: cfg.variant.clone(),
        fast_bid: cfg.fast_bid,
        bots: summaries,
    }
}
