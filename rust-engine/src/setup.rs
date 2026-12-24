//! Exact port of `engine/src/engine.ts::setup()` covering all 28 maps, Original & Recharged,
//! all 5 deck modes, region selection, Northern Europe regional swaps, Manhattan blockSpaces,
//! Middle East step-1 market filtering, and chooseColors/chooseRegions drafts.

use crate::board::Board;
use crate::deck::{plant_catalogue, setup_deck_for_map};
use crate::market::{next_card_is_plug, remove_plants_for_middle_east_step1};
use crate::rng::{SeedRandom, js_shuffle};
use crate::state::{ColorDraftState, GameState, PlayerState, RegionDraftState};
use crate::static_data::{RawCity, RawConnection, RawMap, static_data};
use crate::types::{DeckMode, GameOptions, MAX_CITIES, MAX_PLAYERS, MapId, Phase, Plant, Variant};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const REGIONS_IN_PLAY: [usize; 5] = [3, 3, 4, 5, 5];
pub const CITIES_TO_STEP2: [u8; 5] = [10, 7, 7, 7, 6];
pub const CITIES_TO_STEP2_BW: [u8; 5] = [9, 6, 6, 6, 5];
pub const CITIES_TO_STEP2_BREMEN: [u8; 5] = [5, 5, 5, 5, 4];

pub const CITIES_TO_END: [u8; 5] = [21, 17, 17, 15, 14];
pub const CITIES_TO_END_SA: [u8; 5] = [18, 17, 17, 15, 14];
pub const CITIES_TO_END_BREMEN: [u8; 5] = [13, 13, 13, 12, 11];
pub const CITIES_TO_END_MANHATTAN: [u8; 5] = [18, 17, 17, 15, 14];

pub const PLAYER_COLORS: [&str; 6] = [
    "limegreen",
    "mediumorchid",
    "red",
    "dodgerblue",
    "yellow",
    "brown",
];

pub struct RegionGraph {
    pub regions: Vec<String>,
    pub region_connections: Vec<Vec<String>>,
    pub region_island: HashMap<String, String>,
}

pub fn compute_region_graph(cities: &[RawCity], connections: &[RawConnection]) -> RegionGraph {
    let mut regions: Vec<String> = Vec::new();
    for c in cities {
        if !c.region.is_empty() && !regions.contains(&c.region) {
            regions.push(c.region.clone());
        }
    }
    let city_region: HashMap<&str, &str> = cities
        .iter()
        .map(|c| (c.name.as_str(), c.region.as_str()))
        .collect();

    let mut pairs: Vec<(&str, &str)> = Vec::new();
    for con in connections {
        if con.ignore_for_regions {
            continue;
        }
        if let (Some(&r0), Some(&r1)) = (
            city_region.get(con.nodes[0].as_str()),
            city_region.get(con.nodes[1].as_str()),
        ) {
            pairs.push((r0, r1));
        }
    }

    let region_connections: Vec<Vec<String>> = regions
        .iter()
        .map(|r1| {
            regions
                .iter()
                .filter(|r2| {
                    r1 != *r2
                        && pairs.iter().any(|&(a, b)| {
                            (a == r1 && b == r2.as_str()) || (b == r1 && a == r2.as_str())
                        })
                })
                .cloned()
                .collect()
        })
        .collect();

    let mut region_island = HashMap::new();
    for c in cities {
        if let Some(ref isl) = c.island {
            region_island
                .entry(c.region.clone())
                .or_insert_with(|| isl.clone());
        }
    }

    RegionGraph {
        regions,
        region_connections,
        region_island,
    }
}

pub fn region_pickable(
    map_id: MapId,
    graph: &RegionGraph,
    picked: &[String],
    region: &str,
) -> bool {
    if picked.iter().any(|p| p == region) {
        return false;
    }
    if picked.is_empty() {
        return true;
    }
    let Some(idx) = graph.regions.iter().position(|r| r == region) else {
        return false;
    };
    if graph.region_connections[idx]
        .iter()
        .any(|nb| picked.iter().any(|p| p == nb))
    {
        return true;
    }
    if map_id == MapId::UkIreland {
        let target_island = graph.region_island.get(region);
        let started = picked
            .iter()
            .any(|p| graph.region_island.get(p) == target_island);
        if !started {
            return true;
        }
    }
    if map_id == MapId::Australia {
        return true;
    }
    false
}

