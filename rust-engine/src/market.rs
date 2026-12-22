//! Power plant market management, Step 2 / Step 3 transitions, China rebuild,
//! Manhattan depletion lifecycle, Middle East Step 1 & Step 3, Australia CO2 tax, Chile Step 3.

use crate::board::{DEFAULT_COAL_PRICES, DEFAULT_GARBAGE_PRICES, DEFAULT_OIL_PRICES};
use crate::deck::{plant_catalogue, spain_step2_plants};
use crate::rng::js_shuffle;
use crate::state::GameState;
use crate::static_data::PlantType;
use crate::types::{MapId, Phase, Plant, Variant};

pub fn remove_power_plant(g: &mut GameState, plant_x10: u16) {
    if let Some(pos) = g
        .actual_market
        .iter()
        .position(|p| p.number_x10 == plant_x10)
    {
        g.actual_market.remove(pos);
    } else if let Some(pos) = g
        .future_market
        .iter()
        .position(|p| p.number_x10 == plant_x10)
    {
        g.future_market.remove(pos);
    }
}

pub fn next_card_is_plug(g: &GameState) -> bool {
    g.power_plants_deck
        .first()
        .map(|p| !p.is_step3() && p.is_plug(g.deck_mode))
        .unwrap_or(false)
}

pub fn notice_strike(g: &mut GameState, plant: Plant) {
    if g.map_id != MapId::ParisCustom {
        return;
    }
    let printed = plant.printed_number();
    for c in &g.board.cities {
        if c.strike_plant == printed {
            g.strike_notice_mask |= 1u128 << c.id;
        }
    }
}

pub fn step2_before_step3(g: &GameState) -> bool {
    g.options.step2_before_step3
        && g.step == 1
        && !matches!(
            g.map_id,
            MapId::MiddleEast | MapId::China | MapId::Manhattan
        )
}

pub fn start_step(g: &mut GameState, step: u8) {
    if g.step == step {
        return;
    }
    g.step = step;
    if step == 3 && g.variant == Variant::Recharged && g.options.end_plant_discount_at_step3 {
        g.plant_discount_active = false;
    }
}

pub fn begin_step2(g: &mut GameState) {
    if !g.actual_market.is_empty() {
        g.actual_market.remove(0);
    }
    start_step(g, 2);

    if g.map_id == MapId::SpainPortugal {
        if !g.held_power_plants.is_empty() {
            let held = g.held_power_plants.clone();
            let mut new_deck = held;
            new_deck.append(&mut g.power_plants_deck);
            g.power_plants_deck = new_deck;
        } else if !g.deck_mode.is_shuffled() {
            let held_nums = spain_step2_plants(g.deck_mode);
            if !held_nums.is_empty()
                && !g
                    .power_plants_deck
                    .iter()
                    .any(|p| p.number_x10 == held_nums[0])
            {
                let cat = plant_catalogue(MapId::SpainPortugal, g.deck_mode);
                let mut prepend: Vec<Plant> = held_nums
                    .iter()
                    .filter_map(|&n| cat.iter().copied().find(|p| p.number_x10 == n))
                    .collect();
                prepend.append(&mut g.power_plants_deck);
                g.power_plants_deck = prepend;
            }
        }
    }

    if g.map_id == MapId::Europe {
        let mut market = std::mem::take(&mut g.actual_market);
        market.append(&mut g.future_market);
        market.sort_by_key(|p| p.number_x10);
        let split = 4.min(market.len());
        g.future_market = market.split_off(split);
        g.actual_market = market;
    } else {
        add_power_plant(g);
    }
}

pub fn begin_step2_middle_east(g: &mut GameState) {
    g.middle_east_step2_next = false;
    start_step(g, 2);
    for _ in 0..2 {
        if g.actual_market.is_empty() {
            break;
        }
        g.actual_market.remove(0);
        add_power_plant(g);
    }
}

pub fn enter_step_two_middle_east(g: &mut GameState) {
    let step3 = g.future_market.pop().expect("step3 in future market");
    g.power_plants_deck = js_shuffle(&g.power_plants_deck, &g.seed);
    g.power_plants_deck.push(step3);
    add_power_plant(g);

    start_step(g, 2);
    for _ in 0..2 {
        if !g.actual_market.is_empty() {
            g.actual_market.remove(0);
            add_power_plant(g);
        }
    }
}

