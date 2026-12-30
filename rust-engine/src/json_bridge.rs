//! JSON bridge between BGS saved `GameState` / `Move` JSON and compact Rust types.
//! Used for replaying real BGS games, differential parity testing against JS,
//! and (later) BGS bot / AI Review HTTP serving.

use crate::setup::{PLAYER_COLORS, compute_region_graph};
use crate::state::GameState;
use crate::static_data::static_data;
use crate::types::{DeckMode, GameOptions, MapId, MarketSide, Move, Resource, Variant};
use serde_json::Value;

/// Parse `reconstructionOptions(G.options, G.log)` semantics from a saved BGS game state JSON.
pub fn parse_options_from_saved_state(data: &Value) -> GameOptions {
    let opts = &data["options"];
    let map_name = opts["map"]
        .as_str()
        .or_else(|| data["map"]["name"].as_str())
        .unwrap_or("USA");
    let map = if map_name == "Random" {
        None
    } else {
        MapId::from_name(map_name)
    };
    let variant = Variant::from_str(
        opts["variant"]
            .as_str()
            .or_else(|| data["variant"].as_str())
            .unwrap_or("original"),
    );

    let power_plant_deck = opts["powerPlantDeck"].as_str().and_then(DeckMode::from_str);
    let random_deck = opts["powerPlantDeck"].as_str() == Some("random");

    // Match engine.ts::reconstructionOptions defaults for historical replays:
    // flags omitted on older saved games default to false/legacy unless true in options.
    let has_opt = |k: &str| !opts[k].is_null() && opts.get(k).is_some();

    let mut out = GameOptions {
        map,
        variant,
        fast_bid: opts["fastBid"].as_bool().unwrap_or(false),
        turn_order_auctions: opts["turnOrderAuctions"].as_bool().unwrap_or(false),
        dropped_play_ai: opts["droppedPlayAI"].as_bool().unwrap_or(false),
        show_money: opts["showMoney"].as_bool().unwrap_or(false),
        use_new_recharged_setup: opts["useNewRechargedSetup"].as_bool().unwrap_or(false),
        end_plant_discount_at_step3: opts["endPlantDiscountAtStep3"].as_bool().unwrap_or(false),
        track_total_spent: opts["trackTotalSpent"].as_bool().unwrap_or(true),
        randomize_map: opts["randomizeMap"].as_bool().unwrap_or(false),
        choose_regions: opts["chooseRegions"].as_bool().unwrap_or(false),
        choose_colors: opts["chooseColors"].as_bool().unwrap_or(false),
        alternate_power_plants: opts["alternatePowerPlants"].as_bool().unwrap_or(false),
        power_plant_deck,
        random_deck,
        recharged_starting_resources: if has_opt("rechargedStartingResources") {
            opts["rechargedStartingResources"]
                .as_bool()
                .unwrap_or(false)
        } else {
            false
        },
        stall_ends: opts["stallEnds"].as_bool().unwrap_or(false),
        shuffled_sample: opts["shuffledSample"].as_bool().unwrap_or(false),
        step2_before_step3: opts["step2BeforeStep3"].as_bool().unwrap_or(false),
        fusion_ecological: opts["fusionEcological"].as_bool().unwrap_or(false),
        legacy_ecological: opts["legacyEcological"].as_bool().unwrap_or(false),
        wien_free_garbage: opts["wienFreeGarbage"].as_bool().unwrap_or(false),
        middle_east_step3_card: opts["middleEastStep3Card"].as_bool().unwrap_or(false),
        setup_player_colors_mask: {
            let mut m = 0u8;
            if let Some(arr) = data["setupPlayerColors"].as_array() {
                for (i, v) in arr.iter().enumerate().take(6) {
                    if v.is_string() {
                        m |= 1u8 << i;
                    }
                }
            }
            m
        },
    };

    // Match engine.ts::reconstructionOptions:
    // - legacyEcological when Benelux/Quebec lacks fusionEcological
    // - wienFreeGarbage when Central Europe log shows a $0 garbage buy
    if matches!(out.map, Some(MapId::Benelux | MapId::Quebec)) && !has_opt("fusionEcological") {
        out.legacy_ecological = true;
    }
    if out.map == Some(MapId::CentralEurope) && !has_opt("wienFreeGarbage") {
        if let Some(log) = data["log"].as_array() {
            if log.iter().any(|e| {
                e["simple"]
                    .as_str()
                    .map(|s| s.contains("buys garbage for $0"))
                    .unwrap_or(false)
            }) {
                out.wien_free_garbage = true;
            }
        }
    }
    // Check if options.useNewRechargedSetup was absent in older games vs present
    if !has_opt("useNewRechargedSetup") {
        out.use_new_recharged_setup = false;
    }

    out
}

