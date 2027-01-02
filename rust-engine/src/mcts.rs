//! Determinized Multi-Player Max^n MCTS (PUCT) over Power Grid macro-turns,
//! guided by `PGNetV3` (DeepSets Joint Value + Candidate Policy Network) + optional
//! ValueTable leaf anchor!
//!
//! Key properties:
//! - 100% fair: runs across `D` public-information determinizations (`determinize()`) — never peeks!
//! - Multi-player Max^n: every player in the search tree maximizes *their own* win probability!
//! - Macro-turn branching: Building explores complete 0..k city plans, Resources explores complete
//!   fuel bundles, Bureaucracy uses the exact 2^k subset solver, keeping trees deep and fast!
//! - Exposes `(Move, visit_prob, q_value)` for AlphaZero MCTS self-play training AND BGS AI Review!

use crate::available_moves::available_moves;
use crate::bot::{Bot, ValueTableBot, ValueWeights, eval_player, eval_position};
use crate::features::{
    CANDIDATE_DIM, encode_candidate_move, extract_build_candidate_features, extract_set_encoding,
    extract_state_features,
};
use crate::nn_v3::{NeuralV3Evaluator, PGNetV3};
use crate::search::Evaluator;
use crate::search::determinize;
use crate::state::GameState;
use crate::step::apply_move;
use crate::types::{MAX_PLAYERS, MapId, Move, Phase};
use std::sync::Arc;

/// A macro-turn action: the first atomic `Move`, the full sequence of atomic moves in the turn,
/// and the resulting state after completing the turn.
#[derive(Clone)]
pub struct MacroAction {
    pub first_move: Move,
    pub moves: Vec<Move>,
    pub after_state: GameState,
    pub cand_features: [f32; CANDIDATE_DIM],
}

