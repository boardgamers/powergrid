//! Unified, map-agnostic economic feature representation for Power Grid across ALL 28 maps.
//!
//! Instead of exposing raw map IDs or fixed 42-city vectors (which break on 83-city Manhattan,
//! 25-city Bremen, UK&I islands, dual-market Korea/Chile, etc.), this module translates ANY
//! `GameState` into 5 universal economic concepts:
//!   1. Global pace & structural scalars (`GlobalFeatures`)
//!   2. Per-player expansion & fuel curves (`PlayerFeatures`)
//!   3. Uniform power plant tuples (`PlantFeatures`)
//!   4. Uniform building candidate features (`BuildCandidateFeatures`)
//!   5. Fixed-size flat `f32` encodings ready for both heuristic tuning AND Step 4 neural nets!

use crate::available_moves::{
    alpine_cities_owned, build_options, garbage_price, has_cheese_cellar, market_side_of,
    minimum_plant_bid,
};
use crate::board::CityIsland;
use crate::state::{GameState, PlayerState};
use crate::static_data::PlantType;
use crate::step::calculate_max_cities_powered;
use crate::types::{MAX_CITIES, MAX_PLAYERS, MapId, MarketSide, Plant, Variant};

/// Global tempo & structural rule scalars (identical shape on all 28 maps).
#[derive(Debug, Clone, Copy)]
pub struct GlobalFeatures {
    pub phase: u8,
    pub step: u8,
    pub round: u16,
    pub num_players: u8,
    pub cities_to_step2: u8,
    pub cities_to_end_game: u8,
    pub max_cities_any: u8,
    /// `max_cities_any / cities_to_end_game` clamped to `0..=1`.
    pub progress_endgame: f32,
    /// `max_cities_any / cities_to_step2` clamped to `0..=1` (1.0 once step >= 2).
    pub progress_step2: f32,
    pub cards_left: u16,
    pub has_step3: bool,
    pub manhattan_depletion: u8,
    pub manhattan_recycle_len: u8,
    pub manhattan_open_market: bool,
    pub actual_market_min_bid: f32,
    pub actual_market_max_cap: f32,
    pub is_recharged: bool,
    pub plant_discount_active: bool,
    pub is_fast_bid: bool,
    pub actual_market_size: u8,
    pub is_china_annual: bool,
    /// India: `cities_built_in_current_round / (2 * num_players)`, else 0.
    pub india_outage_ratio: f32,
    /// Australia: highest empty uranium mine slot price (2..7), or 0 if full / non-Australia.
    pub australia_mine_price: f32,
}

/// Per-player unified economic & geographic state.
#[derive(Debug, Clone, Copy)]
pub struct PlayerFeatures {
    pub money: f32,
    pub cities_count: u8,
    pub total_plant_capacity: u8,
    pub max_powerable_now: u8,
    pub power_plants_count: u8,
    pub turn_order_rank: u8, // 0 = first in playerOrder, n-1 = last (best for fuel/building!)
    /// Exact cost for this player to buy their 1st, 2nd, 3rd, 4th cube of `[coal, oil, garbage, uranium]` right now.
    /// `99.0` if unavailable / banned / over `maxPriceAvailable`.
    pub marginal_fuel_costs: [[f32; 4]; 4],
    /// Expected resupply cubes/round into this player's accessible market for `[coal, oil, garbage, uranium]`.
    pub effective_resupply: [f32; 4],
    /// Total opponent + own burn demand per round divided by available market cubes (higher = scarcer).
    pub fuel_scarcity: [f32; 4],
    /// Expected fuel cost per round to fire this player's owned plants at their accessible market prices.
    pub expected_round_fuel_cost: f32,
    /// Sorted costs of the 1st..6th cheapest buildable cities right now (`999.0` if none).
    pub cheapest_build_costs: [f32; 6],
    /// Sum of the cheapest `min(3, remaining_to_end)` buildable cities (measures expansion ease).
    pub next3_build_cost: f32,
    /// Number of buildable cities available right now (regardless of money, `< 9999`).
    pub reachable_open_slots: u8,
    /// How many of this player's top-4 cheapest cities are ALSO cheap (<= +10) for at least one opponent.
    pub contested_cheap_cities: u8,
    /// Whether this player is currently allowed to bid on nuclear plants (always true on normal maps).
    pub nuclear_allowed: bool,
    pub has_free_jump_left: bool,
    pub max_plant_printed: u16,
    /// Special map bonuses held by this player.
    pub alpine_cities: u8,
    pub owns_wien: bool,
    pub owns_versailles: bool,
    pub aged_cheese: u8,
    pub mine_cities_sum: u8,
    pub held_fuel_market_value: f32,
    pub fuel_left: [u8; 4],
    pub fuel_capacity: [u8; 4],
}

/// Complete unified state features across all players.
#[derive(Debug, Clone)]
pub struct StateFeatures {
    pub global: GlobalFeatures,
    pub players: [PlayerFeatures; MAX_PLAYERS],
    pub num_players: usize,
}

/// Unified feature vector for a single candidate `Build(city)` move.
#[derive(Debug, Clone, Copy)]
pub struct BuildCandidateFeatures {
    pub city_id: u8,
    pub price: u16,
    pub free_jump: bool,
    /// How many unbuilt neighboring cities become cheaper (or newly reachable) by building here.
    pub expansion_unlocks: f32,
    /// How many opponents can also reach this city cheaply and would be denied its last open slot in this step!
    pub blocks_last_slot_for_opponents: u8,
    /// True if building here unlocks nuclear bidding on Spain/Central Europe/UK&I/Northern Europe.
    pub unlocks_nuclear: bool,
    pub is_wien: bool,
    pub is_alpine: bool,
    pub is_versailles: bool,
    /// True if building here starts a new island on UK&I.
    pub opens_new_island: bool,
    pub triggers_step2: bool,
    pub triggers_endgame: bool,
}

/// Uniform feature tuple for any power plant from `pid`'s perspective.
#[derive(Debug, Clone, Copy)]
pub struct PlantFeatures {
    pub number_x10: u16,
    pub printed_num: f32,
    pub min_bid_now: f32,
    pub effective_cities_powered: f32,
    pub burn_cost: u8,
    pub plant_type: PlantType,
    pub is_mine: bool,
    pub is_ecological: bool,
    pub needs_permit: bool,
    /// Expected fuel cost per round to run this plant at `pid`'s accessible market prices.
    pub round_fuel_cost: f32,
}

