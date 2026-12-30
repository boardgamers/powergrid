//! Exact port of `engine/src/engine.ts::move()`, phase transitions, fastBid resolution,
//! Bureaucracy resupply & map rules, and End-Game scoring & rankings across all 28 maps.

use crate::available_moves::{
    alpine_cities_owned, build_options, coal_oil_over_capacity, fuel_over_capacity, garbage_price,
    has_cheese_cellar, has_garbage_oil_hybrid, max_storable, ripen_cheese,
};
use crate::board::{Board, DEFAULT_OIL_PRICES};
use crate::deck::phase_out_plants;
use crate::market::{
    add_power_plant, apply_australia_step3_shift, apply_chile_step3,
    apply_manhattan_market_lifecycle, begin_step2, begin_step2_middle_east,
    enter_step_two_middle_east, next_card_is_plug, rebuild_plant_market_for_china,
    remove_power_plant, start_step, step2_before_step3,
};
use crate::rng::js_shuffle;
use crate::setup::{
    CITIES_TO_END, PLAYER_COLORS, apply_regional_power_plants, compute_region_graph,
    filter_map_to_regions,
};
use crate::state::{GameState, PlayerState, SealedAuctionMove};
use crate::static_data::{PlantType, static_data};
use crate::types::{
    DeckMode, MAX_PLAYERS, MapId, MarketSide, Move, Phase, Plant, Resource, Variant,
};
use std::collections::HashSet;
use std::sync::Arc;

const URANIUM_MINE_PRICES: [u16; 6] = [2, 3, 4, 5, 6, 7];

pub fn power_income(g: &GameState, player: &PlayerState) -> i32 {
    let idx = (player.cities_count as usize)
        .min(player.cities_powered as usize)
        .min(g.board.payment_table.len().saturating_sub(1));
    let mut payment = g.board.payment_table[idx] as i32;
    if g.map_id == MapId::India && (g.cities_built_in_current_round as usize) > g.num_players() * 2
    {
        payment = (payment - 3 * (player.cities_count as i32)).max(0);
    }
    payment
}

fn highest_empty_uranium_slot(market: &[u8; 6]) -> Option<usize> {
    (0..6).rev().find(|&i| market[i] < 2)
}

fn sell_uranium_mine(g: &mut GameState, player_id: usize) {
    if g.uranium_mine_market.is_none() {
        return;
    }
    let (mine_count, total_cities) = {
        let pl = &g.players[player_id];
        let mut count = 0usize;
        let mut cities = 0u32;
        for pp in &pl.power_plants {
            if g.is_uranium_mine(*pp) {
                count += 1;
                cities += pp.cities_powered as u32;
            }
        }
        (count, cities)
    };
    if mine_count == 0 {
        return;
    }
    let market = g.uranium_mine_market.as_mut().unwrap();
    let Some(slot) = highest_empty_uranium_slot(market) else {
        return;
    };
    let income = (URANIUM_MINE_PRICES[slot] as i32) * (total_cities as i32);
    for _ in 0..mine_count {
        if let Some(target) = highest_empty_uranium_slot(market) {
            market[target] += 1;
        } else {
            break;
        }
    }
    g.players[player_id].money += income;
}

fn resupply_uranium_mine(g: &mut GameState, count: u8) {
    let Some(ref mut market) = g.uranium_mine_market else {
        return;
    };
    for _ in 0..count {
        if let Some(idx) = (0..6).find(|&i| market[i] > 0) {
            market[idx] -= 1;
        } else {
            break;
        }
    }
}

#[inline]
fn is_skipped_dropped(g: &GameState, p: &crate::state::PlayerState) -> bool {
    p.is_dropped && !g.options.dropped_play_ai
}

fn apply_tribute(g: &mut GameState) {
    let Some(tribute) = g.board.tribute.clone() else {
        return;
    };
    let n = g.num_players();
    let owners: Vec<usize> = (0..n)
        .filter(|&i| {
            !is_skipped_dropped(g, &g.players[i])
                && ((g.players[i].cities_mask >> tribute.city_id) & 1) == 1
        })
        .collect();
    if owners.is_empty() {
        return;
    }
    for owner in owners {
        if g.step == 1 {
            for other in 0..n {
                if other == owner || is_skipped_dropped(g, &g.players[other]) {
                    continue;
                }
                let amount = (tribute.collect as i32).min(g.players[other].money);
                g.players[other].money -= amount;
                g.players[owner].money += amount;
            }
        } else {
            for other in 0..n {
                if other == owner || is_skipped_dropped(g, &g.players[other]) {
                    continue;
                }
                let amount = (tribute.pay as i32).min(g.players[owner].money);
                g.players[owner].money -= amount;
                g.players[other].money += amount;
            }
        }
    }
}

fn start_strikes(g: &mut GameState) {
    if g.map_id != MapId::ParisCustom {
        return;
    }
    g.strikes_mask = g.strike_notice_mask;
    g.strike_notice_mask = 0;
}

pub fn set_player_order(g: &mut GameState) {
    let mut order: Vec<u8> = (0..g.num_players() as u8).collect();
    order.sort_by(|&a, &b| {
        let pa = &g.players[a as usize];
        let pb = &g.players[b as usize];
        pa.cities_count
            .cmp(&pb.cities_count)
            .then_with(|| pa.max_plant_x10().cmp(&pb.max_plant_x10()))
            .then_with(|| a.cmp(&b))
    });
    order.reverse();
    g.player_order = order;
}

fn set_current_player(g: &mut GameState, player_id: u8) {
    g.current_players = vec![player_id];
    if is_skipped_dropped(g, &g.players[player_id as usize])
        && g.players.iter().any(|p| !is_skipped_dropped(g, p))
    {
        g.players[player_id as usize].passed = true;
        next_player(g);
    }
}

fn next_player(g: &mut GameState) {
    if g.phase == Phase::Auction {
        if g.chosen_power_plant.is_none() {
            next_player_auction(g, false);
        } else {
            next_bidder(g);
        }
    } else {
        next_player_reverse(g);
    }
}

/// Who comes after a player when bidding goes round the table.
fn bidder_after(g: &GameState, id: u8) -> u8 {
    let n = g.num_players();
    if !g.options.turn_order_auctions {
        return ((id as usize + 1) % n) as u8;
    }
    let pos = g.player_order.iter().position(|&p| p == id).unwrap();
    g.player_order[(pos + 1) % n]
}

