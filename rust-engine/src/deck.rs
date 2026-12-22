//! Power plant catalogues, deck changes, and all 14 map-specific `setupDeck` hooks.
//! 100% RNG-call-order parity with `engine/src/powerPlants.ts`, `deckChanges.ts`,
//! `engine.ts::defaultSetupDeck`, and `engine/src/maps/*.ts::setupDeck`.

use crate::rng::{SeedRandom, js_shuffle};
use crate::static_data::{PlantType, RawPowerPlant, static_data};
use crate::types::{DeckMode, MapId, Plant, Variant};
use std::collections::HashSet;

pub struct DeckSetupResult {
    pub actual_market: Vec<Plant>,
    pub future_market: Vec<Plant>,
    pub power_plants_deck: Vec<Plant>,
    pub set_aside_plants: Vec<Plant>,
    pub held_power_plants: Vec<Plant>,
}

fn convert_plants(raw: &[RawPowerPlant]) -> Vec<Plant> {
    raw.iter()
        .map(|p| {
            Plant::from_f64_number(
                p.number,
                PlantType::from_u8(p.plant_type),
                p.cost,
                p.cities_powered,
                p.storage,
            )
        })
        .collect()
}

fn india_catalogue(plants: &[Plant], removed_x10: &[u16]) -> Vec<Plant> {
    plants
        .iter()
        .filter(|pp| !removed_x10.contains(&pp.number_x10))
        .map(|&pp| {
            if pp.plant_type == PlantType::Garbage {
                Plant {
                    storage: 2 * pp.cost,
                    cost: pp.cost + 1,
                    ..pp
                }
            } else {
                pp
            }
        })
        .collect()
}

/// Full catalogue before `dealtCatalogue` sampling (`powerPlants.ts::plantCatalogue`).
pub fn plant_catalogue(map_id: MapId, deck: DeckMode) -> Vec<Plant> {
    let sd = static_data();
    let std_p = convert_plants(&sd.decks.standard);
    let d1_p = convert_plants(&sd.decks.deck1);
    let d2_p = convert_plants(&sd.decks.deck2);

    if deck.is_shuffled() {
        let mut combined: Vec<Plant> = Vec::with_capacity(127);
        for &p in &std_p {
            if !p.is_step3() {
                combined.push(p);
            }
        }
        for &p in &d1_p {
            if !p.is_step3() {
                combined.push(Plant {
                    number_x10: p.number_x10 + 1,
                    ..p
                });
            }
        }
        for &p in &d2_p {
            if !p.is_step3() {
                combined.push(Plant {
                    number_x10: p.number_x10 + 2,
                    ..p
                });
            }
        }
        combined.sort_by_key(|p| p.number_x10);
        for &p in &std_p {
            if p.is_step3() {
                combined.push(p);
            }
        }
        if map_id == MapId::India {
            india_catalogue(&combined, &[])
        } else {
            combined
        }
    } else if map_id == MapId::India {
        match deck {
            DeckMode::Standard => india_catalogue(&std_p, &[110]),
            DeckMode::Deck1 => india_catalogue(&d1_p, &[80]),
            DeckMode::Deck2 => india_catalogue(&d2_p, &[130]),
            _ => unreachable!(),
        }
    } else {
        match deck {
            DeckMode::Standard => std_p,
            DeckMode::Deck1 => d1_p,
            DeckMode::Deck2 => d2_p,
            _ => unreachable!(),
        }
    }
}

/// Exact port of `powerPlants.ts::dealtCatalogue`.
pub fn dealt_catalogue(
    map_id: MapId,
    deck: DeckMode,
    rng: &mut SeedRandom,
    sample: bool,
) -> Vec<Plant> {
    let catalogue = plant_catalogue(map_id, deck);
    if deck == DeckMode::Shuffled && sample {
        const STANDARD_PLUG_PLANTS: usize = 13;
        const STANDARD_SOCKET_PLANTS: usize = 29;
        let non_step3: Vec<Plant> = catalogue
            .iter()
            .copied()
            .filter(|p| !p.is_step3())
            .collect();
        let plug_pool: Vec<Plant> = non_step3
            .iter()
            .copied()
            .filter(|p| p.is_plug(deck))
            .collect();
        let socket_pool: Vec<Plant> = non_step3
            .iter()
            .copied()
            .filter(|p| !p.is_plug(deck))
            .collect();
        let seed1 = rng.next_seed_string();
        let plug = &js_shuffle(&plug_pool, &seed1)[..STANDARD_PLUG_PLANTS];
        let seed2 = rng.next_seed_string();
        let socket = &js_shuffle(&socket_pool, &seed2)[..STANDARD_SOCKET_PLANTS];
        let mut out: Vec<Plant> =
            Vec::with_capacity(STANDARD_PLUG_PLANTS + STANDARD_SOCKET_PLANTS + 1);
        out.extend_from_slice(plug);
        out.extend_from_slice(socket);
        out.sort_by_key(|p| p.number_x10);
        for &p in &catalogue {
            if p.is_step3() {
                out.push(p);
            }
        }
        return out;
    }
    if deck != DeckMode::ShuffledUnique {
        return catalogue;
    }
    // Group by floor(number) in insertion order (including Step 3!)
    let mut keys: Vec<u16> = Vec::new();
    let mut groups: Vec<Vec<Plant>> = Vec::new();
    for pp in catalogue {
        let printed = pp.printed_number();
        if let Some(pos) = keys.iter().position(|&k| k == printed) {
            groups[pos].push(pp);
        } else {
            keys.push(printed);
            groups.push(vec![pp]);
        }
    }
    groups
        .into_iter()
        .map(|opts| {
            let idx = (rng.next_f64() * opts.len() as f64).floor() as usize;
            opts[idx]
        })
        .collect()
}

fn for_deck(std_list: &[u16], d1_list: &[u16], d2_list: &[u16], deck: DeckMode) -> Vec<u16> {
    match deck {
        DeckMode::Standard => std_list.iter().map(|&n| n * 10).collect(),
        DeckMode::Deck1 => d1_list.iter().map(|&n| n * 10).collect(),
        DeckMode::Deck2 => d2_list.iter().map(|&n| n * 10).collect(),
        DeckMode::Shuffled | DeckMode::ShuffledUnique => {
            let mut out = Vec::with_capacity(std_list.len() + d1_list.len() + d2_list.len());
            out.extend(std_list.iter().map(|&n| n * 10));
            out.extend(d1_list.iter().map(|&n| n * 10 + 1));
            out.extend(d2_list.iter().map(|&n| n * 10 + 2));
            out
        }
    }
}