/// Compute exact cost for `player` to buy their 1st..4th cube of each fuel `[coal, oil, garbage, uranium]`.
pub fn compute_marginal_fuel_costs(g: &GameState, player: &PlayerState) -> [[f32; 4]; 4] {
    let mut costs = [[99.0f32; 4]; 4];
    let max_price = g
        .board
        .max_price_available
        .map(|m| m[(g.step - 1) as usize])
        .unwrap_or(16);

    let is_dual = g.coal_market_north.is_some();
    let forced_side = if is_dual {
        market_side_of(g, player).or(g.chosen_side)
    } else {
        None
    };
    let allow_south = !is_dual || forced_side != Some(MarketSide::North);
    let allow_north = is_dual && forced_side != Some(MarketSide::South);

    // Coal
    {
        let mut s_m = if allow_south { g.coal_market } else { 0 };
        let mut n_m = if allow_north {
            g.coal_market_north.unwrap_or(0)
        } else {
            0
        };
        let mut storage = if allow_south {
            g.coal_storage.unwrap_or(0)
        } else {
            0
        };
        let mut usa_sup =
            if allow_south && g.variant == Variant::Recharged && g.map_id == MapId::Usa {
                g.coal_supply
            } else {
                0
            };
        for k in 0..4 {
            let p_south = if s_m > 0 {
                let p = g.coal_prices[g.coal_prices.len() - s_m as usize];
                if p <= max_price { Some(p) } else { None }
            } else if usa_sup > 0 && 8 <= max_price {
                Some(8)
            } else {
                None
            };
            let p_storage =
                if storage > 0 && 8 <= max_price && p_south.map(|p| p >= 8).unwrap_or(true) {
                    Some(8)
                } else {
                    None
                };
            let p_north = if n_m > 0 {
                let arr = g.coal_prices_north.as_ref().unwrap();
                let p = arr[arr.len() - n_m as usize];
                if p <= max_price { Some(p) } else { None }
            } else {
                None
            };
            // Pick cheapest available source
            let mut best = u16::MAX;
            let mut src = 0u8;
            if let Some(p) = p_south {
                if p < best {
                    best = p;
                    src = 1;
                }
            }
            if let Some(p) = p_north {
                if p < best {
                    best = p;
                    src = 2;
                }
            }
            if let Some(p) = p_storage {
                if p < best {
                    best = p;
                    src = 3;
                }
            }
            if src == 0 {
                break;
            }
            costs[0][k] = best as f32;
            match src {
                1 => {
                    if s_m > 0 {
                        s_m -= 1;
                    } else {
                        usa_sup -= 1;
                    }
                }
                2 => n_m -= 1,
                3 => storage -= 1,
                _ => {}
            }
        }
    }

    // Oil
    {
        let mut s_m = if allow_south { g.oil_market } else { 0 };
        let mut n_m = if allow_north {
            g.oil_market_north.unwrap_or(0)
        } else {
            0
        };
        for k in 0..4 {
            let p_s = if s_m > 0 {
                let p = g.oil_prices[g.oil_prices.len() - s_m as usize];
                if p <= max_price { Some(p) } else { None }
            } else {
                None
            };
            let p_n = if n_m > 0 {
                let arr = g.oil_prices_north.as_ref().unwrap();
                let p = arr[arr.len() - n_m as usize];
                if p <= max_price { Some(p) } else { None }
            } else {
                None
            };
            match (p_s, p_n) {
                (Some(a), Some(b)) if a <= b => {
                    costs[1][k] = a as f32;
                    s_m -= 1;
                }
                (Some(_), Some(b)) => {
                    costs[1][k] = b as f32;
                    n_m -= 1;
                }
                (Some(a), None) => {
                    costs[1][k] = a as f32;
                    s_m -= 1;
                }
                (None, Some(b)) => {
                    costs[1][k] = b as f32;
                    n_m -= 1;
                }
                (None, None) => break,
            }
        }
    }

    // Garbage
    {
        let closed_s = g.map_id == MapId::MiddleEast && g.step == 1;
        let mut s_m = if allow_south && !closed_s {
            g.garbage_market
        } else {
            0
        };
        let mut n_m = if allow_north {
            g.garbage_market_north.unwrap_or(0)
        } else {
            0
        };
        for k in 0..4 {
            let p_s = if s_m > 0 {
                let raw = g.garbage_prices[g.garbage_prices.len() - s_m as usize];
                let p = garbage_price(g, player, raw);
                if p <= max_price { Some(p) } else { None }
            } else {
                None
            };
            let p_n = if n_m > 0 {
                let arr = g.garbage_prices_north.as_ref().unwrap();
                let p = arr[arr.len() - n_m as usize];
                if p <= max_price { Some(p) } else { None }
            } else {
                None
            };
            match (p_s, p_n) {
                (Some(a), Some(b)) if a <= b => {
                    costs[2][k] = a as f32;
                    s_m -= 1;
                }
                (Some(_), Some(b)) => {
                    costs[2][k] = b as f32;
                    n_m -= 1;
                }
                (Some(a), None) => {
                    costs[2][k] = a as f32;
                    s_m -= 1;
                }
                (None, Some(b)) => {
                    costs[2][k] = b as f32;
                    n_m -= 1;
                }
                (None, None) => break,
            }
        }
    }

    // Uranium (South / main market only)
    if allow_south {
        let mut u_m = g.uranium_market;
        for k in 0..4 {
            if u_m == 0 {
                break;
            }
            let p = g.uranium_prices[g.uranium_prices.len() - u_m as usize];
            if p <= max_price {
                costs[3][k] = p as f32;
                u_m -= 1;
            } else {
                break;
            }
        }
    }

    costs
}