fn next_bidder(g: &mut GameState) {
    loop {
        let idx = bidder_after(g, g.current_players[0]) as usize;
        g.current_players = vec![idx as u8];
        if is_skipped_dropped(g, &g.players[idx])
            && g.players.iter().any(|p| !is_skipped_dropped(g, p))
        {
            g.players[idx].passed = true;
            g.players[idx].skip_auction = true;
            continue;
        }
        if (g.players[idx].skip_auction || g.players[idx].passed)
            && g.players
                .iter()
                .any(|p| !p.skip_auction && !p.passed && !is_skipped_dropped(g, p))
        {
            continue;
        }
        break;
    }
}

fn next_player_reverse(g: &mut GameState) {
    let n = g.num_players();
    loop {
        let cur = g.current_players[0];
        let pos = g.player_order.iter().position(|&id| id == cur).unwrap();
        let next_id = g.player_order[(pos + n - 1) % n];
        g.current_players = vec![next_id];
        if is_skipped_dropped(g, &g.players[next_id as usize])
            && g.players.iter().any(|p| !is_skipped_dropped(g, p))
        {
            g.players[next_id as usize].passed = true;
            continue;
        }
        break;
    }
}

fn next_player_auction(g: &mut GameState, reset: bool) {
    let n = g.num_players();
    let mut first = true;
    loop {
        let next_id = if reset && first {
            first = false;
            g.player_order[0]
        } else {
            first = false;
            let cur = g.current_players[0];
            let pos = g.player_order.iter().position(|&id| id == cur).unwrap();
            g.player_order[(pos + 1) % n]
        };
        g.current_players = vec![next_id];
        let skip_dropped = !g.options.dropped_play_ai;
        let pl = &mut g.players[next_id as usize];
        if pl.is_dropped && skip_dropped {
            pl.passed = true;
            pl.skip_auction = true;
        }
        let skip = pl.skip_auction || pl.passed;
        if skip
            && g.players
                .iter()
                .any(|p| !p.skip_auction && !p.passed && !is_skipped_dropped(g, p))
        {
            continue;
        }
        break;
    }
}

fn refill_market_after_purchase(g: &mut GameState) {
    if !g.pending_market_refill {
        return;
    }
    g.pending_market_refill = false;
    if g.map_id != MapId::China || g.step == 3 {
        add_power_plant(g);
    }
}

fn end_auction(g: &mut GameState, winner_id: u8, bid: u16) {
    let chosen = g.chosen_power_plant.take().expect("chosen plant");
    let used_plant_discount = g.auction_used_plant_discount;
    let map_id = g.map_id;
    let step = g.step;
    let variant = g.variant;

    {
        let skip_dropped = !g.options.dropped_play_ai;
        let winner = &mut g.players[winner_id as usize];
        winner.power_plants.push(chosen);
        winner.money -= bid as i32;
        if map_id == MapId::ParisCustom && step >= 2 {
            winner.permit_plants.push(chosen.number_x10);
        }
        if map_id == MapId::Manhattan
            && variant == Variant::Recharged
            && used_plant_discount
            && !(winner.is_dropped && skip_dropped)
        {
            g.discount_bonus_player = Some(winner_id);
        } else {
            winner.skip_auction = true;
            if g.discount_bonus_player == Some(winner_id) {
                g.discount_bonus_player = None;
            }
        }
        winner.recompute_capacities(map_id);
    }

    remove_power_plant(g, chosen.number_x10);
    g.current_bid = None;
    g.auction_used_plant_discount = false;
    g.pending_market_refill = true;
}

fn to_resources_phase(g: &mut GameState, preserve_plant_discount: bool) {
    if g.map_id == MapId::BadenWuerttemberg || g.round == 1 {
        set_player_order(g);
    }
    let skip_dropped = !g.options.dropped_play_ai;
    for p in &mut g.players {
        p.bid = 0;
        p.passed = p.is_dropped && skip_dropped;
        p.skip_auction = false;
    }
    g.discount_bonus_player = None;

    if g.variant == Variant::Recharged && !preserve_plant_discount {
        if g.plant_discount_active {
            g.plant_discount_active = false;
            if !g.actual_market.is_empty() {
                g.actual_market.remove(0);
                add_power_plant(g);
            }
        } else if g.map_id == MapId::Benelux {
            g.discard_smallest_plant = true;
        }
    }

    if g.middle_east_step2_next {
        begin_step2_middle_east(g);
    }

    if g.future_market.iter().any(|pp| pp.is_step3()) {
        if g.map_id == MapId::MiddleEast && g.step == 1 && !g.options.middle_east_step3_card {
            enter_step_two_middle_east(g);
        } else {
            if step2_before_step3(g) {
                begin_step2(g);
                g.power_plants_deck = js_shuffle(&g.power_plants_deck, &g.seed);
            }
            if !g.actual_market.is_empty() {
                g.actual_market.remove(0);
            }
            g.future_market.pop();
            start_step(g, 3);
            apply_australia_step3_shift(g);
            apply_chile_step3(g);
            let mut market = std::mem::take(&mut g.actual_market);
            market.append(&mut g.future_market);
            g.actual_market = market;
            g.future_market.clear();
        }
    }

    g.phase = Phase::Resources;
    let last = *g.player_order.last().unwrap();
    set_current_player(g, last);
}

fn finish_after_purchase_or_discard(g: &mut GameState) {
    refill_market_after_purchase(g);
    let skip_dropped = !g.options.dropped_play_ai;
    for p in &mut g.players {
        p.bid = 0;
        p.passed = p.is_dropped && skip_dropped;
    }
    if g.players
        .iter()
        .any(|p| !p.skip_auction && !is_skipped_dropped(g, p))
    {
        next_player_auction(g, true);
    } else {
        to_resources_phase(g, false);
    }
}

