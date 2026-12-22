//! Power Grid bots:
//! 1. `RandomBot` — uniform random legal moves
//! 2. `EngineHeuristicBot` — faithful port of JS `engine.ts::moveAI`
//! 3. `ValueTableBot` — interpretable Elektro-conversion-table evaluator (bastiandg Step 3)
//! 4. `LookaheadBot` — multi-phase round-horizon lookahead using `ValueTableBot` rollouts

use crate::available_moves::{
    alpine_cities_owned, available_moves, has_cheese_cellar, minimum_plant_bid,
};
use crate::state::{GameState, PlayerState};
use crate::static_data::PlantType;
use crate::step::{apply_move, calculate_max_cities_powered, power_income};
use crate::types::{MapId, Move, Phase, Plant, Resource};
use serde::{Deserialize, Serialize};

#[inline]
pub fn xorshift64(state: &mut u64) -> u64 {
    let mut x = *state;
    if x == 0 {
        x = 0x9E37_79B9_7F4A_7C15;
    }
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// Interpretable conversion table (in Elektro-equivalents) for position evaluation.
/// Every parameter has a clear gameplay meaning and can be tuned via self-play or the Workbench.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueWeights {
    /// Elektro value per unit of cash early in the game (usually 1.0).
    pub cash_early: f64,
    /// Elektro value per unit of cash near endgame (cash still breaks ties!).
    pub cash_late: f64,
    /// Elektro value per built city in early game.
    pub city_early: f64,
    /// Elektro value per built city near endgame.
    pub city_late: f64,
    /// Value per city of *useful* plant powering capacity (up to cities_to_end_game).
    pub plant_cap_early: f64,
    pub plant_cap_late: f64,
    /// Extra value per city of *currently powerable* cities (built & fueled right now).
    pub powerable_now_early: f64,
    pub powerable_now_late: f64,
    /// Penalty multiplier on expected per-round fuel cost of owned plants (rewards efficient/green plants).
    pub fuel_cost_penalty: f64,
    /// Valuation multiplier for held fuel cubes relative to current market price (useful fuel).
    pub fuel_held_mult: f64,
    /// Bonus per rank for being later in turn order early in the game (cheaper fuel & better building).
    pub turn_order_bonus: f64,
    /// Weight on best opponent vs mean opponent in relative scoring (0.0 = mean, 1.0 = leader).
    pub leader_weight: f64,
    /// Extra bonus per city above plant capacity penalty (encourages building when capacity allows,
    /// discourages stalling on houses when cash is available).
    pub unused_capacity_urgency: f64,
    /// Bonus per Australia uranium mine expected sale revenue.
    pub mine_value_mult: f64,
}

impl Default for ValueWeights {
    fn default() -> Self {
        Self {
            cash_early: 1.0,
            cash_late: 0.55,
            city_early: 22.0,
            city_late: 40.0,
            plant_cap_early: 7.5,
            plant_cap_late: 13.0,
            powerable_now_early: 9.0,
            powerable_now_late: 28.0,
            fuel_cost_penalty: 1.8,
            fuel_held_mult: 1.05,
            turn_order_bonus: 2.5,
            leader_weight: 0.65,
            unused_capacity_urgency: 5.5,
            mine_value_mult: 2.5,
        }
    }
}

pub trait Bot: Send + Sync {
    fn name(&self) -> &str;
    fn choose_move(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Move;
}

/// 1. Uniform random legal move bot.
#[derive(Debug, Clone, Default)]
pub struct RandomBot;

impl Bot for RandomBot {
    fn name(&self) -> &str {
        "random"
    }

    fn choose_move(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Move {
        let legal = available_moves(g, player_id);
        let idx = (xorshift64(rng) as usize) % legal.len();
        legal[idx].clone()
    }
}

/// 2. Faithful port of the original JS `engine/src/engine.ts::moveAI` heuristic.
#[derive(Debug, Clone, Default)]
pub struct EngineHeuristicBot;

impl Bot for EngineHeuristicBot {
    fn name(&self) -> &str {
        "engine_heuristic"
    }