pub fn plant_features_for(
    g: &GameState,
    pid: usize,
    plant: Plant,
    marginal_costs: &[[f32; 4]; 4],
) -> PlantFeatures {
    let p = &g.players[pid];
    let is_mine = g.is_uranium_mine(plant);
    let mut eff_cap = if is_mine {
        0.0
    } else {
        plant.cities_powered as f32
    };
    if g.map_id == MapId::SwitzerlandCustom && plant.plant_type == PlantType::Wind {
        let alpine = alpine_cities_owned(g, p);
        if alpine > 0 {
            eff_cap += 1.0;
        }
    }
    let cost_n = plant.cost as usize;
    let sum_first = |r: usize, n: usize| -> f32 {
        let mut s = 0.0;
        for i in 0..n.min(4) {
            s += marginal_costs[r][i].min(18.0);
        }
        s
    };
    let round_fuel_cost = if is_mine {
        0.0
    } else {
        match plant.plant_type {
            PlantType::Coal => sum_first(0, cost_n),
            PlantType::Oil => sum_first(1, cost_n),
            PlantType::Garbage => {
                let raw = sum_first(2, cost_n);
                if has_cheese_cellar(g) {
                    raw * 0.75
                } else {
                    raw
                }
            }
            PlantType::Uranium => sum_first(3, cost_n),
            PlantType::Hybrid => sum_first(0, cost_n).min(sum_first(1, cost_n)),
            PlantType::GarbageOilHybrid => sum_first(2, cost_n).min(sum_first(1, cost_n)),
            PlantType::Wind | PlantType::Nuclear | PlantType::Step3 => 0.0,
        }
    };
    PlantFeatures {
        number_x10: plant.number_x10,
        printed_num: plant.printed_number() as f32,
        min_bid_now: minimum_plant_bid(g, plant) as f32,
        effective_cities_powered: eff_cap,
        burn_cost: plant.cost,
        plant_type: plant.plant_type,
        is_mine,
        is_ecological: plant.is_ecological(g.options.fusion_ecological),
        needs_permit: g.map_id == MapId::ParisCustom && g.step >= 2,
        round_fuel_cost,
    }
}

fn nuclear_allowed_for_mask(g: &GameState, cities_mask: u128) -> bool {
    match g.map_id {
        MapId::SpainPortugal => {
            let mut m = cities_mask;
            while m != 0 {
                let cid = m.trailing_zeros() as usize;
                m &= m - 1;
                if g.board.cities[cid].region_name != "yellow" {
                    return true;
                }
            }
            false
        }
        MapId::CentralEurope => {
            let mut m = cities_mask;
            while m != 0 {
                let cid = m.trailing_zeros() as usize;
                m &= m - 1;
                if matches!(
                    g.board.cities[cid].region_name.as_str(),
                    "green" | "brown" | "purple"
                ) {
                    return true;
                }
            }
            false
        }
        MapId::UkIreland => {
            let mut m = cities_mask;
            while m != 0 {
                let cid = m.trailing_zeros() as usize;
                m &= m - 1;
                if g.board.cities[cid].region_name != "green" {
                    return true;
                }
            }
            false
        }
        MapId::NorthernEurope => {
            let mut m = cities_mask;
            while m != 0 {
                let cid = m.trailing_zeros() as usize;
                m &= m - 1;
                if matches!(
                    g.board.cities[cid].region_name.as_str(),
                    "purple" | "yellow" | "brown" | "pink"
                ) {
                    return true;
                }
            }
            false
        }
        _ => true,
    }
}