/// Convert a JS `Move` JSON object (`{ name, data, extra?, ... }`) into a Rust `Move`.
pub fn parse_move_json(g: &GameState, mv: &Value) -> Result<Move, String> {
    let name = mv["name"].as_str().ok_or("missing move.name")?;
    let data = &mv["data"];

    match name {
        "ChoosePowerPlant" => {
            let n = data.as_f64().ok_or("ChoosePowerPlant data not number")?;
            Ok(Move::ChoosePowerPlant((n * 10.0).round() as u16))
        }
        "Bid" => {
            let b = data.as_u64().ok_or("Bid data not integer")? as u16;
            Ok(Move::Bid(b))
        }
        "DiscardPowerPlant" => {
            let n = data.as_f64().ok_or("DiscardPowerPlant data not number")?;
            let plant_x10 = (n * 10.0).round() as u16;
            let mut extra = [0u8; 4];
            if let Some(arr) = mv["extra"].as_array() {
                // Map extra indices according to plant type (same as engine.ts:1735-1789)
                let pp = g
                    .players
                    .iter()
                    .flat_map(|p| p.power_plants.iter())
                    .find(|p| p.number_x10 == plant_x10);
                if let Some(pp) = pp {
                    use crate::static_data::PlantType;
                    let e0 = arr.first().and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                    let e1 = arr.get(1).and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                    match pp.plant_type {
                        PlantType::Coal => extra[0] = e0,
                        PlantType::Oil => extra[1] = e0,
                        PlantType::Garbage => extra[2] = e0,
                        PlantType::Uranium => extra[3] = e0,
                        PlantType::Hybrid => {
                            extra[0] = e0;
                            extra[1] = e1;
                        }
                        PlantType::GarbageOilHybrid => {
                            extra[2] = e0;
                            extra[1] = e1;
                        }
                        _ => {}
                    }
                }
            }
            Ok(Move::DiscardPowerPlant { plant_x10, extra })
        }
        "DiscardResources" => {
            let s = data.as_str().ok_or("DiscardResources data not string")?;
            let r = Resource::from_str(s).ok_or_else(|| format!("unknown resource {s}"))?;
            Ok(Move::DiscardResources(r))
        }
        "BuyResource" => {
            let r_str = data["resource"]
                .as_str()
                .ok_or("BuyResource.resource not string")?;
            let resource =
                Resource::from_str(r_str).ok_or_else(|| format!("unknown resource {r_str}"))?;
            let side = match data["side"].as_str() {
                Some("north") => Some(MarketSide::North),
                Some("south") => Some(MarketSide::South),
                _ => None,
            };
            let from_storage = data["fromStorage"].as_bool().unwrap_or(false);
            Ok(Move::BuyResource {
                resource,
                side,
                from_storage,
            })
        }
        "Build" => {
            let cname = data["name"].as_str().ok_or("Build.name not string")?;
            let &city_id = g
                .board
                .city_by_name
                .get(cname)
                .ok_or_else(|| format!("unknown city {cname}"))?;
            let price = data["price"].as_u64().ok_or("Build.price not integer")? as u16;
            let free_jump = data["freeJump"].as_bool().unwrap_or(false);
            Ok(Move::Build {
                city_id,
                price,
                free_jump,
            })
        }
        "UsePowerPlant" => {
            let n = data["powerPlant"]
                .as_f64()
                .ok_or("UsePowerPlant.powerPlant not number")?;
            let plant_x10 = (n * 10.0).round() as u16;
            let mut spent = [0u8; 4];
            if let Some(arr) = data["resourcesSpent"].as_array() {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        if let Some(r) = Resource::from_str(s) {
                            spent[r as usize] += 1;
                        }
                    }
                }
            }
            let cities_powered = data["citiesPowered"]
                .as_u64()
                .ok_or("UsePowerPlant.citiesPowered not integer")?
                as u8;
            let aged_spent = data["agedSpent"].as_u64().unwrap_or(0) as u8;
            Ok(Move::UsePowerPlant {
                plant_x10,
                spent,
                cities_powered,
                aged_spent,
            })
        }
        "ChooseRegion" => {
            let reg = data.as_str().ok_or("ChooseRegion data not string")?;
            let sd = static_data();
            let raw_map = sd.find_map(g.map_id.name(), g.variant.as_str()).unwrap();
            let graph = compute_region_graph(&raw_map.cities, &raw_map.connections);
            let idx = graph
                .regions
                .iter()
                .position(|r| r == reg)
                .ok_or_else(|| format!("unknown region {reg}"))?;
            Ok(Move::ChooseRegion(idx as u8))
        }
        "ChooseColor" => {
            let col = data.as_str().ok_or("ChooseColor data not string")?;
            let idx = PLAYER_COLORS
                .iter()
                .position(|&c| c == col)
                .ok_or_else(|| format!("unknown color {col}"))?;
            Ok(Move::ChooseColor(idx as u8))
        }
        "Pass" => Ok(Move::Pass),
        "ReopenPowering" => {
            let seat = data.as_u64().unwrap_or(0) as u8;
            Ok(Move::ReopenPowering(seat))
        }
        other => Err(format!("unknown move name {other}")),
    }
}