fn resolve_fast_auction(g: &mut GameState, player_id: u8, bid: u16) {
    g.players[player_id as usize].bid = bid;
    g.current_players.retain(|&id| id != player_id);

    if !g.current_players.is_empty() {
        return;
    }

    g.fast_bid_moves = [None; MAX_PLAYERS];
    g.fast_bid_count = 0;

    let eligible_bidders: Vec<u8> = g
        .players
        .iter()
        .filter(|p| !is_skipped_dropped(g, p) && p.bid > 0)
        .map(|p| p.id)
        .collect();
    if eligible_bidders.is_empty() {
        g.plant_discount_active = g.auction_previous_plant_discount_active;
        g.card39_bought = g.auction_previous_card39_bought;
        g.auction_used_plant_discount = false;
        g.chosen_power_plant = None;
        g.current_bid = None;
        g.auctioning_player = None;
        let skip_dropped = !g.options.dropped_play_ai;
        for p in &mut g.players {
            p.bid = 0;
            p.passed = p.is_dropped && skip_dropped;
        }
        if g.players
            .iter()
            .any(|p| !p.skip_auction && !is_skipped_dropped(g, p))
        {
            next_player_auction(g, true);
        } else {
            let preserve_discount = g.plant_discount_active;
            to_resources_phase(g, preserve_discount);
        }
        return;
    }

    let mut bids: Vec<u16> = eligible_bidders
        .iter()
        .map(|&id| g.players[id as usize].bid)
        .collect();
    let highest_bid = *bids.iter().max().expect("at least one eligible fastBid");
    let highest_bidders: Vec<u8> = eligible_bidders
        .iter()
        .copied()
        .filter(|&id| g.players[id as usize].bid == highest_bid)
        .collect();
    let mut winner_id = highest_bidders[0];
    let mut cost = g.minimum_bid;

    if bids.len() > 1 {
        let pos = bids.iter().position(|&b| b == highest_bid).unwrap();
        bids.remove(pos);
        let second_highest = *bids.iter().max().unwrap();
        let mut idx = g.auctioning_player.unwrap() as usize;

        if highest_bidders.len() > 1 {
            while !highest_bidders.contains(&(idx as u8)) {
                idx = bidder_after(g, idx as u8) as usize;
            }
            cost = second_highest;
            winner_id = idx as u8;
        } else {
            cost = 0;
            while cost == 0 {
                if highest_bidders[0] == idx as u8 {
                    cost = second_highest;
                } else if eligible_bidders
                    .iter()
                    .any(|&id| id as usize == idx && g.players[idx].bid == second_highest)
                {
                    cost = second_highest + 1;
                }
                idx = bidder_after(g, idx as u8) as usize;
            }
        }
    }

    end_auction(g, winner_id, cost);

    let winner = &g.players[winner_id as usize];
    let held = winner.non_mine_plant_count(g.map_id);
    let over_limit =
        (held > 4 || (g.num_players() > 2 && held > 3)) && !is_skipped_dropped(g, winner);
    if over_limit {
        set_current_player(g, winner_id);
    } else {
        finish_after_purchase_or_discard(g);
    }
}

fn discard_down_to_capacity(g: &mut GameState, player_id: usize, resource: Resource) {
    let p = &mut g.players[player_id];
    match resource {
        Resource::Coal => {
            let excess = p.coal_left.saturating_sub(p.coal_capacity);
            g.coal_supply += excess;
            p.coal_left = p.coal_left.min(p.coal_capacity);
        }
        Resource::Oil => {
            let excess = p.oil_left.saturating_sub(p.oil_capacity);
            g.oil_supply += excess;
            p.oil_left = p.oil_left.min(p.oil_capacity);
        }
        _ => {}
    }
}

fn discard_down_to_storable(g: &mut GameState, player_id: usize, resource: Resource) {
    let keep = max_storable(&g.players[player_id], resource);
    let p = &mut g.players[player_id];
    match resource {
        Resource::Coal => {
            g.coal_supply += p.coal_left - keep;
            p.coal_left = keep;
        }
        Resource::Oil => {
            g.oil_supply += p.oil_left - keep;
            p.oil_left = keep;
        }
        Resource::Garbage => {
            g.garbage_supply += p.garbage_left - keep;
            p.garbage_left = keep;
        }
        Resource::Uranium => {}
    }
}

fn no_player_can_build(g: &GameState) -> bool {
    g.players
        .iter()
        .filter(|p| !is_skipped_dropped(g, p))
        .all(|p| build_options(g, p).iter().all(|c| c.price >= 9999))
}

fn is_valid_powering_subset(player: &PlayerState, subset: &[Plant], cheese_bonus: u8) -> bool {
    let mut coal_used = 0u8;
    let mut oil_used = 0u8;
    let mut garbage_used = 0u8;
    let mut uranium_used = 0u8;
    let mut hybrid_used = 0u8;
    let mut go_hybrid_used = 0u8;
    for pp in subset {
        match pp.plant_type {
            PlantType::Coal => coal_used += pp.cost,
            PlantType::Oil => oil_used += pp.cost,
            PlantType::Garbage => garbage_used += pp.cost,
            PlantType::Uranium => uranium_used += pp.cost,
            PlantType::Hybrid => hybrid_used += pp.cost,
            PlantType::GarbageOilHybrid => go_hybrid_used += pp.cost,
            PlantType::Wind | PlantType::Nuclear | PlantType::Step3 => {}
        }
    }
    if coal_used > player.coal_left
        || oil_used > player.oil_left
        || garbage_used > player.garbage_left + cheese_bonus
        || uranium_used > player.uranium_left
    {
        return false;
    }
    if hybrid_used > (player.coal_left - coal_used) + (player.oil_left - oil_used) {
        return false;
    }
    if go_hybrid_used > 0 {
        let coal_rem = player.coal_left - coal_used;
        let oil_rem = player.oil_left - oil_used;
        // Note: matches JS `player.garbageLeft - garbageUsed` (signed!)
        let garbage_rem = (player.garbage_left as i16) - (garbage_used as i16);
        if (go_hybrid_used as i16) > garbage_rem + (oil_rem as i16)
            || ((hybrid_used + go_hybrid_used) as i16)
                > (coal_rem as i16) + (oil_rem as i16) + garbage_rem
        {
            return false;
        }
    }
    true
}