/// Extract unified, map-agnostic `StateFeatures` for `g`.
pub fn extract_state_features(g: &GameState) -> StateFeatures {
    let n = g.num_players();
    let max_cities_any = g.players.iter().map(|p| p.cities_count).max().unwrap_or(0);
    let target_end = g.cities_to_end_game.max(1);
    let target_s2 = g.cities_to_step2.max(1);

    let australia_mine_price = g
        .uranium_mine_market
        .and_then(|m| (0..6).rev().find(|&i| m[i] < 2).map(|i| (i + 2) as f32))
        .unwrap_or(0.0);

    let global = GlobalFeatures {
        phase: g.phase as u8,
        step: g.step,
        round: g.round,
        num_players: n as u8,
        cities_to_step2: g.cities_to_step2,
        cities_to_end_game: g.cities_to_end_game,
        max_cities_any,
        progress_endgame: (max_cities_any as f32 / target_end as f32).clamp(0.0, 1.0),
        progress_step2: if g.step >= 2 {
            1.0
        } else {
            (max_cities_any as f32 / target_s2 as f32).clamp(0.0, 1.0)
        },
        cards_left: g.cards_left,
        has_step3: g.map_id != MapId::Manhattan,
        manhattan_depletion: g.manhattan_depletion,
        manhattan_recycle_len: g.manhattan_recycle_pile.len().min(255) as u8,
        manhattan_open_market: g.map_id == MapId::Manhattan
            && (g.manhattan_open_pending
                || (g.manhattan_depletion >= 2 && g.future_market.is_empty())),
        actual_market_min_bid: g
            .actual_market
            .first()
            .map(|p| minimum_plant_bid(g, *p) as f32)
            .unwrap_or(50.0),
        actual_market_max_cap: g
            .actual_market
            .iter()
            .filter(|p| !g.is_uranium_mine(**p))
            .map(|p| p.cities_powered as f32)
            .fold(0.0f32, f32::max),
        is_recharged: g.variant == Variant::Recharged,
        plant_discount_active: g.plant_discount_active,
        is_fast_bid: g.options.fast_bid,
        actual_market_size: g.actual_market.len() as u8,
        is_china_annual: g.map_id == MapId::China && g.step <= 2,
        india_outage_ratio: if g.map_id == MapId::India {
            (g.cities_built_in_current_round as f32) / ((2 * n) as f32)
        } else {
            0.0
        },
        australia_mine_price,
    };

    // Compute table-wide fuel burn demand once (for scarcity ratio)
    let mut table_demand = [0.0f32; 4];
    for p in &g.players {
        for &pp in &p.power_plants {
            if g.is_uranium_mine(pp) {
                continue;
            }
            let c = pp.cost as f32;
            match pp.plant_type {
                PlantType::Coal => table_demand[0] += c,
                PlantType::Oil => table_demand[1] += c,
                PlantType::Garbage => table_demand[2] += c,
                PlantType::Uranium => table_demand[3] += c,
                PlantType::Hybrid => {
                    table_demand[0] += 0.5 * c;
                    table_demand[1] += 0.5 * c;
                }
                PlantType::GarbageOilHybrid => {
                    table_demand[2] += 0.5 * c;
                    table_demand[1] += 0.5 * c;
                }
                _ => {}
            }
        }
    }

    // Precompute unconstrained build options per player (fast stack Dijkstra) to measure
    // expansion costs AND contested cheap cities across all players!
    let mut player_city_prices: [[u16; MAX_CITIES]; MAX_PLAYERS] =
        [[9999; MAX_CITIES]; MAX_PLAYERS];
    let mut top4_cities: [[u8; 4]; MAX_PLAYERS] = [[255; 4]; MAX_PLAYERS];
    let mut top4_lens: [usize; MAX_PLAYERS] = [0; MAX_PLAYERS];
    let mut open_slots_count: [u8; MAX_PLAYERS] = [0; MAX_PLAYERS];
    let mut cheapest6: [[f32; 6]; MAX_PLAYERS] = [[999.0; 6]; MAX_PLAYERS];

    for pid in 0..n {
        // Use a rich temporary money clone so Dijkstra computes true full-board expansion prices,
        // not truncated at current cash (which could be $0 right after Auction!).
        let mut rich_p = g.players[pid].clone();
        rich_p.money = 9999;
        let opts = build_options(g, &rich_p);
        let mut valid: Vec<(u16, u8)> = Vec::with_capacity(opts.len());
        for opt in opts {
            if opt.price < 9999 {
                let cid = opt.city_id as usize;
                if opt.price < player_city_prices[pid][cid] {
                    player_city_prices[pid][cid] = opt.price;
                }
                valid.push((opt.price, opt.city_id));
            }
        }
        // Deduplicate by city_id (Japan freeJump can emit 2 entries for same city)
        valid.sort_by_key(|&(price, cid)| (price, cid));
        let mut seen = 0u128;
        let mut unique_valid: Vec<(u16, u8)> = Vec::with_capacity(valid.len());
        for (price, cid) in valid {
            if ((seen >> cid) & 1) == 0 {
                seen |= 1u128 << cid;
                unique_valid.push((price, cid));
            }
        }
        open_slots_count[pid] = unique_valid.len().min(255) as u8;
        for (k, &(price, cid)) in unique_valid.iter().take(6).enumerate() {
            cheapest6[pid][k] = price as f32;
            if k < 4 {
                top4_cities[pid][k] = cid;
                top4_lens[pid] = k + 1;
            }
        }
    }

    let p_idx = n - 2;
    let s_idx = (g.step - 1) as usize;
    let wien_id = g.board.city_by_name.get("Wien").copied();
    let versailles_id = g.board.tribute.as_ref().map(|t| t.city_id);

    let dummy = PlayerFeatures {
        money: 0.0,
        cities_count: 0,
        total_plant_capacity: 0,
        max_powerable_now: 0,
        power_plants_count: 0,
        turn_order_rank: 0,
        marginal_fuel_costs: [[99.0; 4]; 4],
        effective_resupply: [0.0; 4],
        fuel_scarcity: [0.0; 4],
        expected_round_fuel_cost: 0.0,
        cheapest_build_costs: [999.0; 6],
        next3_build_cost: 999.0,
        reachable_open_slots: 0,
        contested_cheap_cities: 0,
        nuclear_allowed: true,
        has_free_jump_left: false,
        max_plant_printed: 0,
        alpine_cities: 0,
        owns_wien: false,
        owns_versailles: false,
        aged_cheese: 0,
        mine_cities_sum: 0,
        held_fuel_market_value: 0.0,
        fuel_left: [0; 4],
        fuel_capacity: [0; 4],
    };
    let mut players_out = [dummy; MAX_PLAYERS];

    for pid in 0..n {
        let p = &g.players[pid];
        let marginal_fuel_costs = compute_marginal_fuel_costs(g, p);

        // Accessible market resupply & scarcity
        let side = market_side_of(g, p).or(g.chosen_side);
        let use_north = g.coal_market_north.is_some() && side == Some(MarketSide::North);
        let effective_resupply = if use_north {
            let rn = g.board.resupply_north.unwrap();
            [
                rn[0][p_idx][s_idx] as f32,
                rn[1][p_idx][s_idx] as f32,
                rn[2][p_idx][s_idx] as f32,
                0.0,
            ]
        } else {
            let u_res = if g.variant == Variant::Recharged
                && matches!(g.map_id, MapId::Germany | MapId::Italy)
                && g.card39_bought
            {
                0.0
            } else {
                g.board.resupply[3][p_idx][s_idx] as f32
            };
            [
                g.board.resupply[0][p_idx][s_idx] as f32,
                g.board.resupply[1][p_idx][s_idx] as f32,
                g.board.resupply[2][p_idx][s_idx] as f32,
                u_res,
            ]
        };

        let avail = if use_north {
            [
                g.coal_market_north.unwrap_or(0) as f32,
                g.oil_market_north.unwrap_or(0) as f32,
                g.garbage_market_north.unwrap_or(0) as f32,
                0.0,
            ]
        } else {
            [
                (g.coal_market + g.coal_storage.unwrap_or(0)) as f32,
                g.oil_market as f32,
                g.garbage_market as f32,
                g.uranium_market as f32,
            ]
        };
        let mut fuel_scarcity = [0.0f32; 4];
        for r in 0..4 {
            fuel_scarcity[r] = (table_demand[r] / (avail[r] + 1.0)).min(6.0);
        }

        let mut total_cap: u8 = 0;
        let mut expected_round_fuel_cost = 0.0f32;
        let mut wind_count = 0u8;
        let mut mine_cities_sum = 0u8;
        for &pp in &p.power_plants {
            if g.is_uranium_mine(pp) {
                mine_cities_sum = mine_cities_sum.saturating_add(pp.cities_powered);
                continue;
            }
            if !p.permit_plants.contains(&pp.number_x10) {
                total_cap = total_cap.saturating_add(pp.cities_powered);
            }
            if pp.plant_type == PlantType::Wind {
                wind_count += 1;
            }
            let pf = plant_features_for(g, pid, pp, &marginal_fuel_costs);
            expected_round_fuel_cost += pf.round_fuel_cost;
        }
        let alpine = alpine_cities_owned(g, p);
        if g.map_id == MapId::SwitzerlandCustom {
            total_cap = total_cap.saturating_add(alpine.min(wind_count));
        }

        // Contested cheap cities: how many of my top-4 cheapest cities are cheap for an opponent too?
        let mut contested = 0u8;
        for k in 0..top4_lens[pid] {
            let cid = top4_cities[pid][k] as usize;
            let my_p = player_city_prices[pid][cid];
            let opp_wants = (0..n).any(|op| op != pid && player_city_prices[op][cid] <= my_p + 10);
            if opp_wants {
                contested += 1;
            }
        }

        let need = g.cities_to_end_game.saturating_sub(p.cities_count).min(3) as usize;
        let next3_build_cost = if need == 0 {
            0.0
        } else {
            cheapest6[pid][0..need].iter().copied().sum()
        };

        let held_fuel_market_value = (p.coal_left as f32) * marginal_fuel_costs[0][0].min(10.0)
            + (p.oil_left as f32) * marginal_fuel_costs[1][0].min(10.0)
            + (p.garbage_left as f32) * marginal_fuel_costs[2][0].min(10.0)
            + (p.uranium_left as f32) * marginal_fuel_costs[3][0].min(16.0)
            + (p.aged_cheese_clamped() as f32) * marginal_fuel_costs[2][0].min(10.0) * 0.8;

        let turn_order_rank = g
            .player_order
            .iter()
            .position(|&id| id == pid as u8)
            .unwrap_or(0) as u8;

        players_out[pid] = PlayerFeatures {
            money: p.money as f32,
            cities_count: p.cities_count,
            total_plant_capacity: total_cap,
            max_powerable_now: calculate_max_cities_powered(g, p),
            power_plants_count: p.power_plants.len() as u8,
            turn_order_rank,
            marginal_fuel_costs,
            effective_resupply,
            fuel_scarcity,
            expected_round_fuel_cost,
            cheapest_build_costs: cheapest6[pid],
            next3_build_cost,
            reachable_open_slots: open_slots_count[pid],
            contested_cheap_cities: contested,
            nuclear_allowed: nuclear_allowed_for_mask(g, p.cities_mask),
            has_free_jump_left: g.map_id == MapId::Japan && !p.used_free_jump,
            max_plant_printed: p.max_plant_x10() / 10,
            alpine_cities: alpine,
            owns_wien: wien_id
                .map(|id| ((p.cities_mask >> id) & 1) == 1)
                .unwrap_or(false),
            owns_versailles: versailles_id
                .map(|id| ((p.cities_mask >> id) & 1) == 1)
                .unwrap_or(false),
            aged_cheese: p.aged_cheese_clamped(),
            mine_cities_sum,
            held_fuel_market_value,
            fuel_left: [p.coal_left, p.oil_left, p.garbage_left, p.uranium_left],
            fuel_capacity: [
                p.coal_capacity + p.hybrid_capacity,
                p.oil_capacity + p.hybrid_capacity + p.garbage_oil_hybrid_capacity,
                p.garbage_capacity + p.garbage_oil_hybrid_capacity,
                p.uranium_capacity,
            ],
        };
    }

    StateFeatures {
        global,
        players: players_out,
        num_players: n,
    }
}