pub fn spain_step2_plants(deck: DeckMode) -> Vec<u16> {
    for_deck(&[18, 22, 27], &[15, 16, 26], &[17, 24, 28], deck)
}

pub fn removed_plants(
    map_id: MapId,
    deck: DeckMode,
    num_players: usize,
    variant: Variant,
) -> Vec<u16> {
    let few = num_players <= 3;
    match map_id {
        MapId::France => for_deck(
            &[13],
            if variant == Variant::Original {
                &[11]
            } else {
                &[10]
            },
            &[11],
            deck,
        ),
        MapId::Russia => for_deck(&[6, 14], &[6, 21], &[5, 14], deck),
        MapId::India => {
            if deck.is_shuffled() {
                for_deck(&[11], &[8], &[13], deck)
            } else {
                Vec::new()
            }
        }
        MapId::Chile => for_deck(
            &[11, 17, 23, 28, 34, 39],
            &[8, 19, 24, 31, 38, 50],
            &[13, 21, 32, 37, 50],
            deck,
        ),
        MapId::Australia => for_deck(&[17], &[19], &[21], deck),
        MapId::SouthAfrica => for_deck(&[7], &[7], &[10], deck),
        MapId::SpainPortugal => spain_step2_plants(deck),
        MapId::Bremen => {
            let mut s = vec![11, 17, 23, 28, 34, 36, 38, 39, 46];
            let mut d1 = vec![8, 19, 24, 31, 37, 38, 42, 46, 50];
            let mut d2 = vec![13, 21, 32, 33, 34, 37, 38, 46, 50];
            if num_players <= 4 {
                s.extend_from_slice(&[31, 50]);
                d1.extend_from_slice(&[34, 44]);
                d2.extend_from_slice(&[22, 44]);
            }
            for_deck(&s, &d1, &d2, deck)
        }
        MapId::Manhattan => {
            if few {
                for_deck(&[20, 22, 37], &[16, 28, 38], &[22, 28, 36], deck)
            } else {
                Vec::new()
            }
        }
        MapId::China => {
            let col = if few {
                0
            } else if num_players == 4 {
                1
            } else {
                2
            };
            let s: &[&[u16]] = &[
                &[3, 4, 9, 11, 16, 18, 20, 24, 30, 33, 46],
                &[3, 4, 11, 18, 24, 33, 46],
                &[3, 4, 33],
            ];
            let d1: &[&[u16]] = &[
                &[1, 2, 8, 12, 15, 22, 27, 28, 32, 36, 42],
                &[1, 2, 8, 15, 27, 32, 36],
                &[1, 2, 32],
            ];
            let d2: &[&[u16]] = &[
                &[3, 6, 10, 13, 17, 18, 25, 26, 31, 34, 35],
                &[3, 6, 13, 17, 26, 31, 35],
                &[3, 6, 31],
            ];
            for_deck(s[col], d1[col], d2[col], deck)
        }
        _ => Vec::new(),
    }
}

pub fn original_top_plants(map_id: MapId, deck: DeckMode) -> Vec<u16> {
    let eff = if deck.is_shuffled() {
        DeckMode::Standard
    } else {
        deck
    };
    let nums: &[u16] = match (map_id, eff) {
        (MapId::France, DeckMode::Standard) => &[11],
        (MapId::France, DeckMode::Deck1) => &[],
        (MapId::France, DeckMode::Deck2) => &[13],
        (MapId::Brazil, DeckMode::Standard) => &[13, 14],
        (MapId::Brazil, DeckMode::Deck1) => &[11],
        (MapId::Brazil, DeckMode::Deck2) => &[13, 14],
        (MapId::Quebec, DeckMode::Standard) => &[13, 18, 22],
        (MapId::Quebec, DeckMode::Deck1) => &[11, 15, 16],
        (MapId::Quebec, DeckMode::Deck2) => &[11, 17, 24],
        (MapId::Chile, DeckMode::Standard) => &[13],
        (MapId::Chile, DeckMode::Deck1) => &[11],
        (MapId::Chile, DeckMode::Deck2) => &[11],
        (_, DeckMode::Standard) => &[13],
        (_, DeckMode::Deck1) => &[11],
        (_, DeckMode::Deck2) => &[13],
        _ => unreachable!(),
    };
    nums.iter().map(|&n| n * 10).collect()
}

pub fn recharged_market_plants(map_id: MapId, deck: DeckMode) -> Vec<u16> {
    match map_id {
        MapId::France => for_deck(&[11], &[8], &[13], deck),
        MapId::Brazil => for_deck(&[6, 14], &[6], &[5, 14], deck),
        MapId::Quebec => for_deck(&[], &[11, 15, 16], &[11], deck),
        _ => Vec::new(),
    }
}

pub fn phase_out_plants(deck: DeckMode) -> Vec<u16> {
    match deck {
        DeckMode::Standard => vec![390],
        DeckMode::Deck1 => vec![380],
        DeckMode::Deck2 => vec![370],
        DeckMode::Shuffled | DeckMode::ShuffledUnique => vec![390, 381, 372],
    }
}