/// Generate compact, high-value macro-turn actions for `pid` at state `g`.
/// Used identically by both `MctsBot` AND the AlphaZero / Human-BC dataset generator!
pub fn generate_macro_actions(
    g: &GameState,
    pid: u8,
    vt_bot: &ValueTableBot,
    max_actions: usize,
) -> Vec<MacroAction> {
    let legal = available_moves(g, pid);
    if legal.is_empty() {
        return Vec::new();
    }
    let base_vt = eval_position(g, pid, &vt_bot.weights) as f32;

    if legal.len() == 1 || matches!(g.phase, Phase::ColorSelection | Phase::RegionSelection) {
        let mv = legal[0].clone();
        let mut after = g.clone();
        apply_move(&mut after, mv.clone(), pid);
        let dv = eval_position(&after, pid, &vt_bot.weights) as f32 - base_vt;
        let cf = encode_candidate_move(g, pid, &mv, dv);
        return vec![MacroAction {
            first_move: mv.clone(),
            moves: vec![mv],
            after_state: after,
            cand_features: cf,
        }];
    }

    match g.phase {
        Phase::Bureaucracy => {
            // Execute exact 2^k optimal Bureaucracy turn atomically (no wasted branching!)
            let mut sim = g.clone();
            let mut seq: Vec<Move> = Vec::new();
            let mut dummy_rng = 1u64;
            for _ in 0..8 {
                if sim.phase != Phase::Bureaucracy || !sim.current_players.contains(&pid) {
                    break;
                }
                let mv = vt_bot.choose_move(&sim, pid, &mut dummy_rng);
                seq.push(mv.clone());
                let is_pass = matches!(mv, Move::Pass);
                apply_move(&mut sim, mv, pid);
                if is_pass {
                    break;
                }
            }
            if seq.is_empty() {
                seq.push(Move::Pass);
            }
            let fm = seq[0].clone();
            let dv = eval_position(&sim, pid, &vt_bot.weights) as f32 - base_vt;
            let cf = encode_candidate_move(g, pid, &fm, dv);
            vec![MacroAction {
                first_move: fm,
                moves: seq,
                after_state: sim,
                cand_features: cf,
            }]
        }

        Phase::Building => {
            let mut out: Vec<MacroAction> = Vec::with_capacity(max_actions);
            let mut seen_masks: Vec<u128> = Vec::with_capacity(max_actions);

            let mut push_plan = |seq_before_pass: &[Move], st_before_pass: &GameState| {
                if out.len() >= max_actions {
                    return;
                }
                let mask = st_before_pass.players[pid as usize].cities_mask;
                if seen_masks.contains(&mask) {
                    return;
                }
                seen_masks.push(mask);
                let mut after = st_before_pass.clone();
                let mut moves = seq_before_pass.to_vec();
                if after.phase == Phase::Building
                    && after.current_players.first().copied() == Some(pid)
                {
                    apply_move(&mut after, Move::Pass, pid);
                    moves.push(Move::Pass);
                }
                if moves.is_empty() {
                    moves.push(Move::Pass);
                }
                let first_move = moves[0].clone();
                let dv = eval_position(&after, pid, &vt_bot.weights) as f32 - base_vt;
                let cf = encode_candidate_move(g, pid, &first_move, dv);
                out.push(MacroAction {
                    first_move,
                    moves,
                    after_state: after,
                    cand_features: cf,
                });
            };

            // 1. Pass (0 builds)
            push_plan(&[], g);

            // 2. Cheapest chain & Heuristic-best chain (lengths 1..=8 so 2p / cash-rich endgames can jump 7-8 cities!)
            for cheapest_mode in [true, false] {
                let mut sim = g.clone();
                let mut chain: Vec<Move> = Vec::new();
                for _ in 0..8 {
                    if sim.phase != Phase::Building
                        || sim.current_players.first().copied() != Some(pid)
                    {
                        break;
                    }
                    let builds: Vec<Move> = available_moves(&sim, pid)
                        .into_iter()
                        .filter(|m| matches!(m, Move::Build { .. }))
                        .collect();
                    if builds.is_empty() {
                        break;
                    }
                    let chosen = if cheapest_mode {
                        // Cheapest build; break price ties by HIGHEST hub/expansion score (avoids dead-end city_id=0 corners like Glasgow!)
                        builds
                            .into_iter()
                            .min_by(|a, b| {
                                let key = |mv: &Move| -> (u16, i32, u8) {
                                    if let Move::Build {
                                        city_id,
                                        price,
                                        free_jump,
                                    } = *mv
                                    {
                                        let cf = extract_build_candidate_features(
                                            &sim, pid, city_id, price, free_jump,
                                        );
                                        (price, -(cf.expansion_unlocks * 1000.0) as i32, city_id)
                                    } else {
                                        (u16::MAX, 0, 255)
                                    }
                                };
                                key(a).cmp(&key(b))
                            })
                            .unwrap()
                    } else {
                        let w = &vt_bot.weights;
                        builds
                            .into_iter()
                            .max_by(|a, b| {
                                let sc = |mv: &Move| -> f64 {
                                    if let Move::Build {
                                        city_id,
                                        price,
                                        free_jump,
                                    } = *mv
                                    {
                                        let cf = extract_build_candidate_features(
                                            &sim, pid, city_id, price, free_jump,
                                        );
                                        -(price as f64)
                                            + (cf.expansion_unlocks as f64) * w.expansion_bonus
                                            + (cf.blocks_last_slot_for_opponents as f64)
                                                * w.block_bonus
                                            + if cf.unlocks_nuclear {
                                                w.nuclear_unlock_bonus
                                            } else {
                                                0.0
                                            }
                                            + if cf.is_wien || cf.is_alpine {
                                                w.special_city_bonus
                                            } else {
                                                0.0
                                            }
                                            + if cf.triggers_endgame { 8.0 } else { 0.0 }
                                    } else {
                                        -1e9
                                    }
                                };
                                sc(a)
                                    .partial_cmp(&sc(b))
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            })
                            .unwrap()
                    };
                    chain.push(chosen.clone());
                    apply_move(&mut sim, chosen, pid);
                    push_plan(&chain, &sim);
                }
            }

            // 3. Top-3 distinct single-city strategic first builds
            let ranked = vt_bot.rank_candidates(g, pid);
            for (mv, _) in ranked.into_iter().take(4) {
                if matches!(mv, Move::Build { .. }) {
                    let mut sim = g.clone();
                    apply_move(&mut sim, mv.clone(), pid);
                    push_plan(&[mv], &sim);
                }
            }

            out
        }

        Phase::Resources => {
            let mut out: Vec<MacroAction> = Vec::with_capacity(max_actions);
            let mut seen: Vec<u64> = Vec::with_capacity(max_actions);
            let key_of = |st: &GameState| -> u64 {
                let p = &st.players[pid as usize];
                ((p.coal_left as u64) << 24)
                    | ((p.oil_left as u64) << 16)
                    | ((p.garbage_left as u64) << 8)
                    | (p.uranium_left as u64)
                    | (((p.money.max(0) as u64) & 0xFFFF) << 32)
            };
            let mut push_plan = |seq_before_pass: &[Move], st: &GameState| {
                if out.len() >= max_actions {
                    return;
                }
                let k = key_of(st);
                if seen.contains(&k) {
                    return;
                }
                seen.push(k);
                let mut after = st.clone();
                let mut moves = seq_before_pass.to_vec();
                if after.phase == Phase::Resources
                    && after.current_players.first().copied() == Some(pid)
                {
                    apply_move(&mut after, Move::Pass, pid);
                    moves.push(Move::Pass);
                }
                if moves.is_empty() {
                    moves.push(Move::Pass);
                }
                let first_move = moves[0].clone();
                let dv = eval_position(&after, pid, &vt_bot.weights) as f32 - base_vt;
                let cf = encode_candidate_move(g, pid, &first_move, dv);
                out.push(MacroAction {
                    first_move,
                    moves,
                    after_state: after,
                    cand_features: cf,
                });
            };

            push_plan(&[], g);
            if g.map_id == MapId::India {
                for mv in legal {
                    if matches!(mv, Move::BuyResource { .. }) {
                        let mut s = g.clone();
                        apply_move(&mut s, mv.clone(), pid);
                        push_plan(&[mv], &s);
                    }
                }
                return out;
            }
            // Greedy fuel buying stopping points 1..10
            let mut sim = g.clone();
            let mut chain: Vec<Move> = Vec::new();
            for _ in 0..10 {
                if sim.phase != Phase::Resources
                    || sim.current_players.first().copied() != Some(pid)
                {
                    break;
                }
                let best_buy = vt_bot
                    .rank_candidates(&sim, pid)
                    .into_iter()
                    .find(|(m, _)| matches!(m, Move::BuyResource { .. }))
                    .map(|(m, _)| m);
                let Some(bmv) = best_buy else {
                    break;
                };
                chain.push(bmv.clone());
                apply_move(&mut sim, bmv, pid);
                push_plan(&chain, &sim);
            }
            // Exact "fire-all-plants-this-round" bundle: greedily buy cheapest cubes that strictly
            // increase `calculate_max_cities_powered` for all owned plants (zero excess tank hoarding —
            // critical in final rounds like Hearty-castle-6328-3 R12!)
            {
                let mut sim = g.clone();
                let mut chain2: Vec<Move> = Vec::new();
                for _ in 0..10 {
                    if sim.phase != Phase::Resources
                        || sim.current_players.first().copied() != Some(pid)
                    {
                        break;
                    }
                    let cur_cap_pow = {
                        let mut tmp = sim.players[pid as usize].clone();
                        tmp.cities_count = 25;
                        crate::step::calculate_max_cities_powered(&sim, &tmp)
                    };
                    let buys: Vec<Move> = available_moves(&sim, pid)
                        .into_iter()
                        .filter(|m| matches!(m, Move::BuyResource { .. }))
                        .collect();
                    if buys.is_empty() {
                        break;
                    }
                    let marginal = crate::features::compute_marginal_fuel_costs(
                        &sim,
                        &sim.players[pid as usize],
                    );
                    let mut need = [0u8; 4];
                    for &pp in &sim.players[pid as usize].power_plants {
                        if sim.is_uranium_mine(pp)
                            || sim.players[pid as usize]
                                .permit_plants
                                .contains(&pp.number_x10)
                        {
                            continue;
                        }
                        match pp.plant_type {
                            crate::static_data::PlantType::Coal => {
                                need[0] = need[0].saturating_add(pp.cost)
                            }
                            crate::static_data::PlantType::Oil => {
                                need[1] = need[1].saturating_add(pp.cost)
                            }
                            crate::static_data::PlantType::Garbage => {
                                need[2] = need[2].saturating_add(pp.cost)
                            }
                            crate::static_data::PlantType::Uranium => {
                                need[3] = need[3].saturating_add(pp.cost)
                            }
                            crate::static_data::PlantType::Hybrid => {
                                if marginal[0][0] <= marginal[1][0] {
                                    need[0] = need[0].saturating_add(pp.cost);
                                } else {
                                    need[1] = need[1].saturating_add(pp.cost);
                                }
                            }
                            crate::static_data::PlantType::GarbageOilHybrid => {
                                if marginal[2][0] <= marginal[1][0] {
                                    need[2] = need[2].saturating_add(pp.cost);
                                } else {
                                    need[1] = need[1].saturating_add(pp.cost);
                                }
                            }
                            _ => {}
                        }
                    }
                    let pl = &sim.players[pid as usize];
                    let held = [pl.coal_left, pl.oil_left, pl.garbage_left, pl.uranium_left];
                    let mut best_buy: Option<(f32, Move)> = None;
                    for bmv in buys {
                        if let Move::BuyResource { resource, .. } = bmv {
                            let r = resource as usize;
                            if held[r] >= need[r] {
                                continue;
                            }
                            let mut s2 = sim.clone();
                            apply_move(&mut s2, bmv.clone(), pid);
                            let next_pow = {
                                let mut tmp = s2.players[pid as usize].clone();
                                tmp.cities_count = 25;
                                crate::step::calculate_max_cities_powered(&s2, &tmp)
                            };
                            let price = marginal[r][0];
                            let score = if next_pow > cur_cap_pow {
                                100.0 - price
                            } else {
                                40.0 - price
                            };
                            if best_buy.as_ref().map(|(sc, _)| score > *sc).unwrap_or(true) {
                                best_buy = Some((score, bmv));
                            }
                        }
                    }
                    let Some((_, bmv)) = best_buy else {
                        break;
                    };
                    chain2.push(bmv.clone());
                    apply_move(&mut sim, bmv, pid);
                    push_plan(&chain2, &sim);
                }
            }

            // Also 1-cube buy of each distinct legal resource
            for mv in legal {
                if matches!(mv, Move::BuyResource { .. }) {
                    let mut s = g.clone();
                    apply_move(&mut s, mv.clone(), pid);
                    push_plan(&[mv], &s);
                }
            }
            out
        }

        Phase::Auction => {
            let mut cands: Vec<Move> = Vec::with_capacity(max_actions);
            if let Some(chosen) = g.chosen_power_plant {
                let bids: Vec<u16> = legal
                    .iter()
                    .filter_map(|m| match m {
                        Move::Bid(b) => Some(*b),
                        _ => None,
                    })
                    .collect();
                let has_pass = legal.iter().any(|m| matches!(m, Move::Pass));
                if has_pass {
                    cands.push(Move::Pass);
                }
                if !bids.is_empty() {
                    let min_b = bids[0];
                    let max_b = *bids.last().unwrap();
                    if g.options.fast_bid {
                        let fair =
                            (vt_bot.max_willing_bid(g, pid, chosen) as u16).clamp(min_b, max_b);
                        let mut levels = vec![
                            min_b,
                            (min_b + 3).min(max_b),
                            (min_b + 8).min(max_b),
                            fair,
                            fair.saturating_add(5).min(max_b),
                            fair.saturating_sub(4).max(min_b),
                        ];
                        levels.sort();
                        levels.dedup();
                        for b in levels {
                            cands.push(Move::Bid(b));
                        }
                    } else {
                        cands.push(Move::Bid(min_b));
                    }
                }
            } else {
                // ChoosePowerPlant / Pass / DiscardPowerPlant / DiscardResources
                for mv in legal.into_iter().take(max_actions) {
                    cands.push(mv);
                }
            }

            cands
                .into_iter()
                .take(max_actions)
                .map(|mv| {
                    let mut after = g.clone();
                    apply_move(&mut after, mv.clone(), pid);
                    // In open-outcry (`fastBid=false`) active auctions, resolve `Bid(b)` assuming
                    // opponents pass so MCTS immediately sees the EXACT `-b` cash cost + downstream
                    // Resources/Building/Bureaucracy (prevents shallow-tree $42/$91 price-driving traps!).
                    if !g.options.fast_bid
                        && matches!(mv, Move::Bid(_))
                        && g.chosen_power_plant.is_some()
                    {
                        let mut guard = 0usize;
                        while after.phase == Phase::Auction
                            && after.chosen_power_plant.is_some()
                            && guard < 8
                        {
                            let cp = after.current_players[0];
                            if cp == pid {
                                break;
                            }
                            apply_move(&mut after, Move::Pass, cp);
                            guard += 1;
                        }
                        // If winning forced a DiscardPowerPlant / DiscardResources for `pid`, pick best discard!
                        let mut dummy_rng = 7u64;
                        while after.phase == Phase::Auction
                            && after.current_players.first().copied() == Some(pid)
                            && available_moves(&after, pid).iter().any(|m| {
                                matches!(
                                    m,
                                    Move::DiscardPowerPlant { .. } | Move::DiscardResources(_)
                                )
                            })
                            && guard < 16
                        {
                            let dmv = vt_bot.choose_move(&after, pid, &mut dummy_rng);
                            apply_move(&mut after, dmv, pid);
                            guard += 1;
                        }
                    }
                    let dv = eval_position(&after, pid, &vt_bot.weights) as f32 - base_vt;
                    let cf = encode_candidate_move(g, pid, &mv, dv);
                    MacroAction {
                        first_move: mv.clone(),
                        moves: vec![mv],
                        after_state: after,
                        cand_features: cf,
                    }
                })
                .collect()
        }

        _ => Vec::new(),
    }
}