pub fn calculate_max_cities_powered(g: &GameState, player: &PlayerState) -> u8 {
    let countable: Vec<Plant> = player
        .power_plants
        .iter()
        .copied()
        .filter(|pp| !g.is_uranium_mine(*pp) && !player.permit_plants.contains(&pp.number_x10))
        .collect();
    let alpine_owned = alpine_cities_owned(g, player);
    let cheese_bonus = if has_cheese_cellar(g) {
        player.aged_cheese_clamped()
    } else {
        0
    };
    let n = countable.len();
    let mut best = 0u8;
    let mut subset = Vec::with_capacity(n);
    for mask in 0..(1usize << n) {
        subset.clear();
        let mut powered = 0u8;
        let mut winds = 0u8;
        for (i, &pp) in countable.iter().enumerate() {
            if (mask & (1usize << i)) != 0 {
                subset.push(pp);
                powered += pp.cities_powered;
                if pp.plant_type == PlantType::Wind {
                    winds += 1;
                }
            }
        }
        if is_valid_powering_subset(player, &subset, cheese_bonus) {
            let total = powered + alpine_owned.min(winds);
            if total > best {
                best = total;
            }
        }
    }
    player.cities_count.min(best)
}

fn finalize_regions(g: &mut GameState) {
    let draft = g.region_draft.take().expect("region draft");
    let play_regions: HashSet<String> = draft.picked.iter().cloned().collect();
    let sd = static_data();
    let raw_map = sd.find_map(g.map_id.name(), g.variant.as_str()).unwrap();
    let (cities, conns, s3) = filter_map_to_regions(raw_map, &play_regions, g.num_players());
    apply_regional_power_plants(
        raw_map,
        g.map_id,
        &draft.picked,
        &mut g.actual_market,
        &mut g.future_market,
        &mut g.power_plants_deck,
        &g.seed,
        g.deck_mode,
    );
    let board = Arc::new(Board::compile(
        g.map_id,
        raw_map,
        &cities,
        &conns,
        s3.as_deref(),
    ));
    if g.map_id == MapId::UkIreland && g.num_players() == 2 {
        g.cities_to_end_game = CITIES_TO_END[0].min(board.num_cities as u8);
    }
    g.board = board;
    g.known_power_plant_deck = {
        let mut v = g.actual_market.clone();
        v.extend_from_slice(&g.future_market);
        v
    };
    g.cards_left = g.power_plants_deck.len() as u16;
    g.next_card_weak = next_card_is_plug(g);
    g.phase = Phase::Auction;
    let first = g.player_order[0];
    set_current_player(g, first);
}

pub fn advance_color_draft(g: &mut GameState) {
    let mask = g.options.setup_player_colors_mask;
    let next_picker = g
        .player_order
        .iter()
        .copied()
        .find(|&id| g.players[id as usize].color.is_none() && ((mask >> id) & 1) == 0);
    if let Some(pid) = next_picker {
        g.current_players = vec![pid];
        return;
    }
    g.color_draft = None;
    g.phase = if g.region_draft.is_some() {
        Phase::RegionSelection
    } else {
        Phase::Auction
    };
    let first = g.player_order[0];
    set_current_player(g, first);
}