/// Extract unified candidate features for a specific `Build(city_id, price, free_jump)` move.
pub fn extract_build_candidate_features(
    g: &GameState,
    pid: u8,
    city_id: u8,
    price: u16,
    free_jump: bool,
) -> BuildCandidateFeatures {
    let p = &g.players[pid as usize];
    let city = &g.board.cities[city_id as usize];

    // Measure expansion unlocks: count unbuilt open neighboring cities with cheap edges from `city_id`.
    let (offsets, edges) = if g.step3_gates_open() {
        if let (Some(o), Some(e)) = (&g.board.step3_adj_offsets, &g.board.step3_adj_edges) {
            (o.as_slice(), e.as_slice())
        } else {
            (g.board.adj_offsets.as_slice(), g.board.adj_edges.as_slice())
        }
    } else {
        (g.board.adj_offsets.as_slice(), g.board.adj_edges.as_slice())
    };
    let mut expansion_unlocks = 0.0f32;
    for edge in &edges[offsets[city_id as usize]..offsets[city_id as usize + 1]] {
        let nb = edge.to as usize;
        let nb_city = &g.board.cities[nb];
        let max_slots = nb_city.step_slots[(g.step - 1) as usize].min(nb_city.num_slots);
        if ((p.cities_mask >> nb) & 1) == 0
            && ((g.blocked_cities >> nb) & 1) == 0
            && g.city_occupancy[nb] < max_slots
        {
            // Cheaper neighbors give higher expansion score (0-cost edge = 1.0, 15-cost edge = 0.4)
            expansion_unlocks += 15.0 / (15.0 + (edge.cost as f32));
        }
    }

    // Check if taking this city fills its last slot for this step, blocking opponents!
    let max_slots = city.step_slots[(g.step - 1) as usize].min(city.num_slots);
    let fills_last_slot = g.city_occupancy[city_id as usize] + 1 >= max_slots;
    let mut blocks_opps = 0u8;
    if fills_last_slot {
        for (op_id, op) in g.players.iter().enumerate() {
            if op_id == pid as usize
                || op.cities_count == 0
                || ((op.cities_mask >> city_id) & 1) == 1
            {
                continue;
            }
            // Fast check: does opponent own any direct neighbor of `city_id`?
            let adj_to_op = edges[offsets[city_id as usize]..offsets[city_id as usize + 1]]
                .iter()
                .any(|e| ((op.cities_mask >> e.to) & 1) == 1);
            if adj_to_op {
                blocks_opps += 1;
            }
        }
    }

    let was_nuke_ok = nuclear_allowed_for_mask(g, p.cities_mask);
    let now_nuke_ok = nuclear_allowed_for_mask(g, p.cities_mask | (1u128 << city_id));
    let opens_new_island = if city.island != CityIsland::None && p.cities_count > 0 {
        let mut has = false;
        let mut m = p.cities_mask;
        while m != 0 {
            let cid = m.trailing_zeros() as usize;
            m &= m - 1;
            if g.board.cities[cid].island == city.island {
                has = true;
                break;
            }
        }
        !has
    } else {
        false
    };

    let new_count = p.cities_count + 1;
    let is_wien = g.map_id == MapId::CentralEurope && city.name == "Wien";
    let is_versailles = g
        .board
        .tribute
        .as_ref()
        .map(|t| t.city_id == city_id)
        .unwrap_or(false);

    BuildCandidateFeatures {
        city_id,
        price,
        free_jump,
        expansion_unlocks,
        blocks_last_slot_for_opponents: blocks_opps,
        unlocks_nuclear: !was_nuke_ok && now_nuke_ok,
        is_wien,
        is_alpine: city.alpine,
        is_versailles,
        opens_new_island,
        triggers_step2: g.step == 1
            && new_count >= g.cities_to_step2
            && !matches!(g.map_id, MapId::MiddleEast | MapId::Manhattan),
        triggers_endgame: new_count >= g.cities_to_end_game,
    }
}