struct MctsNode {
    state: GameState,
    actor: u8,
    visits: u32,
    value_sum: [f64; MAX_PLAYERS],
    expanded: bool,
    actions: Vec<MacroAction>,
    priors: Vec<f32>,
    children: Vec<Option<usize>>,
}

impl MctsNode {
    fn new(state: GameState) -> Self {
        let actor = state.current_players.first().copied().unwrap_or(0);
        Self {
            state,
            actor,
            visits: 0,
            value_sum: [0.0; MAX_PLAYERS],
            expanded: false,
            actions: Vec::new(),
            priors: Vec::new(),
            children: Vec::new(),
        }
    }
}

fn terminal_values(g: &GameState) -> [f64; MAX_PLAYERS] {
    let mut out = [0.0; MAX_PLAYERS];
    let n = g.num_players();
    let mut best = (0u8, i32::MIN, 0u8);
    for p in &g.players {
        let k = (p.cities_powered, p.money, p.cities_count);
        if k > best {
            best = k;
        }
    }
    let winners = g
        .players
        .iter()
        .filter(|p| (p.cities_powered, p.money, p.cities_count) == best)
        .count()
        .max(1) as f64;
    for i in 0..n {
        let p = &g.players[i];
        let k = (p.cities_powered, p.money, p.cities_count);
        let win_share = if k == best { 1.0 / winners } else { 0.0 };
        let tie_shape = (p.cities_powered as f64) * 0.002 + (p.money as f64) * 0.00005;
        out[i] = win_share + tie_shape;
    }
    out
}

