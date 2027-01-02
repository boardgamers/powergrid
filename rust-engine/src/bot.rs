//! Power Grid bots built on the unified 28-map economic representation (`features.rs`):
//! 1. `RandomBot` — uniform random legal moves
//! 2. `EngineHeuristicBot` — faithful port of JS `engine.ts::moveAI`
//! 3. `ValueTableBot` — interpretable Elektro-conversion-table evaluator + exact Bureaucracy
//!    subset solver + unified expansion/blocking/fuel-curve awareness (bastiandg Step 3)
//! 4. `LookaheadBot` — multi-phase round-horizon lookahead + exact binary-search
//!    willingness-to-pay for `fastBid` second-price auctions!

use crate::available_moves::{
    alpine_cities_owned, available_moves, has_cheese_cellar, minimum_plant_bid, ripen_cheese,
};
use crate::features::{
    compute_marginal_fuel_costs, extract_build_candidate_features, plant_features_for,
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
#[serde(rename_all = "camelCase", default)]
pub struct ValueWeights {
    pub cash_early: f64,
    pub cash_late: f64,
    pub city_early: f64,
    pub city_late: f64,
    pub plant_cap_early: f64,
    pub plant_cap_late: f64,
    pub powerable_now_early: f64,
    pub powerable_now_late: f64,
    pub fuel_cost_penalty: f64,
    pub fuel_held_mult: f64,
    pub turn_order_bonus: f64,
    pub leader_weight: f64,
    pub unused_capacity_urgency: f64,
    pub mine_value_mult: f64,
    // Unified 28-map feature weights (v2):
    /// Fraction of raw 1-ply Elektro gain to bid in Auctions (preserves working capital for Building).
    pub auction_bid_ratio: f64,
    /// Penalty per Elektro below $18 working-capital floor during Auction/Resources (early/mid game).
    pub low_cash_penalty: f64,
    /// Bonus per expansion-unlock score when choosing which city to build (hubs, islands, avoiding corners).
    pub expansion_bonus: f64,
    /// Bonus per opponent denied when taking a city's last open slot in the current Step.
    pub block_bonus: f64,
    /// Bonus for unlocking nuclear plants on Spain/Central Europe/UK&I/Northern Europe.
    pub nuclear_unlock_bonus: f64,
    /// Bonus for special economic cities (Wien, Alpine, Versailles Step 1).
    pub special_city_bonus: f64,
}

impl Default for ValueWeights {
    /// Self-play tuned across all 28 maps (fastBid + normal, Recharged + Original).
    fn default() -> Self {
        Self {
            cash_early: 0.60,
            cash_late: 0.67,
            city_early: 5.0,
            city_late: 29.5,
            plant_cap_early: 4.5,
            plant_cap_late: 2.0,
            powerable_now_early: 11.6,
            powerable_now_late: 33.6,
            fuel_cost_penalty: 0.85,
            fuel_held_mult: 1.17,
            turn_order_bonus: 3.8,
            leader_weight: 0.52,
            unused_capacity_urgency: 1.1,
            mine_value_mult: 3.64,
            auction_bid_ratio: 0.86,
            low_cash_penalty: 0.10,
            expansion_bonus: 2.5,
            block_bonus: 2.05,
            nuclear_unlock_bonus: 2.55,
            special_city_bonus: 2.6,
        }
    }
}

impl ValueWeights {
    pub const PARAM_COUNT: usize = 20;

    pub fn to_vec(&self) -> [f64; Self::PARAM_COUNT] {
        [
            self.cash_early,
            self.cash_late,
            self.city_early,
            self.city_late,
            self.plant_cap_early,
            self.plant_cap_late,
            self.powerable_now_early,
            self.powerable_now_late,
            self.fuel_cost_penalty,
            self.fuel_held_mult,
            self.turn_order_bonus,
            self.leader_weight,
            self.unused_capacity_urgency,
            self.mine_value_mult,
            self.auction_bid_ratio,
            self.low_cash_penalty,
            self.expansion_bonus,
            self.block_bonus,
            self.nuclear_unlock_bonus,
            self.special_city_bonus,
        ]
    }

    pub fn from_vec(v: &[f64; Self::PARAM_COUNT]) -> Self {
        Self {
            cash_early: v[0].clamp(0.3, 2.0),
            cash_late: v[1].clamp(0.1, 2.0),
            city_early: v[2].clamp(5.0, 60.0),
            city_late: v[3].clamp(10.0, 90.0),
            plant_cap_early: v[4].clamp(1.0, 25.0),
            plant_cap_late: v[5].clamp(2.0, 35.0),
            powerable_now_early: v[6].clamp(0.0, 30.0),
            powerable_now_late: v[7].clamp(5.0, 70.0),
            fuel_cost_penalty: v[8].clamp(0.0, 6.0),
            fuel_held_mult: v[9].clamp(0.2, 2.2),
            turn_order_bonus: v[10].clamp(0.0, 12.0),
            leader_weight: v[11].clamp(0.0, 1.0),
            unused_capacity_urgency: v[12].clamp(0.0, 20.0),
            mine_value_mult: v[13].clamp(0.0, 8.0),
            auction_bid_ratio: v[14].clamp(0.35, 1.15),
            low_cash_penalty: v[15].clamp(0.0, 2.0),
            expansion_bonus: v[16].clamp(0.0, 10.0),
            block_bonus: v[17].clamp(0.0, 15.0),
            nuclear_unlock_bonus: v[18].clamp(0.0, 15.0),
            special_city_bonus: v[19].clamp(0.0, 15.0),
        }
    }
}

pub trait Bot: Send + Sync {
    fn name(&self) -> &str;
    fn choose_move(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Move;
    /// Optional whole-turn macro planner (e.g. MCTS returning an entire Building/Resources turn
    /// from a single search instead of re-searching on every individual cube or city!).
    fn choose_turn(&self, _g: &GameState, _player_id: u8, _rng: &mut u64) -> Option<Vec<Move>> {
        None
    }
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
        let rand_f =
            |rng: &mut u64| -> f64 { ((xorshift64(rng) >> 11) as f64) / ((1u64 << 53) as f64) };

        match g.phase {
            Phase::ColorSelection | Phase::RegionSelection => {
                let idx = (xorshift64(rng) as usize) % legal.len();
                legal[idx].clone()
            }
            Phase::Auction => {
                if legal
                    .iter()
                    .any(|m| matches!(m, Move::DiscardPowerPlant { .. }))
                {
                    return legal
                        .into_iter()
                        .filter(|m| matches!(m, Move::DiscardPowerPlant { .. }))
                        .min_by_key(|m| match m {
                            Move::DiscardPowerPlant { plant_x10, .. } => *plant_x10,
                            _ => u16::MAX,
                        })
                        .unwrap();
                }
                if legal.iter().any(|m| matches!(m, Move::DiscardResources(_))) {
                    let cands: Vec<Move> = legal
                        .into_iter()
                        .filter(|m| matches!(m, Move::DiscardResources(_)))
                        .collect();
                    let idx = (xorshift64(rng) as usize) % cands.len();
                    return cands[idx].clone();
                }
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
                        legal.iter().find(
                            |m| matches!(m, Move::BuyResource { resource, .. } if *resource == r),
                        )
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
                let cap: u8 = player.power_plants.iter().map(|p| p.cities_powered).sum();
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

/// Evaluate a single player's absolute position value in Elektro-equivalents using unified 28-map features.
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

    let marginal = compute_marginal_fuel_costs(g, p);
    let mut score = 0.0;

    // 1. Cash + working-capital liquidity floor before Building
    let effective_cash = if g.phase == Phase::Bureaucracy && !p.passed {
        p.money as f64 + power_income(g, p) as f64
    } else {
        p.money as f64
    };
    score += effective_cash * lerp(w.cash_early, w.cash_late);
    if matches!(g.phase, Phase::Auction | Phase::Resources) && progress < 0.85 {
        let shortfall = (18.0 - effective_cash).max(0.0);
        score -= shortfall * w.low_cash_penalty * (1.0 - progress);
    }

    // 2 & 3. Plant portfolio capacity & map-aware fuel efficiency (computed before cities so we
    // distinguish powerable/covered cities from unpowerable overbuilds!)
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
        let pf = plant_features_for(g, pid, pp, &marginal);
        fuel_cost_sum += pf.round_fuel_cost as f64;
    }
    if g.map_id == MapId::SwitzerlandCustom {
        let alpine = alpine_cities_owned(g, p);
        total_cap = total_cap.saturating_add(alpine.min(wind_count));
        score += (alpine as f64) * w.special_city_bonus * 0.75;
    }

    let cities = p.cities_count as f64;
    let cap_f = total_cap as f64;
    let covered_cities = cities.min(cap_f);
    // Allow building up to 3 cities ahead of plant capacity for cheap Step-1/2 positioning,
    // while zeroing out far-excess unpowerable cities (> cap + 3) so bots never build 18 cities with cap 5!
    let effective_cities = cities.min(cap_f + 3.0);
    score += effective_cities * lerp(w.city_early, w.city_late);
    score += covered_cities * w.unused_capacity_urgency;

    let useful_cap = cap_f.min(target + 1.0);
    score += useful_cap * lerp(w.plant_cap_early, w.plant_cap_late);
    score -= fuel_cost_sum * w.fuel_cost_penalty * (1.0 - 0.5 * progress);

    // 4. Currently powerable cities (fueled & built)
    let powerable_now = if g.phase == Phase::Bureaucracy && !p.passed {
        let extra = calculate_max_cities_powered_remaining(g, p);
        (p.cities_powered.saturating_add(extra)).min(p.cities_count) as f64
    } else {
        calculate_max_cities_powered(g, p) as f64
    };
    score += powerable_now * lerp(w.powerable_now_early, w.powerable_now_late);

    // 5. Held fuel cubes valued at this player's accessible market prices
    let fuel_val = (p.coal_left as f64) * (marginal[0][0].min(10.0) as f64)
        + (p.oil_left as f64) * (marginal[1][0].min(10.0) as f64)
        + (p.garbage_left as f64) * (marginal[2][0].min(10.0) as f64)
        + (p.uranium_left as f64) * (marginal[3][0].min(16.0) as f64)
        + (p.aged_cheese_clamped() as f64) * (marginal[2][0].min(10.0) as f64) * 0.8;
    score += fuel_val * w.fuel_held_mult * (1.0 - 0.35 * progress);

    // 6. Turn order advantage in early/mid game (later in order = better!)
    if let Some(pos) = g.player_order.iter().position(|&id| id == pid as u8) {
        score += (pos as f64) * w.turn_order_bonus * (1.0 - progress);
    }

    score
}

fn calculate_max_cities_powered_remaining(g: &GameState, p: &PlayerState) -> u8 {
    let mut temp = p.clone();
    temp.power_plants
        .retain(|pp| p.power_plants_not_used.contains(&pp.number_x10));
    temp.cities_count = 25;
    calculate_max_cities_powered(g, &temp)
}

/// Relative position evaluation from `pid`'s perspective (in Elektro-equivalents).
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

    // Suicide-trigger guard: strongly penalize triggering GameEnd when far behind in powered cities,
    // and reward triggering when strictly ahead!
    let endgame_triggered = g
        .players
        .iter()
        .any(|pl| pl.cities_count >= g.cities_to_end_game);
    let endgame_adj =
        if endgame_triggered && matches!(g.phase, Phase::Building | Phase::Bureaucracy) {
            let pow_of = |idx: usize| -> i32 {
                let pl = &g.players[idx];
                if g.phase == Phase::Bureaucracy && !pl.passed {
                    let extra = calculate_max_cities_powered_remaining(g, pl);
                    pl.cities_powered.saturating_add(extra).min(pl.cities_count) as i32
                } else {
                    calculate_max_cities_powered(g, pl) as i32
                }
            };
            let my_p = pow_of(me);
            let mut best_opp_p = -1i32;
            for i in 0..g.num_players() {
                if i != me {
                    best_opp_p = best_opp_p.max(pow_of(i));
                }
            }
            if my_p > best_opp_p {
                40.0 + ((my_p - best_opp_p) as f64) * 25.0
            } else if my_p + 2 <= best_opp_p {
                -40.0 + ((my_p - best_opp_p) as f64) * 25.0
            } else {
                0.0
            }
        } else {
            0.0
        };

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
    let mean_opp = if opp_cnt > 0.0 {
        sum_opp / opp_cnt
    } else {
        0.0
    };
    let opp_ref = w.leader_weight * best_opp + (1.0 - w.leader_weight) * mean_opp;
    my_v - opp_ref + endgame_adj
}

/// Exact Bureaucracy subset solver:
/// Recursively explores all legal firing subsets of `power_plants_not_used` (at most 2^4 = 16 states!)
/// and picks the first move leading to the highest `power_income + remaining_fuel_value + ripened_cheese`!
fn choose_exact_bureaucracy_move(g: &GameState, pid: u8, _w: &ValueWeights) -> (Move, f64) {
    let marginal = compute_marginal_fuel_costs(g, &g.players[pid as usize]);
    let target = (g.cities_to_end_game as f64).max(1.0);
    let max_c = g.players.iter().map(|p| p.cities_count).max().unwrap_or(0) as f64;
    let endgame = g
        .players
        .iter()
        .any(|p| p.cities_count >= g.cities_to_end_game);
    let progress = (max_c / target).clamp(0.0, 1.0);
    // Cash is ALWAYS the unit of account (1.0); unburned fuel in tank is worth strictly less than
    // its replacement cost (~0.75 early -> 0.0 in endgame) so bots NEVER hoard $6 of coal instead
    // of earning +$12 in Bureaucracy!
    let cash_w = 1.0;
    let fuel_w = if endgame || max_c >= (target - 1.0).max(1.0) {
        0.0
    } else {
        0.75 * (1.0 - 0.40 * progress)
    };

    fn eval_terminal_bureaucracy(
        g: &GameState,
        pid: usize,
        marginal: &[[f32; 4]; 4],
        cash_w: f64,
        fuel_w: f64,
    ) -> f64 {
        let mut p = g.players[pid].clone();
        let powered = p.cities_powered.min(p.cities_count) as f64;
        let income = power_income(g, &p) as f64;
        if fuel_w == 0.0 {
            return powered * 1000.0 + income;
        }
        ripen_cheese(g, &mut p);
        let fuel_val = (p.coal_left as f64) * (marginal[0][0].min(10.0) as f64)
            + (p.oil_left as f64) * (marginal[1][0].min(10.0) as f64)
            + (p.garbage_left as f64) * (marginal[2][0].min(10.0) as f64)
            + (p.uranium_left as f64) * (marginal[3][0].min(16.0) as f64)
            + (p.aged_cheese_clamped() as f64) * (marginal[2][0].min(10.0) as f64) * 0.8;
        income * cash_w + fuel_val * fuel_w
    }

    fn search(
        g: &GameState,
        pid: u8,
        min_plant_x10: u16,
        marginal: &[[f32; 4]; 4],
        cash_w: f64,
        fuel_w: f64,
    ) -> (Move, f64) {
        let legal = available_moves(g, pid);
        let mut best_mv = Move::Pass;
        let mut best_val = f64::NEG_INFINITY;

        if legal.iter().any(|m| matches!(m, Move::Pass)) {
            best_val = eval_terminal_bureaucracy(g, pid as usize, marginal, cash_w, fuel_w);
            best_mv = Move::Pass;
        }

        for mv in &legal {
            if let Move::UsePowerPlant { plant_x10, .. } = *mv {
                // Canonical ordering avoids permuting the same subset (2^k instead of k! states)
                if plant_x10 < min_plant_x10 {
                    continue;
                }
                let mut sim = g.clone();
                apply_move(&mut sim, mv.clone(), pid);
                let (_, val) = search(&sim, pid, plant_x10, marginal, cash_w, fuel_w);
                if val > best_val {
                    best_val = val;
                    best_mv = mv.clone();
                }
            }
        }
        // Fallback if India requires firing a plant smaller than min_plant_x10
        if best_val == f64::NEG_INFINITY {
            return (legal[0].clone(), 0.0);
        }
        (best_mv, best_val)
    }

    search(g, pid, 0, &marginal, cash_w, fuel_w)
}

/// 3. Interpretable Value-Table Bot using unified 28-map features + exact Bureaucracy solver.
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

    /// Estimate the maximum Elektro `pid` is willing to pay for `plant` right now.
    pub fn max_willing_bid(&self, g: &GameState, pid: u8, plant: Plant) -> i32 {
        let base_val = eval_player(g, pid as usize, &self.weights);
        let mut sim = g.clone();
        let me = pid as usize;
        sim.players[me].power_plants.push(plant);
        if sim.map_id == MapId::ParisCustom && sim.step >= 2 {
            sim.players[me].permit_plants.push(plant.number_x10);
        }
        sim.players[me].recompute_capacities(sim.map_id);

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
                s2.players[me].coal_left = s2.players[me]
                    .coal_left
                    .min(s2.players[me].coal_capacity + s2.players[me].hybrid_capacity);
                s2.players[me].oil_left = s2.players[me].oil_left.min(
                    s2.players[me].oil_capacity
                        + s2.players[me].hybrid_capacity
                        + s2.players[me].garbage_oil_hybrid_capacity,
                );
                s2.players[me].garbage_left = s2.players[me].garbage_left.min(
                    s2.players[me].garbage_capacity + s2.players[me].garbage_oil_hybrid_capacity,
                );
                s2.players[me].uranium_left = s2.players[me]
                    .uranium_left
                    .min(s2.players[me].uranium_capacity);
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
        let gain_elektro = ((best_after_free - base_val) / cash_scale
            * self.weights.auction_bid_ratio)
            .floor() as i32;
        gain_elektro.max(0)
    }

    /// Score all relevant candidate moves at `(g, player_id)` (best-first).
    pub fn rank_candidates(&self, g: &GameState, player_id: u8) -> Vec<(Move, f64)> {
        let legal = available_moves(g, player_id);
        if legal.len() <= 1 {
            return legal.into_iter().map(|m| (m, 0.0)).collect();
        }
        let mut scored: Vec<(Move, f64)> = Vec::with_capacity(legal.len());

        match g.phase {
            Phase::Auction => {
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
                            // Second-price sealed auction: bid our true willingness-to-pay!
                            let target = (fair.max(min_b as i32) as u16).min(max_b);
                            let surplus = (fair as f64) - (min_b as f64);
                            scored.push((Move::Bid(target), surplus));
                            if target > min_b {
                                scored.push((Move::Bid(min_b), surplus - 1.0));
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
                    for mv in legal {
                        let mut sim = g.clone();
                        apply_move(&mut sim, mv.clone(), player_id);
                        let v = eval_position(&sim, player_id, &self.weights);
                        scored.push((mv, v));
                    }
                }
            }
            Phase::Building => {
                let w = &self.weights;
                for mv in legal {
                    let mut sim = g.clone();
                    let extra_geo = if let Move::Build {
                        city_id,
                        price,
                        free_jump,
                    } = mv
                    {
                        let cf = extract_build_candidate_features(
                            g, player_id, city_id, price, free_jump,
                        );
                        let mut b = (cf.expansion_unlocks as f64) * w.expansion_bonus
                            + (cf.blocks_last_slot_for_opponents as f64) * w.block_bonus;
                        if cf.unlocks_nuclear {
                            b += w.nuclear_unlock_bonus;
                        }
                        if cf.is_wien || cf.is_alpine || (cf.is_versailles && g.step == 1) {
                            b += w.special_city_bonus;
                        } else if cf.is_versailles && g.step >= 2 {
                            b -= w.special_city_bonus;
                        }
                        b
                    } else {
                        0.0
                    };
                    apply_move(&mut sim, mv.clone(), player_id);
                    let v = eval_position(&sim, player_id, w) + extra_geo;
                    scored.push((mv, v));
                }
            }
            Phase::Resources => {
                for mv in legal {
                    let mut sim = g.clone();
                    apply_move(&mut sim, mv.clone(), player_id);
                    let v = eval_position(&sim, player_id, &self.weights);
                    scored.push((mv, v));
                }
            }
            Phase::Bureaucracy => {
                let (best_mv, best_val) =
                    choose_exact_bureaucracy_move(g, player_id, &self.weights);
                scored.push((best_mv, best_val));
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
        if g.phase == Phase::Bureaucracy {
            return choose_exact_bureaucracy_move(g, player_id, &self.weights).0;
        }
        let ranked = self.rank_candidates(g, player_id);
        ranked.first().map(|(m, _)| m.clone()).unwrap_or(Move::Pass)
    }
}

/// 4. Round-Horizon Lookahead Bot with exact `fastBid` binary-search willingness-to-pay!
#[derive(Debug, Clone)]
pub struct LookaheadBot {
    pub label: String,
    pub base: ValueTableBot,
    pub beam_width: usize,
    pub rounds_ahead: u16,
}

impl LookaheadBot {
    pub fn new(
        label: impl Into<String>,
        weights: ValueWeights,
        beam_width: usize,
        rounds_ahead: u16,
    ) -> Self {
        Self {
            label: label.into(),
            base: ValueTableBot::with_weights("base", weights),
            beam_width: beam_width.max(2),
            rounds_ahead: rounds_ahead.max(1),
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
        while sim.phase != Phase::GameEnd && sim.round < target_round && steps < 250 {
            let cp = sim.current_players[0];
            let next_mv = self.base.choose_move(&sim, cp, rng);
            apply_move(&mut sim, next_mv, cp);
            steps += 1;
        }
        eval_position(&sim, player_id, &self.base.weights)
    }

    /// Exact binary-search willingness-to-pay for `fastBid` second-price sealed auctions:
    /// finds the highest bid `b*` where winning the chosen plant at price `b*` still beats
    /// passing (and letting the remaining players finish the auction) at the round horizon!
    fn choose_fast_bid_lookahead(&self, g: &GameState, player_id: u8, rng: &mut u64) -> Move {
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

        // Baseline: what happens if I Pass (or if I'm the nominator and can't pass, bid min_b)?
        let v_pass = if has_pass {
            let mut sim = g.clone();
            apply_move(&mut sim, Move::Pass, player_id);
            self.rollout_to_horizon(sim, player_id, target_round, rng)
        } else {
            f64::NEG_INFINITY
        };

        // Helper: simulate winning the auction at exact payment `price` by forcing all other
        // active fastBid bidders to Pass while I bid `price` (evaluating exact marginal value of winning at `price`!).
        let eval_win_at = |price: u16, rng: &mut u64| -> f64 {
            let mut sim = g.clone();
            // Ensure my payment equals `price` when everyone else passes (fastBid charges minimum_bid if 1 bidder,
            // so we temporarily raise minimum_bid to `price` in this hypothetical win-at-`price` probe!).
            sim.minimum_bid = price;
            apply_move(&mut sim, Move::Bid(price), player_id);
            let others: Vec<u8> = sim.current_players.clone();
            for op in others {
                if sim.phase == Phase::Auction && sim.chosen_power_plant.is_some() {
                    apply_move(&mut sim, Move::Pass, op);
                }
            }
            self.rollout_to_horizon(sim, player_id, target_round, rng)
        };

        // First check if even winning at `min_b` beats `v_pass`!
        let v_min = eval_win_at(min_b, rng);
        if has_pass && v_min < v_pass {
            return Move::Pass;
        }

        // Binary search the indifference price `b* ∈ [min_b, max_b]` in <= 8 steps!
        // Note: cap upper search at `min(max_b, min_b + 80)` so we stay fast & sharp.
        let mut lo = min_b;
        let mut hi = max_b.min(min_b.saturating_add(80));
        let mut best_willing = min_b;
        // Compare against `v_pass` (or if nominator who must bid, compare against letting an opponent win at `mid`!).
        let ref_val = if has_pass {
            v_pass
        } else {
            // Nominator reference: value of bidding min_b and letting opponents resolve normally
            let mut sim = g.clone();
            apply_move(&mut sim, Move::Bid(min_b), player_id);
            self.rollout_to_horizon(sim, player_id, target_round, rng)
        };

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

    pub fn rank_candidates_lookahead(
        &self,
        g: &GameState,
        player_id: u8,
        rng: &mut u64,
    ) -> Vec<(Move, f64)> {
        if g.phase == Phase::Bureaucracy {
            let (mv, val) = choose_exact_bureaucracy_move(g, player_id, &self.base.weights);
            return vec![(mv, val)];
        }
        if g.phase == Phase::Auction && g.options.fast_bid && g.chosen_power_plant.is_some() {
            let mv = self.choose_fast_bid_lookahead(g, player_id, rng);
            return vec![(mv, 0.0)];
        }

        let ranked = self.base.rank_candidates(g, player_id);
        if ranked.len() <= 1 || matches!(g.phase, Phase::ColorSelection | Phase::RegionSelection) {
            return ranked;
        }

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
            let v = self.rollout_to_horizon(sim, player_id, target_round, rng);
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
