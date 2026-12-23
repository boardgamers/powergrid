//! BGS Post-Game AI Review (`POST /api/bgs/analyze`) conforming 100% to
//! `https://docs.boardgamers.space/guide/ai-review` and `packages/models/ai-review.ts`.
//!
//! Produces:
//! - `model`: `{ name, version, label }`
//! - `metric`: `{ unit: "winProb", label: "%", marginAgainst: "bestOpponent", blunderThreshold: 10 }`
//! - `seats`, `summary.bySeat` (`evaluated`, `avgLoss`, `maxLoss`, `blunders`)
//! - `timeline`: `{ logIndex, round, actual, projected }` aligned to `wrapper.replay(state, { to })`
//! - `decisions`: turn-level decisions at exact pre-turn `logIndex`, with complete legal `Move[]`
//!   arrays in `candidates[].move` so BGS "Try in Analysis" forks cleanly!

use crate::available_moves::available_moves;
use crate::bot::{Bot, ValueTableBot, eval_position};
use crate::features::{encode_candidate_move, extract_set_encoding, extract_state_features};
use crate::json_bridge::{move_to_json, parse_move_json, parse_options_from_saved_state};
use crate::live_state::plan_single_turn;
use crate::mcts::MctsBot;
use crate::nn::NeuralEvaluator;
use crate::nn_v3::{NeuralV3Evaluator, PGNetV3};
use crate::search::{Evaluator, SearchBot, ValueTableEvaluator};
use crate::setup::setup;
use crate::state::GameState;
use crate::step::apply_move;
use crate::types::{Move, Phase, Resource};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeRequest {
    pub game_id: Option<String>,
    pub boardgame: Option<String>,
    pub version: Option<u32>,
    pub state: Value,
    #[serde(default)]
    pub players: Vec<Value>,
    pub seats: Vec<u8>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPayload {
    pub model: ReviewModel,
    pub metric: ReviewMetric,
    pub seats: Vec<u8>,
    pub summary: ReviewSummary,
    pub timeline: Vec<TimelinePoint>,
    pub decisions: Vec<ReviewDecision>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewModel {
    pub name: String,
    pub version: String,
    pub label: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewMetric {
    pub unit: String,
    pub label: String,
    pub margin_against: String,
    pub blunder_threshold: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSummary {
    pub by_seat: BTreeMap<String, SeatSummary>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeatSummary {
    pub evaluated: usize,
    pub avg_loss: f64,
    pub max_loss: f64,
    pub blunders: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePoint {
    pub log_index: usize,
    pub round: u16,
    pub actual: Vec<f64>,
    pub projected: Vec<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewDecision {
    pub log_index: usize,
    pub seat: u8,
    pub round: u16,
    pub context: String,
    pub played: PlayedMove,
    pub loss: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub played_rank: Option<usize>,
    pub candidates: Vec<CandidateEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayedMove {
    #[serde(rename = "move")]
    pub move_payload: Value,
    pub label: String,
}

// Custom serialization to output key name `"move"` instead of `"movePayload"`:
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateEntry {
    #[serde(rename = "move")]
    pub move_payload: Value,
    pub label: String,
    pub margin: f64,
    pub projected: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prior: Option<f64>,
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Convert evaluator outputs to per-seat win probabilities in `0.0..=100.0` summing to `100.0`.
fn projected_win_probs(
    g: &GameState,
    nn: Option<&Arc<NeuralEvaluator>>,
    v3: Option<&Arc<PGNetV3>>,
    fallback: &ValueTableEvaluator,
) -> Vec<f64> {
    let n = g.num_players();
    if g.phase == Phase::GameEnd {
        let mut best_key = (0u8, i32::MIN, 0u8);
        for p in &g.players {
            let k = (p.cities_powered, p.money, p.cities_count);
            if k > best_key {
                best_key = k;
            }
        }
        let winners: Vec<bool> = g
            .players
            .iter()
            .map(|p| (p.cities_powered, p.money, p.cities_count) == best_key)
            .collect();
        let cnt = winners.iter().filter(|&&w| w).count().max(1) as f64;
        return winners
            .into_iter()
            .map(|w| if w { round1(100.0 / cnt) } else { 0.0 })
            .collect();
    }
    if let Some(net) = v3 {
        let preds = net.predict_all_seats(g);
        // Blend 0.85 * PGNetV3 + 0.15 * ValueTable softmax (matches MctsBot's vt_blend=0.15 for smooth calibration!)
        let raw_vt = fallback.eval_all(g);
        let max_vt = raw_vt[..n]
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let exps: Vec<f64> = raw_vt[..n]
            .iter()
            .map(|&v| ((v - max_vt) / 28.0).exp())
            .collect();
        let vt_sum: f64 = exps.iter().sum::<f64>().max(1e-9);
        let blended: Vec<f64> = (0..n)
            .map(|i| 0.85 * (preds[i].win_prob as f64) + 0.15 * (exps[i] / vt_sum))
            .collect();
        let bsum: f64 = blended.iter().sum::<f64>().max(1e-9);
        return blended
            .into_iter()
            .map(|p| round1(100.0 * p / bsum))
            .collect();
    }
    if let Some(ev) = nn {
        let preds = ev.net.predict_all_seats(g);
        return (0..n)
            .map(|i| round1((preds[i].win_prob as f64) * 100.0))
            .collect();
    }
    // Softmax over ValueTable Elektro scores when no NN is loaded
    let raw = fallback.eval_all(g);
    let max_v = raw[..n].iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let exps: Vec<f64> = raw[..n]
        .iter()
        .map(|&v| ((v - max_v) / 25.0).exp())
        .collect();
    let sum: f64 = exps.iter().sum::<f64>().max(1e-9);
    exps.into_iter().map(|e| round1(100.0 * e / sum)).collect()
}

fn margin_against_best_opp(projected: &[f64], seat: usize) -> f64 {
    let my = projected[seat];
    let best_opp = projected
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != seat)
        .map(|(_, &v)| v)
        .fold(f64::NEG_INFINITY, f64::max);
    round2(my - best_opp)
}

/// Format a human-readable summary of a full turn `Move[]` array (concise, <= 180 chars).
fn describe_turn(g: &GameState, moves: &[Move]) -> String {
    if moves.is_empty() {
        return "Pass".into();
    }
    let mut builds = Vec::new();
    let mut total_build_cost = 0u16;
    let mut buys = [0u8; 4];
    let mut fires = Vec::new();
    let mut fire_cities = 0u8;
    let mut other = Vec::new();

    for mv in moves {
        match mv {
            Move::Build { city_id, price, .. } => {
                builds.push(g.board.cities[*city_id as usize].name.clone());
                total_build_cost += *price;
            }
            Move::BuyResource { resource, .. } => buys[*resource as usize] += 1,
            Move::UsePowerPlant {
                plant_x10,
                cities_powered,
                ..
            } => {
                fires.push(format!("#{}", (*plant_x10 as f64) / 10.0));
                fire_cities += *cities_powered;
            }
            Move::ChoosePowerPlant(n) => other.push(format!("Nominate #{}", (*n as f64) / 10.0)),
            Move::Bid(b) => other.push(format!("Bid ${b}")),
            Move::DiscardPowerPlant { plant_x10, .. } => {
                other.push(format!("Discard #{}", (*plant_x10 as f64) / 10.0))
            }
            Move::DiscardResources(r) => other.push(format!("Discard {}", r.as_str())),
            Move::ChooseRegion(idx) => other.push(format!("Region #{idx}")),
            Move::ChooseColor(idx) => other.push(format!("Color #{idx}")),
            Move::Pass | Move::ReopenPowering(_) => {}
        }
    }

    let label = if !builds.is_empty() {
        format!("Build {} (${total_build_cost})", builds.join(", "))
    } else if buys.iter().any(|&c| c > 0) {
        let mut parts = Vec::new();
        for (i, r) in Resource::ALL.iter().enumerate() {
            if buys[i] > 0 {
                parts.push(format!("{} {}", buys[i], r.as_str()));
            }
        }
        format!("Buy {}", parts.join(", "))
    } else if !fires.is_empty() {
        format!("Power {fire_cities} ({})", fires.join(", "))
    } else if !other.is_empty() {
        other.join(" → ")
    } else {
        "Pass".into()
    };

    if label.len() > 180 {
        format!("{}…", &label[..177])
    } else {
        label
    }
}

/// Group consecutive moves by the same player into committed turns with their exact pre-turn `logIndex`.
struct LoggedTurn {
    start_log_index: usize,
    seat: u8,
    round: u16,
    phase: Phase,
    moves_json: Vec<Value>,
    moves: Vec<Move>,
    state_before: GameState,
    state_after: GameState,
}

/// Run full BGS AI Review on an ended Power Grid game state.
pub fn analyze_game<F>(
    req: &AnalyzeRequest,
    nn_eval: Option<Arc<NeuralEvaluator>>,
    v3_net: Option<Arc<PGNetV3>>,
    model_version: &str,
    mut on_progress: F,
) -> Result<ReviewPayload, String>
where
    F: FnMut(usize, usize, &str),
{
    let data = &req.state;
    if data["options"]["randomizeMap"].as_bool().unwrap_or(false) {
        return Err("Randomized maps are not yet supported by AI Review replay".into());
    }
    let num_players = data["players"]
        .as_array()
        .ok_or("state.players missing")?
        .len();
    if !(2..=6).contains(&num_players) {
        return Err(format!("Unsupported player count: {num_players}"));
    }
    let seed = data["seed"]
        .as_str()
        .ok_or("state.seed missing (ended game state required)")?;
    if seed == "secret" {
        return Err("Cannot review redacted active game state".into());
    }
    if req.seats.is_empty() || req.seats.iter().any(|&s| (s as usize) >= num_players) {
        return Err("Invalid seats requested".into());
    }
    let requested_seats: HashSet<u8> = req.seats.iter().copied().collect();

    let options = parse_options_from_saved_state(data);
    let mut g = setup(num_players, options, seed);
    let log = data["log"].as_array().ok_or("state.log missing")?;

    let total_moves: usize = log
        .iter()
        .filter(|e| e["type"].as_str() == Some("move"))
        .count();
    let fallback_eval = ValueTableEvaluator::default();
    let mut timeline: Vec<TimelinePoint> = Vec::new();
    let mut last_timeline_key = (0u16, 255u8);

    // 1. Replay the entire game cleanly, collecting timeline points & grouping committed turns!
    // Emit 1-based move-only indices (1..=total_moves) matching Power Grid viewer's `replay:to` / `replay:info.end`!
    let mut turns: Vec<LoggedTurn> = Vec::new();
    let mut i = 0usize;
    let mut move_count = 0usize;
    while i < log.len() {
        let item = &log[i];
        if item["type"].as_str() != Some("move") {
            i += 1;
            continue;
        }
        let seat = item["player"].as_u64().ok_or("log move missing player")? as u8;
        let mv_json = &item["move"];
        if mv_json["name"].as_str() == Some("ReopenPowering") {
            move_count += 1;
            i += 1;
            continue;
        }

        // 1-based move-only index for this turn's first move (1..=total_moves)
        let start_move_index = (move_count + 1).min(total_moves.max(1));

        // Emit timeline point at start of each (round, phase)
        let tkey = (g.round, g.phase as u8);
        if tkey != last_timeline_key
            && matches!(
                g.phase,
                Phase::Auction | Phase::Resources | Phase::Building | Phase::Bureaucracy
            )
        {
            last_timeline_key = tkey;
            timeline.push(TimelinePoint {
                log_index: start_move_index,
                round: g.round,
                actual: g.players.iter().map(|p| p.cities_count as f64).collect(),
                projected: projected_win_probs(
                    &g,
                    nn_eval.as_ref(),
                    v3_net.as_ref(),
                    &fallback_eval,
                ),
            });
        }

        let start_log_index = start_move_index;
        let start_round = g.round;
        let start_phase = g.phase;
        let state_before = g.clone();
        let mut turn_moves_json = Vec::new();
        let mut turn_moves = Vec::new();

        // Collect all atomic moves belonging to this player's committed turn!
        loop {
            let cur_item = &log[i];
            if cur_item["type"].as_str() != Some("move") {
                break;
            }
            let cur_seat = cur_item["player"].as_u64().unwrap_or(255) as u8;
            if cur_seat != seat {
                break;
            }
            let cur_mv_json = &cur_item["move"];
            if cur_mv_json["name"].as_str() == Some("ReopenPowering") {
                break;
            }
            let mv = parse_move_json(&g, cur_mv_json)?;
            let is_pass = matches!(mv, Move::Pass);
            let is_commit = matches!(
                mv,
                Move::Bid(_) | Move::ChooseRegion(_) | Move::ChooseColor(_)
            );
            let is_choose = matches!(mv, Move::ChoosePowerPlant(_));
            let is_discard_plant = matches!(mv, Move::DiscardPowerPlant { .. });

            turn_moves_json.push(move_to_json(&g, &mv));
            turn_moves.push(mv.clone());
            apply_move(&mut g, mv, seat);
            move_count += 1;
            i += 1;

            let auto_won_choose = is_choose && g.chosen_power_plant.is_none();
            let done_discard = is_discard_plant
                && !available_moves(&g, seat)
                    .iter()
                    .any(|m| matches!(m, Move::DiscardResources(_)));

            if is_pass
                || is_commit
                || auto_won_choose
                || done_discard
                || g.phase != start_phase
                || g.round != start_round
                || !g.current_players.contains(&seat)
                || i >= log.len()
            {
                break;
            }
        }

        turns.push(LoggedTurn {
            start_log_index,
            seat,
            round: start_round,
            phase: start_phase,
            moves_json: turn_moves_json,
            moves: turn_moves,
            state_before,
            state_after: g.clone(),
        });
    }

    // Final timeline point at GameEnd (exact `replay:info.end` = total_moves!)
    timeline.push(TimelinePoint {
        log_index: total_moves.max(1),
        round: g.round,
        actual: g.players.iter().map(|p| p.cities_powered as f64).collect(),
        projected: projected_win_probs(&g, nn_eval.as_ref(), v3_net.as_ref(), &fallback_eval),
    });

    // 2. Evaluate requested seats' non-trivial turns using SearchBot(NeuralEvaluator)
    let eval_turns: Vec<&LoggedTurn> = turns
        .iter()
        .filter(|t| {
            requested_seats.contains(&t.seat)
                && matches!(
                    t.phase,
                    Phase::Auction | Phase::Resources | Phase::Building | Phase::Bureaucracy
                )
        })
        .collect();

    let total_to_eval = eval_turns.len().max(1);
    on_progress(0, total_to_eval, "evaluating");

    let search_bot: Box<dyn Bot> = if let Some(ref net) = v3_net {
        Box::new(MctsBot::new("review-v3", net.clone(), 2, 24))
    } else {
        let evaluator: Arc<dyn Evaluator> = match &nn_eval {
            Some(ev) => ev.clone(),
            None => Arc::new(ValueTableEvaluator::default()),
        };
        Box::new(SearchBot::with_evaluator("review", evaluator, 2, 1, 6))
    };
    let rollout_bot = ValueTableBot::default();
    let _v3_eval_unused = v3_net
        .as_ref()
        .map(|n| NeuralV3Evaluator::new((**n).clone(), 0.15));
    let mut rng: u64 = 0xA5A5_5A5A_1234_9876;

    let mut decisions: Vec<ReviewDecision> = Vec::new();
    let mut seat_losses: BTreeMap<u8, Vec<f64>> = BTreeMap::new();
    for &s in &req.seats {
        seat_losses.insert(s, Vec::new());
    }

    for (idx, turn) in eval_turns.iter().enumerate() {
        if idx % 5 == 0 {
            on_progress(idx, total_to_eval, "evaluating");
        }
        let legal_start = available_moves(&turn.state_before, turn.seat);
        if legal_start.len() <= 1 {
            continue; // Forced move — skip
        }

        // Common Random Numbers per decision so all candidates face identical rollout noise!
        let crn_seed = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul((turn.start_log_index as u64) + 1);
        let eval_after_turn = |after: &GameState| -> Vec<f64> {
            let mut sim = after.clone();
            let mut crn = crn_seed;
            let target_round = turn.round.saturating_add(1);
            let mut steps = 0usize;
            while sim.phase != Phase::GameEnd && sim.round < target_round && steps < 200 {
                let cp = sim.current_players[0];
                let nm = rollout_bot.choose_move(&sim, cp, &mut crn);
                apply_move(&mut sim, nm, cp);
                steps += 1;
            }
            projected_win_probs(&sim, nn_eval.as_ref(), v3_net.as_ref(), &fallback_eval)
        };

        let played_proj = eval_after_turn(&turn.state_after);
        let played_wp = played_proj[turn.seat as usize];
        let played_label = describe_turn(&turn.state_before, &turn.moves);
        let played_move_val = Value::Array(turn.moves_json.clone());

        // Precompute V3 state embedding once for exact Candidate Policy Head `prior` probabilities!
        let v3_emb = v3_net.as_ref().map(|net| {
            let sf = extract_state_features(&turn.state_before);
            let enc = extract_set_encoding(&turn.state_before, &sf, turn.seat as usize);
            net.evaluate_set(&enc)
        });
        let base_vt = eval_position(&turn.state_before, turn.seat, &rollout_bot.weights) as f32;

        // Build candidate turns: played turn + SearchBot/MCTS recommended turn + ValueTable turn + Pass (if legal)
        let mut cand_list: Vec<(Value, String, f64, Vec<f64>, Option<f32>)> = Vec::new();
        let mut seen_moves: Vec<String> = Vec::new();

        let mut add_cand = |mv_val: Value,
                            label: String,
                            proj: Vec<f64>,
                            first_mv: Option<&Move>,
                            after_st: &GameState| {
            let key = mv_val.to_string();
            if seen_moves.contains(&key) {
                return;
            }
            seen_moves.push(key);
            let margin = margin_against_best_opp(&proj, turn.seat as usize);
            let logit = match (&v3_net, &v3_emb, first_mv) {
                (Some(net), Some(emb), Some(fm)) => {
                    let dv =
                        eval_position(after_st, turn.seat, &rollout_bot.weights) as f32 - base_vt;
                    let cf = encode_candidate_move(&turn.state_before, turn.seat, fm, dv);
                    Some(net.score_candidate(emb, &cf))
                }
                _ => None,
            };
            cand_list.push((mv_val, label, margin, proj, logit));
        };

        // 1. Always include played move
        add_cand(
            played_move_val.clone(),
            played_label.clone(),
            played_proj,
            turn.moves.first(),
            &turn.state_after,
        );

        // 2. Include SearchBot/MCTS recommended complete turn
        let rec_turn_json =
            plan_single_turn(&turn.state_before, turn.seat, search_bot.as_ref(), &mut rng);
        if !rec_turn_json.is_empty() {
            let mut sim = turn.state_before.clone();
            let mut parsed = Vec::new();
            let mut ok = true;
            for mj in &rec_turn_json {
                if let Ok(m) = parse_move_json(&sim, mj) {
                    apply_move(&mut sim, m.clone(), turn.seat);
                    parsed.push(m);
                } else {
                    ok = false;
                    break;
                }
            }
            if ok && !parsed.is_empty() {
                let proj = eval_after_turn(&sim);
                let lbl = describe_turn(&turn.state_before, &parsed);
                add_cand(Value::Array(rec_turn_json), lbl, proj, parsed.first(), &sim);
            }
        }

        // 3. Include ValueTableBot's complete turn as an alternative
        let vt_turn_json = plan_single_turn(&turn.state_before, turn.seat, &rollout_bot, &mut rng);
        if !vt_turn_json.is_empty() {
            let mut sim = turn.state_before.clone();
            let mut parsed = Vec::new();
            let mut ok = true;
            for mj in &vt_turn_json {
                if let Ok(m) = parse_move_json(&sim, mj) {
                    apply_move(&mut sim, m.clone(), turn.seat);
                    parsed.push(m);
                } else {
                    ok = false;
                    break;
                }
            }
            if ok && !parsed.is_empty() {
                let proj = eval_after_turn(&sim);
                let lbl = describe_turn(&turn.state_before, &parsed);
                add_cand(Value::Array(vt_turn_json), lbl, proj, parsed.first(), &sim);
            }
        }

        // 4. Include Pass if legal (important contrast in Building / Auction / Resources)
        if legal_start.iter().any(|m| matches!(m, Move::Pass)) {
            let mut sim = turn.state_before.clone();
            let pass_json = vec![move_to_json(&sim, &Move::Pass)];
            apply_move(&mut sim, Move::Pass, turn.seat);
            let proj = eval_after_turn(&sim);
            add_cand(
                Value::Array(pass_json),
                "Pass".into(),
                proj,
                Some(&Move::Pass),
                &sim,
            );
        }

        // Sort candidates best-first by acting seat's win probability (tie-broken by margin)!
        let seat_idx = turn.seat as usize;
        cand_list.sort_by(|a, b| {
            b.3[seat_idx]
                .partial_cmp(&a.3[seat_idx])
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
        });
        cand_list.truncate(5);

        // Softmax V3 Policy Head logits across the returned candidates to populate BGS `candidate.prior`!
        let priors: Vec<Option<f64>> =
            if cand_list.iter().all(|c| c.4.is_some()) && !cand_list.is_empty() {
                let max_l = cand_list
                    .iter()
                    .map(|c| c.4.unwrap())
                    .fold(f32::NEG_INFINITY, f32::max);
                let exps: Vec<f64> = cand_list
                    .iter()
                    .map(|c| ((c.4.unwrap() - max_l) as f64).exp())
                    .collect();
                let sum: f64 = exps.iter().sum::<f64>().max(1e-9);
                exps.into_iter()
                    .map(|e| Some((e / sum * 1000.0).round() / 1000.0))
                    .collect()
            } else {
                vec![None; cand_list.len()]
            };

        // Loss in winProb percentage points (0..100), matching metric.unit = "winProb"
        let best_wp = cand_list[0].3[seat_idx];
        let loss = round2((best_wp - played_wp).max(0.0));
        let played_key = played_move_val.to_string();
        let played_rank = cand_list
            .iter()
            .position(|(mv, _, _, _, _)| mv.to_string() == played_key);

        seat_losses.get_mut(&turn.seat).unwrap().push(loss);

        let candidates: Vec<CandidateEntry> = cand_list
            .into_iter()
            .zip(priors)
            .map(
                |((mv, label, margin, projected, _), prior)| CandidateEntry {
                    move_payload: mv,
                    label,
                    margin,
                    projected,
                    prior,
                },
            )
            .collect();

        decisions.push(ReviewDecision {
            log_index: turn.start_log_index,
            seat: turn.seat,
            round: turn.round,
            context: format!("Round {} — {} phase", turn.round, turn.phase.as_str()),
            played: PlayedMove {
                move_payload: played_move_val,
                label: played_label,
            },
            loss,
            played_rank,
            candidates,
        });
    }

    on_progress(total_to_eval, total_to_eval, "evaluating");

    let mut by_seat = BTreeMap::new();
    for (&seat, losses) in &seat_losses {
        let evaluated = losses.len();
        let avg_loss = if evaluated > 0 {
            round2(losses.iter().sum::<f64>() / (evaluated as f64))
        } else {
            0.0
        };
        let max_loss = round2(losses.iter().copied().fold(0.0f64, f64::max));
        let blunders = losses.iter().filter(|&&l| l >= 10.0).count();
        by_seat.insert(
            seat.to_string(),
            SeatSummary {
                evaluated,
                avg_loss,
                max_loss,
                blunders,
            },
        );
    }

    Ok(ReviewPayload {
        model: ReviewModel {
            name: "pg-rust".into(),
            version: model_version.to_string(),
            label: if v3_net.is_some() {
                "Expert (Neural V3 MCTS)".into()
            } else if nn_eval.is_some() {
                "Expert (Neural)".into()
            } else {
                "Strong (ValueTable)".into()
            },
        },
        metric: ReviewMetric {
            unit: "winProb".into(),
            label: "%".into(),
            margin_against: "bestOpponent".into(),
            blunder_threshold: 10.0,
        },
        seats: req.seats.clone(),
        summary: ReviewSummary { by_seat },
        timeline,
        decisions,
    })
}
