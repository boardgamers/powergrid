//! Direct live BGS `GameState` JSON loader (handles `stripSecret`-redacted states where
//! `seed === "secret"`, `powerPlantsDeck === []`, and hidden opponent `money === -1`)
//! PLUS complete saveable turn planner (`plan_full_turn_lines`) for BGS external HTTP bots!

use crate::available_moves::available_moves;
use crate::board::Board;
use crate::bot::{Bot, EngineHeuristicBot, ValueTableBot, xorshift64};
use crate::deck::{phase_out_plants, plant_catalogue};
use crate::json_bridge::{move_to_json, parse_options_from_saved_state};
use crate::setup::PLAYER_COLORS;
use crate::state::{ColorDraftState, GameState, PlayerState, RegionDraftState};
use crate::static_data::{PlantType, RawCity, RawConnection, static_data};
use crate::step::apply_move;
use crate::types::{
    DeckMode, MAX_CITIES, MAX_PLAYERS, MapId, MarketSide, Move, Phase, Plant, Resource,
};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

fn parse_plant(v: &Value) -> Option<Plant> {
    let number = v["number"].as_f64()?;
    let pt = v["type"].as_u64()? as u8;
    let cost = v["cost"].as_u64()? as u8;
    let cities_powered = v["citiesPowered"].as_u64()? as u8;
    let storage = v["storage"].as_u64().map(|x| x as u8);
    Some(Plant::from_f64_number(
        number,
        PlantType::from_u8(pt),
        cost,
        cities_powered,
        storage,
    ))
}

fn parse_plant_array(v: &Value) -> Vec<Plant> {
    v.as_array()
        .map(|arr| arr.iter().filter_map(parse_plant).collect())
        .unwrap_or_default()
}

fn parse_u16_array(v: &Value) -> Option<Vec<u16>> {
    v.as_array().map(|arr| {
        arr.iter()
            .filter_map(|x| x.as_u64().map(|n| n as u16))
            .collect()
    })
}

fn parse_raw_cities(v: &Value) -> Result<Vec<RawCity>, String> {
    let arr = v.as_array().ok_or("missing map.cities array")?;
    let mut out = Vec::with_capacity(arr.len());
    for c in arr {
        out.push(RawCity {
            name: c["name"].as_str().ok_or("city missing name")?.to_string(),
            region: c["region"].as_str().unwrap_or("").to_string(),
            transregional: c["transregional"].as_bool().unwrap_or(false),
            slot_costs: parse_u16_array(&c["slotCosts"]),
            step_slots: c["stepSlots"].as_array().map(|a| {
                a.iter()
                    .filter_map(|x| x.as_u64().map(|n| n as u8))
                    .collect()
            }),
            single_occupancy: c["singleOccupancy"].as_bool().unwrap_or(false),
            min_players: c["minPlayers"].as_u64().map(|n| n as u8),
            island: c["island"].as_str().map(|s| s.to_string()),
            connection_cost: c["connectionCost"].as_u64().map(|n| n as u16),
            grid: c["grid"].as_str().map(|s| s.to_string()),
            alpine: c["alpine"].as_bool().unwrap_or(false),
            strike: c["strike"].as_u64().map(|n| n as u16),
        });
    }
    Ok(out)
}

fn parse_raw_connections(v: &Value) -> Vec<RawConnection> {
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for con in arr {
        if let Some(nodes) = con["nodes"].as_array() {
            if nodes.len() == 2 {
                if let (Some(a), Some(b)) = (nodes[0].as_str(), nodes[1].as_str()) {
                    out.push(RawConnection {
                        nodes: [a.to_string(), b.to_string()],
                        cost: con["cost"].as_u64().unwrap_or(0) as u16,
                        ignore_for_regions: con["ignoreForRegions"].as_bool().unwrap_or(false),
                    });
                }
            }
        }
    }
    out
}