    fn choose_move(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Move {
        let legal = available_moves(g, player_id);
        if legal.len() == 1 {
            return legal[0].clone();
        }
        let player = &g.players[player_id as usize];
        let has_pass = legal.iter().any(|m| matches!(m, Move::Pass));
        let rand_f = |rng: &mut u64| -> f64 {
            ((xorshift64(rng) >> 11) as f64) / ((1u64 << 53) as f64)
        };

        match g.phase {
            Phase::ColorSelection | Phase::RegionSelection => {
                let idx = (xorshift64(rng) as usize) % legal.len();
                legal[idx].clone()
            }
            Phase::Auction => {
                // DiscardPowerPlant
                if legal.iter().any(|m| matches!(m, Move::DiscardPowerPlant { .. })) {
                    return legal
                        .into_iter()
                        .filter(|m| matches!(m, Move::DiscardPowerPlant { .. }))
                        .min_by_key(|m| match m {
                            Move::DiscardPowerPlant { plant_x10, .. } => *plant_x10,
                            _ => u16::MAX,
                        })
                        .unwrap();
                }
                // DiscardResources
                if legal.iter().any(|m| matches!(m, Move::DiscardResources(_))) {
                    let cands: Vec<Move> = legal
                        .into_iter()
                        .filter(|m| matches!(m, Move::DiscardResources(_)))
                        .collect();
                    let idx = (xorshift64(rng) as usize) % cands.len();
                    return cands[idx].clone();
                }
                // ChoosePowerPlant
                let chooses: Vec<Move> = legal
                    .iter()
                    .filter(|m| matches!(m, Move::ChoosePowerPlant(_)))
                    .cloned()
                    .collect();
                if !chooses.is_empty() {
                    let first_num = match chooses[0] {
                        Move::ChoosePowerPlant(n) => (n / 10) as i32,
                        _ => 0,
                    };
                    if !has_pass || (rand_f(rng) > 0.5 && player.money - first_num >= 20) {
                        let idx = (xorshift64(rng) as usize) % chooses.len();
                        return chooses[idx].clone();
                    }
                    return Move::Pass;
                }
                // Bid
                let bids: Vec<u16> = legal
                    .iter()
                    .filter_map(|m| match m {
                        Move::Bid(b) => Some(*b),
                        _ => None,
                    })
                    .collect();
                if !bids.is_empty() {
                    if !has_pass || (rand_f(rng) > 0.5 && player.money - (bids[0] as i32) >= 15) {
                        if g.options.fast_bid {
                            let idx = ((rand_f(rng) * (bids.len() as f64) / 2.0).floor() as usize)
                                .min(bids.len() - 1);
                            return Move::Bid(bids[idx]);
                        }
                        return Move::Bid(bids[0]);
                    }
                    return Move::Pass;
                }
                Move::Pass
            }
            Phase::Resources => {
                if player.money > 20 {
                    let find_res = |r: Resource| {
                        legal.iter().find(|m| {
                            matches!(m, Move::BuyResource { resource, .. } if *resource == r)
                        })
                    };
                    let go = player.garbage_oil_hybrid_capacity;
                    if let Some(m) = find_res(Resource::Coal) {
                        if (player.coal_left as f64)
                            < ((player.coal_capacity + player.hybrid_capacity) as f64) / 2.0
                        {
                            return m.clone();
                        }
                    }
                    if let Some(m) = find_res(Resource::Oil) {
                        if (player.oil_left as f64)
                            < ((player.oil_capacity + player.hybrid_capacity + go) as f64) / 2.0
                        {
                            return m.clone();
                        }
                    }
                    if let Some(m) = find_res(Resource::Garbage) {
                        if (player.garbage_left as f64)
                            < ((player.garbage_capacity + go) as f64) / 2.0
                        {
                            return m.clone();
                        }
                    }
                    if let Some(m) = find_res(Resource::Uranium) {
                        if (player.uranium_left as f64) < (player.uranium_capacity as f64) / 2.0 {
                            return m.clone();
                        }
                    }
                }
                Move::Pass
            }
            Phase::Building => {
                let cap: u8 = player
                    .power_plants
                    .iter()
                    .map(|p| p.cities_powered)
                    .sum();
                let builds: Vec<Move> = legal
                    .iter()
                    .filter(|m| matches!(m, Move::Build { .. }))
                    .cloned()
                    .collect();
                if !builds.is_empty() && (player.money >= 30 || cap > player.cities_count) {
                    let min_price = builds
                        .iter()
                        .map(|m| match m {
                            Move::Build { price, .. } => *price,
                            _ => u16::MAX,
                        })
                        .min()
                        .unwrap();
                    let cheapest: Vec<&Move> = builds
                        .iter()
                        .filter(|m| matches!(m, Move::Build { price, .. } if *price == min_price))
                        .collect();
                    let idx = (xorshift64(rng) as usize) % cheapest.len();
                    return cheapest[idx].clone();
                }
                Move::Pass
            }
            Phase::Bureaucracy => {
                let uses: Vec<Move> = legal
                    .iter()
                    .filter(|m| matches!(m, Move::UsePowerPlant { .. }))
                    .cloned()
                    .collect();
                if !uses.is_empty() && (!has_pass || player.cities_count > player.cities_powered) {
                    let mut sorted = uses;
                    let cheese = has_cheese_cellar(g);
                    sorted.sort_by_key(|m| match m {
                        Move::UsePowerPlant {
                            spent,
                            cities_powered,
                            aged_spent,
                            ..
                        } => {
                            let rank = if cheese {
                                if *aged_spent > 0 {
                                    0u8
                                } else if spent[2] > 0 {
                                    2
                                } else {
                                    1
                                }
                            } else {
                                0
                            };
                            (rank, *cities_powered)
                        }
                        _ => (9, 99),
                    });
                    return sorted[0].clone();
                }
                Move::Pass
            }
            Phase::Order | Phase::GameEnd => legal[0].clone(),
        }
    }
}

/// Marginal market price for one cube of `r` (used to value fuel & plant efficiency).
#[inline]
pub fn marginal_fuel_price(g: &GameState, r: Resource) -> f64 {
    match r {
        Resource::Coal => {
            if g.coal_market > 0 {
                g.coal_prices[g.coal_prices.len() - g.coal_market as usize] as f64
            } else {
                9.0
            }
        }
        Resource::Oil => {
            if g.oil_market > 0 {
                g.oil_prices[g.oil_prices.len() - g.oil_market as usize] as f64
            } else {
                9.0
            }
        }
        Resource::Garbage => {
            if g.garbage_market > 0 {
                g.garbage_prices[g.garbage_prices.len() - g.garbage_market as usize] as f64
            } else {
                9.0
            }
        }
        Resource::Uranium => {
            if g.uranium_market > 0 {
                g.uranium_prices[g.uranium_prices.len() - g.uranium_market as usize] as f64
            } else {
                16.0
            }
        }
    }
}

fn plant_round_fuel_cost(g: &GameState, pp: Plant) -> f64 {
    let c = pp.cost as f64;
    match pp.plant_type {
        PlantType::Coal => c * marginal_fuel_price(g, Resource::Coal),
        PlantType::Oil => c * marginal_fuel_price(g, Resource::Oil),
        PlantType::Garbage => c * marginal_fuel_price(g, Resource::Garbage),
        PlantType::Uranium => c * marginal_fuel_price(g, Resource::Uranium),
        PlantType::Hybrid => {
            c * marginal_fuel_price(g, Resource::Coal).min(marginal_fuel_price(g, Resource::Oil))
        }
        PlantType::GarbageOilHybrid => {
            c * marginal_fuel_price(g, Resource::Garbage).min(marginal_fuel_price(g, Resource::Oil))
        }
        PlantType::Wind | PlantType::Nuclear | PlantType::Step3 => 0.0,
    }
}

/// Evaluate a single player's absolute position value in Elektro-equivalents.
pub fn eval_player(g: &GameState, pid: usize, w: &ValueWeights) -> f64 {
    let p = &g.players[pid];
    let target = (g.cities_to_end_game as f64).max(1.0);
    let max_cities_any = g
        .players
        .iter()
        .map(|pl| pl.cities_count)
        .max()
        .unwrap_or(0) as f64;
    let progress = (max_cities_any / target).clamp(0.0, 1.0);
    let lerp = |a: f64, b: f64| a * (1.0 - progress) + b * progress;

    let mut score = 0.0;

    // 1. Cash (including pending Bureaucracy payout if currently in Bureaucracy!)
    let effective_cash = if g.phase == Phase::Bureaucracy && !p.passed {
        p.money as f64 + power_income(g, p) as f64
    } else {
        p.money as f64
    };
    score += effective_cash * lerp(w.cash_early, w.cash_late);

    // 2. Built cities
    let cities = p.cities_count as f64;
    score += cities * lerp(w.city_early, w.city_late);

    // 3. Plant portfolio capacity & efficiency
    let mut total_cap: u8 = 0;
    let mut fuel_cost_sum = 0.0;
    let mut wind_count: u8 = 0;
    for &pp in &p.power_plants {
        if g.is_uranium_mine(pp) {
            if let Some(ref m) = g.uranium_mine_market {
                let price = (0..6)
                    .rev()
                    .find(|&i| m[i] < 2)
                    .map(|i| (i + 2) as f64)
                    .unwrap_or(1.0);
                score += (pp.cities_powered as f64) * price * w.mine_value_mult;
            }
            continue;
        }
        if !p.permit_plants.contains(&pp.number_x10) {
            total_cap = total_cap.saturating_add(pp.cities_powered);
        }
        if pp.plant_type == PlantType::Wind {
            wind_count += 1;
        }
        fuel_cost_sum += plant_round_fuel_cost(g, pp);
    }
    if g.map_id == MapId::SwitzerlandCustom {
        let alpine = alpine_cities_owned(g, p);
        total_cap = total_cap.saturating_add(alpine.min(wind_count));
        score += (alpine as f64) * 3.0;
    }

    let useful_cap = (total_cap as f64).min(target + 1.0);
    score += useful_cap * lerp(w.plant_cap_early, w.plant_cap_late);
    score -= fuel_cost_sum * w.fuel_cost_penalty * (1.0 - 0.5 * progress);

    // Encourage building cities up to our plant capacity (prevents stalling on houses!)
    let covered_cities = cities.min(total_cap as f64);
    score += covered_cities * w.unused_capacity_urgency;

    // 4. Currently powerable cities (fueled & built)
    let powerable_now = if g.phase == Phase::Bureaucracy && !p.passed {
        // In Bureaucracy, combine already-fired cities + remaining fireable capacity
        let extra = calculate_max_cities_powered_remaining(g, p);
        (p.cities_powered.saturating_add(extra)).min(p.cities_count) as f64
    } else {
        calculate_max_cities_powered(g, p) as f64
    };
    score += powerable_now * lerp(w.powerable_now_early, w.powerable_now_late);

    // 5. Held fuel cubes valued at market price (diminishing value beyond 1 round's burn)
    let fuel_val = (p.coal_left as f64) * marginal_fuel_price(g, Resource::Coal)
        + (p.oil_left as f64) * marginal_fuel_price(g, Resource::Oil)
        + (p.garbage_left as f64) * marginal_fuel_price(g, Resource::Garbage)
        + (p.uranium_left as f64) * marginal_fuel_price(g, Resource::Uranium)
        + (p.aged_cheese_clamped() as f64) * marginal_fuel_price(g, Resource::Garbage) * 0.8;
    score += fuel_val * w.fuel_held_mult * (1.0 - 0.35 * progress);

    // 6. Turn order advantage in early/mid game (later in order = better!)
    if let Some(pos) = g.player_order.iter().position(|&id| id == pid as u8) {
        score += (pos as f64) * w.turn_order_bonus * (1.0 - progress);
    }

    score
}

/// Helper for Bureaucracy: max additional cities powerable from `power_plants_not_used`.
fn calculate_max_cities_powered_remaining(g: &GameState, p: &PlayerState) -> u8 {
    let mut temp = p.clone();
    temp.power_plants
        .retain(|pp| p.power_plants_not_used.contains(&pp.number_x10));
    temp.cities_count = 25; // uncapped here, caller caps against p.cities_count
    calculate_max_cities_powered(g, &temp)
}

/// Relative position evaluation from `pid`'s perspective (in Elektro-equivalents).
/// Terminal `GameEnd` returns exact win/tie/loss score + tie-break margin.
pub fn eval_position(g: &GameState, pid: u8, w: &ValueWeights) -> f64 {
    let me = pid as usize;
    if g.phase == Phase::GameEnd {
        let my_p = g.players[me].cities_powered as i32;
        let my_m = g.players[me].money;
        let my_c = g.players[me].cities_count as i32;
        let my_key = (my_p, my_m, my_c);

        let mut best_opp = (-1i32, i32::MIN, -1i32);
        let mut num_tied_top = 0;
        let mut max_all = my_key;
        for (i, pl) in g.players.iter().enumerate() {
            let key = (pl.cities_powered as i32, pl.money, pl.cities_count as i32);
            if key > max_all {
                max_all = key;
            }
            if i != me && key > best_opp {
                best_opp = key;
            }
        }
        for pl in &g.players {
            let key = (pl.cities_powered as i32, pl.money, pl.cities_count as i32);
            if key == max_all {
                num_tied_top += 1;
            }
        }
        let outcome = if my_key == max_all {
            10_000.0 / (num_tied_top as f64)
        } else {
            -10_000.0
        };
        let margin = ((my_p - best_opp.0) as f64) * 200.0
            + ((my_m - best_opp.1) as f64) * 1.0
            + ((my_c - best_opp.2) as f64) * 2.0;
        return outcome + margin;
    }

    let my_v = eval_player(g, me, w);
    let mut best_opp = f64::NEG_INFINITY;
    let mut sum_opp = 0.0;
    let mut opp_cnt = 0.0;
    for i in 0..g.num_players() {
        if i == me {
            continue;
        }
        let v = eval_player(g, i, w);
        if v > best_opp {
            best_opp = v;
        }
        sum_opp += v;
        opp_cnt += 1.0;
    }
    let mean_opp = if opp_cnt > 0.0 { sum_opp / opp_cnt } else { 0.0 };
    let opp_ref = w.leader_weight * best_opp + (1.0 - w.leader_weight) * mean_opp;
    my_v - opp_ref
}

/// 3. Interpretable Value-Table Bot (bastiandg Step 3).
#[derive(Debug, Clone)]
pub struct ValueTableBot {
    pub label: String,
    pub weights: ValueWeights,
}

impl Default for ValueTableBot {
    fn default() -> Self {
        Self {
            label: "value_table".to_string(),
            weights: ValueWeights::default(),
        }
    }
}

impl ValueTableBot {
    pub fn with_weights(label: impl Into<String>, weights: ValueWeights) -> Self {
        Self {
            label: label.into(),
            weights,
        }
    }