/// Evaluate all `N` seats in `[0..1]` win-probability scale using `PGNetV3` + optional ValueTable blend!
fn evaluate_leaf_v3(
    g: &GameState,
    net: &PGNetV3,
    vt_blend: f64,
    vt_weights: &ValueWeights,
) -> ([f64; MAX_PLAYERS], Option<crate::nn_v3::StateEmbedding>) {
    if g.phase == Phase::GameEnd {
        return (terminal_values(g), None);
    }
    // Exact terminal evaluation once the final Building phase has ended into final Bureaucracy!
    if g.phase == Phase::Bureaucracy
        && g.players
            .iter()
            .any(|p| p.cities_count >= g.cities_to_end_game)
    {
        let n = g.num_players();
        let mut keys = [(0u8, i32::MIN, 0u8); MAX_PLAYERS];
        let mut best = (0u8, i32::MIN, 0u8);
        for i in 0..n {
            let p = &g.players[i];
            let pow = if !p.passed {
                let mut tmp = p.clone();
                tmp.power_plants
                    .retain(|pp| p.power_plants_not_used.contains(&pp.number_x10));
                tmp.cities_count = 25;
                p.cities_powered
                    .saturating_add(crate::step::calculate_max_cities_powered(g, &tmp))
                    .min(p.cities_count)
            } else {
                p.cities_powered.min(p.cities_count)
            };
            keys[i] = (pow, p.money, p.cities_count);
            if keys[i] > best {
                best = keys[i];
            }
        }
        let winners = (0..n).filter(|&i| keys[i] == best).count().max(1) as f64;
        let mut out = [0.0; MAX_PLAYERS];
        for i in 0..n {
            let ws = if keys[i] == best { 1.0 / winners } else { 0.0 };
            out[i] = ws + (keys[i].0 as f64) * 0.002 + (keys[i].1 as f64) * 0.00005;
        }
        return (out, None);
    }
    let sf = extract_state_features(g);
    let n = g.num_players();
    let actor = g.current_players.first().copied().unwrap_or(0) as usize;
    let mut actor_emb = None;

    let mut nn_wp = [0.0f64; MAX_PLAYERS];
    let mut wp_sum = 0.0;
    for pid in 0..n {
        let enc = extract_set_encoding(g, &sf, pid);
        let emb = net.evaluate_set(&enc);
        nn_wp[pid] = emb.value.win_prob as f64;
        wp_sum += nn_wp[pid];
        if pid == actor {
            actor_emb = Some(emb);
        }
    }
    if wp_sum > 1e-6 {
        for pid in 0..n {
            nn_wp[pid] /= wp_sum;
        }
    }

    if vt_blend > 0.0 {
        let mut vt_raw = [0.0f64; MAX_PLAYERS];
        let mut max_vt = f64::NEG_INFINITY;
        for pid in 0..n {
            vt_raw[pid] = eval_player(g, pid, vt_weights);
            if vt_raw[pid] > max_vt {
                max_vt = vt_raw[pid];
            }
        }
        let mut vt_sum = 0.0;
        for pid in 0..n {
            vt_raw[pid] = ((vt_raw[pid] - max_vt) / 28.0).exp();
            vt_sum += vt_raw[pid];
        }
        for pid in 0..n {
            let vt_p = vt_raw[pid] / vt_sum.max(1e-9);
            nn_wp[pid] = (1.0 - vt_blend) * nn_wp[pid] + vt_blend * vt_p;
        }
    }

    (nn_wp, actor_emb)
}