/// Load a live (possibly `stripSecret`-redacted!) BGS `GameState` JSON directly into a Rust `GameState`.
/// Works across ALL 28 maps, `chooseRegions`, `randomizeMap`, `fastBid`, and `showMoney: false`.
pub fn from_live_state_json(
    data: &Value,
    perspective_pid: u8,
    rng: &mut u64,
) -> Result<GameState, String> {
    let map_name = data["map"]["name"]
        .as_str()
        .or_else(|| data["options"]["map"].as_str())
        .ok_or("missing map.name")?;
    let map_id = MapId::from_name(map_name).ok_or_else(|| format!("unknown map {map_name}"))?;
    let mut options = parse_options_from_saved_state(data);
    options.map = Some(map_id);
    let variant = options.variant;
    let deck_mode = options.power_plant_deck.unwrap_or_else(|| {
        if options.alternate_power_plants && matches!(map_id, MapId::Europe | MapId::NorthAmerica) {
            DeckMode::Deck2
        } else {
            DeckMode::Standard
        }
    });
    options.power_plant_deck = Some(deck_mode);

    let sd = static_data();
    let raw_static_map = sd
        .find_map(map_id.name(), variant.as_str())
        .ok_or_else(|| format!("map {map_name} not in static_data"))?;

    // Compile Board directly from live `data["map"]` (automatically handles region selection & randomizeMap!)
    let live_cities = parse_raw_cities(&data["map"]["cities"])?;
    let live_conns = parse_raw_connections(&data["map"]["connections"]);
    let live_step3 = if data["map"]["step3Connections"].is_array() {
        Some(parse_raw_connections(&data["map"]["step3Connections"]))
    } else {
        None
    };
    let board = Arc::new(Board::compile(
        map_id,
        raw_static_map,
        &live_cities,
        &live_conns,
        live_step3.as_deref(),
    ));

    let raw_players = data["players"].as_array().ok_or("missing players array")?;
    let num_players = raw_players.len();
    if !(2..=6).contains(&num_players) {
        return Err(format!("invalid player count {num_players}"));
    }

    let mut city_occupancy = [0u8; MAX_CITIES];
    let mut players = Vec::with_capacity(num_players);
    for (idx, rp) in raw_players.iter().enumerate() {
        let mut pl = PlayerState::new(idx as u8);
        pl.power_plants = parse_plant_array(&rp["powerPlants"]);
        pl.coal_left = rp["coalLeft"].as_i64().unwrap_or(0).max(0) as u8;
        pl.oil_left = rp["oilLeft"].as_i64().unwrap_or(0).max(0) as u8;
        pl.garbage_left = rp["garbageLeft"].as_i64().unwrap_or(0).max(0) as u8;
        pl.aged_cheese = rp["agedCheese"].as_u64().unwrap_or(0) as u8;
        pl.uranium_left = rp["uraniumLeft"].as_i64().unwrap_or(0).max(0) as u8;
        pl.recompute_capacities(map_id);

        // Handle hidden opponent money (`money == -1` after stripSecret when showMoney == false)
        let raw_money = rp["money"].as_i64().unwrap_or(50) as i32;
        pl.money = if raw_money < 0 && idx as u8 != perspective_pid {
            // Reasonable public estimate when money is hidden: 50 + totalIncome - totalSpent if tracked, else heuristic
            let inc = rp["totalIncome"].as_i64().unwrap_or(0);
            let spent = rp["totalSpentCities"].as_i64().unwrap_or(0)
                + rp["totalSpentConnections"].as_i64().unwrap_or(0)
                + rp["totalSpentPlants"].as_i64().unwrap_or(0)
                + rp["totalSpentResources"].as_i64().unwrap_or(0);
            if inc > 0 || spent > 0 {
                (50 + inc - spent).clamp(10, 250) as i32
            } else {
                let c = rp["cities"].as_array().map(|a| a.len()).unwrap_or(0) as i32;
                (30 + c * 4).min(120)
            }
        } else {
            raw_money.max(0)
        };

        pl.houses_left = rp["housesLeft"].as_u64().unwrap_or(22) as u8;
        if let Some(cities) = rp["cities"].as_array() {
            for c in cities {
                if let Some(cname) = c["name"].as_str() {
                    if let Some(&cid) = board.city_by_name.get(cname) {
                        if ((pl.cities_mask >> cid) & 1) == 0 {
                            pl.cities_mask |= 1u128 << cid;
                            pl.cities_count += 1;
                            city_occupancy[cid as usize] += 1;
                        }
                    }
                }
            }
        }

        if let Some(arr) = rp["powerPlantsNotUsed"].as_array() {
            pl.power_plants_not_used = arr
                .iter()
                .filter_map(|v| v.as_f64().map(|n| (n * 10.0).round() as u16))
                .collect();
        }
        if let Some(arr) = rp["permitPlants"].as_array() {
            pl.permit_plants = arr
                .iter()
                .filter_map(|v| v.as_f64().map(|n| (n * 10.0).round() as u16))
                .collect();
        }
        pl.bid = rp["bid"].as_u64().unwrap_or(0) as u16;
        pl.passed = rp["passed"].as_bool().unwrap_or(false);
        pl.skip_auction = rp["skipAuction"].as_bool().unwrap_or(false);
        pl.cities_powered = rp["citiesPowered"].as_u64().unwrap_or(0) as u8;
        pl.target_cities_powered = rp["targetCitiesPowered"].as_u64().map(|n| n as u8);
        pl.used_free_jump = rp["usedFreeJump"].as_bool().unwrap_or(false);
        pl.is_dropped = rp["isDropped"].as_bool().unwrap_or(false);
        pl.color = rp["color"]
            .as_str()
            .and_then(|s| PLAYER_COLORS.iter().position(|&c| c == s).map(|i| i as u8));
        players.push(pl);
    }

    let player_order: Vec<u8> = data["playerOrder"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_u64().map(|n| n as u8))
                .collect()
        })
        .unwrap_or_else(|| (0..num_players as u8).collect());
    let current_players: Vec<u8> = data["currentPlayers"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_u64().map(|n| n as u8))
                .collect()
        })
        .unwrap_or_default();

    let actual_market = parse_plant_array(&data["actualMarket"]);
    let future_market = parse_plant_array(&data["futureMarket"]);
    let set_aside_plants = parse_plant_array(&data["setAsidePlants"]);
    let held_power_plants = parse_plant_array(&data["heldPowerPlants"]);
    let known_power_plant_deck = parse_plant_array(&data["knownPowerPlantDeck"]);
    let known_power_plant_deck_step3 = parse_plant_array(&data["knownPowerPlantDeckStep3"]);
    let manhattan_recycle_pile = parse_plant_array(&data["manhattanRecyclePile"]);
    let chosen_power_plant = parse_plant(&data["chosenPowerPlant"]);

    let step = data["step"].as_u64().unwrap_or(1) as u8;
    let phase = data["phase"]
        .as_str()
        .and_then(Phase::from_str)
        .ok_or("invalid phase")?;
    let round = data["round"].as_u64().unwrap_or(1) as u16;
    let cards_left = data["cardsLeft"].as_u64().unwrap_or(0) as u16;
    let next_card_weak = data["nextCardWeak"].as_bool().unwrap_or(false);

    // Load powerPlantsDeck if present, OR reconstruct a fair unseen deck of length `cards_left`!
    let mut power_plants_deck = parse_plant_array(&data["powerPlantsDeck"]);
    if power_plants_deck.is_empty() && cards_left > 0 {
        let mut seen: HashSet<u16> = HashSet::new();
        for p in actual_market
            .iter()
            .chain(future_market.iter())
            .chain(known_power_plant_deck.iter())
            .chain(set_aside_plants.iter())
            .chain(held_power_plants.iter())
            .chain(manhattan_recycle_pile.iter())
            .chain(chosen_power_plant.iter())
        {
            seen.insert(p.number_x10);
        }
        for pl in &players {
            for p in &pl.power_plants {
                seen.insert(p.number_x10);
            }
        }
        let cat = plant_catalogue(map_id, deck_mode);
        let mut step3_card = None;
        let mut unseen: Vec<Plant> = Vec::new();
        for pp in cat {
            if pp.is_step3() {
                if step < 3 && map_id != MapId::Manhattan && !seen.contains(&pp.number_x10) {
                    step3_card = Some(pp);
                }
            } else if !seen.contains(&pp.number_x10) {
                unseen.push(pp);
            }
        }
        // Shuffle unseen cards fairly with xorshift64
        for i in (1..unseen.len()).rev() {
            let j = (xorshift64(rng) as usize) % (i + 1);
            unseen.swap(i, j);
        }
        let want_non_step3 =
            (cards_left as usize).saturating_sub(usize::from(step3_card.is_some()));
        unseen.truncate(want_non_step3);
        if next_card_weak {
            if let Some(pos) = unseen.iter().position(|p| p.is_plug(deck_mode)) {
                unseen.swap(0, pos);
            }
        }
        if let Some(s3) = step3_card {
            unseen.push(s3);
        }
        power_plants_deck = unseen;
    }

    let mut blocked_cities = 0u128;
    if let Some(arr) = data["blockedCities"].as_array() {
        for cname in arr.iter().filter_map(|v| v.as_str()) {
            if let Some(&cid) = board.city_by_name.get(cname) {
                blocked_cities |= 1u128 << cid;
            }
        }
    }
    let mut strikes_mask = 0u128;
    if let Some(arr) = data["strikes"].as_array() {
        for cname in arr.iter().filter_map(|v| v.as_str()) {
            if let Some(&cid) = board.city_by_name.get(cname) {
                strikes_mask |= 1u128 << cid;
            }
        }
    }
    let mut strike_notice_mask = 0u128;
    if let Some(arr) = data["strikeNotice"].as_array() {
        for cname in arr.iter().filter_map(|v| v.as_str()) {
            if let Some(&cid) = board.city_by_name.get(cname) {
                strike_notice_mask |= 1u128 << cid;
            }
        }
    }

    let uranium_mine_market = data["uraniumMineMarket"].as_array().and_then(|arr| {
        if arr.len() == 6 {
            let mut m = [0u8; 6];
            for i in 0..6 {
                m[i] = arr[i].as_u64().unwrap_or(0) as u8;
            }
            Some(m)
        } else {
            None
        }
    });

    // In stripSecret'd fastBid states, the nominator's already-submitted secret bid is redacted
    // to 0 even though they are guaranteed to have bid >= minimum_bid. Restore the public lower
    // bound so simulating a Pass by the last bidder resolves cleanly without panicking!
    let auctioning_player = data["auctioningPlayer"].as_u64().map(|n| n as u8);
    let minimum_bid = data["minimunBid"].as_u64().unwrap_or(0) as u16;
    if phase == Phase::Auction && options.fast_bid && chosen_power_plant.is_some() {
        if let Some(ap) = auctioning_player {
            if !current_players.contains(&ap) && players[ap as usize].bid == 0 {
                players[ap as usize].bid = minimum_bid.max(1);
            }
        }
    }

    let current_nomination_index = data["log"].as_array().and_then(|log| {
        log.iter().rposition(|entry| {
            entry["type"].as_str() == Some("move")
                && entry["move"]["name"].as_str() == Some("ChoosePowerPlant")
                && entry["player"].as_u64().map(|n| n as u8) == auctioning_player
                && entry["move"]["data"]
                    .as_f64()
                    .map(|n| (n * 10.0).round() as u16)
                    == chosen_power_plant.map(|plant| plant.number_x10)
        })
    });
    let legacy_used_discount = current_nomination_index
        .and_then(|index| data["log"].as_array().and_then(|log| log.get(index)))
        .map(|entry| {
            entry["move"]["usedPlantDiscount"]
                .as_bool()
                .unwrap_or(false)
        })
        .unwrap_or(false);
    let mut pending_phase_out = false;
    let mut legacy_phase_out_bought = false;
    if let Some(log) = data["log"].as_array() {
        for (index, entry) in log.iter().enumerate() {
            if entry["type"].as_str() == Some("move")
                && entry["move"]["name"].as_str() == Some("ChoosePowerPlant")
            {
                let number = entry["move"]["data"]
                    .as_f64()
                    .map(|n| (n * 10.0).round() as u16);
                pending_phase_out = current_nomination_index != Some(index)
                    && number
                        .map(|n| phase_out_plants(deck_mode).contains(&n))
                        .unwrap_or(false);
            } else if entry["type"].as_str() == Some("event")
                && entry["event"]
                    .as_str()
                    .unwrap_or("")
                    .contains("wins the bid")
            {
                if pending_phase_out {
                    legacy_phase_out_bought = true;
                }
                pending_phase_out = false;
            }
        }
    }

    let region_draft = data["regionDraft"].as_object().map(|obj| RegionDraftState {
        regions_needed: obj
            .get("regionsNeeded")
            .and_then(|v| v.as_u64())
            .unwrap_or(3) as u8,
        picked: obj
            .get("picked")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default(),
    });
    let color_draft = data["colorDraft"].as_object().map(|obj| ColorDraftState {
        picked: obj
            .get("picked")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default(),
    });

    Ok(GameState {
        coal_prices: parse_u16_array(&data["coalPrices"])
            .unwrap_or_else(|| board.coal_prices.clone()),
        oil_prices: parse_u16_array(&data["oilPrices"]).unwrap_or_else(|| board.oil_prices.clone()),
        garbage_prices: parse_u16_array(&data["garbagePrices"])
            .unwrap_or_else(|| board.garbage_prices.clone()),
        uranium_prices: parse_u16_array(&data["uraniumPrices"])
            .unwrap_or_else(|| board.uranium_prices.clone()),
        coal_prices_north: parse_u16_array(&data["coalPricesNorth"])
            .or_else(|| board.coal_prices_north.clone()),
        oil_prices_north: parse_u16_array(&data["oilPricesNorth"])
            .or_else(|| board.oil_prices_north.clone()),
        garbage_prices_north: parse_u16_array(&data["garbagePricesNorth"])
            .or_else(|| board.garbage_prices_north.clone()),
        board,
        map_id,
        variant,
        deck_mode,
        options,
        seed: data["seed"].as_str().unwrap_or("live").to_string(),
        players,
        player_order,
        current_players,
        city_occupancy,
        blocked_cities,
        power_plants_deck,
        actual_market,
        future_market,
        set_aside_plants,
        held_power_plants,
        known_power_plant_deck,
        known_power_plant_deck_step3,
        power_plant_deck_after_step3: None,
        manhattan_recycle_pile,
        coal_supply: data["coalSupply"].as_u64().unwrap_or(0) as u8,
        oil_supply: data["oilSupply"].as_u64().unwrap_or(0) as u8,
        garbage_supply: data["garbageSupply"].as_u64().unwrap_or(0) as u8,
        uranium_supply: data["uraniumSupply"].as_u64().unwrap_or(0) as u8,
        coal_market: data["coalMarket"].as_u64().unwrap_or(0) as u8,
        oil_market: data["oilMarket"].as_u64().unwrap_or(0) as u8,
        garbage_market: data["garbageMarket"].as_u64().unwrap_or(0) as u8,
        uranium_market: data["uraniumMarket"].as_u64().unwrap_or(0) as u8,
        coal_storage: data["coalStorage"].as_u64().map(|n| n as u8),
        uranium_mine_market,
        coal_market_north: data["coalMarketNorth"].as_u64().map(|n| n as u8),
        oil_market_north: data["oilMarketNorth"].as_u64().map(|n| n as u8),
        garbage_market_north: data["garbageMarketNorth"].as_u64().map(|n| n as u8),
        step,
        phase,
        round,
        new_turn: data["newTurn"].as_bool().unwrap_or(true),
        chosen_power_plant,
        chosen_resource: data["chosenResource"].as_str().and_then(Resource::from_str),
        chosen_side: match data["chosenSide"].as_str() {
            Some("north") => Some(MarketSide::North),
            Some("south") => Some(MarketSide::South),
            _ => None,
        },
        current_bid: data["currentBid"].as_u64().map(|n| n as u16),
        auctioning_player,
        highest_bidders: Vec::new(),
        auction_skips: data["auctionSkips"].as_u64().unwrap_or(0) as u8,
        minimum_bid,
        plant_discount_active: data["plantDiscountActive"].as_bool().unwrap_or(false),
        auction_used_plant_discount: data["auctionUsedPlantDiscount"]
            .as_bool()
            .unwrap_or(legacy_used_discount),
        auction_previous_plant_discount_active: data["auctionPreviousPlantDiscountActive"]
            .as_bool()
            .unwrap_or_else(|| {
                let saved_active = data["plantDiscountActive"].as_bool().unwrap_or(false);
                if legacy_used_discount {
                    true
                } else {
                    saved_active
                }
            }),
        auction_previous_card39_bought: data["auctionPreviousCard39Bought"]
            .as_bool()
            .unwrap_or(legacy_phase_out_bought),
        discount_bonus_player: data["discountBonusPlayer"].as_u64().map(|n| n as u8),
        pending_market_refill: data["pendingMarketRefill"].as_bool().unwrap_or(false),
        discard_smallest_plant: data["discardSmallestPlant"].as_bool().unwrap_or(false),
        next_card_weak,
        cards_left,
        card39_bought: data["card39Bought"].as_bool().unwrap_or(false),
        fast_bid_moves: [None; MAX_PLAYERS],
        fast_bid_count: 0,
        cities_to_step2: data["citiesToStep2"].as_u64().unwrap_or(7) as u8,
        cities_to_end_game: data["citiesToEndGame"].as_u64().unwrap_or(17) as u8,
        cities_built_in_current_round: data["citiesBuiltInCurrentRound"].as_u64().unwrap_or(0)
            as u8,
        manhattan_depletion: data["manhattanDepletion"].as_u64().unwrap_or(0) as u8,
        manhattan_open_pending: data["manhattanOpenPending"].as_bool().unwrap_or(false),
        middle_east_step2_next: data["middleEastStep2Next"].as_bool().unwrap_or(false),
        middle_east_step3_drawn_once: false,
        strikes_mask,
        strike_notice_mask,
        region_draft,
        color_draft,
    })
}