    /// Estimate the maximum Elektro `pid` is willing to pay for `plant` right now
    /// by comparing `eval_player` after winning it (with optimal discard if over limit) vs passing.
    pub fn max_willing_bid(&self, g: &GameState, pid: u8, plant: Plant) -> i32 {
        let base_val = eval_player(g, pid as usize, &self.weights);
        let mut sim = g.clone();
        let me = pid as usize;
        sim.players[me].power_plants.push(plant);
        if sim.map_id == MapId::ParisCustom && sim.step >= 2 {
            sim.players[me].permit_plants.push(plant.number_x10);
        }
        sim.players[me].recompute_capacities(sim.map_id);

        // If over plant hand limit, simulate discarding the best non-new, non-mine plant.
        let held = sim.players[me].non_mine_plant_count(sim.map_id);
        let limit = if sim.num_players() == 2 { 4 } else { 3 };
        let best_after_free = if held > limit {
            let last_idx = sim.players[me].power_plants.len() - 1;
            let mut best = f64::NEG_INFINITY;
            for i in 0..last_idx {
                if sim.is_uranium_mine(sim.players[me].power_plants[i]) {
                    continue;
                }
                let mut s2 = sim.clone();
                s2.players[me].power_plants.remove(i);
                s2.players[me].recompute_capacities(s2.map_id);
                // Clamp overflow fuels to capacity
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
                s2.players[me].uranium_left =
                    s2.players[me].uranium_left.min(s2.players[me].uranium_capacity);
                let v = eval_player(&s2, me, &self.weights);
                if v > best {
                    best = v;
                }
            }
            best
        } else {
            eval_player(&sim, me, &self.weights)
        };

        let cash_scale = {
            let target = (g.cities_to_end_game as f64).max(1.0);
            let max_c = g.players.iter().map(|p| p.cities_count).max().unwrap_or(0) as f64;
            let prog = (max_c / target).clamp(0.0, 1.0);
            (self.weights.cash_early * (1.0 - prog) + self.weights.cash_late * prog).max(0.25)
        };
        // In Auction, we still need cash for Resources & Building this round, so discount raw
        // asset-value gain slightly (leaving working capital for fuel and houses).
        let gain_elektro = ((best_after_free - base_val) / cash_scale * 0.65).floor() as i32;
        gain_elektro.max(0)
    }