pub fn apply_australia_step3_shift(g: &mut GameState) {
    if g.map_id != MapId::Australia {
        return;
    }
    if g.coal_prices.first().copied() == Some(3) {
        return;
    }
    let shifted = vec![
        3, 3, 3, 4, 4, 4, 5, 5, 5, 6, 6, 6, 7, 7, 7, 8, 8, 8, 9, 9, 9, 10, 10, 10,
    ];
    g.coal_prices = shifted.clone();
    g.oil_prices = shifted.clone();
    g.garbage_prices = shifted;
}

pub fn apply_chile_step3(g: &mut GameState) {
    if g.map_id != MapId::Chile || g.coal_market_north.is_none() {
        return;
    }
    g.coal_prices = DEFAULT_COAL_PRICES.to_vec();
    g.oil_prices = DEFAULT_OIL_PRICES.to_vec();
    g.garbage_prices = DEFAULT_GARBAGE_PRICES.to_vec();
    g.coal_market += g.coal_market_north.take().unwrap_or(0);
    g.oil_market += g.oil_market_north.take().unwrap_or(0);
    g.garbage_market += g.garbage_market_north.take().unwrap_or(0);
    g.coal_prices_north = None;
    g.oil_prices_north = None;
    g.garbage_prices_north = None;
    g.chosen_side = None;

    if !g.set_aside_plants.is_empty() {
        if g.power_plant_deck_after_step3.is_none() {
            let mut new_deck = std::mem::take(&mut g.set_aside_plants);
            new_deck.append(&mut g.power_plants_deck);
            g.power_plants_deck = new_deck;
        } else {
            g.set_aside_plants.clear();
        }
    }

    let cat = plant_catalogue(MapId::Chile, g.deck_mode);
    let boost_one = |pp: &mut Plant| {
        if pp.plant_type == PlantType::Wind {
            let base = cat
                .iter()
                .find(|c| c.number_x10 == pp.number_x10)
                .map(|c| c.cities_powered)
                .unwrap_or(pp.cities_powered);
            pp.cities_powered = base + 1;
        }
    };
    for p in &mut g.power_plants_deck {
        boost_one(p);
    }
    for p in &mut g.actual_market {
        boost_one(p);
    }
    for p in &mut g.future_market {
        boost_one(p);
    }
    for pl in &mut g.players {
        for p in &mut pl.power_plants {
            boost_one(p);
        }
    }
    if let Some(ref mut cp) = g.chosen_power_plant {
        boost_one(cp);
    }
    if let Some(ref mut after) = g.power_plant_deck_after_step3 {
        for p in after {
            boost_one(p);
        }
    }
}

pub fn apply_manhattan_depletion_on_empty_deck(g: &mut GameState) {
    if g.map_id != MapId::Manhattan || !g.power_plants_deck.is_empty() {
        return;
    }
    if g.manhattan_depletion == 0 && !g.manhattan_recycle_pile.is_empty() {
        let seed = format!("{}:manhattan-depletion-1", g.seed);
        g.power_plants_deck = js_shuffle(&g.manhattan_recycle_pile, &seed);
        g.manhattan_recycle_pile.clear();
        g.manhattan_depletion = 1;
    } else if g.manhattan_depletion == 1 {
        g.manhattan_depletion = 2;
        g.manhattan_open_pending = true;
    }
}