/// Plan ONE complete, saveable Power Grid turn (`Move[]` JSON) for `player_id` starting from `g`.
/// Stops cleanly at the first committed turn boundary (matching `engine.ts:2180` + `wrapper.toSave`).
///
/// Edge case (`Coarse-keep-5611-6`): in Step 3 / empty-deck states (or when no market-refill event is
/// pushed to `G.log`), `DiscardPowerPlant` / `DiscardResources` (or `India` `BuyResource`) can transition
/// directly into the next phase (`Resources` / `Building`) with the SAME `player_id` still current and
/// `lastLog.type === 'move'`, which leaves `G.newTurn === false` in `engine.ts`! When `allow_phase_carry`
/// is true and no refill/step/event occurred, we continue planning into the new phase until the turn commits.
fn plan_single_turn_inner(
    g: &GameState,
    player_id: u8,
    bot: &dyn Bot,
    rng: &mut u64,
    allow_phase_carry: bool,
) -> (Vec<Value>, bool) {
    let mut sim = g.clone();
    let mut cur_phase = sim.phase;
    let start_round = sim.round;
    let mut out = Vec::new();
    let mut carried_phase = false;
    let mut planned_queue: std::collections::VecDeque<Move> = std::collections::VecDeque::new();

    for _ in 0..32 {
        if sim.phase != cur_phase
            || sim.round != start_round
            || !sim.current_players.contains(&player_id)
        {
            break;
        }
        let legal = available_moves(&sim, player_id);
        if legal.is_empty() {
            break;
        }
        // Use whole-turn macro planner (e.g. MctsBot) once per phase instead of re-searching on every cube/city!
        if planned_queue.is_empty() {
            if let Some(turn_moves) = bot.choose_turn(&sim, player_id, rng) {
                planned_queue.extend(turn_moves);
            }
        }
        let mv = match planned_queue.pop_front() {
            Some(cand) if legal.contains(&cand) => cand,
            _ => {
                planned_queue.clear();
                bot.choose_move(&sim, player_id, rng)
            }
        };
        let mv_json = move_to_json(&sim, &mv);
        let is_pass = matches!(mv, Move::Pass);
        let is_commit = matches!(
            mv,
            Move::Bid(_) | Move::ChooseRegion(_) | Move::ChooseColor(_)
        );
        let is_choose_plant = matches!(mv, Move::ChoosePowerPlant(_));
        let is_discard = matches!(
            mv,
            Move::DiscardPowerPlant { .. } | Move::DiscardResources(_)
        );
        let is_buy_resource = matches!(mv, Move::BuyResource { .. });

        let cards_before = sim.cards_left;
        let market_before = (sim.actual_market.len(), sim.future_market.len());
        let step_before = sim.step;

        apply_move(&mut sim, mv, player_id);
        out.push(mv_json);

        // Stop immediately at explicit committed turn boundaries!
        if is_pass || is_commit {
            break;
        }
        // ChoosePowerPlant auto-win logs a "wins the bid" event -> always commits (`newTurn = true`).
        // Multi-player ChoosePowerPlant keeps `chosen_power_plant = Some` -> opening Bid is in same buffer.
        if is_choose_plant && sim.chosen_power_plant.is_none() {
            break;
        }

        let phase_changed = sim.phase != cur_phase;
        let drew_or_shifted = sim.cards_left != cards_before
            || (sim.actual_market.len(), sim.future_market.len()) != market_before
            || sim.step != step_before;

        // If DiscardPowerPlant / DiscardResources / India BuyResource transitioned to the next phase
        // with NO market/step event AND the SAME player still current, `engine.ts` keeps `newTurn = false`,
        // so the turn buffer must continue into the new phase!
        if allow_phase_carry
            && phase_changed
            && (is_discard || is_buy_resource)
            && !drew_or_shifted
            && sim.round == start_round
            && sim.current_players.contains(&player_id)
        {
            cur_phase = sim.phase;
            carried_phase = true;
            planned_queue.clear();
            continue;
        }

        if is_discard
            && !available_moves(&sim, player_id)
                .iter()
                .any(|m| matches!(m, Move::DiscardResources(_)))
        {
            break;
        }
    }

    (out, carried_phase)
}