/// Fixed-length flat `f32` encoding of a state from `perspective_pid`'s viewpoint
/// (ready for Step 4 neural network input across ALL 28 maps & 2..6 players!).
pub const FLAT_STATE_DIM: usize = 80;

pub fn encode_flat_state(f: &StateFeatures, perspective_pid: usize) -> [f32; FLAT_STATE_DIM] {
    let mut v = [0.0f32; FLAT_STATE_DIM];
    let g = &f.global;
    let me = &f.players[perspective_pid];

    // [0..16] Global pace & rules
    v[0] = (g.step as f32) / 3.0;
    v[1] = (g.round as f32) / 16.0;
    v[2] = (g.num_players as f32) / 6.0;
    v[3] = g.progress_step2;
    v[4] = g.progress_endgame;
    v[5] = (g.cards_left as f32) / 40.0;
    v[6] = if g.has_step3 { 1.0 } else { 0.0 };
    v[7] = (g.manhattan_depletion as f32) / 2.0;
    v[8] = if g.is_recharged { 1.0 } else { 0.0 };
    v[9] = if g.plant_discount_active { 1.0 } else { 0.0 };
    v[10] = if g.is_fast_bid { 1.0 } else { 0.0 };
    v[11] = (g.actual_market_size as f32) / 6.0;
    v[12] = if g.is_china_annual { 1.0 } else { 0.0 };
    v[13] = g.india_outage_ratio;
    v[14] = g.australia_mine_price / 7.0;
    v[15] = (g.cities_to_end_game as f32) / 21.0;

    // [16..46] Perspective player unified economic state
    let target = (g.cities_to_end_game as f32).max(1.0);
    v[16] = me.money / 100.0;
    v[17] = (me.cities_count as f32) / target;
    v[18] = (me.total_plant_capacity as f32) / target;
    v[19] = (me.max_powerable_now as f32) / target;
    v[20] = (me.power_plants_count as f32) / 4.0;
    v[21] = (me.turn_order_rank as f32) / ((g.num_players.saturating_sub(1)).max(1) as f32);
    v[22] = me.expected_round_fuel_cost / 30.0;
    v[23] = me.cheapest_build_costs[0].min(100.0) / 50.0;
    v[24] = me.cheapest_build_costs[1].min(100.0) / 50.0;
    v[25] = me.cheapest_build_costs[2].min(100.0) / 50.0;
    v[26] = me.next3_build_cost.min(200.0) / 100.0;
    v[27] = (me.reachable_open_slots as f32) / 40.0;
    v[28] = (me.contested_cheap_cities as f32) / 4.0;
    v[29] = if me.nuclear_allowed { 1.0 } else { 0.0 };
    v[30] = (me.alpine_cities as f32) / 4.0;
    v[31] = if me.owns_wien { 1.0 } else { 0.0 };
    v[32] = if me.owns_versailles { 1.0 } else { 0.0 };
    v[33] = (me.aged_cheese as f32) / 6.0;
    v[34] = (me.mine_cities_sum as f32) / 8.0;
    v[35] = me.held_fuel_market_value / 50.0;
    for r in 0..4 {
        v[36 + r] = me.marginal_fuel_costs[r][0].min(20.0) / 16.0;
        v[40 + r] = me.effective_resupply[r] / 9.0;
        v[44 + r] = me.fuel_scarcity[r] / 6.0;
    }

    // [48..64] Best-opponent & mean-opponent summary (permutation-invariant across 2..6 players!)
    let mut best_cities = 0.0f32;
    let mut best_cap = 0.0f32;
    let mut best_pow = 0.0f32;
    let mut best_money = 0.0f32;
    let mut sum_cities = 0.0f32;
    let mut sum_cap = 0.0f32;
    let mut sum_pow = 0.0f32;
    let mut sum_money = 0.0f32;
    let mut best_next3 = 999.0f32;
    let mut opp_cnt = 0.0f32;
    for i in 0..f.num_players {
        if i == perspective_pid {
            continue;
        }
        let op = &f.players[i];
        best_cities = best_cities.max(op.cities_count as f32);
        best_cap = best_cap.max(op.total_plant_capacity as f32);
        best_pow = best_pow.max(op.max_powerable_now as f32);
        best_money = best_money.max(op.money);
        best_next3 = best_next3.min(op.next3_build_cost);
        sum_cities += op.cities_count as f32;
        sum_cap += op.total_plant_capacity as f32;
        sum_pow += op.max_powerable_now as f32;
        sum_money += op.money;
        opp_cnt += 1.0;
    }
    let d = opp_cnt.max(1.0);
    v[48] = best_cities / target;
    v[49] = best_cap / target;
    v[50] = best_pow / target;
    v[51] = best_money / 100.0;
    v[52] = (sum_cities / d) / target;
    v[53] = (sum_cap / d) / target;
    v[54] = (sum_pow / d) / target;
    v[55] = (sum_money / d) / 100.0;
    v[56] = ((me.cities_count as f32) - best_cities) / target;
    v[57] = ((me.max_powerable_now as f32) - best_pow) / target;
    v[58] = (me.money - best_money) / 100.0;
    v[59] = best_next3.min(200.0) / 100.0;
    for r in 0..4 {
        v[60 + r] = (me.fuel_left[r] as f32) / 8.0;
    }
    // [64..72] Phase one-hot + endgame distance & capacity headroom
    v[64] = if g.phase == 3 { 1.0 } else { 0.0 }; // Auction
    v[65] = if g.phase == 4 { 1.0 } else { 0.0 }; // Resources
    v[66] = if g.phase == 5 { 1.0 } else { 0.0 }; // Building
    v[67] = if g.phase == 6 { 1.0 } else { 0.0 }; // Bureaucracy
    v[68] = ((target - (me.cities_count as f32)).max(0.0)) / target;
    v[69] = ((target - best_cities).max(0.0)) / target;
    v[70] = ((me.total_plant_capacity as f32) - (me.cities_count as f32)).clamp(-10.0, 10.0) / 10.0;
    v[71] = (me.fuel_capacity.iter().map(|&x| x as f32).sum::<f32>()) / 20.0;
    // [72..80] Japan free-jump, Manhattan depletion tempo, plant market & turn-order tiebreak features
    let mut best_opp_plant = 0.0f32;
    for i in 0..f.num_players {
        if i != perspective_pid {
            best_opp_plant = best_opp_plant.max(f.players[i].max_plant_printed as f32);
        }
    }
    v[72] = if me.has_free_jump_left { 1.0 } else { 0.0 };
    v[73] = (g.manhattan_recycle_len as f32) / 16.0;
    v[74] = if g.manhattan_open_market { 1.0 } else { 0.0 };
    v[75] = (me.max_plant_printed as f32) / 50.0;
    v[76] = best_opp_plant / 50.0;
    v[77] = g.actual_market_min_bid / 50.0;
    v[78] = g.actual_market_max_cap / 8.0;
    v[79] = ((g.round as f32) - (me.cities_count as f32) * 0.6).clamp(-10.0, 10.0) / 10.0;
    v
}