    /// Score all relevant candidate moves at `(g, player_id)` (best-first) for both play & Workbench inspection.
    pub fn rank_candidates(&self, g: &GameState, player_id: u8) -> Vec<(Move, f64)> {
        let legal = available_moves(g, player_id);
        if legal.len() <= 1 {
            return legal.into_iter().map(|m| (m, 0.0)).collect();
        }
        let mut scored: Vec<(Move, f64)> = Vec::with_capacity(legal.len());

        match g.phase {
            Phase::Auction => {
                // Bidding phase: don't iterate 100 individual Bid(b) integers; score smart bids + Pass!
                if let Some(chosen) = g.chosen_power_plant {
                    let fair = self.max_willing_bid(g, player_id, chosen);
                    let bids: Vec<u16> = legal
                        .iter()
                        .filter_map(|m| match m {
                            Move::Bid(b) => Some(*b),
                            _ => None,
                        })
                        .collect();
                    let has_pass = legal.iter().any(|m| matches!(m, Move::Pass));
                    if !bids.is_empty() {
                        let min_b = bids[0];
                        let max_b = *bids.last().unwrap();
                        if g.options.fast_bid {
                            // Second-price sealed auction: bidding true value is dominant!
                            let target = (fair.max(min_b as i32) as u16).min(max_b);
                            let surplus = (fair as f64) - (target as f64);
                            scored.push((Move::Bid(target), surplus + 0.5));
                            if target > min_b {
                                scored.push((Move::Bid(min_b), (fair as f64) - (min_b as f64) - 1.0));
                            }
                        } else {
                            let surplus = (fair as f64) - (min_b as f64);
                            scored.push((Move::Bid(min_b), surplus));
                        }
                    }
                    if has_pass {
                        scored.push((Move::Pass, 0.0));
                    }
                } else if legal.iter().any(|m| matches!(m, Move::ChoosePowerPlant(_))) {
                    for mv in legal {
                        match mv {
                            Move::ChoosePowerPlant(nx10) => {
                                let pp = *g
                                    .actual_market
                                    .iter()
                                    .find(|p| p.number_x10 == nx10)
                                    .unwrap();
                                let min_b = minimum_plant_bid(g, pp) as f64;
                                let fair = self.max_willing_bid(g, player_id, pp) as f64;
                                scored.push((mv, fair - min_b));
                            }
                            Move::Pass => scored.push((Move::Pass, 0.0)),
                            _ => scored.push((mv, -1e6)),
                        }
                    }
                } else {
                    // DiscardPowerPlant / DiscardResources
                    for mv in legal {
                        let mut sim = g.clone();
                        apply_move(&mut sim, mv.clone(), player_id);
                        let v = eval_position(&sim, player_id, &self.weights);
                        scored.push((mv, v));
                    }
                }
            }
            Phase::Resources | Phase::Building | Phase::Bureaucracy => {
                // Evaluate every legal move directly by simulating 1 step and scoring `eval_position`!
                // Note: In Building, also check if Pass ends the game immediately (so winning builds beat Pass!).
                for mv in legal {
                    let mut sim = g.clone();
                    apply_move(&mut sim, mv.clone(), player_id);
                    let v = eval_position(&sim, player_id, &self.weights);
                    scored.push((mv, v));
                }
            }
            _ => {
                for mv in legal {
                    scored.push((mv, 0.0));
                }
            }
        }

        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored
    }
}

impl Bot for ValueTableBot {
    fn name(&self) -> &str {
        &self.label
    }