pub fn apply_manhattan_market_lifecycle(g: &mut GameState) {
    let pop_biggest_future = |g: &mut GameState| -> Option<Plant> {
        if g.future_market.is_empty() {
            return None;
        }
        g.future_market.sort_by_key(|p| p.number_x10);
        g.future_market.pop()
    };

    let refill_market_to = |g: &mut GameState, size: usize| {
        while g.actual_market.len() + g.future_market.len() < size
            && !g.power_plants_deck.is_empty()
        {
            let drawn = g.power_plants_deck.remove(0);
            g.known_power_plant_deck.push(drawn);
            g.future_market.push(drawn);
        }
        let mut market = std::mem::take(&mut g.actual_market);
        market.append(&mut g.future_market);
        market.sort_by_key(|p| p.number_x10);
        let split = 4.min(market.len());
        g.future_market = market.split_off(split);
        g.actual_market = market;
    };

    if g.manhattan_depletion == 0 {
        for _ in 0..2 {
            if let Some(plant) = pop_biggest_future(g) {
                g.manhattan_recycle_pile.push(plant);
            } else {
                break;
            }
        }
        refill_market_to(g, 8);
        if g.power_plants_deck.is_empty() && !g.manhattan_recycle_pile.is_empty() {
            let seed = format!("{}:manhattan-depletion-1", g.seed);
            g.power_plants_deck = js_shuffle(&g.manhattan_recycle_pile, &seed);
            g.manhattan_recycle_pile.clear();
            g.manhattan_depletion = 1;
            refill_market_to(g, 8);
        }
    } else if g.manhattan_depletion == 1 {
        if let Some(plant) = pop_biggest_future(g) {
            g.power_plants_deck.push(plant);
        }
        refill_market_to(g, 8);
        if g.power_plants_deck.is_empty() {
            g.manhattan_depletion = 2;
            let mut market = std::mem::take(&mut g.actual_market);
            market.append(&mut g.future_market);
            market.sort_by_key(|p| p.number_x10);
            g.actual_market = market;
            g.future_market.clear();
        }
    } else {
        g.manhattan_open_pending = false;
        if !g.future_market.is_empty() {
            let mut market = std::mem::take(&mut g.actual_market);
            market.append(&mut g.future_market);
            market.sort_by_key(|p| p.number_x10);
            g.actual_market = market;
            g.future_market.clear();
        }
        if !g.actual_market.is_empty() {
            g.actual_market.remove(0);
        }
    }
}

pub fn remove_plants_for_middle_east_step1(g: &mut GameState) {
    loop {
        let Some(plant) = g
            .actual_market
            .iter()
            .copied()
            .find(|pp| matches!(pp.plant_type, PlantType::Garbage | PlantType::Uranium))
        else {
            break;
        };

        remove_power_plant(g, plant.number_x10);
        if !plant.is_plug(g.deck_mode) {
            g.power_plants_deck.push(plant);
        }

        let next_future_num_x10 = g
            .future_market
            .iter()
            .find(|pp| !matches!(pp.plant_type, PlantType::Garbage | PlantType::Uranium))
            .map(|pp| pp.number_x10)
            .unwrap_or(1000);

        let suitable = g.power_plants_deck.iter().any(|pp| {
            !matches!(pp.plant_type, PlantType::Garbage | PlantType::Uranium)
                || pp.number_x10 > next_future_num_x10
        });
        if !suitable {
            break;
        }

        add_power_plant(g);
    }
}