// === V3 DeepSets Structured State & Candidate Move Encodings ===

pub const MAX_MARKET_SLOTS: usize = 10;
pub const MARKET_PLANT_DIM: usize = 14;
pub const MAX_OPP_SLOTS: usize = 5;
pub const OPP_SEAT_DIM: usize = 20;
pub const CANDIDATE_DIM: usize = 24;

/// Set-structured, permutation-invariant encoding of a Power Grid state from `perspective_pid`'s view.
#[derive(Debug, Clone)]
pub struct StateSetEncoding {
    pub me: [f32; FLAT_STATE_DIM],
    pub market: [[f32; MARKET_PLANT_DIM]; MAX_MARKET_SLOTS],
    pub market_len: usize,
    pub opps: [[f32; OPP_SEAT_DIM]; MAX_OPP_SLOTS],
    pub opps_len: usize,
}

fn encode_market_plant(
    g: &GameState,
    pid: usize,
    pp: Plant,
    marginal: &[[f32; 4]; 4],
    is_actual: bool,
    is_chosen: bool,
) -> [f32; MARKET_PLANT_DIM] {
    let pf = plant_features_for(g, pid, pp, marginal);
    let mut out = [0.0f32; MARKET_PLANT_DIM];
    out[0] = pf.printed_num / 50.0;
    out[1] = pf.min_bid_now / 50.0;
    out[2] = pf.effective_cities_powered / 8.0;
    out[3] = (pf.burn_cost as f32) / 3.0;
    out[4] = pf.round_fuel_cost / 24.0;
    match pf.plant_type {
        PlantType::Coal => out[5] = 1.0,
        PlantType::Oil => out[6] = 1.0,
        PlantType::Garbage => out[7] = 1.0,
        PlantType::Uranium => out[8] = 1.0,
        PlantType::Hybrid | PlantType::GarbageOilHybrid => out[9] = 1.0,
        PlantType::Wind | PlantType::Nuclear => out[10] = 1.0,
        PlantType::Step3 => {}
    }
    out[11] = if is_actual { 1.0 } else { 0.0 };
    out[12] = if pf.is_mine { 1.0 } else { 0.0 };
    out[13] = if is_chosen { 1.0 } else { 0.0 };
    out
}

pub fn extract_set_encoding(
    g: &GameState,
    sf: &StateFeatures,
    perspective_pid: usize,
) -> StateSetEncoding {
    let me = encode_flat_state(sf, perspective_pid);
    let marginal = &sf.players[perspective_pid].marginal_fuel_costs;

    let mut market = [[0.0f32; MARKET_PLANT_DIM]; MAX_MARKET_SLOTS];
    let mut market_len = 0usize;
    if let Some(chosen) = g.chosen_power_plant {
        if market_len < MAX_MARKET_SLOTS {
            market[market_len] =
                encode_market_plant(g, perspective_pid, chosen, marginal, true, true);
            market_len += 1;
        }
    }
    for &pp in &g.actual_market {
        if market_len >= MAX_MARKET_SLOTS {
            break;
        }
        market[market_len] = encode_market_plant(g, perspective_pid, pp, marginal, true, false);
        market_len += 1;
    }
    for &pp in &g.future_market {
        if market_len >= MAX_MARKET_SLOTS {
            break;
        }
        market[market_len] = encode_market_plant(g, perspective_pid, pp, marginal, false, false);
        market_len += 1;
    }

    let target = (sf.global.cities_to_end_game as f32).max(1.0);
    let my_cities = sf.players[perspective_pid].cities_count as f32;
    let my_pow = sf.players[perspective_pid].max_powerable_now as f32;
    let n_denom = (sf.global.num_players.saturating_sub(1)).max(1) as f32;

    let mut opps = [[0.0f32; OPP_SEAT_DIM]; MAX_OPP_SLOTS];
    let mut opps_len = 0usize;
    for pid in 0..sf.num_players {
        if pid == perspective_pid || opps_len >= MAX_OPP_SLOTS {
            continue;
        }
        let op = &sf.players[pid];
        let pl = &g.players[pid];
        let mut burn = [0.0f32; 4];
        for &pp in &pl.power_plants {
            if g.is_uranium_mine(pp) {
                continue;
            }
            let c = pp.cost as f32;
            match pp.plant_type {
                PlantType::Coal => burn[0] += c,
                PlantType::Oil => burn[1] += c,
                PlantType::Garbage => burn[2] += c,
                PlantType::Uranium => burn[3] += c,
                PlantType::Hybrid => {
                    burn[0] += 0.5 * c;
                    burn[1] += 0.5 * c;
                }
                PlantType::GarbageOilHybrid => {
                    burn[2] += 0.5 * c;
                    burn[1] += 0.5 * c;
                }
                _ => {}
            }
        }
        let mut row = [0.0f32; OPP_SEAT_DIM];
        row[0] = op.money / 100.0;
        row[1] = (op.cities_count as f32) / target;
        row[2] = (op.total_plant_capacity as f32) / target;
        row[3] = (op.max_powerable_now as f32) / target;
        row[4] = (op.turn_order_rank as f32) / n_denom;
        row[5] = (op.max_plant_printed as f32) / 50.0;
        row[6] = op.expected_round_fuel_cost / 30.0;
        row[7] = op.next3_build_cost.min(200.0) / 100.0;
        for r in 0..4 {
            row[8 + r] = (op.fuel_left[r] as f32) / 8.0;
            row[12 + r] = burn[r] / 6.0;
        }
        row[16] = if pl.passed || pl.skip_auction {
            1.0
        } else {
            0.0
        };
        row[17] = ((op.cities_count as f32) - my_cities) / target;
        row[18] = ((op.max_powerable_now as f32) - my_pow) / target;
        row[19] = (op.reachable_open_slots as f32) / 40.0;
        opps[opps_len] = row;
        opps_len += 1;
    }

    StateSetEncoding {
        me,
        market,
        market_len,
        opps,
        opps_len,
    }
}

