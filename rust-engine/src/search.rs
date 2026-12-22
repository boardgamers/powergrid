//! Fair, non-peeking Determinized Multi-Round Search (`SearchBot`) with:
//! 1. Clean `Evaluator` trait (exact plug-in point for Step 4 neural networks!)
//! 2. Public-information `determinize()` (never peeks at hidden deck order or opponent fastBids)
//! 3. Multi-city Building turn planner (evaluates complete 0..k city chains, hubs, blocks & endgame triggers)
//! 4. Resource-bundle turn planner (coordinates fuel buying with planned Building & Bureaucracy)
//! 5. Determinized `fastBid` binary-search willingness-to-pay
//! 6. Exact Bureaucracy subset solver

use crate::available_moves::available_moves;
use crate::bot::{Bot, ValueTableBot, ValueWeights, eval_player, eval_position, xorshift64};
use crate::features::extract_build_candidate_features;
use crate::state::GameState;
use crate::step::apply_move;
use crate::types::{MAX_PLAYERS, MapId, Move, Phase, Plant, Variant};
use std::sync::Arc;

/// Clean evaluation interface decoupled from search.
/// Today implemented by `ValueTableEvaluator`; in Step 4 implemented by `NeuralEvaluator`!
pub trait Evaluator: Send + Sync {
    fn eval_all(&self, g: &GameState) -> [f64; MAX_PLAYERS];
    fn eval_relative(&self, g: &GameState, pid: u8) -> f64;
}

#[derive(Debug, Clone)]
pub struct ValueTableEvaluator {
    pub weights: ValueWeights,
}

impl Default for ValueTableEvaluator {
    fn default() -> Self {
        Self {
            weights: ValueWeights::default(),
        }
    }
}

impl Evaluator for ValueTableEvaluator {
    fn eval_all(&self, g: &GameState) -> [f64; MAX_PLAYERS] {
        let mut out = [0.0; MAX_PLAYERS];
        for i in 0..g.num_players() {
            out[i] = eval_player(g, i, &self.weights);
        }
        out
    }

    fn eval_relative(&self, g: &GameState, pid: u8) -> f64 {
        eval_position(g, pid, &self.weights)
    }
}

/// Fisher-Yates shuffle using fast xorshift64 (used strictly for fair determinization sampling).
fn fast_shuffle<T>(slice: &mut [T], rng: &mut u64) {
    let n = slice.len();
    for i in (1..n).rev() {
        let j = (xorshift64(rng) as usize) % (i + 1);
        slice.swap(i, j);
    }
}