fn softmax_f32(logits: &[f32]) -> Vec<f32> {
    if logits.is_empty() {
        return Vec::new();
    }
    let m = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut exps: Vec<f32> = logits.iter().map(|&x| (x - m).exp()).collect();
    let s: f32 = exps.iter().sum::<f32>().max(1e-9);
    for e in &mut exps {
        *e /= s;
    }
    exps
}

/// Determinized Max^n PUCT MCTS Bot powered by `PGNetV3`!
#[derive(Clone)]
pub struct MctsBot {
    pub label: String,
    pub net: Arc<PGNetV3>,
    pub vt_bot: ValueTableBot,
    pub determinizations: usize,
    pub sims_per_det: usize,
    pub c_puct: f64,
    pub vt_blend: f64,
    pub max_actions: usize,
}

impl MctsBot {
    pub fn new(
        label: impl Into<String>,
        net: Arc<PGNetV3>,
        determinizations: usize,
        sims_per_det: usize,
    ) -> Self {
        Self {
            label: label.into(),
            net,
            vt_bot: ValueTableBot::default(),
            determinizations: determinizations.max(1),
            sims_per_det: sims_per_det.max(4),
            c_puct: 1.35,
            vt_blend: 0.15,
            max_actions: 10,
        }
    }

    /// Run Determinized Max^n PUCT MCTS and return `(MacroAction, visit_prob, q_value)` ordered best-first!
    pub fn search_root(
        &self,
        g: &GameState,
        player_id: u8,
        rng: &mut u64,
    ) -> Vec<(MacroAction, f32, f64)> {
        let root_actions = generate_macro_actions(g, player_id, &self.vt_bot, self.max_actions);
        if root_actions.len() <= 1 {
            return root_actions.into_iter().map(|a| (a, 1.0, 0.5)).collect();
        }

        let k = root_actions.len();
        let mut total_visits = vec![0u32; k];
        let mut total_q = vec![0.0f64; k];
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(2500);

        for det_i in 0..self.determinizations {
            if det_i > 0 && std::time::Instant::now() >= deadline {
                break;
            }
            let world = determinize(g, player_id, rng);
            let mut arena: Vec<MctsNode> = Vec::with_capacity(self.sims_per_det + 2);
            arena.push(MctsNode::new(world));

            // Expand root node with the exact `root_actions` (re-keyed onto `world`'s deck!)
            let (root_vals, root_emb) = evaluate_leaf_v3(
                &arena[0].state,
                &self.net,
                self.vt_blend,
                &self.vt_bot.weights,
            );
            let root_logits: Vec<f32> = if let Some(ref emb) = root_emb {
                root_actions
                    .iter()
                    .map(|a| self.net.score_candidate(emb, &a.cand_features))
                    .collect()
            } else {
                vec![0.0; k]
            };
            let world_deck = arena[0].state.power_plants_deck.clone();
            let det_actions: Vec<MacroAction> = root_actions
                .iter()
                .map(|a| {
                    let mut st = a.after_state.clone();
                    st.power_plants_deck = world_deck.clone();
                    MacroAction {
                        first_move: a.first_move.clone(),
                        moves: a.moves.clone(),
                        after_state: st,
                        cand_features: a.cand_features,
                    }
                })
                .collect();
            arena[0].expanded = true;
            arena[0].actions = det_actions;
            arena[0].priors = softmax_f32(&root_logits);
            arena[0].children = vec![None; k];
            arena[0].visits = 1;
            arena[0].value_sum = root_vals;

            // Run `sims_per_det` PUCT simulations (guarded by 2.5s hard wall-clock budget)
            for sim_i in 0..self.sims_per_det {
                if sim_i >= 8 && (sim_i & 3) == 0 && std::time::Instant::now() >= deadline {
                    break;
                }
                let mut path: Vec<usize> = vec![0];
                let mut cur = 0usize;

                // Selection
                loop {
                    let node = &arena[cur];
                    if !node.expanded
                        || node.actions.is_empty()
                        || node.state.phase == Phase::GameEnd
                    {
                        break;
                    }
                    let actor = node.actor as usize;
                    let sqrt_n = (node.visits as f64).sqrt();
                    let parent_q = if node.visits > 0 {
                        node.value_sum[actor] / (node.visits as f64)
                    } else {
                        0.25
                    };

                    let mut best_i = 0usize;
                    let mut best_score = f64::NEG_INFINITY;
                    for i in 0..node.actions.len() {
                        let (q, nv) = if let Some(cid) = node.children[i] {
                            let ch = &arena[cid];
                            if ch.visits > 0 {
                                (ch.value_sum[actor] / (ch.visits as f64), ch.visits as f64)
                            } else {
                                (parent_q, 0.0)
                            }
                        } else {
                            (parent_q, 0.0)
                        };
                        let u = self.c_puct * (node.priors[i] as f64) * sqrt_n / (1.0 + nv);
                        let sc = q + u;
                        if sc > best_score {
                            best_score = sc;
                            best_i = i;
                        }
                    }

                    if let Some(cid) = arena[cur].children[best_i] {
                        cur = cid;
                        path.push(cur);
                    } else {
                        let child_state = arena[cur].actions[best_i].after_state.clone();
                        let new_id = arena.len();
                        arena.push(MctsNode::new(child_state));
                        arena[cur].children[best_i] = Some(new_id);
                        cur = new_id;
                        path.push(cur);
                        break;
                    }
                }

                // Expansion & Evaluation
                let leaf_vals = if arena[cur].state.phase == Phase::GameEnd {
                    terminal_values(&arena[cur].state)
                } else {
                    let (vals, emb) = evaluate_leaf_v3(
                        &arena[cur].state,
                        &self.net,
                        self.vt_blend,
                        &self.vt_bot.weights,
                    );
                    if !arena[cur].expanded {
                        let acts = generate_macro_actions(
                            &arena[cur].state,
                            arena[cur].actor,
                            &self.vt_bot,
                            self.max_actions,
                        );
                        let logits: Vec<f32> = if let Some(ref e) = emb {
                            acts.iter()
                                .map(|a| self.net.score_candidate(e, &a.cand_features))
                                .collect()
                        } else {
                            vec![0.0; acts.len()]
                        };
                        let len = acts.len();
                        arena[cur].expanded = true;
                        arena[cur].actions = acts;
                        arena[cur].priors = softmax_f32(&logits);
                        arena[cur].children = vec![None; len];
                    }
                    vals
                };

                // Backpropagation (Max^n vector backup!)
                let n = arena[0].state.num_players();
                for &nid in &path {
                    arena[nid].visits += 1;
                    for p in 0..n {
                        arena[nid].value_sum[p] += leaf_vals[p];
                    }
                }
            }

            // Accumulate root statistics across determinizations
            for i in 0..k {
                if let Some(cid) = arena[0].children[i] {
                    total_visits[i] += arena[cid].visits;
                    total_q[i] += arena[cid].value_sum[player_id as usize];
                }
            }
        }

        let sum_v = (total_visits.iter().sum::<u32>()).max(1) as f32;
        let mut results: Vec<(MacroAction, f32, f64)> = root_actions
            .into_iter()
            .enumerate()
            .map(|(i, a)| {
                let v = total_visits[i];
                let q = if v > 0 { total_q[i] / (v as f64) } else { 0.0 };
                (a, (v as f32) / sum_v, q)
            })
            .collect();

        results.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
        });
        results
    }
}