/// Exact port of `engine.ts::defaultSetupDeck`.
pub fn default_setup_deck(
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    use_new_recharged_setup: bool,
    deck: DeckMode,
    map_id: MapId,
    step3_from_bottom: usize,
    sample_shuffled: bool,
) -> DeckSetupResult {
    let removed = removed_plants(map_id, deck, num_players, variant);
    let dealt = dealt_catalogue(map_id, deck, rng, sample_shuffled);
    let held_power_plants = if map_id == MapId::SpainPortugal && deck.is_shuffled() {
        let held_nums = spain_step2_plants(deck);
        dealt
            .iter()
            .copied()
            .filter(|pp| held_nums.contains(&pp.number_x10))
            .collect()
    } else {
        Vec::new()
    };

    let catalogue: Vec<Plant> = dealt
        .into_iter()
        .filter(|pp| !removed.contains(&pp.number_x10))
        .collect();

    let (actual_market, future_market, mut power_plants_deck);
    if variant == Variant::Original {
        let mut working = catalogue.clone();
        working.drain(0..8.min(working.len()));
        let top_nums = original_top_plants(map_id, deck);
        let mut top_cards = Vec::new();
        for num in top_nums {
            if let Some(pos) = working.iter().position(|pp| pp.number_x10 == num) {
                top_cards.push(working.remove(pos));
            }
        }
        let step3 = working.pop().expect("step3 card");
        let seed = rng.next_seed_string();
        let mut shuffled = js_shuffle(&working, &seed);
        if num_players <= 3 {
            shuffled.drain(0..8.min(shuffled.len()));
        } else if num_players == 4 {
            shuffled.drain(0..4.min(shuffled.len()));
        }
        power_plants_deck = Vec::with_capacity(top_cards.len() + shuffled.len() + 1);
        power_plants_deck.extend(top_cards);
        power_plants_deck.extend(shuffled);
        let pos = power_plants_deck.len().saturating_sub(step3_from_bottom);
        power_plants_deck.insert(pos, step3);
        actual_market = catalogue[0..4].to_vec();
        future_market = catalogue[4..8].to_vec();
    } else {
        let plugs_raw: Vec<Plant> = catalogue
            .iter()
            .copied()
            .filter(|pp| !pp.is_step3() && pp.is_plug(deck))
            .collect();
        let mut sockets: Vec<Plant> = catalogue
            .iter()
            .copied()
            .filter(|pp| pp.is_step3() || !pp.is_plug(deck))
            .collect();
        let seed1 = rng.next_seed_string();
        let mut initial = js_shuffle(&plugs_raw, &seed1);
        let mut market: Vec<Plant> = initial.drain(0..8.min(initial.len())).collect();
        market.sort_by_key(|p| p.number_x10);
        let first_card = initial.remove(0);
        let step3 = sockets.pop().expect("step3 card");
        let seed2 = rng.next_seed_string();
        let shuffled_sockets = js_shuffle(&sockets, &seed2);

        let mut body = if num_players == 2 {
            initial.drain(0..1.min(initial.len()));
            let mut rest = shuffled_sockets[5.min(shuffled_sockets.len())..].to_vec();
            rest.extend(initial);
            let s = rng.next_seed_string();
            js_shuffle(&rest, &s)
        } else if num_players == 3 {
            initial.drain(0..2.min(initial.len()));
            let mut rest = shuffled_sockets[6.min(shuffled_sockets.len())..].to_vec();
            rest.extend(initial);
            let s = rng.next_seed_string();
            js_shuffle(&rest, &s)
        } else if num_players == 4 {
            initial.drain(0..1.min(initial.len()));
            let mut rest = shuffled_sockets[3.min(shuffled_sockets.len())..].to_vec();
            rest.extend(initial);
            let s = rng.next_seed_string();
            js_shuffle(&rest, &s)
        } else if use_new_recharged_setup {
            let mut rest = shuffled_sockets;
            rest.extend(initial);
            let s = rng.next_seed_string();
            js_shuffle(&rest, &s)
        } else {
            shuffled_sockets
        };

        power_plants_deck = Vec::with_capacity(body.len() + 2);
        power_plants_deck.push(first_card);
        power_plants_deck.append(&mut body);
        let pos = power_plants_deck.len().saturating_sub(step3_from_bottom);
        power_plants_deck.insert(pos, step3);
        actual_market = market[0..4].to_vec();
        future_market = market[4..8].to_vec();
    }

    DeckSetupResult {
        actual_market,
        future_market,
        power_plants_deck,
        set_aside_plants: Vec::new(),
        held_power_plants,
    }
}

/// Dispatch to map-specific `setupDeck` or `default_setup_deck`.
pub fn setup_deck_for_map(
    map_id: MapId,
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    use_new_recharged_setup: bool,
    deck: DeckMode,
    fusion_ecological: bool,
    sample_shuffled: bool,
) -> DeckSetupResult {
    match map_id {
        MapId::Australia => default_setup_deck(
            num_players,
            variant,
            rng,
            true,
            deck,
            MapId::Australia,
            0,
            sample_shuffled,
        ),
        MapId::India => default_setup_deck(
            num_players,
            variant,
            rng,
            true,
            deck,
            MapId::India,
            0,
            sample_shuffled,
        ),
        MapId::SouthAfrica => default_setup_deck(
            num_players,
            variant,
            rng,
            true,
            deck,
            MapId::SouthAfrica,
            0,
            sample_shuffled,
        ),
        MapId::SpainPortugal => default_setup_deck(
            num_players,
            variant,
            rng,
            true,
            deck,
            MapId::SpainPortugal,
            0,
            sample_shuffled,
        ),
        MapId::UkIreland => default_setup_deck(
            num_players,
            variant,
            rng,
            true,
            deck,
            MapId::UkIreland,
            2,
            sample_shuffled,
        ),
        MapId::Brazil => setup_deck_brazil(num_players, variant, rng, deck, sample_shuffled),
        MapId::Bremen => setup_deck_bremen(num_players, variant, rng, deck, sample_shuffled),
        MapId::Chile => setup_deck_chile(num_players, variant, rng, deck, sample_shuffled),
        MapId::China => setup_deck_china(num_players, variant, rng, deck, sample_shuffled),
        MapId::Europe => setup_deck_europe(num_players, rng, deck, sample_shuffled),
        MapId::France => setup_deck_france(num_players, variant, rng, deck, sample_shuffled),
        MapId::Manhattan => setup_deck_manhattan(num_players, variant, rng, deck, sample_shuffled),
        MapId::Quebec => setup_deck_quebec(
            num_players,
            variant,
            rng,
            deck,
            fusion_ecological,
            sample_shuffled,
        ),
        MapId::Russia => setup_deck_russia(num_players, variant, rng, deck, sample_shuffled),
        _ => default_setup_deck(
            num_players,
            variant,
            rng,
            use_new_recharged_setup,
            deck,
            map_id,
            0,
            sample_shuffled,
        ),
    }
}