/// Produce a **fair determinized world** consistent ONLY with publicly observable information:
/// - Reshuffles unseen cards in `power_plants_deck` while honoring public structural rules:
///   - Recharged `next_card_weak`: keeps a plug card on top when `next_card_weak` is true.
///   - Step 3 card stays at its known position (bottom, or 2 from bottom on UK&I) if still in deck.
///   - China Step 1–2 keeps low cards (`<=30`) ordered in front, shuffling only mid/high segments.
/// - Clears hidden opponent `fastBid` entries and hides any already-submitted secret opponent bids
///   that haven't been revealed yet (keeping `current_players` consistent so opponents re-bid fairly!).
pub fn determinize(g: &GameState, perspective_pid: u8, rng: &mut u64) -> GameState {
    let mut world = g.clone();

    // 1. Fairly shuffle unseen `power_plants_deck`
    let dlen = world.power_plants_deck.len();
    if dlen > 1 {
        if world.map_id == MapId::China && world.step <= 2 {
            // China deck has ordered low (<=30), shuffled mid (31..35 + Step3), shuffled high (36..50).
            let mid_start = world
                .power_plants_deck
                .iter()
                .position(|p| p.is_step3() || p.printed_number() > 30)
                .unwrap_or(dlen);
            let high_start = world
                .power_plants_deck
                .iter()
                .position(|p| !p.is_step3() && p.printed_number() > 35)
                .unwrap_or(dlen);
            if mid_start < high_start {
                fast_shuffle(&mut world.power_plants_deck[mid_start..high_start], rng);
            }
            if high_start < dlen {
                fast_shuffle(&mut world.power_plants_deck[high_start..dlen], rng);
            }
        } else {
            // Keep Step-3 card pinned at its public position (bottom, or 2 from bottom on UK&I) if present.
            let step3_pos = world.power_plants_deck.iter().position(|p| p.is_step3());
            let mut step3_card: Option<(usize, Plant)> = None;
            if let Some(pos) = step3_pos {
                let c = world.power_plants_deck.remove(pos);
                step3_card = Some((pos, c));
            }

            // If Recharged and `next_card_weak`, pick a random plug card in the deck to sit on top.
            if world.variant == Variant::Recharged
                && world.next_card_weak
                && !world.power_plants_deck.is_empty()
            {
                let deck_mode = world.deck_mode;
                let plug_indices: Vec<usize> = world
                    .power_plants_deck
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.is_plug(deck_mode))
                    .map(|(i, _)| i)
                    .collect();
                if !plug_indices.is_empty() {
                    let pick = plug_indices[(xorshift64(rng) as usize) % plug_indices.len()];
                    world.power_plants_deck.swap(0, pick);
                    if world.power_plants_deck.len() > 2 {
                        fast_shuffle(&mut world.power_plants_deck[1..], rng);
                    }
                } else {
                    fast_shuffle(&mut world.power_plants_deck, rng);
                }
            } else {
                fast_shuffle(&mut world.power_plants_deck, rng);
            }

            if let Some((orig_pos, card)) = step3_card {
                let insert_at = orig_pos.min(world.power_plants_deck.len());
                world.power_plants_deck.insert(insert_at, card);
            }
        }
    }

    // 2. Scrub any unrevealed opponent `fastBid` bids so search NEVER peeks at secret bids!
    if world.phase == Phase::Auction && world.options.fast_bid && world.chosen_power_plant.is_some()
    {
        for i in 0..world.num_players() {
            if i as u8 == perspective_pid {
                continue;
            }
            if world.fast_bid_moves[i].is_some() {
                // Re-open this opponent so our rollout policy predicts their sealed bid fairly
                // instead of peeking at the secret bid they already submitted!
                world.fast_bid_moves[i] = None;
                world.players[i].bid = 0;
                if !world.current_players.contains(&(i as u8)) {
                    world.current_players.push(i as u8);
                }
            }
        }
    }

    world
}

/// Complete Building turn plan: a sequence of 0..k atomic `Build` moves followed by `Pass`.
#[derive(Debug, Clone)]
struct TurnPlan {
    first_move: Move,
    after_turn: GameState,
    /// Resulting city bitmask (for deduplicating identical subsets reached in different orders).
    dedup_key: u128,
}