/// Apply one atomic move for `player_id` (equivalent to `engine.ts::move(G, move, playerNumber)`).
pub fn apply_move(g: &mut GameState, mv: Move, player_id: u8) {
    let pid = player_id as usize;

    match mv {
        Move::ChoosePowerPlant(plant_x10) => {
            let chosen = *g
                .actual_market
                .iter()
                .find(|p| p.number_x10 == plant_x10)
                .expect("chosen plant in actualMarket");
            g.chosen_power_plant = Some(chosen);
            g.auctioning_player = Some(player_id);
            g.auction_used_plant_discount = false;
            g.auction_previous_plant_discount_active = g.plant_discount_active;
            g.auction_previous_card39_bought = g.card39_bought;

            let deck_for_phase_out = g.options.power_plant_deck.unwrap_or(DeckMode::Standard);
            if phase_out_plants(deck_for_phase_out).contains(&plant_x10) {
                g.card39_bought = true;
            }

            if g.variant == Variant::Recharged
                && g.plant_discount_active
                && g.actual_market
                    .first()
                    .map(|p| p.number_x10 == chosen.number_x10)
                    .unwrap_or(false)
            {
                g.minimum_bid = 1;
                g.plant_discount_active = false;
                g.auction_used_plant_discount = true;
            } else {
                g.minimum_bid = chosen.printed_number();
            }

            let not_passed: Vec<u8> = g
                .players
                .iter()
                .filter(|p| !p.skip_auction && !is_skipped_dropped(g, p))
                .map(|p| p.id)
                .collect();
            if not_passed.len() == 1 {
                let winner_id = not_passed[0];
                let min_bid = g.minimum_bid;
                end_auction(g, winner_id, min_bid);

                let held = g.players[winner_id as usize].non_mine_plant_count(g.map_id);
                let over_limit = held > 4 || (g.num_players() > 2 && held > 3);
                if let Some(bonus_pid) = g.discount_bonus_player {
                    if !over_limit {
                        refill_market_after_purchase(g);
                    }
                    set_current_player(g, bonus_pid);
                } else if !over_limit {
                    refill_market_after_purchase(g);
                    to_resources_phase(g, false);
                }
            } else if g.options.fast_bid {
                g.current_players = g
                    .player_order
                    .iter()
                    .copied()
                    .filter(|&id| {
                        !g.players[id as usize].skip_auction
                            && !is_skipped_dropped(g, &g.players[id as usize])
                    })
                    .collect();
            }
        }

        Move::Bid(amount) => {
            if g.options.fast_bid {
                g.fast_bid_moves[pid] = Some(SealedAuctionMove::Bid(amount));
                g.fast_bid_count += 1;
                resolve_fast_auction(g, player_id, amount);
            } else {
                g.current_bid = Some(amount);
                g.players[pid].bid = amount;
                next_bidder(g);
            }
        }

        Move::ChooseRegion(region_idx) => {
            let sd = static_data();
            let raw_map = sd.find_map(g.map_id.name(), g.variant.as_str()).unwrap();
            let graph = compute_region_graph(&raw_map.cities, &raw_map.connections);
            let region_name = graph.regions[region_idx as usize].clone();
            let done = {
                let draft = g.region_draft.as_mut().expect("region draft");
                draft.picked.push(region_name);
                draft.picked.len() >= draft.regions_needed as usize
            };
            if done {
                finalize_regions(g);
            } else {
                let pos = g
                    .player_order
                    .iter()
                    .position(|&id| id == player_id)
                    .unwrap();
                let next_id = g.player_order[(pos + 1) % g.num_players()];
                g.current_players = vec![next_id];
            }
        }

        Move::ChooseColor(color_idx) => {
            g.players[pid].color = Some(color_idx);
            if let Some(ref mut draft) = g.color_draft {
                draft
                    .picked
                    .push(PLAYER_COLORS[color_idx as usize].to_string());
            }
            advance_color_draft(g);
        }

        Move::Pass => match g.phase {
            Phase::Auction => {
                if g.chosen_power_plant.is_none() {
                    g.players[pid].skip_auction = true;
                    if g.discount_bonus_player == Some(player_id) {
                        g.discount_bonus_player = None;
                    }
                    g.auction_skips += 1;
                    if g.auction_skips == 1
                        && g.map_id == MapId::Russia
                        && !g.actual_market.is_empty()
                    {
                        g.actual_market.remove(0);
                        add_power_plant(g);
                    }

                    if g.players
                        .iter()
                        .any(|p| !p.skip_auction && !is_skipped_dropped(g, p))
                    {
                        next_player_auction(g, false);
                    } else {
                        if g.auction_skips as usize == g.num_players()
                            && g.map_id == MapId::BadenWuerttemberg
                        {
                            for _ in 0..2 {
                                if !g.actual_market.is_empty() {
                                    g.actual_market.remove(0);
                                    add_power_plant(g);
                                }
                            }
                        } else if g.auction_skips as usize == g.num_players()
                            && g.variant == Variant::Original
                            && !matches!(g.map_id, MapId::China | MapId::Russia)
                            && !g.actual_market.is_empty()
                        {
                            g.actual_market.remove(0);
                            add_power_plant(g);
                        }
                        to_resources_phase(g, false);
                    }
                } else if g.options.fast_bid {
                    g.fast_bid_moves[pid] = Some(SealedAuctionMove::Pass);
                    g.fast_bid_count += 1;
                    resolve_fast_auction(g, player_id, 0);
                } else {
                    g.players[pid].passed = true;
                    let not_passed: Vec<u8> = g
                        .players
                        .iter()
                        .filter(|p| !p.passed && !p.skip_auction && !is_skipped_dropped(g, p))
                        .map(|p| p.id)
                        .collect();
                    if not_passed.len() == 1 {
                        let winner_id = not_passed[0];
                        let wbid = g.players[winner_id as usize].bid;
                        end_auction(g, winner_id, wbid);
                        let winner = &g.players[winner_id as usize];
                        let held = winner.non_mine_plant_count(g.map_id);
                        let over_limit = (held > 4 || (g.num_players() > 2 && held > 3))
                            && !is_skipped_dropped(g, winner);
                        if over_limit {
                            set_current_player(g, winner_id);
                        } else {
                            finish_after_purchase_or_discard(g);
                        }
                    } else {
                        next_bidder(g);
                    }
                }
            }

            Phase::Resources => {
                if g.map_id == MapId::India {
                    if g.chosen_resource.is_some() {
                        g.chosen_resource = None;
                    } else {
                        g.players[pid].passed = true;
                    }
                } else {
                    g.players[pid].passed = true;
                }

                if matches!(g.map_id, MapId::Korea | MapId::Chile) {
                    g.chosen_side = None;
                }

                if g.players
                    .iter()
                    .all(|p| p.passed || is_skipped_dropped(g, p))
                {
                    let skip_dropped = !g.options.dropped_play_ai;
                    for p in &mut g.players {
                        p.passed = p.is_dropped && skip_dropped;
                    }
                    g.phase = Phase::Building;
                    if g.middle_east_step2_next {
                        begin_step2_middle_east(g);
                    }
                    if g.map_id == MapId::India {
                        g.cities_built_in_current_round = 0;
                    }
                    let last = *g.player_order.last().unwrap();
                    set_current_player(g, last);
                    if is_skipped_dropped(g, &g.players[g.current_players[0] as usize])
                        && g.players.iter().any(|p| !is_skipped_dropped(g, p))
                    {
                        let cid = g.current_players[0] as usize;
                        g.players[cid].passed = true;
                        next_player_reverse(g);
                    }
                } else {
                    next_player_reverse(g);
                }

                if g.map_id == MapId::India && g.phase == Phase::Resources {
                    while g.players[g.current_players[0] as usize].passed {
                        next_player_reverse(g);
                    }
                }
            }

            Phase::Building => {
                g.players[pid].passed = true;
                if g.players
                    .iter()
                    .all(|p| p.passed || is_skipped_dropped(g, p))
                {
                    let max_cities = g.players.iter().map(|p| p.cities_count).max().unwrap_or(0);
                    if g.step == 1 {
                        let total_built: usize =
                            g.players.iter().map(|p| p.cities_count as usize).sum();
                        let all_filled = total_built >= g.board.num_cities;
                        if (max_cities >= g.cities_to_step2 || all_filled)
                            && !matches!(g.map_id, MapId::MiddleEast | MapId::Manhattan)
                        {
                            begin_step2(g);
                        }
                    }

                    let stuck = g.options.stall_ends
                        && max_cities < g.cities_to_end_game
                        && g.step == 3
                        && no_player_can_build(g);

                    if max_cities >= g.cities_to_end_game || stuck {
                        g.phase = Phase::GameEnd;
                        g.current_players.clear();
                        for i in 0..g.num_players() {
                            let powered = calculate_max_cities_powered(g, &g.players[i]);
                            g.players[i].cities_powered = powered;
                        }
                        if g.map_id == MapId::India
                            && (g.cities_built_in_current_round as usize) > g.num_players() * 2
                        {
                            for i in 0..g.num_players() {
                                let idx = (g.players[i].cities_powered as usize)
                                    .min(g.board.payment_table.len().saturating_sub(1));
                                let pay = (g.board.payment_table[idx] as i32
                                    - 3 * (g.players[i].cities_count as i32))
                                    .max(0);
                                g.players[i].money += pay;
                            }
                        }
                        if g.uranium_mine_market.is_some() {
                            let rev: Vec<u8> = g.player_order.iter().copied().rev().collect();
                            for idx in rev {
                                sell_uranium_mine(g, idx as usize);
                            }
                        }
                    } else {
                        let skip_dropped = !g.options.dropped_play_ai;
                        for p in &mut g.players {
                            p.passed = p.is_dropped && skip_dropped;
                            p.power_plants_not_used = p
                                .power_plants
                                .iter()
                                .filter(|pp| !p.permit_plants.contains(&pp.number_x10))
                                .map(|pp| pp.number_x10)
                                .collect();
                        }
                        g.phase = Phase::Bureaucracy;
                        g.current_players = g
                            .player_order
                            .iter()
                            .copied()
                            .filter(|&id| {
                                !g.players[id as usize].passed
                                    && !is_skipped_dropped(g, &g.players[id as usize])
                            })
                            .collect();

                        if g.map_id == MapId::India {
                            for i in 0..g.num_players() {
                                let target = calculate_max_cities_powered(g, &g.players[i]);
                                g.players[i].target_cities_powered = Some(target);
                            }
                        }

                        if g.middle_east_step2_next {
                            begin_step2_middle_east(g);
                        }

                        if g.map_id == MapId::China && g.step <= 2 {
                            rebuild_plant_market_for_china(g);
                        } else if g.future_market.is_empty() && g.map_id != MapId::Manhattan {
                            start_step(g, 3);
                            apply_australia_step3_shift(g);
                            apply_chile_step3(g);
                        }
                    }
                } else {
                    next_player_reverse(g);
                }
            }

            Phase::Bureaucracy => {
                g.players[pid].passed = true;
                let payment = power_income(g, &g.players[pid]);
                let mut pl = std::mem::replace(&mut g.players[pid], PlayerState::new(player_id));
                ripen_cheese(g, &mut pl);
                pl.money += payment;
                pl.cities_powered = 0;
                if g.map_id == MapId::India {
                    pl.target_cities_powered = Some(0);
                }
                g.players[pid] = pl;

                if g.players
                    .iter()
                    .all(|p| p.passed || is_skipped_dropped(g, p))
                {
                    end_bureaucracy_round(g);
                } else {
                    g.current_players = g
                        .player_order
                        .iter()
                        .copied()
                        .filter(|&id| {
                            !g.players[id as usize].passed
                                && !is_skipped_dropped(g, &g.players[id as usize])
                        })
                        .collect();
                }
            }

            _ => {}
        },

        Move::DiscardPowerPlant { plant_x10, extra } => {
            let map_id = g.map_id;
            let pos = g.players[pid]
                .power_plants
                .iter()
                .position(|p| p.number_x10 == plant_x10)
                .expect("plant to discard");
            let pp = g.players[pid].power_plants.remove(pos);
            g.players[pid].recompute_capacities(map_id);

            let has_extra = extra.iter().any(|&v| v > 0);
            if has_extra {
                g.coal_supply += extra[0];
                g.players[pid].coal_left -= extra[0];
                g.oil_supply += extra[1];
                g.players[pid].oil_left -= extra[1];
                g.garbage_supply += extra[2];
                g.players[pid].garbage_left -= extra[2];
                g.uranium_supply += extra[3];
                g.players[pid].uranium_left -= extra[3];
                let _ = pp;
                finish_after_purchase_or_discard(g);
            } else {
                let go_hybrid = has_garbage_oil_hybrid(&g.players[pid]);
                let mut to_discard = if go_hybrid {
                    fuel_over_capacity(&g.players[pid])
                } else {
                    coal_oil_over_capacity(&g.players[pid])
                };

                if !go_hybrid && g.players[pid].garbage_left > g.players[pid].garbage_capacity {
                    let excess = g.players[pid].garbage_left - g.players[pid].garbage_capacity;
                    g.garbage_supply += excess;
                    g.players[pid].garbage_left = g.players[pid].garbage_capacity;
                }
                if g.players[pid].uranium_left > g.players[pid].uranium_capacity {
                    let excess = g.players[pid].uranium_left - g.players[pid].uranium_capacity;
                    g.uranium_supply += excess;
                    g.players[pid].uranium_left = g.players[pid].uranium_capacity;
                }

                if to_discard.len() == 1 {
                    let r = to_discard.pop().unwrap();
                    if go_hybrid {
                        discard_down_to_storable(g, pid, r);
                    } else {
                        discard_down_to_capacity(g, pid, r);
                    }
                }
                if to_discard.is_empty() {
                    finish_after_purchase_or_discard(g);
                }
            }
        }

        Move::DiscardResources(resource) => {
            match resource {
                Resource::Coal => {
                    g.players[pid].coal_left -= 1;
                    g.coal_supply += 1;
                }
                Resource::Oil => {
                    g.players[pid].oil_left -= 1;
                    g.oil_supply += 1;
                }
                Resource::Garbage if has_garbage_oil_hybrid(&g.players[pid]) => {
                    g.players[pid].garbage_left -= 1;
                    g.garbage_supply += 1;
                }
                _ => {}
            }
            let go_hybrid = has_garbage_oil_hybrid(&g.players[pid]);
            let mut to_discard = if go_hybrid {
                fuel_over_capacity(&g.players[pid])
            } else {
                coal_oil_over_capacity(&g.players[pid])
            };
            if to_discard.len() == 1 {
                let r = to_discard.pop().unwrap();
                if go_hybrid {
                    discard_down_to_storable(g, pid, r);
                } else {
                    discard_down_to_capacity(g, pid, r);
                }
            }
            if to_discard.is_empty() {
                finish_after_purchase_or_discard(g);
            }
        }

        Move::BuyResource {
            resource,
            side,
            from_storage,
        } => {
            g.chosen_resource = Some(resource);
            if let Some(s) = side {
                g.chosen_side = Some(s);
            }
            let is_north = side == Some(MarketSide::North);
            let price: u16 = match resource {
                Resource::Coal => {
                    if is_north {
                        let m = g.coal_market_north.as_mut().unwrap();
                        let prices = g.coal_prices_north.as_ref().unwrap();
                        let p = prices[prices.len() - *m as usize];
                        g.players[pid].coal_left += 1;
                        *m -= 1;
                        p
                    } else if from_storage {
                        g.players[pid].coal_left += 1;
                        *g.coal_storage.as_mut().unwrap() -= 1;
                        8
                    } else if g.coal_market == 0 {
                        g.players[pid].coal_left += 1;
                        g.coal_supply -= 1;
                        8
                    } else {
                        let p = g.coal_prices[g.coal_prices.len() - g.coal_market as usize];
                        g.players[pid].coal_left += 1;
                        g.coal_market -= 1;
                        p
                    }
                }
                Resource::Oil => {
                    if is_north {
                        let m = g.oil_market_north.as_mut().unwrap();
                        let prices = g.oil_prices_north.as_ref().unwrap();
                        let p = prices[prices.len() - *m as usize];
                        g.players[pid].oil_left += 1;
                        *m -= 1;
                        p
                    } else {
                        let p = g.oil_prices[g.oil_prices.len() - g.oil_market as usize];
                        g.players[pid].oil_left += 1;
                        g.oil_market -= 1;
                        p
                    }
                }
                Resource::Garbage => {
                    if is_north {
                        let m = g.garbage_market_north.as_mut().unwrap();
                        let prices = g.garbage_prices_north.as_ref().unwrap();
                        let p = prices[prices.len() - *m as usize];
                        g.players[pid].garbage_left += 1;
                        *m -= 1;
                        p
                    } else {
                        let raw_p =
                            g.garbage_prices[g.garbage_prices.len() - g.garbage_market as usize];
                        let p = garbage_price(g, &g.players[pid], raw_p);
                        g.players[pid].garbage_left += 1;
                        g.garbage_market -= 1;
                        p
                    }
                }
                Resource::Uranium => {
                    let p = g.uranium_prices[g.uranium_prices.len() - g.uranium_market as usize];
                    g.players[pid].uranium_left += 1;
                    g.uranium_market -= 1;
                    p
                }
            };
            g.players[pid].money -= price as i32;
        }

        Move::Build {
            city_id,
            price,
            free_jump,
        } => {
            let mut is_japan_free_jump = false;
            if g.map_id == MapId::Japan
                && !g.players[pid].used_free_jump
                && g.players[pid].cities_count >= 1
            {
                if g.round == 1 && ((g.board.starting_cities_mask >> city_id) & 1) == 1 {
                    is_japan_free_jump = true;
                } else if free_jump {
                    is_japan_free_jump = true;
                }
            }

            g.city_occupancy[city_id as usize] += 1;
            g.players[pid].cities_mask |= 1u128 << city_id;
            g.players[pid].cities_count += 1;
            g.players[pid].money -= price as i32;

            if is_japan_free_jump {
                g.players[pid].used_free_jump = true;
            }
            if g.map_id == MapId::India {
                g.cities_built_in_current_round += 1;
            }

            if g.variant == Variant::Original
                && !g.actual_market.is_empty()
                && (g.players[pid].cities_count as u16) >= g.actual_market[0].printed_number()
                && !matches!(
                    g.map_id,
                    MapId::China | MapId::Russia | MapId::BadenWuerttemberg
                )
            {
                // Note: JS compares `player.cities.length >= G.actualMarket[0].number`
                if (g.players[pid].cities_count as u16) * 10 >= g.actual_market[0].number_x10 {
                    g.actual_market.remove(0);
                    add_power_plant(g);
                }
            }
        }

        Move::UsePowerPlant {
            plant_x10,
            spent,
            cities_powered,
            aged_spent,
        } => {
            g.players[pid]
                .power_plants_not_used
                .retain(|&x| x != plant_x10);
            let aged_before = g.players[pid].aged_cheese_clamped();

            // Coal
            if spent[0] > 0 {
                g.players[pid].coal_left -= spent[0];
                if let Some(ref mut storage) = g.coal_storage {
                    *storage += spent[0];
                } else {
                    g.coal_supply += spent[0];
                }
            }
            // Oil
            if spent[1] > 0 {
                g.players[pid].oil_left -= spent[1];
                g.oil_supply += spent[1];
            }
            // Garbage
            if spent[2] > 0 {
                g.players[pid].garbage_left -= spent[2];
                g.garbage_supply += spent[2];
            }
            // Uranium
            if spent[3] > 0 {
                g.players[pid].uranium_left -= spent[3];
                g.uranium_supply += spent[3];
            }

            if aged_before > 0 {
                g.players[pid].aged_cheese = aged_before
                    .saturating_sub(aged_spent)
                    .min(g.players[pid].garbage_left);
            }
            g.players[pid].cities_powered += cities_powered;
        }

        Move::ReopenPowering(_) => {
            // Revision-only move handled by wrapper/replay, not core simulation.
        }
    }

    g.cards_left = g.power_plants_deck.len() as u16;
    g.next_card_weak = next_card_is_plug(g);
}