/// Exact final-round Building solver: once ANY player has already triggered `GameEnd`
/// (`cities_count >= cities_to_end_game`), no future auctions or fuel buys exist — so maximizing
/// `(final_powered_cities, remaining_money)` reduces to building cheapest cities up to our exact
/// currently-fueled powerable capacity (never passing with spare cash while under-built, and never
/// wasting tiebreak cash beyond powerable capacity!).
fn exact_triggered_endgame_build(g: &GameState, player_id: u8) -> Option<Move> {
    if g.phase != Phase::Building {
        return None;
    }
    if !g
        .players
        .iter()
        .any(|p| p.cities_count >= g.cities_to_end_game)
    {
        return None;
    }
    let legal = available_moves(g, player_id);
    let cur_pow = crate::step::calculate_max_cities_powered(g, &g.players[player_id as usize]);
    let mut best_build: Option<(u16, u8, Move)> = None;
    for mv in &legal {
        if let Move::Build { city_id, price, .. } = *mv {
            let mut sim = g.clone();
            apply_move(&mut sim, mv.clone(), player_id);
            let next_pow =
                crate::step::calculate_max_cities_powered(&sim, &sim.players[player_id as usize]);
            if next_pow > cur_pow {
                let key = (price, city_id);
                if best_build
                    .as_ref()
                    .map(|(p, c, _)| key < (*p, *c))
                    .unwrap_or(true)
                {
                    best_build = Some((price, city_id, mv.clone()));
                }
            }
        }
    }
    if let Some((_, _, mv)) = best_build {
        Some(mv)
    } else if legal.iter().any(|m| matches!(m, Move::Pass)) {
        Some(Move::Pass)
    } else {
        legal.into_iter().next()
    }
}