/// Encode ANY legal Power Grid move into a uniform 24-dim feature vector for the Candidate Policy Head.
pub fn encode_candidate_move(
    g: &GameState,
    pid: u8,
    mv: &crate::types::Move,
    vt_delta: f32,
) -> [f32; CANDIDATE_DIM] {
    use crate::types::Move;
    let p = &g.players[pid as usize];
    let money = (p.money.max(1)) as f32;
    let marginal = compute_marginal_fuel_costs(g, p);
    let mut out = [0.0f32; CANDIDATE_DIM];

    match *mv {
        Move::ChoosePowerPlant(nx10) => {
            out[0] = 1.0;
            if let Some(&pp) = g.actual_market.iter().find(|x| x.number_x10 == nx10) {
                let pf = plant_features_for(g, pid as usize, pp, &marginal);
                out[6] = pf.min_bid_now / 100.0;
                out[7] = (pf.min_bid_now / money).min(2.0);
                out[8] = pf.effective_cities_powered / 8.0;
                out[9] = pf.round_fuel_cost / 24.0;
                out[10] = if pf.is_ecological || pf.plant_type == PlantType::Nuclear {
                    1.0
                } else {
                    0.0
                };
                match pf.plant_type {
                    PlantType::Coal | PlantType::Hybrid => out[18] = 1.0,
                    PlantType::Oil => out[19] = 1.0,
                    PlantType::Garbage | PlantType::GarbageOilHybrid => out[20] = 1.0,
                    PlantType::Uranium => out[21] = 1.0,
                    _ => {}
                }
            }
        }
        Move::Bid(b) => {
            out[1] = 1.0;
            let bf = b as f32;
            out[6] = bf / 100.0;
            out[7] = (bf / money).min(2.0);
            if let Some(pp) = g.chosen_power_plant {
                let pf = plant_features_for(g, pid as usize, pp, &marginal);
                // Bid above printed face value (works identically on BOTH fastBid=true and open-outcry fastBid=false!)
                out[11] = ((bf - pf.printed_num).max(0.0) / 30.0).min(3.0);
                // Bid relative to direct bid-over-min_bid
                out[12] = ((bf - (g.minimum_bid as f32)).max(0.0) / 30.0).min(3.0);
                out[8] = pf.effective_cities_powered / 8.0;
                out[9] = pf.round_fuel_cost / 24.0;
                out[10] = if pf.is_ecological || pf.plant_type == PlantType::Nuclear {
                    1.0
                } else {
                    0.0
                };
            } else {
                out[11] = ((bf - (g.minimum_bid as f32)).max(0.0) / 30.0).min(3.0);
            }
        }
        Move::BuyResource { resource, .. } => {
            out[2] = 1.0;
            let r = resource as usize;
            let price = marginal[r][0].min(16.0);
            out[6] = price / 100.0;
            out[7] = (price / money).min(2.0);
            out[18 + r] = 1.0;
        }
        Move::Build {
            city_id,
            price,
            free_jump,
        } => {
            out[3] = 1.0;
            let cf = extract_build_candidate_features(g, pid, city_id, price, free_jump);
            let pf = price as f32;
            out[6] = pf / 100.0;
            out[7] = (pf / money).min(2.0);
            out[13] = (cf.expansion_unlocks / 4.0).min(2.0);
            out[14] = (cf.blocks_last_slot_for_opponents as f32) / 3.0;
            out[15] = if cf.unlocks_nuclear
                || cf.is_wien
                || cf.is_alpine
                || cf.is_versailles
                || cf.opens_new_island
            {
                1.0
            } else {
                0.0
            };
            out[16] = if cf.triggers_step2 { 1.0 } else { 0.0 };
            out[17] = if cf.triggers_endgame { 1.0 } else { 0.0 };
        }
        Move::UsePowerPlant { cities_powered, .. } => {
            out[4] = 1.0;
            out[8] = (cities_powered as f32) / 8.0;
        }
        Move::Pass => {
            out[5] = 1.0;
            out[23] = 1.0;
        }
        Move::DiscardPowerPlant { plant_x10, .. } => {
            out[5] = 1.0;
            out[6] = ((plant_x10 / 10) as f32) / 50.0;
        }
        Move::DiscardResources(r) => {
            out[5] = 1.0;
            out[18 + (r as usize)] = 1.0;
        }
        _ => {
            out[5] = 1.0;
        }
    }

    out[22] = (vt_delta / 40.0).clamp(-3.0, 3.0);
    out
}
