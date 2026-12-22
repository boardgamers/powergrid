//! Exact port of `engine/src/available-moves.ts` covering all 28 maps and all 11 moves.

use crate::board::{CityGrid, CityIsland};
use crate::setup::{PLAYER_COLORS, compute_region_graph, region_pickable};
use crate::state::{GameState, PlayerState};
use crate::static_data::{PlantType, static_data};
use crate::types::{MapId, MarketSide, Move, Phase, Plant, Resource};

#[inline]
pub fn minimum_plant_bid(g: &GameState, plant: Plant) -> u16 {
    if g.plant_discount_active
        && g.actual_market
            .first()
            .map(|p| p.number_x10 == plant.number_x10)
            .unwrap_or(false)
    {
        1
    } else {
        plant.printed_number()
    }
}

#[inline]
pub fn has_cheese_cellar(g: &GameState) -> bool {
    g.map_id == MapId::SwitzerlandCustom
}

pub fn cheese_mix(need: u8, fresh: u8, aged: u8) -> Option<(u8, u8)> {
    let mut best: Option<(u8, u8, u8)> = None; // (aged, fresh, waste)
    for a in 0..=aged {
        let f = need.saturating_sub(2 * a);
        if f > fresh {
            continue;
        }
        let waste = 2 * a + f - need;
        let better = match best {
            None => true,
            Some((ba, bf, bw)) => waste < bw || (waste == bw && (a + f) < (ba + bf)),
        };
        if better {
            best = Some((a, f, waste));
        }
        if 2 * a >= need {
            break;
        }
    }
    best.map(|(a, f, _)| (a, f))
}

pub fn ripen_cheese(g: &GameState, player: &mut PlayerState) -> u8 {
    if !has_cheese_cellar(g) {
        return 0;
    }
    let mut total_room: u8 = 0;
    let mut rested_room: u8 = 0;
    for pp in &player.power_plants {
        if pp.plant_type == PlantType::Garbage {
            let r = 2 * pp.cost;
            total_room += r;
            if player.power_plants_not_used.contains(&pp.number_x10) {
                rested_room += r;
            }
        }
    }
    if rested_room == 0 {
        return 0;
    }
    let aged = player.aged_cheese_clamped();
    let fired_room = total_room - rested_room;
    let aged_in_rested = aged.saturating_sub(fired_room);
    let ripe = (player.garbage_left - aged).min(rested_room.saturating_sub(aged_in_rested));
    if ripe > 0 {
        player.aged_cheese = aged + ripe;
    }
    ripe
}

pub fn alpine_cities_owned(g: &GameState, player: &PlayerState) -> u8 {
    let mut count = 0u8;
    let mut m = player.cities_mask;
    while m != 0 {
        let cid = m.trailing_zeros() as usize;
        m &= m - 1;
        if cid < g.board.num_cities && g.board.cities[cid].alpine {
            count += 1;
        }
    }
    count
}

pub fn alpine_bonus_left(g: &GameState, player: &PlayerState) -> u8 {
    let owned = alpine_cities_owned(g, player);
    if owned == 0 {
        return 0;
    }
    let fired = player
        .power_plants
        .iter()
        .filter(|pp| {
            pp.plant_type == PlantType::Wind
                && !player.power_plants_not_used.contains(&pp.number_x10)
        })
        .count() as u8;
    owned.saturating_sub(fired)
}

pub fn garbage_price(g: &GameState, player: &PlayerState, printed_price: u16) -> u16 {
    if g.map_id != MapId::CentralEurope {
        return printed_price;
    }
    if let Some(&wien_id) = g.board.city_by_name.get("Wien") {
        if ((player.cities_mask >> wien_id) & 1) == 1 {
            return if g.options.wien_free_garbage {
                printed_price.saturating_sub(1)
            } else {
                printed_price.saturating_sub(1).max(1)
            };
        }
    }
    printed_price
}

pub fn market_side_of(g: &GameState, player: &PlayerState) -> Option<MarketSide> {
    if g.map_id != MapId::Chile || g.coal_market_north.is_none() || player.cities_count == 0 {
        return None;
    }
    let mut m = player.cities_mask;
    while m != 0 {
        let cid = m.trailing_zeros() as usize;
        m &= m - 1;
        if cid < g.board.num_cities && g.board.cities[cid].grid == CityGrid::North {
            return Some(MarketSide::North);
        }
    }
    Some(MarketSide::South)
}