/// Convert a Rust `Move` back into canonical JS `Move` JSON (`{ name, data }`) for differential checks.
pub fn move_to_json(g: &GameState, mv: &Move) -> Value {
    match mv {
        Move::ChoosePowerPlant(n) => {
            serde_json::json!({ "name": "ChoosePowerPlant", "data": (*n as f64) / 10.0 })
        }
        Move::Bid(b) => serde_json::json!({ "name": "Bid", "data": b }),
        Move::DiscardPowerPlant { plant_x10, .. } => {
            serde_json::json!({ "name": "DiscardPowerPlant", "data": (*plant_x10 as f64) / 10.0 })
        }
        Move::DiscardResources(r) => {
            serde_json::json!({ "name": "DiscardResources", "data": r.as_str() })
        }
        Move::BuyResource {
            resource,
            side,
            from_storage,
        } => {
            let mut obj = serde_json::Map::new();
            obj.insert("resource".into(), Value::String(resource.as_str().into()));
            if let Some(s) = side {
                obj.insert(
                    "side".into(),
                    Value::String(
                        match s {
                            MarketSide::North => "north",
                            MarketSide::South => "south",
                        }
                        .into(),
                    ),
                );
            }
            if *from_storage {
                obj.insert("fromStorage".into(), Value::Bool(true));
            }
            serde_json::json!({ "name": "BuyResource", "data": Value::Object(obj) })
        }
        Move::Build {
            city_id,
            price,
            free_jump,
        } => {
            let mut obj = serde_json::Map::new();
            obj.insert(
                "name".into(),
                Value::String(g.board.cities[*city_id as usize].name.clone()),
            );
            obj.insert("price".into(), Value::from(*price));
            if *free_jump {
                obj.insert("freeJump".into(), Value::Bool(true));
            }
            serde_json::json!({ "name": "Build", "data": Value::Object(obj) })
        }
        Move::UsePowerPlant {
            plant_x10,
            spent,
            cities_powered,
            aged_spent,
        } => {
            let mut resources: Vec<Value> = Vec::new();
            // Match exact JS order: Coal, Garbage, Oil, Uranium (wait: Hybrid is Coal then Oil;
            // GarbageOilHybrid is Garbage then Oil!).
            for _ in 0..spent[0] {
                resources.push(Value::String("coal".into()));
            }
            for _ in 0..spent[2] {
                resources.push(Value::String("garbage".into()));
            }
            for _ in 0..spent[1] {
                resources.push(Value::String("oil".into()));
            }
            for _ in 0..spent[3] {
                resources.push(Value::String("uranium".into()));
            }
            let mut obj = serde_json::Map::new();
            obj.insert(
                "powerPlant".into(),
                serde_json::json!((*plant_x10 as f64) / 10.0),
            );
            obj.insert("resourcesSpent".into(), Value::Array(resources));
            obj.insert("citiesPowered".into(), Value::from(*cities_powered));
            if *aged_spent > 0 {
                obj.insert("agedSpent".into(), Value::from(*aged_spent));
            }
            serde_json::json!({ "name": "UsePowerPlant", "data": Value::Object(obj) })
        }
        Move::ChooseRegion(idx) => {
            let sd = static_data();
            let raw_map = sd.find_map(g.map_id.name(), g.variant.as_str()).unwrap();
            let graph = compute_region_graph(&raw_map.cities, &raw_map.connections);
            serde_json::json!({ "name": "ChooseRegion", "data": graph.regions[*idx as usize] })
        }
        Move::ChooseColor(idx) => {
            serde_json::json!({ "name": "ChooseColor", "data": PLAYER_COLORS[*idx as usize] })
        }
        Move::Pass => serde_json::json!({ "name": "Pass", "data": true }),
        Move::ReopenPowering(seat) => serde_json::json!({ "name": "ReopenPowering", "data": seat }),
    }
}