fn setup_deck_brazil(
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    deck: DeckMode,
    sample: bool,
) -> DeckSetupResult {
    let dealt = dealt_catalogue(MapId::Brazil, deck, rng, sample);
    let garbage_sockets: Vec<Plant> = dealt
        .iter()
        .copied()
        .filter(|pp| pp.plant_type == PlantType::Garbage && !pp.is_plug(deck))
        .collect();
    let garbage_nums: HashSet<u16> = garbage_sockets.iter().map(|p| p.number_x10).collect();

    if variant == Variant::Original {
        let actual_market = dealt[0..4].to_vec();
        let future_market = dealt[4..8].to_vec();
        let mut working = dealt[8..].to_vec();
        let top_nums = original_top_plants(MapId::Brazil, deck);
        let mut top_cards = Vec::new();
        for num in top_nums {
            if let Some(pos) = working.iter().position(|pp| pp.number_x10 == num) {
                top_cards.push(working.remove(pos));
            }
        }
        let step3 = working.pop().expect("step3");
        let non_garbage: Vec<Plant> = working
            .into_iter()
            .filter(|pp| !garbage_nums.contains(&pp.number_x10))
            .collect();
        let s1 = rng.next_seed_string();
        let mut shuf = js_shuffle(&non_garbage, &s1);
        if num_players <= 3 {
            shuf.drain(0..8.min(shuf.len()));
        } else if num_players == 4 {
            shuf.drain(0..4.min(shuf.len()));
        }
        shuf.extend(garbage_sockets);
        let s2 = rng.next_seed_string();
        let shuf2 = js_shuffle(&shuf, &s2);
        let mut power_plants_deck = Vec::with_capacity(top_cards.len() + shuf2.len() + 1);
        power_plants_deck.extend(top_cards);
        power_plants_deck.extend(shuf2);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market,
            future_market,
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        }
    } else {
        let forced_nums = recharged_market_plants(MapId::Brazil, deck);
        let mut market: Vec<Plant> = dealt
            .iter()
            .copied()
            .filter(|pp| forced_nums.contains(&pp.number_x10))
            .collect();
        let other_plugs: Vec<Plant> = dealt
            .iter()
            .copied()
            .filter(|pp| {
                !pp.is_step3() && pp.is_plug(deck) && !forced_nums.contains(&pp.number_x10)
            })
            .collect();
        let s1 = rng.next_seed_string();
        let mut shuf_plugs = js_shuffle(&other_plugs, &s1);
        let need = 8usize.saturating_sub(market.len());
        market.extend(shuf_plugs.drain(0..need.min(shuf_plugs.len())));
        market.sort_by_key(|p| p.number_x10);
        let first_card = shuf_plugs.remove(0);

        let mut sockets: Vec<Plant> = dealt
            .iter()
            .copied()
            .filter(|pp| {
                pp.is_step3() || (!pp.is_plug(deck) && !garbage_nums.contains(&pp.number_x10))
            })
            .collect();
        let step3 = sockets.pop().expect("step3");
        let s2 = rng.next_seed_string();
        let shuf_sockets = js_shuffle(&sockets, &s2);

        let mut combined = if num_players == 2 {
            shuf_plugs.drain(0..1.min(shuf_plugs.len()));
            let mut r = shuf_sockets[5.min(shuf_sockets.len())..].to_vec();
            r.extend(shuf_plugs);
            let s = rng.next_seed_string();
            js_shuffle(&r, &s)
        } else if num_players == 3 {
            shuf_plugs.drain(0..2.min(shuf_plugs.len()));
            let mut r = shuf_sockets[6.min(shuf_sockets.len())..].to_vec();
            r.extend(shuf_plugs);
            let s = rng.next_seed_string();
            js_shuffle(&r, &s)
        } else if num_players == 4 {
            shuf_plugs.drain(0..1.min(shuf_plugs.len()));
            let mut r = shuf_sockets[3.min(shuf_sockets.len())..].to_vec();
            r.extend(shuf_plugs);
            let s = rng.next_seed_string();
            js_shuffle(&r, &s)
        } else {
            let mut r = shuf_sockets;
            r.extend(shuf_plugs);
            let s = rng.next_seed_string();
            js_shuffle(&r, &s)
        };
        combined.extend(garbage_sockets);
        let s4 = rng.next_seed_string();
        let body = js_shuffle(&combined, &s4);
        let mut power_plants_deck = Vec::with_capacity(body.len() + 2);
        power_plants_deck.push(first_card);
        power_plants_deck.extend(body);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market: market[0..4].to_vec(),
            future_market: market[4..8].to_vec(),
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        }
    }
}

fn setup_deck_bremen(
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    deck: DeckMode,
    sample: bool,
) -> DeckSetupResult {
    let removed = removed_plants(MapId::Bremen, deck, num_players, variant);
    let mut plants: Vec<Plant> = dealt_catalogue(MapId::Bremen, deck, rng, sample)
        .into_iter()
        .filter(|pp| !removed.contains(&pp.number_x10))
        .collect();
    let step3 = plants.pop().expect("step3");

    if variant == Variant::Original {
        let actual_market = plants[0..4].to_vec();
        let future_market = plants[4..8].to_vec();
        let top_num = original_top_plants(MapId::Bremen, deck).first().copied();
        let mut top_card = None;
        let mut rest = Vec::new();
        for pp in plants.into_iter().skip(8) {
            if top_card.is_none() && Some(pp.number_x10) == top_num {
                top_card = Some(pp);
            } else {
                rest.push(pp);
            }
        }
        let s = rng.next_seed_string();
        let shuf = js_shuffle(&rest, &s);
        let mut power_plants_deck = Vec::with_capacity(shuf.len() + 2);
        if let Some(tc) = top_card {
            power_plants_deck.push(tc);
        }
        power_plants_deck.extend(shuf);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market,
            future_market,
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        }
    } else {
        let plugs: Vec<Plant> = plants
            .iter()
            .copied()
            .filter(|pp| pp.is_plug(deck))
            .collect();
        let sockets: Vec<Plant> = plants
            .iter()
            .copied()
            .filter(|pp| !pp.is_plug(deck))
            .collect();
        let s1 = rng.next_seed_string();
        let mut shuf_plugs = js_shuffle(&plugs, &s1);
        let mut market: Vec<Plant> = shuf_plugs.drain(0..8.min(shuf_plugs.len())).collect();
        market.sort_by_key(|p| p.number_x10);
        let first_card = shuf_plugs.remove(0);
        let mut combined = sockets;
        combined.extend(shuf_plugs);
        let s2 = rng.next_seed_string();
        let body = js_shuffle(&combined, &s2);
        let mut power_plants_deck = Vec::with_capacity(body.len() + 2);
        power_plants_deck.push(first_card);
        power_plants_deck.extend(body);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market: market[0..4].to_vec(),
            future_market: market[4..8].to_vec(),
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        }
    }
}