fn end_bureaucracy_round(g: &mut GameState) {
    let p_idx = g.num_players() - 2;
    let s_idx = (g.step - 1) as usize;

    // 1. Australia uranium mine sales & resupply
    if g.uranium_mine_market.is_some() {
        let rev: Vec<u8> = g.player_order.iter().copied().rev().collect();
        for idx in rev {
            sell_uranium_mine(g, idx as usize);
        }
        if let Some(ref umr) = g.board.uranium_mine_resupply {
            resupply_uranium_mine(g, umr[p_idx][s_idx]);
        }
    }

    // 2. Resource resupply (North first on Korea / Chile)
    let coal_cap_s = (g.coal_prices.len() as u8).saturating_sub(g.coal_market);
    let oil_cap_s = (g.oil_prices.len() as u8).saturating_sub(g.oil_market);
    let garbage_cap_s = (g.garbage_prices.len() as u8).saturating_sub(g.garbage_market);
    let uranium_cap_s = (g.uranium_prices.len() as u8).saturating_sub(g.uranium_market);

    if let Some(rn) = g.board.resupply_north {
        if let Some(ref mut cmn) = g.coal_market_north {
            let cap = (g.coal_prices_north.as_ref().unwrap().len() as u8).saturating_sub(*cmn);
            let add = g.coal_supply.min(rn[0][p_idx][s_idx]).min(cap);
            *cmn += add;
            g.coal_supply -= add;
        }
        if let Some(ref mut omn) = g.oil_market_north {
            let cap = (g.oil_prices_north.as_ref().unwrap().len() as u8).saturating_sub(*omn);
            let add = g.oil_supply.min(rn[1][p_idx][s_idx]).min(cap);
            *omn += add;
            g.oil_supply -= add;
        }
        if let Some(ref mut gmn) = g.garbage_market_north {
            let cap = (g.garbage_prices_north.as_ref().unwrap().len() as u8).saturating_sub(*gmn);
            let add = g.garbage_supply.min(rn[2][p_idx][s_idx]).min(cap);
            *gmn += add;
            g.garbage_supply -= add;
        }
    }

    // Coal South (South Africa pulls from coalStorage first)
    let coal_want = g.board.resupply[0][p_idx][s_idx];
    if let Some(ref mut storage) = g.coal_storage {
        let want = coal_want.min(coal_cap_s);
        let from_storage = (*storage).min(want);
        let from_supply = g.coal_supply.min(want - from_storage);
        g.coal_market += from_storage + from_supply;
        *storage -= from_storage;
        g.coal_supply -= from_supply;
    } else {
        let add = g.coal_supply.min(coal_want).min(coal_cap_s);
        g.coal_market += add;
        g.coal_supply -= add;
    }

    // Oil South (Middle East shifts prices downward on short supply)
    let oil_want = g.board.resupply[1][p_idx][s_idx];
    if g.map_id == MapId::MiddleEast {
        if g.oil_market == 0 {
            g.oil_prices = DEFAULT_OIL_PRICES.to_vec();
        }
        for _ in 0..oil_want {
            if g.oil_supply > 0 {
                g.oil_market += 1;
                g.oil_supply -= 1;
            } else {
                g.oil_prices.pop();
                g.oil_prices.insert(0, 1);
            }
        }
    } else {
        let add = g.oil_supply.min(oil_want).min(oil_cap_s);
        g.oil_market += add;
        g.oil_supply -= add;
    }

    // Garbage South
    let garbage_want = g.board.resupply[2][p_idx][s_idx];
    let g_add = g.garbage_supply.min(garbage_want).min(garbage_cap_s);
    g.garbage_market += g_add;
    g.garbage_supply -= g_add;

    // Uranium South (Recharged Germany / Italy stop after phase-out plant bought)
    if g.variant != Variant::Recharged
        || !matches!(g.map_id, MapId::Germany | MapId::Italy)
        || !g.card39_bought
    {
        let uranium_want = g.board.resupply[3][p_idx][s_idx];
        let u_add = g.uranium_supply.min(uranium_want).min(uranium_cap_s);
        g.uranium_market += u_add;
        g.uranium_supply -= u_add;
    }

    // 3. Power plant market Bureaucracy update
    if g.map_id == MapId::Manhattan {
        apply_manhattan_market_lifecycle(g);
    } else if g.map_id == MapId::MiddleEast && g.step == 2 && !g.future_market.is_empty() {
        let pp = g.future_market.pop().unwrap();
        g.power_plants_deck.push(pp);
        add_power_plant(g);

        if !g.options.middle_east_step3_card || !g.future_market.is_empty() {
            let pp2 = if !g.future_market.is_empty() {
                g.future_market.pop()
            } else {
                g.actual_market.pop()
            };
            if let Some(p2) = pp2 {
                g.power_plants_deck.push(p2);
                add_power_plant(g);
            }
        }
    } else if !g.future_market.is_empty() {
        if g.map_id == MapId::Benelux
            && (g.variant == Variant::Original || g.discard_smallest_plant)
        {
            if !g.actual_market.is_empty() {
                g.actual_market.remove(0);
                add_power_plant(g);
            }
            g.discard_smallest_plant = false;
        }

        let to_push = if g.map_id == MapId::Quebec {
            let fe = g.options.fusion_ecological;
            if let Some(pos) = g.future_market.iter().rposition(|pp| !pp.is_ecological(fe)) {
                Some(g.future_market.remove(pos))
            } else if let Some(pos) = g.actual_market.iter().rposition(|pp| !pp.is_ecological(fe)) {
                Some(g.actual_market.remove(pos))
            } else {
                None
            }
        } else {
            g.future_market.pop()
        };

        if let Some(pp) = to_push {
            g.power_plants_deck.push(pp);
            add_power_plant(g);
        }
    } else if !g.actual_market.is_empty() && (g.map_id != MapId::China || g.step == 3) {
        g.actual_market.remove(0);
        add_power_plant(g);
    }

    // 4. End-of-round rules & transition to next round
    apply_tribute(g);
    g.round += 1;
    start_strikes(g);
    for p in &mut g.players {
        p.permit_plants.clear();
    }

    if g.map_id != MapId::BadenWuerttemberg {
        set_player_order(g);
    }
    let skip_dropped = !g.options.dropped_play_ai;
    for p in &mut g.players {
        p.passed = p.is_dropped && skip_dropped;
    }
    g.auction_skips = 0;

    if g.middle_east_step2_next {
        begin_step2_middle_east(g);
    }

    if !g.actual_market.is_empty() {
        g.phase = Phase::Auction;
        if g.future_market.is_empty() && !matches!(g.map_id, MapId::China | MapId::Manhattan) {
            start_step(g, 3);
            apply_australia_step3_shift(g);
            apply_chile_step3(g);
        }
        g.plant_discount_active = g.variant == Variant::Recharged
            && !(g.options.end_plant_discount_at_step3 && g.step == 3)
            && !matches!(
                g.map_id,
                MapId::China | MapId::Russia | MapId::BadenWuerttemberg
            );
        let first = g.player_order[0];
        set_current_player(g, first);
    } else {
        to_resources_phase(g, false);
    }
}

pub fn scores(g: &GameState) -> Vec<u8> {
    if g.ended() {
        g.players.iter().map(|p| p.cities_powered).collect()
    } else {
        vec![0; g.num_players()]
    }
}

/// Seat IDs sorted best-first by (citiesPowered, money, citiesCount) descending.
pub fn players_sorted_by_score(g: &GameState) -> Vec<u8> {
    let mut ids: Vec<u8> = (0..g.num_players() as u8).collect();
    ids.sort_by(|&a, &b| {
        let pa = &g.players[a as usize];
        let pb = &g.players[b as usize];
        pa.cities_powered
            .cmp(&pb.cities_powered)
            .then_with(|| pa.money.cmp(&pb.money))
            .then_with(|| pa.cities_count.cmp(&pb.cities_count))
            .then_with(|| a.cmp(&b))
    });
    ids.reverse();
    ids
}