pub fn filter_map_to_regions(
    raw: &RawMap,
    play_regions: &HashSet<String>,
    num_players: usize,
) -> (Vec<RawCity>, Vec<RawConnection>, Option<Vec<RawConnection>>) {
    let mut kept_names: HashSet<&str> = HashSet::new();
    let mut cities: Vec<RawCity> = Vec::new();
    for c in &raw.cities {
        if play_regions.contains(&c.region)
            && c.min_players
                .map(|m| num_players >= m as usize)
                .unwrap_or(true)
        {
            kept_names.insert(c.name.as_str());
            cities.push(c.clone());
        }
    }
    // Retain regionless cities (e.g. Chile's Salta) connected to at least one retained city.
    for c in &raw.cities {
        if c.region.is_empty()
            && c.min_players
                .map(|m| num_players >= m as usize)
                .unwrap_or(true)
        {
            let connected = raw.connections.iter().any(|con| {
                (con.nodes[0] == c.name && kept_names.contains(con.nodes[1].as_str()))
                    || (con.nodes[1] == c.name && kept_names.contains(con.nodes[0].as_str()))
            });
            if connected {
                kept_names.insert(c.name.as_str());
                cities.push(c.clone());
            }
        }
    }
    // Preserve exact original city order from `raw.cities`!
    let final_cities: Vec<RawCity> = raw
        .cities
        .iter()
        .filter(|c| kept_names.contains(c.name.as_str()))
        .cloned()
        .collect();

    let connections: Vec<RawConnection> = raw
        .connections
        .iter()
        .filter(|con| {
            kept_names.contains(con.nodes[0].as_str()) && kept_names.contains(con.nodes[1].as_str())
        })
        .cloned()
        .collect();

    let step3_connections = raw.step3_connections.as_ref().map(|s3| {
        s3.iter()
            .filter(|con| {
                kept_names.contains(con.nodes[0].as_str())
                    && kept_names.contains(con.nodes[1].as_str())
            })
            .cloned()
            .collect()
    });

    (final_cities, connections, step3_connections)
}

/// Exact port of `engine.ts::applyRegionalPowerPlants` (Northern Europe).
pub fn apply_regional_power_plants(
    raw: &RawMap,
    map_id: MapId,
    play_regions_in_order: &[String],
    actual_market: &mut Vec<Plant>,
    future_market: &mut Vec<Plant>,
    power_plants_deck: &mut Vec<Plant>,
    seed: &str,
    deck: DeckMode,
) {
    let Some(ref rpp_map) = raw.regional_power_plants else {
        return;
    };
    let mut regional_rng = SeedRandom::new(&format!("{seed}-regional"));
    let actual_size = actual_market.len();
    let market_size = actual_market.len() + future_market.len();
    let shuffled = deck.is_shuffled();
    let catalogue = plant_catalogue(map_id, deck);

    for region in play_regions_in_order {
        let Some(replacements) = rpp_map.get(region) else {
            continue;
        };
        for raw_pp in replacements {
            let pp = Plant::from_f64_number(
                raw_pp.number,
                crate::static_data::PlantType::from_u8(raw_pp.plant_type),
                raw_pp.cost,
                raw_pp.cities_powered,
                raw_pp.storage,
            );
            if shuffled {
                let printed = pp.printed_number();
                let mut replaced = false;
                for list in [
                    &mut *actual_market,
                    &mut *future_market,
                    &mut *power_plants_deck,
                ] {
                    let mut i = 0;
                    while i < list.len() {
                        if list[i].printed_number() == printed {
                            if !replaced {
                                list[i] = pp;
                                replaced = true;
                                i += 1;
                            } else {
                                list.remove(i);
                            }
                        } else {
                            i += 1;
                        }
                    }
                }
                if !replaced {
                    let idx = 1
                        + (regional_rng.next_f64()
                            * (power_plants_deck.len().saturating_sub(1)) as f64)
                            .floor() as usize;
                    power_plants_deck.insert(idx.min(power_plants_deck.len()), pp);
                }
            } else {
                for list in [
                    &mut *actual_market,
                    &mut *future_market,
                    &mut *power_plants_deck,
                ] {
                    for slot in list.iter_mut() {
                        if slot.number_x10 == pp.number_x10 {
                            *slot = pp;
                        }
                    }
                }
                if !catalogue.iter().any(|c| c.number_x10 == pp.number_x10) {
                    let idx = 1
                        + (regional_rng.next_f64()
                            * (power_plants_deck.len().saturating_sub(1)) as f64)
                            .floor() as usize;
                    power_plants_deck.insert(idx.min(power_plants_deck.len()), pp);
                }
            }
        }
    }

    if shuffled {
        while actual_market.len() + future_market.len() < market_size && power_plants_deck.len() > 1
        {
            future_market.push(power_plants_deck.remove(0));
        }
        let mut combined = std::mem::take(actual_market);
        combined.append(future_market);
        combined.sort_by_key(|p| p.number_x10);
        let split = actual_size.min(combined.len());
        *future_market = combined.split_off(split);
        *actual_market = combined;
    }
}