fn setup_deck_chile(
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    deck: DeckMode,
    sample: bool,
) -> DeckSetupResult {
    let base = if deck.is_shuffled() {
        dealt_catalogue(MapId::Chile, deck, rng, sample)
    } else {
        plant_catalogue(MapId::Chile, deck)
    };
    let removed = removed_plants(MapId::Chile, deck, num_players, variant);
    let mut plants: Vec<Plant> = base
        .into_iter()
        .filter(|pp| !removed.contains(&pp.number_x10))
        .collect();

    let set_aside_plants: Vec<Plant> = if deck.is_shuffled() {
        let mut winds: Vec<Plant> = plants
            .iter()
            .copied()
            .filter(|pp| pp.plant_type == PlantType::Wind)
            .collect();
        winds.sort_by_key(|p| p.number_x10);
        let start = winds.len().saturating_sub(3);
        winds[start..].to_vec()
    } else {
        let nums: &[u16] = match deck {
            DeckMode::Standard => &[330, 370, 440],
            DeckMode::Deck1 => &[260, 320, 390],
            DeckMode::Deck2 => &[310, 360, 440],
            _ => unreachable!(),
        };
        nums.iter()
            .filter_map(|&n| plants.iter().copied().find(|pp| pp.number_x10 == n))
            .collect()
    };
    let set_aside_nums: HashSet<u16> = set_aside_plants.iter().map(|p| p.number_x10).collect();
    plants.retain(|pp| !set_aside_nums.contains(&pp.number_x10));
    let step3 = plants.pop().expect("step3");

    if variant == Variant::Original {
        let actual_market = plants[0..4].to_vec();
        let future_market = plants[4..8].to_vec();
        let mut rest = plants[8..].to_vec();
        let top_card = if deck.is_shuffled() {
            let pos = rest
                .iter()
                .enumerate()
                .filter(|(_, p)| p.plant_type == PlantType::Wind)
                .min_by_key(|(_, p)| p.number_x10)
                .map(|(i, _)| i);
            pos.map(|i| rest.remove(i))
        } else {
            let num = original_top_plants(MapId::Chile, deck)[0];
            rest.iter()
                .position(|p| p.number_x10 == num)
                .map(|i| rest.remove(i))
        };
        let s = rng.next_seed_string();
        let shuf = js_shuffle(&rest, &s);
        let mut power_plants_deck = Vec::with_capacity(shuf.len() + 2);
        if let Some(tc) = top_card {
            power_plants_deck.push(tc);
        }
        power_plants_deck.extend(shuf);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market,
            future_market,
            power_plants_deck,
            set_aside_plants,
            held_power_plants: Vec::new(),
        }
    } else {
        let plugs: Vec<Plant> = plants
            .iter()
            .copied()
            .filter(|pp| pp.is_plug(deck))
            .collect();
        let sockets: Vec<Plant> = plants
            .iter()
            .copied()
            .filter(|pp| !pp.is_plug(deck))
            .collect();
        let s1 = rng.next_seed_string();
        let mut shuf_plugs = js_shuffle(&plugs, &s1);
        let mut market: Vec<Plant> = shuf_plugs.drain(0..8.min(shuf_plugs.len())).collect();
        market.sort_by_key(|p| p.number_x10);
        let first_card = shuf_plugs.remove(0);
        let s2 = rng.next_seed_string();
        let mut shuf_sockets = js_shuffle(&sockets, &s2);
        shuf_sockets.extend(shuf_plugs);
        let s3 = rng.next_seed_string();
        let body = js_shuffle(&shuf_sockets, &s3);
        let mut power_plants_deck = Vec::with_capacity(body.len() + 2);
        power_plants_deck.push(first_card);
        power_plants_deck.extend(body);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market: market[0..4].to_vec(),
            future_market: market[4..8].to_vec(),
            power_plants_deck,
            set_aside_plants,
            held_power_plants: Vec::new(),
        }
    }
}

fn setup_deck_china(
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    deck: DeckMode,
    sample: bool,
) -> DeckSetupResult {
    let removed = removed_plants(MapId::China, deck, num_players, variant);
    let plants: Vec<Plant> = dealt_catalogue(MapId::China, deck, rng, sample)
        .into_iter()
        .filter(|pp| !removed.contains(&pp.number_x10))
        .collect();
    let mut low = Vec::new();
    let mut mid = Vec::new();
    let mut high = Vec::new();
    let mut step3 = None;
    for pp in plants {
        if pp.is_step3() {
            step3 = Some(pp);
        } else {
            let n = pp.printed_number();
            if n <= 30 {
                low.push(pp);
            } else if n <= 35 {
                mid.push(pp);
            } else {
                high.push(pp);
            }
        }
    }
    if let Some(s3) = step3 {
        mid.push(s3);
    }
    let s1 = rng.next_seed_string();
    let shuf_mid = js_shuffle(&mid, &s1);
    let s2 = rng.next_seed_string();
    let shuf_high = js_shuffle(&high, &s2);

    let actual_market: Vec<Plant> = low.drain(0..num_players.min(low.len())).collect();
    let mut power_plants_deck = Vec::with_capacity(low.len() + shuf_mid.len() + shuf_high.len());
    power_plants_deck.extend(low);
    power_plants_deck.extend(shuf_mid);
    power_plants_deck.extend(shuf_high);

    DeckSetupResult {
        actual_market,
        future_market: Vec::new(),
        power_plants_deck,
        set_aside_plants: Vec::new(),
        held_power_plants: Vec::new(),
    }
}

fn setup_deck_europe(
    num_players: usize,
    rng: &mut SeedRandom,
    deck: DeckMode,
    sample: bool,
) -> DeckSetupResult {
    let mut plants = dealt_catalogue(MapId::Europe, deck, rng, sample);
    let step3_pos = plants.iter().position(|p| p.is_step3()).expect("step3");
    let step3 = plants.remove(step3_pos);

    let plugs: Vec<Plant> = plants
        .iter()
        .copied()
        .filter(|pp| pp.is_plug(deck))
        .collect();
    let sockets: Vec<Plant> = plants
        .iter()
        .copied()
        .filter(|pp| !pp.is_plug(deck))
        .collect();

    let s1 = rng.next_seed_string();
    let mut shuf_plugs = js_shuffle(&plugs, &s1);
    let s2 = rng.next_seed_string();
    let mut shuf_sockets = js_shuffle(&sockets, &s2);

    let mut market: Vec<Plant> = shuf_plugs.drain(0..9.min(shuf_plugs.len())).collect();
    market.sort_by_key(|p| p.number_x10);
    let actual_market = market[0..4].to_vec();
    let future_market = market[4..9.min(market.len())].to_vec();

    let (drop_plug, drop_sock) = match num_players {
        2 => (1usize, 5usize),
        3 => (2, 6),
        4 => (1, 3),
        _ => (0, 0),
    };
    let actual_drop_plug = drop_plug.min(shuf_plugs.len());
    let shortfall = drop_plug - actual_drop_plug;
    shuf_plugs.drain(0..actual_drop_plug);
    let actual_drop_sock = (drop_sock + shortfall).min(shuf_sockets.len());
    shuf_sockets.drain(0..actual_drop_sock);

    let mut combined = shuf_plugs;
    combined.extend(shuf_sockets);
    let s3 = rng.next_seed_string();
    let mut power_plants_deck = js_shuffle(&combined, &s3);
    if power_plants_deck
        .first()
        .map(|p| p.is_plug(deck))
        .unwrap_or(false)
    {
        if let Some(idx) = power_plants_deck.iter().position(|p| !p.is_plug(deck)) {
            power_plants_deck.swap(0, idx);
        }
    }
    power_plants_deck.push(step3);

    DeckSetupResult {
        actual_market,
        future_market,
        power_plants_deck,
        set_aside_plants: Vec::new(),
        held_power_plants: Vec::new(),
    }
}