#[inline]
pub fn has_garbage_oil_hybrid(player: &PlayerState) -> bool {
    player.garbage_oil_hybrid_capacity > 0
}

#[inline]
pub fn can_store_fuel(player: &PlayerState, coal: u8, oil: u8, garbage: u8) -> bool {
    let co = coal.saturating_sub(player.coal_capacity);
    let oo = oil.saturating_sub(player.oil_capacity);
    let go = garbage.saturating_sub(player.garbage_capacity);
    co <= player.hybrid_capacity
        && go <= player.garbage_oil_hybrid_capacity
        && oo <= (player.hybrid_capacity - co) + (player.garbage_oil_hybrid_capacity - go)
}

#[inline]
pub fn can_store_one_more(player: &PlayerState, r: Resource) -> bool {
    can_store_fuel(
        player,
        player.coal_left + u8::from(r == Resource::Coal),
        player.oil_left + u8::from(r == Resource::Oil),
        player.garbage_left + u8::from(r == Resource::Garbage),
    )
}

pub fn coal_oil_over_capacity(player: &PlayerState) -> Vec<Resource> {
    let mut over = Vec::new();
    let oil_overflow = if player.hybrid_capacity > 0 {
        player.oil_left.saturating_sub(player.oil_capacity)
    } else {
        0
    };
    if player.coal_left > 0
        && (player.coal_capacity + player.hybrid_capacity) < (player.coal_left + oil_overflow)
    {
        over.push(Resource::Coal);
    }
    let coal_overflow = if player.hybrid_capacity > 0 {
        player.coal_left.saturating_sub(player.coal_capacity)
    } else {
        0
    };
    if player.oil_left > 0
        && (player.oil_capacity + player.hybrid_capacity) < (player.oil_left + coal_overflow)
    {
        over.push(Resource::Oil);
    }
    over
}

pub fn fuel_over_capacity(player: &PlayerState) -> Vec<Resource> {
    if can_store_fuel(
        player,
        player.coal_left,
        player.oil_left,
        player.garbage_left,
    ) {
        return Vec::new();
    }
    let mut over = Vec::new();
    if player.coal_left > player.coal_capacity {
        over.push(Resource::Coal);
    }
    if player.oil_left > player.oil_capacity {
        over.push(Resource::Oil);
    }
    if player.garbage_left > player.garbage_capacity {
        over.push(Resource::Garbage);
    }
    over
}

pub fn max_storable(player: &PlayerState, resource: Resource) -> u8 {
    let mut amount = player.resource_left(resource);
    while amount > 0 {
        let (c, o, g) = match resource {
            Resource::Coal => (amount, player.oil_left, player.garbage_left),
            Resource::Oil => (player.coal_left, amount, player.garbage_left),
            Resource::Garbage => (player.coal_left, player.oil_left, amount),
            Resource::Uranium => return player.uranium_capacity.min(player.uranium_left),
        };
        if can_store_fuel(player, c, o, g) {
            break;
        }
        amount -= 1;
    }
    amount
}