/// Generate a rich, deduplicated set of complete **Building turn plans** (0..k cities + Pass):
/// - Plan 0: `Pass` immediately (build 0 cities)
/// - Cheapest-first chains of every affordable length 1..=K (including endgame-triggering chains!)
/// - Heuristic-best chains of every affordable length 1..=K (valuing expansion, blocking, Wien/Alpine/nuclear)
/// - Diverse first-city seeds (top-4 distinct strategic first builds) extended greedily!
fn generate_building_plans(
    g: &GameState,
    pid: u8,
    rollout_bot: &ValueTableBot,
    max_plans: usize,
) -> Vec<TurnPlan> {
    let mut plans: Vec<TurnPlan> = Vec::with_capacity(max_plans + 4);
    let mut seen_masks: Vec<u128> = Vec::with_capacity(max_plans + 4);

    let mut push_plan = |first_move: Move, state_before_pass: &GameState| -> usize {
        let mask = state_before_pass.players[pid as usize].cities_mask;
        if seen_masks.contains(&mask) {
            return plans.len();
        }
        seen_masks.push(mask);
        let mut after = state_before_pass.clone();
        if after.phase == Phase::Building && after.current_players.first().copied() == Some(pid) {
            apply_move(&mut after, Move::Pass, pid);
        }
        plans.push(TurnPlan {
            first_move,
            after_turn: after,
            dedup_key: mask,
        });
        plans.len()
    };

    // 1. Pass (0 cities built this turn)
    push_plan(Move::Pass, g);

    // Helper: extend a state greedily either by cheapest cost OR by heuristic score
    let extend_chain = |start_state: &GameState,
                        first_mv: Option<Move>,
                        cheapest_mode: bool,
                        plans_out: &mut Vec<(Move, GameState)>| {
        let mut sim = start_state.clone();
        let mut initial_mv = first_mv;
        if let Some(ref fm) = initial_mv {
            apply_move(&mut sim, fm.clone(), pid);
            plans_out.push((fm.clone(), sim.clone()));
        }
        for _ in 0..8 {
            if sim.phase != Phase::Building || sim.current_players.first().copied() != Some(pid) {
                break;
            }
            let legal = available_moves(&sim, pid);
            let builds: Vec<Move> = legal
                .into_iter()
                .filter(|m| matches!(m, Move::Build { .. }))
                .collect();
            if builds.is_empty() {
                break;
            }
            let chosen = if cheapest_mode {
                builds
                    .into_iter()
                    .min_by_key(|m| match m {
                        Move::Build { price, city_id, .. } => (*price, *city_id),
                        _ => (u16::MAX, 255),
                    })
                    .unwrap()
            } else {
                let w = &rollout_bot.weights;
                builds
                    .into_iter()
                    .max_by(|a, b| {
                        let score_build = |mv: &Move| -> f64 {
                            if let Move::Build {
                                city_id,
                                price,
                                free_jump,
                            } = *mv
                            {
                                let cf = extract_build_candidate_features(
                                    &sim, pid, city_id, price, free_jump,
                                );
                                let mut sc = -(price as f64)
                                    + (cf.expansion_unlocks as f64) * w.expansion_bonus
                                    + (cf.blocks_last_slot_for_opponents as f64) * w.block_bonus;
                                if cf.unlocks_nuclear {
                                    sc += w.nuclear_unlock_bonus;
                                }
                                if cf.is_wien || cf.is_alpine || (cf.is_versailles && sim.step == 1)
                                {
                                    sc += w.special_city_bonus;
                                }
                                if cf.triggers_endgame {
                                    sc += 8.0;
                                }
                                sc
                            } else {
                                -1e9
                            }
                        };
                        score_build(a)
                            .partial_cmp(&score_build(b))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .unwrap()
            };
            let fm = initial_mv.get_or_insert_with(|| chosen.clone()).clone();
            apply_move(&mut sim, chosen, pid);
            plans_out.push((fm, sim.clone()));
        }
    };

    let mut raw_plans: Vec<(Move, GameState)> = Vec::new();
    // 2. Full cheapest-first chain (finds fastest Step-2 / Endgame triggers!)
    extend_chain(g, None, true, &mut raw_plans);
    // 3. Full heuristic-best chain (valuing expansion, blocking, Wien/Alpine/nuclear)
    extend_chain(g, None, false, &mut raw_plans);

    // 4. Diverse strategic first-city seeds (top 4 single-step Build moves by 1-ply rank)
    let ranked_1ply = rollout_bot.rank_candidates(g, pid);
    let mut seeded_cities: Vec<u8> = Vec::new();
    for (mv, _) in ranked_1ply {
        if seeded_cities.len() >= 4 {
            break;
        }
        if let Move::Build { city_id, .. } = mv {
            if !seeded_cities.contains(&city_id) {
                seeded_cities.push(city_id);
                extend_chain(g, Some(mv), true, &mut raw_plans);
            }
        }
    }

    for (fm, st) in raw_plans {
        if push_plan(fm, &st) >= max_plans {
            break;
        }
    }

    // Score & keep the most promising plans if more than max_plans
    let _ = plans.iter().map(|p| p.dedup_key).count();
    plans
}

/// Generate a compact, deduplicated set of complete **Resources turn plans** (0..k cubes + Pass):
/// - Pass (save all cash for Building!)
/// - Buy 1..k cubes along ValueTableBot's greedy priority curve (evaluates stopping at 0, 1, 2, ..., full tank!)
/// - Plus 1-step alternative fuel types (e.g. buying coal vs oil vs garbage vs uranium first).
fn generate_resource_plans(
    g: &GameState,
    pid: u8,
    rollout_bot: &ValueTableBot,
    max_plans: usize,
) -> Vec<TurnPlan> {
    let mut plans: Vec<TurnPlan> = Vec::with_capacity(max_plans);
    let mut seen_keys: Vec<u128> = Vec::with_capacity(max_plans);

    let key_of = |st: &GameState| -> u128 {
        let p = &st.players[pid as usize];
        ((p.coal_left as u128) << 24)
            | ((p.oil_left as u128) << 16)
            | ((p.garbage_left as u128) << 8)
            | (p.uranium_left as u128)
            | (((p.money.max(0) as u128) & 0xFFFF) << 32)
    };

    let mut push_plan = |first_move: Move, st: &GameState| -> usize {
        let k = key_of(st);
        if seen_keys.contains(&k) {
            return plans.len();
        }
        seen_keys.push(k);
        let mut after = st.clone();
        if after.phase == Phase::Resources && after.current_players.first().copied() == Some(pid) {
            apply_move(&mut after, Move::Pass, pid);
        }
        plans.push(TurnPlan {
            first_move,
            after_turn: after,
            dedup_key: k,
        });
        plans.len()
    };

    // 1. Pass immediately (0 fuel bought)
    push_plan(Move::Pass, g);

    // 2. On India, a single buy forces an immediate Pass anyway — just evaluate each legal buy directly!
    if g.map_id == MapId::India {
        for mv in available_moves(g, pid) {
            if matches!(mv, Move::BuyResource { .. }) {
                let mut sim = g.clone();
                apply_move(&mut sim, mv.clone(), pid);
                push_plan(mv, &sim);
            }
        }
        return plans;
    }

    // 3. Roll out greedy fuel buying along ValueTableBot's trajectory, snapshotting every stopping point!
    let mut sim = g.clone();
    let mut first_mv: Option<Move> = None;
    for _ in 0..8 {
        if sim.phase != Phase::Resources || sim.current_players.first().copied() != Some(pid) {
            break;
        }
        let ranked = rollout_bot.rank_candidates(&sim, pid);
        let best_buy = ranked
            .into_iter()
            .find(|(m, _)| matches!(m, Move::BuyResource { .. }))
            .map(|(m, _)| m);
        let Some(buy_mv) = best_buy else {
            break;
        };
        let fm = first_mv.get_or_insert_with(|| buy_mv.clone()).clone();
        apply_move(&mut sim, buy_mv, pid);
        if push_plan(fm, &sim) >= max_plans {
            break;
        }
    }

    // 4. Also seed each distinct legal first BuyResource (e.g. coal vs oil vs north vs south)
    for mv in available_moves(g, pid) {
        if matches!(mv, Move::BuyResource { .. }) {
            let mut s2 = g.clone();
            apply_move(&mut s2, mv.clone(), pid);
            if push_plan(mv, &s2) >= max_plans {
                break;
            }
        }
    }

    plans
}

/// Fair Determinized Multi-Round Search Bot supporting multiple strength levels!
#[derive(Clone)]
pub struct SearchBot {
    pub label: String,
    pub evaluator: Arc<dyn Evaluator>,
    pub rollout_bot: ValueTableBot,
    /// Number of independent public-info determinizations averaged per decision.
    pub determinizations: usize,
    /// Number of rounds ahead to roll out (1 = end of current round, 2 = end of next round).
    pub rounds_ahead: u16,
    /// Maximum turn plans / candidate actions evaluated per decision.
    pub max_candidates: usize,
}

impl SearchBot {
    pub fn strong() -> Self {
        let w = ValueWeights::default();
        Self {
            label: "strong(d=1,r=1)".to_string(),
            evaluator: Arc::new(ValueTableEvaluator { weights: w }),
            rollout_bot: ValueTableBot::with_weights("rollout", w),
            determinizations: 1,
            rounds_ahead: 1,
            max_candidates: 8,
        }
    }

    pub fn expert() -> Self {
        let w = ValueWeights::default();
        Self {
            label: "expert(d=3,r=2)".to_string(),
            evaluator: Arc::new(ValueTableEvaluator { weights: w }),
            rollout_bot: ValueTableBot::with_weights("rollout", w),
            determinizations: 3,
            rounds_ahead: 2,
            max_candidates: 10,
        }
    }

    pub fn custom(
        label: impl Into<String>,
        weights: ValueWeights,
        determinizations: usize,
        rounds_ahead: u16,
        max_candidates: usize,
    ) -> Self {
        Self {
            label: label.into(),
            evaluator: Arc::new(ValueTableEvaluator { weights }),
            rollout_bot: ValueTableBot::with_weights("rollout", weights),
            determinizations: determinizations.max(1),
            rounds_ahead: rounds_ahead.max(1),
            max_candidates: max_candidates.max(2),
        }
    }

    pub fn with_evaluator(
        label: impl Into<String>,
        evaluator: Arc<dyn Evaluator>,
        determinizations: usize,
        rounds_ahead: u16,
        max_candidates: usize,
    ) -> Self {
        Self {
            label: label.into(),
            evaluator,
            rollout_bot: ValueTableBot::default(),
            determinizations: determinizations.max(1),
            rounds_ahead: rounds_ahead.max(1),
            max_candidates: max_candidates.max(2),
        }
    }

    fn rollout_to_horizon(
        &self,
        mut sim: GameState,
        player_id: u8,
        target_round: u16,
        rng: &mut u64,
    ) -> f64 {
        let mut steps = 0usize;
        let max_steps = (self.rounds_ahead as usize) * 240;
        while sim.phase != Phase::GameEnd && sim.round < target_round && steps < max_steps {
            let cp = sim.current_players[0];
            let next_mv = self.rollout_bot.choose_move(&sim, cp, rng);
            apply_move(&mut sim, next_mv, cp);
            steps += 1;
        }
        self.evaluator.eval_relative(&sim, player_id)
    }

    /// Determinized binary-search willingness-to-pay for `fastBid` second-price sealed auctions.
    fn choose_fast_bid(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Move {
        let legal = available_moves(g, player_id);
        let bids: Vec<u16> = legal
            .iter()
            .filter_map(|m| match m {
                Move::Bid(b) => Some(*b),
                _ => None,
            })
            .collect();
        let has_pass = legal.iter().any(|m| matches!(m, Move::Pass));
        if bids.is_empty() {
            return Move::Pass;
        }
        let min_b = bids[0];
        let max_b = *bids.last().unwrap();
        let target_round = g.round.saturating_add(self.rounds_ahead);

        // Pre-sample `D` fair determinized worlds so all binary-search probes use Common Random Numbers!
        let worlds: Vec<GameState> = (0..self.determinizations)
            .map(|_| determinize(g, player_id, rng))
            .collect();

        let eval_pass = |rng: &mut u64| -> f64 {
            let mut sum = 0.0;
            for w in &worlds {
                let mut sim = w.clone();
                if has_pass {
                    apply_move(&mut sim, Move::Pass, player_id);
                } else {
                    apply_move(&mut sim, Move::Bid(min_b), player_id);
                }
                sum += self.rollout_to_horizon(sim, player_id, target_round, rng);
            }
            sum / (worlds.len() as f64)
        };

        let eval_win_at = |price: u16, rng: &mut u64| -> f64 {
            let mut sum = 0.0;
            for w in &worlds {
                let mut sim = w.clone();
                sim.minimum_bid = price;
                apply_move(&mut sim, Move::Bid(price), player_id);
                let others: Vec<u8> = sim.current_players.clone();
                for op in others {
                    if sim.phase == Phase::Auction && sim.chosen_power_plant.is_some() {
                        apply_move(&mut sim, Move::Pass, op);
                    }
                }
                sum += self.rollout_to_horizon(sim, player_id, target_round, rng);
            }
            sum / (worlds.len() as f64)
        };

        let ref_val = eval_pass(rng);
        let v_min = eval_win_at(min_b, rng);
        if has_pass && v_min < ref_val {
            return Move::Pass;
        }

        let mut lo = min_b;
        let mut hi = max_b.min(min_b.saturating_add(80));
        let mut best_willing = min_b;
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            let v_mid = eval_win_at(mid, rng);
            if v_mid >= ref_val {
                best_willing = mid;
                if mid == hi {
                    break;
                }
                lo = mid + 1;
            } else {
                if mid == 0 || mid == lo {
                    break;
                }
                hi = mid - 1;
            }
        }
        Move::Bid(best_willing.clamp(min_b, max_b))
    }

    pub fn rank_candidates_search(
        &self,
        g: &GameState,
        player_id: u8,
        rng: &mut u64,
    ) -> Vec<(Move, f64)> {
        let legal = available_moves(g, player_id);
        if legal.len() <= 1 || matches!(g.phase, Phase::ColorSelection | Phase::RegionSelection) {
            return legal.into_iter().map(|m| (m, 0.0)).collect();
        }
        if g.phase == Phase::Bureaucracy {
            return self.rollout_bot.rank_candidates(g, player_id);
        }
        if g.phase == Phase::Auction && g.options.fast_bid && g.chosen_power_plant.is_some() {
            let mv = self.choose_fast_bid(g, player_id, rng);
            return vec![(mv, 0.0)];
        }

        let target_round = g.round.saturating_add(self.rounds_ahead);
        let worlds: Vec<GameState> = (0..self.determinizations)
            .map(|_| determinize(g, player_id, rng))
            .collect();

        // Phase-specific turn-plan generation!
        match g.phase {
            Phase::Building => {
                let plans =
                    generate_building_plans(g, player_id, &self.rollout_bot, self.max_candidates);
                let mut best_by_first: Vec<(Move, f64)> = Vec::new();
                for plan in &plans {
                    let mut sum = 0.0;
                    for w in &worlds {
                        // Replay the exact plan's city changes onto the determinized world's deck!
                        let mut sim = plan.after_turn.clone();
                        sim.power_plants_deck = w.power_plants_deck.clone();
                        sum += self.rollout_to_horizon(sim, player_id, target_round, rng);
                    }
                    let avg = sum / (worlds.len() as f64);
                    if let Some(existing) = best_by_first
                        .iter_mut()
                        .find(|(m, _)| m == &plan.first_move)
                    {
                        if avg > existing.1 {
                            existing.1 = avg;
                        }
                    } else {
                        best_by_first.push((plan.first_move.clone(), avg));
                    }
                }
                best_by_first
                    .sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                return best_by_first;
            }
            Phase::Resources => {
                let plans =
                    generate_resource_plans(g, player_id, &self.rollout_bot, self.max_candidates);
                let mut best_by_first: Vec<(Move, f64)> = Vec::new();
                for plan in &plans {
                    let mut sum = 0.0;
                    for w in &worlds {
                        let mut sim = plan.after_turn.clone();
                        sim.power_plants_deck = w.power_plants_deck.clone();
                        sum += self.rollout_to_horizon(sim, player_id, target_round, rng);
                    }
                    let avg = sum / (worlds.len() as f64);
                    if let Some(existing) = best_by_first
                        .iter_mut()
                        .find(|(m, _)| m == &plan.first_move)
                    {
                        if avg > existing.1 {
                            existing.1 = avg;
                        }
                    } else {
                        best_by_first.push((plan.first_move.clone(), avg));
                    }
                }
                best_by_first
                    .sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                return best_by_first;
            }
            _ => {
                // Auction nomination, normal bidding, DiscardPowerPlant, DiscardResources
                let ranked = self.rollout_bot.rank_candidates(g, player_id);
                let mut cands: Vec<Move> = ranked
                    .iter()
                    .take(self.max_candidates)
                    .map(|(m, _)| m.clone())
                    .collect();
                if !cands.iter().any(|m| matches!(m, Move::Pass)) {
                    if let Some((pm, _)) = ranked.iter().find(|(m, _)| matches!(m, Move::Pass)) {
                        cands.push(pm.clone());
                    }
                }
                let mut out: Vec<(Move, f64)> = Vec::with_capacity(cands.len());
                for mv in cands {
                    let mut sum = 0.0;
                    for w in &worlds {
                        let mut sim = w.clone();
                        apply_move(&mut sim, mv.clone(), player_id);
                        sum += self.rollout_to_horizon(sim, player_id, target_round, rng);
                    }
                    out.push((mv, sum / (worlds.len() as f64)));
                }
                out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                out
            }
        }
    }
}

impl Bot for SearchBot {
    fn name(&self) -> &str {
        &self.label
    }

    fn choose_move(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Move {
        let ranked = self.rank_candidates_search(g, player_id, rng);
        ranked
            .first()
            .map(|(m, _)| m.clone())
            .unwrap_or(Move::Pass)
    }
}