fn setup_deck_france(
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    deck: DeckMode,
    sample: bool,
) -> DeckSetupResult {
    if variant == Variant::Original {
        return default_setup_deck(
            num_players,
            variant,
            rng,
            true,
            deck,
            MapId::France,
            0,
            sample,
        );
    }
    let removed = removed_plants(MapId::France, deck, num_players, variant);
    let plants: Vec<Plant> = dealt_catalogue(MapId::France, deck, rng, sample)
        .into_iter()
        .filter(|pp| !removed.contains(&pp.number_x10))
        .collect();
    let forced_nums = recharged_market_plants(MapId::France, deck);
    let mut market: Vec<Plant> = plants
        .iter()
        .copied()
        .filter(|pp| forced_nums.contains(&pp.number_x10))
        .collect();
    let other_plugs: Vec<Plant> = plants
        .iter()
        .copied()
        .filter(|pp| !pp.is_step3() && pp.is_plug(deck) && !forced_nums.contains(&pp.number_x10))
        .collect();
    let s1 = rng.next_seed_string();
    let mut shuf_plugs = js_shuffle(&other_plugs, &s1);
    let need = 8usize.saturating_sub(market.len());
    market.extend(shuf_plugs.drain(0..need.min(shuf_plugs.len())));
    market.sort_by_key(|p| p.number_x10);
    let first_card = shuf_plugs.remove(0);

    let mut sockets: Vec<Plant> = plants
        .iter()
        .copied()
        .filter(|pp| pp.is_step3() || !pp.is_plug(deck))
        .collect();
    let step3 = sockets.pop().expect("step3");
    let s2 = rng.next_seed_string();
    let mut shuf_sockets = js_shuffle(&sockets, &s2);

    let (drop_plug, drop_sock) = match num_players {
        2 => (0usize, 6usize),
        3 => (1, 6),
        4 => (0, 3),
        _ => (0, 0),
    };
    shuf_plugs.drain(0..drop_plug.min(shuf_plugs.len()));
    shuf_sockets.drain(0..drop_sock.min(shuf_sockets.len()));

    let mut combined = shuf_sockets;
    combined.extend(shuf_plugs);
    let s3 = rng.next_seed_string();
    let body = js_shuffle(&combined, &s3);

    let mut power_plants_deck = Vec::with_capacity(body.len() + 2);
    power_plants_deck.push(first_card);
    power_plants_deck.extend(body);
    power_plants_deck.push(step3);

    DeckSetupResult {
        actual_market: market[0..4].to_vec(),
        future_market: market[4..8].to_vec(),
        power_plants_deck,
        set_aside_plants: Vec::new(),
        held_power_plants: Vec::new(),
    }
}

fn setup_deck_manhattan(
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    deck: DeckMode,
    sample: bool,
) -> DeckSetupResult {
    let removed = removed_plants(MapId::Manhattan, deck, num_players, variant);
    let mut plants: Vec<Plant> = dealt_catalogue(MapId::Manhattan, deck, rng, sample)
        .into_iter()
        .filter(|pp| !removed.contains(&pp.number_x10))
        .collect();
    let _step3 = plants.pop(); // Boxed (Manhattan stays in Step 1 forever)

    let plugs: Vec<Plant> = plants
        .iter()
        .copied()
        .filter(|pp| pp.is_plug(deck))
        .collect();
    let sockets: Vec<Plant> = plants
        .iter()
        .copied()
        .filter(|pp| !pp.is_plug(deck))
        .collect();
    let s1 = rng.next_seed_string();
    let mut shuf_plugs = js_shuffle(&plugs, &s1);
    let s2 = rng.next_seed_string();
    let shuf_sockets = js_shuffle(&sockets, &s2);

    if shuf_plugs.len() > 9 {
        let drop = shuf_plugs.len() - 9;
        shuf_plugs.drain(0..drop);
    }
    let mut market: Vec<Plant> = shuf_plugs.drain(0..8.min(shuf_plugs.len())).collect();
    market.sort_by_key(|p| p.number_x10);
    let mut power_plants_deck = Vec::with_capacity(shuf_plugs.len() + shuf_sockets.len());
    power_plants_deck.extend(shuf_plugs);
    power_plants_deck.extend(shuf_sockets);

    DeckSetupResult {
        actual_market: market[0..4].to_vec(),
        future_market: market[4..8].to_vec(),
        power_plants_deck,
        set_aside_plants: Vec::new(),
        held_power_plants: Vec::new(),
    }
}