pub fn add_power_plant(g: &mut GameState) {
    if g.map_id == MapId::Manhattan && g.power_plants_deck.is_empty() {
        apply_manhattan_depletion_on_empty_deck(g);
    }

    if g.power_plants_deck.is_empty() {
        if g.map_id == MapId::Manhattan && g.manhattan_open_pending {
            let mut market = std::mem::take(&mut g.actual_market);
            market.append(&mut g.future_market);
            market.sort_by_key(|p| p.number_x10);
            let split = 4.min(market.len());
            g.future_market = market.split_off(split);
            g.actual_market = market;
        }
        return;
    }

    let mut pp = g.power_plants_deck.remove(0);
    if g.step == 3 {
        g.known_power_plant_deck_step3.push(pp);
    } else {
        g.known_power_plant_deck.push(pp);
    }

    if g.variant == Variant::Original && g.map_id != MapId::China {
        let max_cities = g
            .players
            .iter()
            .map(|p| p.cities_count as u16)
            .max()
            .unwrap_or(0);
        while pp.printed_number() <= max_cities {
            if !g.power_plants_deck.is_empty() {
                pp = g.power_plants_deck.remove(0);
                if g.step == 3 {
                    g.known_power_plant_deck_step3.push(pp);
                } else {
                    g.known_power_plant_deck.push(pp);
                }
            } else {
                break;
            }
        }
    }

    let mut skip_add = false;
    if pp.is_step3() && g.options.middle_east_step3_card && g.map_id == MapId::MiddleEast {
        if g.step == 1 && !g.middle_east_step2_next {
            let seed = format!("{}:middle-east-step-3", g.seed);
            g.power_plants_deck = js_shuffle(&g.power_plants_deck, &seed);
            g.power_plants_deck.push(pp);
            g.middle_east_step2_next = true;
            add_power_plant(g);
            return;
        }
        g.power_plants_deck = js_shuffle(&g.power_plants_deck, &g.seed);
        if g.phase != Phase::Auction {
            if !g.actual_market.is_empty() {
                g.actual_market.remove(0);
            }
            let mut market = std::mem::take(&mut g.actual_market);
            market.append(&mut g.future_market);
            market.sort_by_key(|p| p.number_x10);
            g.actual_market = market;
            g.future_market.clear();
            return;
        }
    } else if pp.is_step3() {
        if g.phase != Phase::Auction && step2_before_step3(g) {
            begin_step2(g);
        }
        if let Some(after) = g.power_plant_deck_after_step3.clone() {
            g.power_plants_deck = after;
        } else if g.map_id == MapId::China {
            start_step(g, 3);
        } else {
            g.power_plants_deck = js_shuffle(&g.power_plants_deck, &g.seed);
        }

        if g.phase != Phase::Auction {
            if g.map_id == MapId::MiddleEast && g.step == 1 {
                let mut market = std::mem::take(&mut g.actual_market);
                market.append(&mut g.future_market);
                market.push(pp);
                market.sort_by_key(|p| p.number_x10);
                let split = 4.min(market.len());
                g.future_market = market.split_off(split);
                g.actual_market = market;
                enter_step_two_middle_east(g);
                skip_add = true;
            } else {
                if g.map_id == MapId::UkIreland && g.step == 1 {
                    start_step(g, 2);
                }
                if !g.actual_market.is_empty() {
                    g.actual_market.remove(0);
                }
                let mut market = std::mem::take(&mut g.actual_market);
                market.append(&mut g.future_market);
                market.sort_by_key(|p| p.number_x10);
                g.actual_market = market;
                g.future_market.clear();
            }
        }
    } else {
        if g.plant_discount_active
            && !g.actual_market.is_empty()
            && pp.number_x10 < g.actual_market[0].number_x10
        {
            g.plant_discount_active = false;
            add_power_plant(g);
            return;
        } else {
            notice_strike(g, pp);
        }
    }

    if g.map_id == MapId::China && !pp.is_step3() {
        g.actual_market.push(pp);
        g.actual_market.sort_by_key(|p| p.number_x10);
    } else if !skip_add {
        let had_future = !g.future_market.is_empty();
        let mut market = std::mem::take(&mut g.actual_market);
        market.append(&mut g.future_market);
        market.push(pp);
        market.sort_by_key(|p| p.number_x10);

        if !had_future {
            let cap = if g.map_id == MapId::Russia { 4 } else { 6 };
            market.truncate(cap);
            g.actual_market = market;
            g.future_market.clear();
        } else if g.map_id == MapId::Russia {
            let split = 3.min(market.len());
            g.future_market = market.split_off(split);
            g.actual_market = market;
        } else if g.map_id == MapId::Benelux
            && market
                .get(4)
                .map(|p| p.is_ecological(g.options.fusion_ecological))
                .unwrap_or(false)
        {
            let split = 5.min(market.len());
            g.future_market = market.split_off(split);
            g.actual_market = market;
        } else {
            let split = 4.min(market.len());
            g.future_market = market.split_off(split);
            g.actual_market = market;
        }

        if g.map_id == MapId::MiddleEast && g.step == 1 {
            remove_plants_for_middle_east_step1(g);
        }
    }
}

pub fn rebuild_plant_market_for_china(g: &mut GameState) {
    let n = g.num_players();
    let min_plants_to_add = if n <= 3 {
        1usize
    } else if n <= 5 {
        2
    } else {
        3
    };
    let current_actual_size = g.actual_market.len();
    let min_size = n - 1;
    let num_plants_to_add = min_plants_to_add.max(min_size.saturating_sub(current_actual_size));

    for _ in 0..num_plants_to_add {
        if g.step == 3 {
            break;
        }
        add_power_plant(g);
    }

    while n == 2 && g.actual_market.len() < 2 && g.step != 3 && !g.power_plants_deck.is_empty() {
        add_power_plant(g);
    }

    if g.step == 3 {
        g.actual_market.retain(|pp| !pp.is_step3());
        while g.actual_market.len() > 4 {
            g.actual_market.remove(0);
        }
        while g.actual_market.len() < 4 && !g.power_plants_deck.is_empty() {
            add_power_plant(g);
        }
    } else {
        let target_size = (n - 1).max(2);
        while g.actual_market.len() > target_size {
            g.actual_market.remove(0);
        }
    }
}