    fn choose_move(&self, g: &GameState, player_id: u8, _rng: &mut u64) -> Move {
        let ranked = self.rank_candidates(g, player_id);
        ranked[0].0.clone()
    }
}

/// 4. Round-Horizon Lookahead Bot:
/// Takes the top-K candidates from `ValueTableBot` (always including `Pass` if legal),
/// rolls each forward with `ValueTableBot` to the end of the current round (past Bureaucracy)
/// or `GameEnd`, and picks the move with the highest lookahead evaluation!
#[derive(Debug, Clone)]
pub struct LookaheadBot {
    pub label: String,
    pub base: ValueTableBot,
    /// Number of top candidate moves to evaluate via round-horizon rollout.
    pub beam_width: usize,
    /// How many rounds ahead to roll out (1 = through end of current round's Bureaucracy).
    pub rounds_ahead: u16,
}

impl LookaheadBot {
    pub fn new(label: impl Into<String>, weights: ValueWeights, beam_width: usize, rounds_ahead: u16) -> Self {
        Self {
            label: label.into(),
            base: ValueTableBot::with_weights("base", weights),
            beam_width: beam_width.max(2),
            rounds_ahead: rounds_ahead.max(1),
        }
    }

    pub fn rank_candidates_lookahead(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Vec<(Move, f64)> {
        let ranked = self.base.rank_candidates(g, player_id);
        if ranked.len() <= 1 || matches!(g.phase, Phase::ColorSelection | Phase::RegionSelection) {
            return ranked;
        }

        // Select top `beam_width` candidates, always ensuring Pass is included if legal.
        let mut cands: Vec<Move> = ranked
            .iter()
            .take(self.beam_width)
            .map(|(m, _)| m.clone())
            .collect();
        if !cands.iter().any(|m| matches!(m, Move::Pass)) {
            if let Some((pm, _)) = ranked.iter().find(|(m, _)| matches!(m, Move::Pass)) {
                cands.push(pm.clone());
            }
        }

        let target_round = g.round.saturating_add(self.rounds_ahead);
        let mut out: Vec<(Move, f64)> = Vec::with_capacity(cands.len());

        for mv in cands {
            let mut sim = g.clone();
            apply_move(&mut sim, mv.clone(), player_id);
            let mut steps = 0usize;
            while sim.phase != Phase::GameEnd && sim.round < target_round && steps < 250 {
                let cp = sim.current_players[0];
                let next_mv = self.base.choose_move(&sim, cp, rng);
                apply_move(&mut sim, next_mv, cp);
                steps += 1;
            }
            let v = eval_position(&sim, player_id, &self.base.weights);
            out.push((mv, v));
        }

        out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        out
    }
}

impl Bot for LookaheadBot {
    fn name(&self) -> &str {
        &self.label
    }

    fn choose_move(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Move {
        let ranked = self.rank_candidates_lookahead(g, player_id, rng);
        ranked[0].0.clone()
    }
}