fn setup_deck_quebec(
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    deck: DeckMode,
    fusion_ecological: bool,
    sample: bool,
) -> DeckSetupResult {
    if deck.is_shuffled() {
        let mut plants = dealt_catalogue(MapId::Quebec, deck, rng, sample);
        let step3 = plants.pop().expect("step3");

        let (actual_market, future_market, top_card, mut plugs_rest, mut sockets_rest) = if variant
            == Variant::Original
        {
            let actual = plants[0..4].to_vec();
            let future = plants[4..8].to_vec();
            let mut rest = plants[8..].to_vec();
            let top = rest
                .iter()
                .position(|p| p.number_x10 == 130)
                .or_else(|| rest.iter().position(|p| p.is_plug(deck)))
                .map(|i| rest.remove(i));
            (actual, future, top, rest, Vec::new())
        } else {
            let plugs: Vec<Plant> = plants.iter().copied().filter(|p| p.is_plug(deck)).collect();
            let sockets: Vec<Plant> = plants
                .iter()
                .copied()
                .filter(|p| !p.is_plug(deck))
                .collect();
            let s1 = rng.next_seed_string();
            let mut shuf_plugs = js_shuffle(&plugs, &s1);
            let mut market: Vec<Plant> = shuf_plugs.drain(0..8.min(shuf_plugs.len())).collect();
            market.sort_by_key(|p| p.number_x10);
            let top = if shuf_plugs.is_empty() {
                None
            } else {
                Some(shuf_plugs.remove(0))
            };
            (
                market[0..4].to_vec(),
                market[4..8].to_vec(),
                top,
                shuf_plugs,
                sockets,
            )
        };

        let mut all_rest: Vec<Plant> = Vec::with_capacity(plugs_rest.len() + sockets_rest.len());
        all_rest.extend(&plugs_rest);
        all_rest.extend(&sockets_rest);
        let mut eco_candidates: Vec<Plant> = all_rest
            .iter()
            .copied()
            .filter(|p| p.is_ecological(fusion_ecological))
            .collect();
        eco_candidates.sort_by_key(|p| p.number_x10);
        let protected: Vec<Plant> = eco_candidates.into_iter().take(2).collect();
        let protected_nums: HashSet<u16> = protected.iter().map(|p| p.number_x10).collect();
        plugs_rest.retain(|p| !protected_nums.contains(&p.number_x10));
        sockets_rest.retain(|p| !protected_nums.contains(&p.number_x10));

        let removable = |pool: &[Plant], count: usize, rng: &mut SeedRandom| -> Vec<Plant> {
            let s = rng.next_seed_string();
            let shuf = js_shuffle(pool, &s);
            let mut removed_set = HashSet::new();
            for pp in shuf {
                if removed_set.len() >= count {
                    break;
                }
                if !pp.is_ecological(fusion_ecological) {
                    removed_set.insert(pp.number_x10);
                }
            }
            pool.iter()
                .copied()
                .filter(|p| !removed_set.contains(&p.number_x10))
                .collect()
        };

        let remaining = if variant == Variant::Original {
            let drop = match num_players {
                2 | 3 => 8,
                4 => 4,
                _ => 0,
            };
            removable(&plugs_rest, drop, rng)
        } else {
            let (dp, ds) = match num_players {
                2 => (1, 5),
                3 => (2, 6),
                4 => (1, 3),
                _ => (0, 0),
            };
            let mut r1 = removable(&plugs_rest, dp, rng);
            let r2 = removable(&sockets_rest, ds, rng);
            r1.extend(r2);
            r1
        };

        let s_final = rng.next_seed_string();
        let body = js_shuffle(&remaining, &s_final);
        let mut power_plants_deck = Vec::with_capacity(1 + protected.len() + body.len() + 1);
        if let Some(tc) = top_card {
            power_plants_deck.push(tc);
        }
        power_plants_deck.extend(protected);
        power_plants_deck.extend(body);
        power_plants_deck.push(step3);
        return DeckSetupResult {
            actual_market,
            future_market,
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        };
    }

    // Single decks on Quebec
    let catalogue = plant_catalogue(MapId::Quebec, deck);
    if variant == Variant::Original {
        let top_nums = original_top_plants(MapId::Quebec, deck);
        let set_aside: Vec<Plant> = catalogue
            .iter()
            .copied()
            .filter(|p| top_nums.contains(&p.number_x10))
            .collect();
        let other_eco: Vec<Plant> = catalogue
            .iter()
            .copied()
            .filter(|p| p.is_ecological(fusion_ecological) && !top_nums.contains(&p.number_x10))
            .collect();
        let mut non_eco: Vec<Plant> = catalogue
            .iter()
            .copied()
            .filter(|p| !p.is_ecological(fusion_ecological))
            .collect();
        let actual_market = non_eco[0..4].to_vec();
        let future_market = non_eco[4..8].to_vec();
        let mut rest = non_eco.split_off(8);
        let step3 = rest.pop().expect("step3");
        let s1 = rng.next_seed_string();
        let mut shuf = js_shuffle(&rest, &s1);
        if num_players <= 3 {
            shuf.drain(0..8.min(shuf.len()));
        } else if num_players == 4 {
            shuf.drain(0..4.min(shuf.len()));
        }
        shuf.extend(other_eco);
        let s2 = rng.next_seed_string();
        let body = js_shuffle(&shuf, &s2);
        let mut power_plants_deck = Vec::with_capacity(set_aside.len() + body.len() + 1);
        power_plants_deck.extend(set_aside);
        power_plants_deck.extend(body);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market,
            future_market,
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        }
    } else if deck == DeckMode::Standard {
        // Recharged Standard Quebec
        let mut plants = catalogue;
        let step3 = plants.pop().expect("step3");
        let mut base_market: Vec<Plant> = Vec::new();
        let mut eco_18_22: Vec<Plant> = Vec::new();
        let mut other_eco: Vec<Plant> = Vec::new();
        let mut non_eco_11_15: Vec<Plant> = Vec::new();
        let mut non_eco_16_plus: Vec<Plant> = Vec::new();

        for pp in plants {
            let n = pp.printed_number();
            if n <= 10 || n == 13 {
                base_market.push(pp);
            } else if n == 18 || n == 22 {
                eco_18_22.push(pp);
            } else if pp.is_ecological(fusion_ecological) {
                other_eco.push(pp);
            } else if n <= 15 {
                non_eco_11_15.push(pp);
            } else {
                non_eco_16_plus.push(pp);
            }
        }

        let (dp, ds) = match num_players {
            2 => (1usize, 5usize),
            3 => (2, 6),
            4 => (1, 3),
            _ => (0, 0),
        };
        if num_players <= 4 {
            let s1 = rng.next_seed_string();
            non_eco_11_15 = js_shuffle(&non_eco_11_15, &s1);
            non_eco_11_15.drain(0..dp.min(non_eco_11_15.len()));
            let s2 = rng.next_seed_string();
            non_eco_16_plus = js_shuffle(&non_eco_16_plus, &s2);
            non_eco_16_plus.drain(0..ds.min(non_eco_16_plus.len()));
        }

        base_market.extend(non_eco_11_15);
        let s3 = rng.next_seed_string();
        let mut shuf_init = js_shuffle(&base_market, &s3);
        let mut market: Vec<Plant> = shuf_init.drain(0..8.min(shuf_init.len())).collect();
        market.sort_by_key(|p| p.number_x10);
        let top = shuf_init.remove(0);

        let mut rest = shuf_init;
        rest.extend(other_eco);
        rest.extend(non_eco_16_plus);
        let s4 = rng.next_seed_string();
        let body = js_shuffle(&rest, &s4);

        let mut power_plants_deck = Vec::with_capacity(1 + eco_18_22.len() + body.len() + 1);
        power_plants_deck.push(top);
        power_plants_deck.extend(eco_18_22);
        power_plants_deck.extend(body);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market: market[0..4].to_vec(),
            future_market: market[4..8].to_vec(),
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        }
    } else {
        // Recharged Deck 1 / Deck 2 Quebec
        let mut plants = catalogue;
        let step3 = plants.pop().expect("step3");
        let forced_nums = recharged_market_plants(MapId::Quebec, deck);
        let held_nums: &[u16] = if deck == DeckMode::Deck2 {
            &[170, 240]
        } else {
            &[]
        };
        let last_plug: u16 = if deck == DeckMode::Deck1 { 16 } else { 15 };

        let mut market: Vec<Plant> = plants
            .iter()
            .copied()
            .filter(|p| forced_nums.contains(&p.number_x10))
            .collect();
        let held: Vec<Plant> = plants
            .iter()
            .copied()
            .filter(|p| held_nums.contains(&p.number_x10))
            .collect();
        let rest: Vec<Plant> = plants
            .into_iter()
            .filter(|p| !forced_nums.contains(&p.number_x10) && !held_nums.contains(&p.number_x10))
            .collect();

        let plugs: Vec<Plant> = rest
            .iter()
            .copied()
            .filter(|p| p.printed_number() <= last_plug)
            .collect();
        let sockets: Vec<Plant> = rest
            .iter()
            .copied()
            .filter(|p| p.printed_number() > last_plug)
            .collect();

        let s1 = rng.next_seed_string();
        let mut shuf_plugs = js_shuffle(&plugs, &s1);
        let need = 8usize.saturating_sub(market.len());
        market.extend(shuf_plugs.drain(0..need.min(shuf_plugs.len())));
        market.sort_by_key(|p| p.number_x10);
        let first_card = shuf_plugs.remove(0);

        let s2 = rng.next_seed_string();
        let mut shuf_sockets = js_shuffle(&sockets, &s2);

        let (dp, ds) = match num_players {
            2 => (1usize, 5usize),
            3 => (2, 6),
            4 => (1, 3),
            _ => (0, 0),
        };
        let remove_non_eco = |vec: &mut Vec<Plant>, mut count: usize| {
            let mut i = 0;
            while i < vec.len() && count > 0 {
                if !vec[i].is_ecological(fusion_ecological) {
                    vec.remove(i);
                    count -= 1;
                } else {
                    i += 1;
                }
            }
        };
        remove_non_eco(&mut shuf_plugs, dp);
        remove_non_eco(&mut shuf_sockets, ds);

        let mut combined = shuf_plugs;
        combined.extend(shuf_sockets);
        let s3 = rng.next_seed_string();
        let body = js_shuffle(&combined, &s3);

        let mut power_plants_deck = Vec::with_capacity(held.len() + 1 + body.len() + 1);
        power_plants_deck.extend(held);
        power_plants_deck.push(first_card);
        power_plants_deck.extend(body);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market: market[0..4].to_vec(),
            future_market: market[4..8].to_vec(),
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        }
    }
}