impl Bot for MctsBot {
    fn name(&self) -> &str {
        &self.label
    }

    fn choose_move(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Move {
        if let Some(mv) = exact_triggered_endgame_build(g, player_id) {
            return mv;
        }
        let ranked = self.search_root(g, player_id, rng);
        ranked
            .first()
            .map(|(a, _, _)| a.first_move.clone())
            .unwrap_or(Move::Pass)
    }

    fn choose_turn(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Option<Vec<Move>> {
        // In Resources, Building (when not triggered-endgame), and Bureaucracy, ONE MCTS root search
        // already evaluates complete macro-turns — return the winning turn sequence directly (~12x faster!).
        if !matches!(
            g.phase,
            Phase::Resources | Phase::Building | Phase::Bureaucracy
        ) {
            return None;
        }
        if g.phase == Phase::Building
            && g.players.iter().any(|p| p.cities_count >= g.cities_to_end_game)
        {
            return None;
        }
        let ranked = self.search_root(g, player_id, rng);
        ranked.into_iter().next().map(|(a, _, _)| a.moves)
    }
}

/// Fast Policy-Only Bot using `PGNetV3`'s Candidate Policy Head (0 search simulations, ~0.3 ms/move!).
#[derive(Clone)]
pub struct PolicyV3Bot {
    pub label: String,
    pub net: Arc<PGNetV3>,
    pub vt_bot: ValueTableBot,
}

impl PolicyV3Bot {
    pub fn new(label: impl Into<String>, net: Arc<PGNetV3>) -> Self {
        Self {
            label: label.into(),
            net,
            vt_bot: ValueTableBot::default(),
        }
    }
}

/// Evaluate open-outcry (`fastBid=false`) `Bid(min_bid)` vs `Pass` by comparing
/// winning `chosen` at `min_bid` against passing using `PGNetV3`'s calibrated Value Head + ValueTable anchor.
fn should_bid_open_outcry(
    g: &GameState,
    player_id: u8,
    chosen: crate::types::Plant,
    min_bid: u16,
    net: &PGNetV3,
    vt_bot: &ValueTableBot,
) -> bool {
    let me = player_id as usize;
    // Build hypothetical post-win state (paying `min_bid` and discarding weakest excess plant if at limit)
    let mut after_win = g.clone();
    after_win.players[me].money -= min_bid as i32;
    after_win.players[me].power_plants.push(chosen);
    if after_win.map_id == MapId::ParisCustom && after_win.step >= 2 {
        after_win.players[me].permit_plants.push(chosen.number_x10);
    }
    after_win.players[me].recompute_capacities(after_win.map_id);
    after_win.chosen_power_plant = None;
    after_win.current_bid = None;
    after_win.players[me].skip_auction = true;

    let held = after_win.players[me].non_mine_plant_count(after_win.map_id);
    let limit = if after_win.num_players() == 2 { 4 } else { 3 };
    if held > limit {
        let last_idx = after_win.players[me].power_plants.len() - 1;
        let mut best_state = None;
        let mut best_v = f64::NEG_INFINITY;
        for i in 0..last_idx {
            if after_win.is_uranium_mine(after_win.players[me].power_plants[i]) {
                continue;
            }
            let mut s2 = after_win.clone();
            s2.players[me].power_plants.remove(i);
            s2.players[me].recompute_capacities(s2.map_id);
            s2.players[me].coal_left = s2.players[me]
                .coal_left
                .min(s2.players[me].coal_capacity + s2.players[me].hybrid_capacity);
            s2.players[me].oil_left = s2.players[me].oil_left.min(
                s2.players[me].oil_capacity
                    + s2.players[me].hybrid_capacity
                    + s2.players[me].garbage_oil_hybrid_capacity,
            );
            s2.players[me].garbage_left = s2.players[me]
                .garbage_left
                .min(s2.players[me].garbage_capacity + s2.players[me].garbage_oil_hybrid_capacity);
            s2.players[me].uranium_left = s2.players[me]
                .uranium_left
                .min(s2.players[me].uranium_capacity);
            let v = eval_player(&s2, me, &vt_bot.weights);
            if v > best_v {
                best_v = v;
                best_state = Some(s2);
            }
        }
        if let Some(s2) = best_state {
            after_win = s2;
        }
    }

    let mut after_pass = g.clone();
    apply_move(&mut after_pass, Move::Pass, player_id);

    let ev = NeuralV3Evaluator::new(net.clone(), 0.20);
    ev.eval_relative(&after_win, player_id) >= ev.eval_relative(&after_pass, player_id)
}

impl Bot for PolicyV3Bot {
    fn name(&self) -> &str {
        &self.label
    }

    fn choose_move(&self, g: &GameState, player_id: u8, _rng: &mut u64) -> Move {
        if let Some(mv) = exact_triggered_endgame_build(g, player_id) {
            return mv;
        }
        // In open-outcry (`fastBid=false`) active auctions, evaluate winning at `min_bid` vs passing
        // with PGNetV3's Value Head so 0-search policy doesn't overbid `$1` at a time up to full cash!
        if g.phase == Phase::Auction && !g.options.fast_bid {
            if let Some(chosen) = g.chosen_power_plant {
                let legal = available_moves(g, player_id);
                let has_pass = legal.iter().any(|m| matches!(m, Move::Pass));
                let min_bid = legal.iter().find_map(|m| match m {
                    Move::Bid(b) => Some(*b),
                    _ => None,
                });
                if let (true, Some(mb)) = (has_pass, min_bid) {
                    return if should_bid_open_outcry(
                        g,
                        player_id,
                        chosen,
                        mb,
                        &self.net,
                        &self.vt_bot,
                    ) {
                        Move::Bid(mb)
                    } else {
                        Move::Pass
                    };
                }
            }
        }

        let acts = generate_macro_actions(g, player_id, &self.vt_bot, 10);
        if acts.is_empty() {
            return Move::Pass;
        }
        if acts.len() == 1 {
            return acts[0].first_move.clone();
        }
        let sf = extract_state_features(g);
        let enc = extract_set_encoding(g, &sf, player_id as usize);
        let emb = self.net.evaluate_set(&enc);
        acts.into_iter()
            .max_by(|a, b| {
                let sa = self.net.score_candidate(&emb, &a.cand_features);
                let sb = self.net.score_candidate(&emb, &b.cand_features);
                sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|a| a.first_move)
            .unwrap_or(Move::Pass)
    }
}