/// Whether `player` is banned from bidding on/nominating Uranium plants on nuclear-ban maps.
fn is_nuclear_banned(g: &GameState, player: &PlayerState) -> bool {
    match g.map_id {
        MapId::SpainPortugal => {
            // Every owned city is yellow (note: vacuously true when player has 0 cities!).
            let mut m = player.cities_mask;
            while m != 0 {
                let cid = m.trailing_zeros() as usize;
                m &= m - 1;
                if g.board.cities[cid].region_name != "yellow" {
                    return false;
                }
            }
            true
        }
        MapId::CentralEurope => {
            // Must own at least one city in green/brown/purple.
            let mut m = player.cities_mask;
            while m != 0 {
                let cid = m.trailing_zeros() as usize;
                m &= m - 1;
                if matches!(
                    g.board.cities[cid].region_name.as_str(),
                    "green" | "brown" | "purple"
                ) {
                    return false;
                }
            }
            true
        }
        MapId::UkIreland => {
            // Every owned city is green (vacuously true when 0 cities!).
            let mut m = player.cities_mask;
            while m != 0 {
                let cid = m.trailing_zeros() as usize;
                m &= m - 1;
                if g.board.cities[cid].region_name != "green" {
                    return false;
                }
            }
            true
        }
        MapId::NorthernEurope => {
            // Must own at least one city in purple/yellow/brown/pink.
            let mut m = player.cities_mask;
            while m != 0 {
                let cid = m.trailing_zeros() as usize;
                m &= m - 1;
                if matches!(
                    g.board.cities[cid].region_name.as_str(),
                    "purple" | "yellow" | "brown" | "pink"
                ) {
                    return false;
                }
            }
            true
        }
        _ => false,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BuildOption {
    pub city_id: u8,
    pub price: u16,
    pub free_jump: bool,
}

/// Exact port of `available-moves.ts::buildOptions` (priced before money filter; 9999 = ineligible).
pub fn build_options(g: &GameState, player: &PlayerState) -> Vec<BuildOption> {
    if player.cities_count >= 21 {
        return Vec::new();
    }
    let is_japan = g.map_id == MapId::Japan;
    let n = g.board.num_cities;
    let mut to_build: Vec<BuildOption> = Vec::with_capacity(n + 6);

    if player.cities_count == 0 {
        for cid in 0..n {
            if !is_japan || ((g.board.starting_cities_mask >> cid) & 1) == 1 {
                to_build.push(BuildOption {
                    city_id: cid as u8,
                    price: 0,
                    free_jump: false,
                });
            }
        }
    } else if is_japan && g.round == 1 {
        if !player.used_free_jump {
            for cid in 0..n {
                if ((g.board.starting_cities_mask >> cid) & 1) == 1 {
                    to_build.push(BuildOption {
                        city_id: cid as u8,
                        price: 0,
                        free_jump: false,
                    });
                }
            }
        }
    } else {
        let budget = player.money.max(0).min(u16::MAX as i32) as u16;
        let dist = g
            .board
            .dijkstra_from_mask(player.cities_mask, g.step3_gates_open(), budget);
        for cid in 0..n {
            to_build.push(BuildOption {
                city_id: cid as u8,
                price: dist[cid],
                free_jump: false,
            });
        }
        if is_japan && !player.used_free_jump {
            // Preserve `startingCities` declaration order
            let sd = static_data();
            if let Some(raw_map) = sd.find_map(g.map_id.name(), g.variant.as_str()) {
                if let Some(ref sc) = raw_map.starting_cities {
                    for cname in sc {
                        if let Some(&cid) = g.board.city_by_name.get(cname) {
                            if ((player.cities_mask >> cid) & 1) == 0 {
                                to_build.push(BuildOption {
                                    city_id: cid,
                                    price: 0,
                                    free_jump: true,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // Precompute player islands mask for UK & Ireland
    let mut player_islands_mask = 0u8;
    if g.board.cross_island_surcharge > 0 && player.cities_count > 0 {
        let mut m = player.cities_mask;
        while m != 0 {
            let cid = m.trailing_zeros() as usize;
            m &= m - 1;
            let isl = g.board.cities[cid].island;
            if isl != CityIsland::None {
                player_islands_mask |= 1u8 << (isl as u8);
            }
        }
    }

    for opt in &mut to_build {
        let cid = opt.city_id as usize;
        let city = &g.board.cities[cid];

        if ((g.blocked_cities >> cid) & 1) == 1 || ((g.strikes_mask >> cid) & 1) == 1 {
            opt.price = 9999;
            continue;
        }
        let others = g.city_occupancy[cid];
        let owned = ((player.cities_mask >> cid) & 1) == 1;

        if city.transregional {
            if g.step < 2 {
                opt.price = 9999;
                continue;
            }
            let max_slots = city.step_slots[(g.step - 1) as usize];
            if others >= max_slots || others >= city.num_slots || owned {
                opt.price = 9999;
            } else {
                // Note: transregional cities without explicit slotCosts use 15 (step 2) / 20 (step 3)
                // Check whether city had explicit slotCosts via RawMap? Actually in all 28 maps,
                // Baden-Württemberg's Strasbourg has slotCosts=None, so defaults to [10,15,20].
                // Let's handle both cleanly: transregional fee = if step==3 {20} else {15} when default.
                let fee = if city.slot_costs == [10, 15, 20] && city.num_slots == 3 {
                    if g.step == 3 { 20 } else { 15 }
                } else {
                    city.slot_costs[others as usize]
                };
                opt.price = opt.price.saturating_add(fee);
            }
            continue;
        }

        if city.island != CityIsland::None
            && g.board.cross_island_surcharge > 0
            && player.cities_count > 0
        {
            if (player_islands_mask & (1u8 << (city.island as u8))) == 0 {
                opt.price = if others > 0 {
                    9999
                } else {
                    10 + g.board.cross_island_surcharge
                };
                continue;
            }
        }

        if city.single_occupancy {
            if player.cities_count == 0 || others >= 1 || owned {
                opt.price = 9999;
                continue;
            }
            // Chile border spaces have explicit slotCosts (num_slots == 1, slot_costs[0] == 10);
            // South Africa foreign spaces have no slotCosts (default [10,15,20], num_slots == 3 -> 0 fee).
            let extra = if city.num_slots < 3 {
                city.slot_costs[0]
            } else {
                0
            };
            opt.price = opt.price.saturating_add(extra);
            continue;
        }

        if g.map_id == MapId::Australia && player.cities_count > 0 {
            opt.price = opt.price.min(20);
        }

        if g.map_id == MapId::Manhattan && player.cities_count > 0 {
            opt.price = opt.price.saturating_sub(5);
        }

        let max_slots = city.step_slots[(g.step - 1) as usize];
        if others >= max_slots || others >= city.num_slots || owned {
            opt.price = 9999;
        } else {
            opt.price = opt.price.saturating_add(city.slot_costs[others as usize]);
        }
    }

    to_build
}

/// Generate all legal moves for `player_id` in the current `GameState`.
pub fn available_moves(g: &GameState, player_id: u8) -> Vec<Move> {
    let player = &g.players[player_id as usize];
    let mut moves: Vec<Move> = Vec::new();

    match g.phase {
        Phase::Auction => {
            let held = player.non_mine_plant_count(g.map_id);
            let over_limit = held > 4 || (g.num_players() > 2 && held > 3);
            if over_limit {
                let last_idx = player.power_plants.len().saturating_sub(1);
                for (i, pp) in player.power_plants.iter().enumerate() {
                    if i != last_idx && !g.is_uranium_mine(*pp) {
                        moves.push(Move::DiscardPowerPlant {
                            plant_x10: pp.number_x10,
                            extra: [0; 4],
                        });
                    }
                }
                return moves;
            }

            let mut to_discard = if has_garbage_oil_hybrid(player) {
                fuel_over_capacity(player)
            } else {
                coal_oil_over_capacity(player)
            };
            if !has_garbage_oil_hybrid(player) && player.garbage_capacity < player.garbage_left {
                to_discard.push(Resource::Garbage);
            }
            if player.uranium_capacity < player.uranium_left {
                to_discard.push(Resource::Uranium);
            }
            if !to_discard.is_empty() {
                for r in to_discard {
                    moves.push(Move::DiscardResources(r));
                }
                return moves;
            }

            let banned_nuke = is_nuclear_banned(g, player);
            match g.chosen_power_plant {
                None => {
                    for &pp in &g.actual_market {
                        if player.money >= minimum_plant_bid(g, pp) as i32
                            && (!banned_nuke || pp.plant_type != PlantType::Uranium)
                        {
                            moves.push(Move::ChoosePowerPlant(pp.number_x10));
                        }
                    }
                    if g.round > 1 || g.discount_bonus_player == Some(player.id) {
                        moves.push(Move::Pass);
                    }
                }
                Some(chosen) => {
                    let allow_bid = !banned_nuke || chosen.plant_type != PlantType::Uranium;
                    if allow_bid {
                        let lo = if g.options.fast_bid {
                            Some(g.minimum_bid)
                        } else if let Some(cb) = g.current_bid {
                            if (cb as i32) < player.money {
                                Some(cb + 1)
                            } else {
                                None
                            }
                        } else {
                            Some(g.minimum_bid)
                        };
                        if let Some(start) = lo {
                            let hi = player.money.max(0) as u16;
                            if start <= hi {
                                for b in start..=hi {
                                    moves.push(Move::Bid(b));
                                }
                            }
                        }
                    }
                    if g.options.fast_bid {
                        if Some(player.id) != g.auctioning_player {
                            moves.push(Move::Pass);
                        }
                    } else if g.current_bid.is_some() {
                        moves.push(Move::Pass);
                    }
                }
            }
        }

        Phase::Resources => {
            if g.map_id == MapId::India && g.chosen_resource.is_some() {
                moves.push(Move::Pass);
                return moves;
            }
            let max_price = g
                .board
                .max_price_available
                .map(|m| m[(g.step - 1) as usize])
                .unwrap_or(16);

            let is_dual = g.coal_market_north.is_some();
            let side = (if is_dual {
                market_side_of(g, player)
            } else {
                None
            })
            .or(g.chosen_side);
            let allow_south = !is_dual || side != Some(MarketSide::North);
            let allow_north = is_dual && side != Some(MarketSide::South);

            let go_hybrid = has_garbage_oil_hybrid(player);
            let coal_room = |hyb_used: u8| -> bool {
                if go_hybrid {
                    can_store_one_more(player, Resource::Coal)
                } else {
                    (player.coal_capacity + player.hybrid_capacity) > (hyb_used + player.coal_left)
                }
            };
            let oil_room = |hyb_used: u8| -> bool {
                if go_hybrid {
                    can_store_one_more(player, Resource::Oil)
                } else {
                    (player.oil_capacity + player.hybrid_capacity) > (hyb_used + player.oil_left)
                }
            };
            let garbage_room = || -> bool {
                if go_hybrid {
                    can_store_one_more(player, Resource::Garbage)
                } else {
                    player.garbage_capacity > player.garbage_left
                }
            };

            let oil_hyb_used = if player.hybrid_capacity > 0 {
                player.oil_left.saturating_sub(player.oil_capacity)
            } else {
                0
            };
            let coal_hyb_used = if player.hybrid_capacity > 0 {
                player.coal_left.saturating_sub(player.coal_capacity)
            } else {
                0
            };

            // Coal South / Main
            if allow_south && g.coal_market > 0 {
                let price = g.coal_prices[g.coal_prices.len() - g.coal_market as usize];
                if player.money >= price as i32 && coal_room(oil_hyb_used) && price <= max_price {
                    moves.push(Move::BuyResource {
                        resource: Resource::Coal,
                        side: if is_dual {
                            Some(MarketSide::South)
                        } else {
                            None
                        },
                        from_storage: false,
                    });
                }
            } else if allow_south
                && g.variant == crate::types::Variant::Recharged
                && g.map_id == MapId::Usa
                && g.coal_supply > 0
                && player.money >= 8
                && coal_room(oil_hyb_used)
            {
                moves.push(Move::BuyResource {
                    resource: Resource::Coal,
                    side: None,
                    from_storage: false,
                });
            }

            // South Africa coal storage ($8 when market price >= 8 or empty)
            if allow_south && g.coal_storage.unwrap_or(0) > 0 {
                let market_price = if g.coal_market > 0 {
                    g.coal_prices[g.coal_prices.len() - g.coal_market as usize]
                } else {
                    u16::MAX
                };
                if player.money >= 8
                    && coal_room(oil_hyb_used)
                    && 8 <= max_price
                    && market_price >= 8
                {
                    moves.push(Move::BuyResource {
                        resource: Resource::Coal,
                        side: None,
                        from_storage: true,
                    });
                }
            }

            // Coal North
            if allow_north && g.coal_market_north.unwrap_or(0) > 0 {
                let m = g.coal_market_north.unwrap() as usize;
                let prices = g.coal_prices_north.as_ref().unwrap();
                let price = prices[prices.len() - m];
                if player.money >= price as i32 && coal_room(oil_hyb_used) && price <= max_price {
                    moves.push(Move::BuyResource {
                        resource: Resource::Coal,
                        side: Some(MarketSide::North),
                        from_storage: false,
                    });
                }
            }

            // Oil South
            if allow_south && g.oil_market > 0 {
                let price = g.oil_prices[g.oil_prices.len() - g.oil_market as usize];
                if player.money >= price as i32 && oil_room(coal_hyb_used) && price <= max_price {
                    moves.push(Move::BuyResource {
                        resource: Resource::Oil,
                        side: if is_dual {
                            Some(MarketSide::South)
                        } else {
                            None
                        },
                        from_storage: false,
                    });
                }
            }

            // Oil North
            if allow_north && g.oil_market_north.unwrap_or(0) > 0 {
                let m = g.oil_market_north.unwrap() as usize;
                let prices = g.oil_prices_north.as_ref().unwrap();
                let price = prices[prices.len() - m];
                if player.money >= price as i32 && oil_room(coal_hyb_used) && price <= max_price {
                    moves.push(Move::BuyResource {
                        resource: Resource::Oil,
                        side: Some(MarketSide::North),
                        from_storage: false,
                    });
                }
            }

            // Garbage South
            let garbage_closed = g.map_id == MapId::MiddleEast && g.step == 1;
            if allow_south && g.garbage_market > 0 && !garbage_closed {
                let raw_price =
                    g.garbage_prices[g.garbage_prices.len() - g.garbage_market as usize];
                let price = garbage_price(g, player, raw_price);
                if player.money >= price as i32 && garbage_room() && price <= max_price {
                    moves.push(Move::BuyResource {
                        resource: Resource::Garbage,
                        side: if is_dual {
                            Some(MarketSide::South)
                        } else {
                            None
                        },
                        from_storage: false,
                    });
                }
            }

            // Garbage North
            if allow_north && g.garbage_market_north.unwrap_or(0) > 0 {
                let m = g.garbage_market_north.unwrap() as usize;
                let prices = g.garbage_prices_north.as_ref().unwrap();
                let price = prices[prices.len() - m];
                if player.money >= price as i32 && garbage_room() && price <= max_price {
                    moves.push(Move::BuyResource {
                        resource: Resource::Garbage,
                        side: Some(MarketSide::North),
                        from_storage: false,
                    });
                }
            }

            // Uranium South
            if allow_south && g.uranium_market > 0 {
                let price = g.uranium_prices[g.uranium_prices.len() - g.uranium_market as usize];
                if player.money >= price as i32
                    && player.uranium_capacity > player.uranium_left
                    && price <= max_price
                {
                    moves.push(Move::BuyResource {
                        resource: Resource::Uranium,
                        side: if is_dual {
                            Some(MarketSide::South)
                        } else {
                            None
                        },
                        from_storage: false,
                    });
                }
            }

            moves.push(Move::Pass);
        }

        Phase::Building => {
            for opt in build_options(g, player) {
                if (opt.price as i32) <= player.money && (!g.options.stall_ends || opt.price < 9999)
                {
                    moves.push(Move::Build {
                        city_id: opt.city_id,
                        price: opt.price,
                        free_jump: opt.free_jump,
                    });
                }
            }
            moves.push(Move::Pass);
        }

        Phase::Bureaucracy => {
            let alpine_left = alpine_bonus_left(g, player);
            let mut usable_count = 0usize;
            for &pp in &player.power_plants {
                if g.is_uranium_mine(pp) || !player.power_plants_not_used.contains(&pp.number_x10) {
                    continue;
                }
                match pp.plant_type {
                    PlantType::Coal => {
                        if player.coal_left >= pp.cost {
                            usable_count += 1;
                            moves.push(Move::UsePowerPlant {
                                plant_x10: pp.number_x10,
                                spent: [pp.cost, 0, 0, 0],
                                cities_powered: pp.cities_powered,
                                aged_spent: 0,
                            });
                        }
                    }
                    PlantType::Oil => {
                        if player.oil_left >= pp.cost {
                            usable_count += 1;
                            moves.push(Move::UsePowerPlant {
                                plant_x10: pp.number_x10,
                                spent: [0, pp.cost, 0, 0],
                                cities_powered: pp.cities_powered,
                                aged_spent: 0,
                            });
                        }
                    }
                    PlantType::Garbage => {
                        if has_cheese_cellar(g) {
                            let aged = player.aged_cheese_clamped();
                            if let Some((a, f)) =
                                cheese_mix(pp.cost, player.garbage_left - aged, aged)
                            {
                                usable_count += 1;
                                moves.push(Move::UsePowerPlant {
                                    plant_x10: pp.number_x10,
                                    spent: [0, 0, a + f, 0],
                                    cities_powered: pp.cities_powered,
                                    aged_spent: a,
                                });
                            }
                        } else if player.garbage_left >= pp.cost {
                            usable_count += 1;
                            moves.push(Move::UsePowerPlant {
                                plant_x10: pp.number_x10,
                                spent: [0, 0, pp.cost, 0],
                                cities_powered: pp.cities_powered,
                                aged_spent: 0,
                            });
                        }
                    }
                    PlantType::Uranium => {
                        if player.uranium_left >= pp.cost {
                            usable_count += 1;
                            moves.push(Move::UsePowerPlant {
                                plant_x10: pp.number_x10,
                                spent: [0, 0, 0, pp.cost],
                                cities_powered: pp.cities_powered,
                                aged_spent: 0,
                            });
                        }
                    }
                    PlantType::Wind | PlantType::Nuclear => {
                        usable_count += 1;
                        let bonus = u8::from(pp.plant_type == PlantType::Wind && alpine_left > 0);
                        moves.push(Move::UsePowerPlant {
                            plant_x10: pp.number_x10,
                            spent: [0, 0, 0, 0],
                            cities_powered: pp.cities_powered + bonus,
                            aged_spent: 0,
                        });
                    }
                    PlantType::Hybrid => {
                        if player.coal_left + player.oil_left >= pp.cost {
                            for coal in (0..=pp.cost).rev() {
                                let oil = pp.cost - coal;
                                if coal <= player.coal_left && oil <= player.oil_left {
                                    usable_count += 1;
                                    moves.push(Move::UsePowerPlant {
                                        plant_x10: pp.number_x10,
                                        spent: [coal, oil, 0, 0],
                                        cities_powered: pp.cities_powered,
                                        aged_spent: 0,
                                    });
                                }
                            }
                        }
                    }
                    PlantType::GarbageOilHybrid => {
                        for garbage in (0..=pp.cost).rev() {
                            let oil = pp.cost - garbage;
                            if garbage <= player.garbage_left && oil <= player.oil_left {
                                usable_count += 1;
                                moves.push(Move::UsePowerPlant {
                                    plant_x10: pp.number_x10,
                                    spent: [0, oil, garbage, 0],
                                    cities_powered: pp.cities_powered,
                                    aged_spent: 0,
                                });
                            }
                        }
                    }
                    PlantType::Step3 => {}
                }
            }

            let india_can_pass = g.map_id != MapId::India
                || player.cities_powered >= player.target_cities_powered.unwrap_or(0)
                || usable_count == 0;
            if india_can_pass {
                moves.push(Move::Pass);
            }
        }

        Phase::RegionSelection => {
            let sd = static_data();
            let raw_map = sd.find_map(g.map_id.name(), g.variant.as_str()).unwrap();
            let graph = compute_region_graph(&raw_map.cities, &raw_map.connections);
            let picked = g
                .region_draft
                .as_ref()
                .map(|d| d.picked.as_slice())
                .unwrap_or(&[]);
            for (idx, reg) in graph.regions.iter().enumerate() {
                if region_pickable(g.map_id, &graph, picked, reg) {
                    moves.push(Move::ChooseRegion(idx as u8));
                }
            }
        }

        Phase::ColorSelection => {
            let taken = g
                .color_draft
                .as_ref()
                .map(|d| d.picked.as_slice())
                .unwrap_or(&[]);
            for (idx, color) in PLAYER_COLORS.iter().enumerate() {
                if !taken.iter().any(|t| t == color) {
                    moves.push(Move::ChooseColor(idx as u8));
                }
            }
        }

        Phase::Order | Phase::GameEnd => {}
    }

    moves
}