fn setup_deck_russia(
    num_players: usize,
    variant: Variant,
    rng: &mut SeedRandom,
    deck: DeckMode,
    sample: bool,
) -> DeckSetupResult {
    let removed = removed_plants(MapId::Russia, deck, num_players, variant);
    let mut plants: Vec<Plant> = dealt_catalogue(MapId::Russia, deck, rng, sample)
        .into_iter()
        .filter(|pp| !removed.contains(&pp.number_x10))
        .collect();
    let step3 = plants.pop().expect("step3");

    if variant == Variant::Original {
        let actual_market = plants[0..3].to_vec();
        let future_market = plants[3..6].to_vec();
        let mut rest = plants[6..].to_vec();

        let top_num = original_top_plants(MapId::Russia, deck)[0];
        let top_card = rest
            .iter()
            .position(|p| p.number_x10 == top_num)
            .map(|i| rest.remove(i));

        let next_two: Vec<Plant> = if deck.is_shuffled() {
            let take = 2.min(rest.len());
            rest.drain(0..take).collect()
        } else {
            let nums: &[u16] = match deck {
                DeckMode::Deck1 => &[80, 90],
                _ => &[100, 110],
            };
            let mut out = Vec::new();
            for &n in nums {
                if let Some(pos) = rest.iter().position(|p| p.number_x10 == n) {
                    out.push(rest.remove(pos));
                }
            }
            out
        };

        let s1 = rng.next_seed_string();
        let mut shuf = js_shuffle(&rest, &s1);
        if num_players <= 3 {
            shuf.drain(0..8.min(shuf.len()));
        } else if num_players == 4 {
            shuf.drain(0..4.min(shuf.len()));
        }
        let mut top5: Vec<Plant> = shuf.drain(0..3.min(shuf.len())).collect();
        top5.extend(next_two);
        let s2 = rng.next_seed_string();
        let shuf_top5 = js_shuffle(&top5, &s2);

        let mut power_plants_deck = Vec::with_capacity(1 + shuf_top5.len() + shuf.len() + 1);
        if let Some(tc) = top_card {
            power_plants_deck.push(tc);
        }
        power_plants_deck.extend(shuf_top5);
        power_plants_deck.extend(shuf);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market,
            future_market,
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        }
    } else {
        let plugs: Vec<Plant> = plants.iter().copied().filter(|p| p.is_plug(deck)).collect();
        let sockets: Vec<Plant> = plants
            .iter()
            .copied()
            .filter(|p| !p.is_plug(deck))
            .collect();
        let s1 = rng.next_seed_string();
        let mut shuf_plugs = js_shuffle(&plugs, &s1);
        let s2 = rng.next_seed_string();
        let mut shuf_sockets = js_shuffle(&sockets, &s2);
        let drop_sock = match num_players {
            2 => 6usize,
            3 => 8,
            4 => 4,
            _ => 0,
        };
        shuf_sockets.drain(0..drop_sock.min(shuf_sockets.len()));
        let mut market: Vec<Plant> = shuf_plugs.drain(0..6.min(shuf_plugs.len())).collect();
        market.sort_by_key(|p| p.number_x10);
        let mut power_plants_deck = Vec::with_capacity(shuf_plugs.len() + shuf_sockets.len() + 1);
        power_plants_deck.extend(shuf_plugs);
        power_plants_deck.extend(shuf_sockets);
        power_plants_deck.push(step3);
        DeckSetupResult {
            actual_market: market[0..3].to_vec(),
            future_market: market[3..6].to_vec(),
            power_plants_deck,
            set_aside_plants: Vec::new(),
            held_power_plants: Vec::new(),
        }
    }
}