pub fn plan_single_turn(g: &GameState, player_id: u8, bot: &dyn Bot, rng: &mut u64) -> Vec<Value> {
    plan_single_turn_inner(g, player_id, bot, rng, true).0
}

/// Generate candidate saveable turn lines (`{"lines": [turn1, turn2, ...]}`) for BGS `/move`.
pub fn plan_bot_lines(
    g: &GameState,
    player_id: u8,
    primary_bot: &dyn Bot,
    rng: &mut u64,
) -> Vec<Vec<Value>> {
    let mut lines: Vec<Vec<Value>> = Vec::with_capacity(4);
    let (primary, carried) = plan_single_turn_inner(g, player_id, primary_bot, rng, true);
    if !primary.is_empty() {
        lines.push(primary);
    }

    // ONLY compute the single-phase prefix backup when `primary` actually carried across a phase boundary
    // (avoids running MCTS twice on every ordinary turn!).
    if carried {
        let (primary_short, _) = plan_single_turn_inner(g, player_id, primary_bot, rng, false);
        if !primary_short.is_empty() && !lines.contains(&primary_short) {
            lines.push(primary_short);
        }
    }

    // Safe fallback 1: ValueTableBot (~0.1 ms)
    let vt = ValueTableBot::default();
    let (fb1, _) = plan_single_turn_inner(g, player_id, &vt, rng, true);
    if !fb1.is_empty() && !lines.contains(&fb1) {
        lines.push(fb1);
    }

    // Safe fallback 2: EngineHeuristicBot (~0.02 ms)
    let eh = EngineHeuristicBot;
    let (fb2, _) = plan_single_turn_inner(g, player_id, &eh, rng, true);
    if !fb2.is_empty() && !lines.contains(&fb2) {
        lines.push(fb2);
    }

    lines
}