/// Exact port of `maps/manhattan.ts::blockSpaces`.
fn manhattan_block_spaces(
    num_players: usize,
    cities: &[crate::board::CityInfo],
    rng: &mut SeedRandom,
) -> u128 {
    if num_players >= 5 {
        return 0;
    }
    let mult = if num_players <= 3 { 2 } else { 1 };
    let tiers: [(u16, usize); 6] = [
        (10, 3 * mult),
        (15, 3 * mult),
        (20, 2 * mult),
        (25, 2 * mult),
        (30, 2 * mult),
        (35, 2 * mult),
    ];
    let mut blocked = 0u128;
    for (price, count) in tiers {
        let candidates: Vec<u8> = cities
            .iter()
            .filter(|c| c.slot_costs[0] == price)
            .map(|c| c.id)
            .collect();
        let s = rng.next_seed_string();
        let shuf = js_shuffle(&candidates, &s);
        for &cid in shuf.iter().take(count) {
            blocked |= 1u128 << cid;
        }
    }
    blocked
}

/// Exact port of `engine/src/engine.ts::setup`.
pub fn setup(num_players: usize, options: GameOptions, seed: &str) -> GameState {
    assert!((2..=6).contains(&num_players), "num_players must be 2..=6");
    let sd = static_data();
    let mut rng = SeedRandom::new(seed);
    let variant = options.variant;

    // 1. Resolve map ('Random' excludes Chile and custom maps).
    let map_id = match options.map {
        Some(id) => id,
        None => {
            let mut map_rng = SeedRandom::new(&format!("{seed}-map"));
            let pool: Vec<&str> = sd
                .standard_map_order
                .iter()
                .map(|s| s.as_str())
                .filter(|&name| name != "Chile")
                .collect();
            let idx = (map_rng.next_f64() * pool.len() as f64).floor() as usize;
            MapId::from_name(pool[idx]).expect("valid map name")
        }
    };
    let raw_map = sd
        .find_map(map_id.name(), variant.as_str())
        .expect("map exists in static_data");

    // 2. Resolve powerPlantDeck.
    let deck_mode = if options.random_deck {
        let mut deck_rng = SeedRandom::new(&format!("{seed}-deck"));
        let idx = (deck_rng.next_f64() * 3.0).floor() as usize;
        match idx {
            0 => DeckMode::Standard,
            1 => DeckMode::Deck1,
            _ => DeckMode::Deck2,
        }
    } else if let Some(explicit) = options.power_plant_deck {
        explicit
    } else if options.alternate_power_plants
        && matches!(map_id, MapId::Europe | MapId::NorthAmerica)
    {
        DeckMode::Deck2
    } else {
        DeckMode::Standard
    };

    let sample_shuffled = deck_mode == DeckMode::Shuffled && options.shuffled_sample;
    let effective_fusion_eco = if options.legacy_ecological {
        true
    } else {
        options.fusion_ecological
    };

    // 3. Build deck BEFORE region selection / blockSpaces.
    let mut deck_res = setup_deck_for_map(
        map_id,
        num_players,
        variant,
        &mut rng,
        options.use_new_recharged_setup,
        deck_mode,
        effective_fusion_eco,
        sample_shuffled,
    );

    let p = num_players - 2;

    // 4. Region selection (normal path).
    let graph = compute_region_graph(&raw_map.cities, &raw_map.connections);
    let regions_needed = REGIONS_IN_PLAY[p].min(graph.regions.len());
    let mut pending_region_draft: Option<RegionDraftState> = None;

    let (active_cities, active_connections, active_step3_connections) = if options.choose_regions
        && graph.regions.len() > regions_needed
    {
        pending_region_draft = Some(RegionDraftState {
            regions_needed: regions_needed as u8,
            picked: raw_map.fixed_regions.clone(),
        });
        (
            raw_map.cities.clone(),
            raw_map.connections.clone(),
            raw_map.step3_connections.clone(),
        )
    } else {
        let mut play_regions_order: Vec<String> = raw_map.fixed_regions.clone();
        let mut play_regions_set: HashSet<String> = play_regions_order.iter().cloned().collect();
        while play_regions_set.len() != regions_needed {
            let idx = (rng.next_f64() * graph.regions.len() as f64).floor() as usize;
            let region = &graph.regions[idx];
            if region_pickable(map_id, &graph, &play_regions_order, region) {
                play_regions_order.push(region.clone());
                play_regions_set.insert(region.clone());
                if map_id == MapId::Italy
                    && play_regions_set.contains("red")
                    && play_regions_set.contains("green")
                    && play_regions_set.contains("blue")
                {
                    play_regions_order.clear();
                    play_regions_set.clear();
                }
            }
        }
        let filtered = filter_map_to_regions(raw_map, &play_regions_set, num_players);
        apply_regional_power_plants(
            raw_map,
            map_id,
            &play_regions_order,
            &mut deck_res.actual_market,
            &mut deck_res.future_market,
            &mut deck_res.power_plants_deck,
            seed,
            deck_mode,
        );
        filtered
    };

    let board = Arc::new(Board::compile(
        map_id,
        raw_map,
        &active_cities,
        &active_connections,
        active_step3_connections.as_deref(),
    ));

    // 5. Initial resource markets & supplies.
    let start_res: [u8; 4] =
        if variant == Variant::Recharged && options.recharged_starting_resources {
            raw_map
                .starting_resources_recharged
                .as_ref()
                .map(|v| [v[0], v[1], v[2], v[3]])
                .unwrap_or([24, 18, 9, 2])
        } else {
            raw_map
                .starting_resources_original
                .as_ref()
                .map(|v| [v[0], v[1], v[2], v[3]])
                .unwrap_or([24, 18, if variant == Variant::Original { 6 } else { 9 }, 2])
        };
    let start_supply: [u8; 4] = raw_map
        .starting_supply
        .as_ref()
        .map(|v| [v[0], v[1], v[2], v[3]])
        .unwrap_or([24, 24, 24, 12]);
    let north_res = raw_map
        .starting_resources_north
        .as_ref()
        .map(|v| [v[0], v[1], v[2]]);

    let coal_supply = start_supply[0]
        .saturating_sub(start_res[0])
        .saturating_sub(north_res.map(|n| n[0]).unwrap_or(0));
    let oil_supply = start_supply[1]
        .saturating_sub(start_res[1])
        .saturating_sub(north_res.map(|n| n[1]).unwrap_or(0));
    let garbage_supply = start_supply[2]
        .saturating_sub(start_res[2])
        .saturating_sub(north_res.map(|n| n[2]).unwrap_or(0));
    let uranium_supply = start_supply[3].saturating_sub(start_res[3]);

    let cities_to_step2 = match map_id {
        MapId::BadenWuerttemberg => CITIES_TO_STEP2_BW[p],
        MapId::Bremen => CITIES_TO_STEP2_BREMEN[p],
        _ => CITIES_TO_STEP2[p],
    };
    let cities_to_end_game = match map_id {
        MapId::SouthAfrica => CITIES_TO_END_SA[p],
        MapId::Bremen => CITIES_TO_END_BREMEN[p],
        MapId::Manhattan => CITIES_TO_END_MANHATTAN[p],
        MapId::UkIreland if num_players == 2 => CITIES_TO_END[p].min(board.num_cities as u8),
        _ => CITIES_TO_END[p],
    };

    let plant_discount_active = variant == Variant::Recharged
        && !matches!(
            map_id,
            MapId::China | MapId::Russia | MapId::BadenWuerttemberg
        );

    let known_power_plant_deck = {
        let mut v = deck_res.actual_market.clone();
        v.extend_from_slice(&deck_res.future_market);
        v
    };
    let cards_left = deck_res.power_plants_deck.len() as u16;

    let players: Vec<PlayerState> = (0..num_players as u8).map(PlayerState::new).collect();
    let player_order: Vec<u8> = (0..num_players as u8).collect();

    let mut resolved_options = options;
    resolved_options.map = Some(map_id);
    resolved_options.power_plant_deck = Some(deck_mode);

    let mut g = GameState {
        coal_prices: board.coal_prices.clone(),
        oil_prices: board.oil_prices.clone(),
        garbage_prices: board.garbage_prices.clone(),
        uranium_prices: board.uranium_prices.clone(),
        coal_prices_north: board.coal_prices_north.clone(),
        oil_prices_north: board.oil_prices_north.clone(),
        garbage_prices_north: board.garbage_prices_north.clone(),
        board,
        map_id,
        variant,
        deck_mode,
        options: resolved_options,
        seed: seed.to_string(),
        players,
        player_order,
        current_players: vec![0],
        city_occupancy: [0u8; MAX_CITIES],
        blocked_cities: 0,
        power_plants_deck: deck_res.power_plants_deck,
        actual_market: deck_res.actual_market,
        future_market: deck_res.future_market,
        set_aside_plants: deck_res.set_aside_plants,
        held_power_plants: deck_res.held_power_plants,
        known_power_plant_deck,
        known_power_plant_deck_step3: Vec::new(),
        power_plant_deck_after_step3: None,
        manhattan_recycle_pile: Vec::new(),
        coal_supply,
        oil_supply,
        garbage_supply,
        uranium_supply,
        coal_market: start_res[0],
        oil_market: start_res[1],
        garbage_market: start_res[2],
        uranium_market: start_res[3],
        coal_storage: if map_id == MapId::SouthAfrica {
            Some(0)
        } else {
            None
        },
        uranium_mine_market: if map_id == MapId::Australia {
            Some([2, 2, 2, 2, 2, 2])
        } else {
            None
        },
        coal_market_north: north_res.map(|n| n[0]),
        oil_market_north: north_res.map(|n| n[1]),
        garbage_market_north: north_res.map(|n| n[2]),
        step: 1,
        phase: Phase::Auction,
        round: 1,
        new_turn: true,
        chosen_power_plant: None,
        chosen_resource: None,
        chosen_side: None,
        current_bid: None,
        auctioning_player: None,
        highest_bidders: Vec::new(),
        auction_skips: 0,
        minimum_bid: 0,
        plant_discount_active,
        auction_used_plant_discount: false,
        auction_previous_plant_discount_active: plant_discount_active,
        auction_previous_card39_bought: false,
        discount_bonus_player: None,
        pending_market_refill: false,
        discard_smallest_plant: false,
        next_card_weak: variant == Variant::Recharged,
        cards_left,
        card39_bought: false,
        fast_bid_moves: [None; MAX_PLAYERS],
        fast_bid_count: 0,
        cities_to_step2,
        cities_to_end_game,
        cities_built_in_current_round: 0,
        manhattan_depletion: 0,
        manhattan_open_pending: false,
        middle_east_step2_next: false,
        middle_east_step3_drawn_once: false,
        strikes_mask: 0,
        strike_notice_mask: 0,
        region_draft: None,
        color_draft: None,
    };

    if map_id == MapId::MiddleEast {
        remove_plants_for_middle_east_step1(&mut g);
        g.cards_left = g.power_plants_deck.len() as u16;
        g.next_card_weak = next_card_is_plug(&g);
    }

    if let Some(draft) = pending_region_draft {
        g.phase = Phase::RegionSelection;
        g.region_draft = Some(draft);
    }

    if g.options.choose_colors {
        g.phase = Phase::ColorSelection;
        g.color_draft = Some(ColorDraftState { picked: Vec::new() });
        crate::step::advance_color_draft(&mut g);
    }

    if raw_map.has_block_spaces && map_id == MapId::Manhattan {
        g.blocked_cities = manhattan_block_spaces(num_players, &g.board.cities, &mut rng);
    }

    g
}
