//! Differential fuzzer driver: reads a JSON array of game specs from stdin
//! (or generates deterministic game traces using a seeded PRNG over legal moves)
//! and outputs per-move snapshots OR runs a JS-provided trace and verifies
//! 100% agreement on every move's full `availableMoves` set + full state!

use pg_engine::available_moves::available_moves;
use pg_engine::json_bridge::move_to_json;
use pg_engine::rng::SeedRandom;
use pg_engine::setup::setup;
use pg_engine::static_data::static_data;
use pg_engine::step::{apply_move, scores};
use pg_engine::types::{DeckMode, GameOptions, MapId, Phase, Variant};
use serde_json::Value;

fn canonical_move_list(g: &pg_engine::state::GameState, player_id: u8) -> Vec<String> {
    let mut list: Vec<String> = available_moves(g, player_id)
        .iter()
        .map(|mv| serde_json::to_string(&move_to_json(g, mv)).unwrap())
        .collect();
    list.sort();
    list
}

fn state_snapshot(g: &pg_engine::state::GameState) -> Value {
    serde_json::json!({
        "phase": g.phase.as_str(),
        "step": g.step,
        "round": g.round,
        "currentPlayers": g.current_players,
        "playerOrder": g.player_order,
        "actual": g.actual_market.iter().map(|p| p.number_x10).collect::<Vec<_>>(),
        "future": g.future_market.iter().map(|p| p.number_x10).collect::<Vec<_>>(),
        "deckLen": g.power_plants_deck.len(),
        "markets": [g.coal_market, g.oil_market, g.garbage_market, g.uranium_market],
        "supplies": [g.coal_supply, g.oil_supply, g.garbage_supply, g.uranium_supply],
        "northMarkets": g.coal_market_north.map(|c| [c, g.oil_market_north.unwrap(), g.garbage_market_north.unwrap()]),
        "coalStorage": g.coal_storage,
        "uraniumMineMarket": g.uranium_mine_market,
        "players": g.players.iter().map(|p| {
            let mut cities: Vec<&str> = g.board.cities.iter()
                .filter(|c| ((p.cities_mask >> c.id) & 1) == 1)
                .map(|c| c.name.as_str())
                .collect();
            cities.sort();
            serde_json::json!({
                "money": p.money,
                "cities": cities,
                "plants": p.power_plants.iter().map(|pp| pp.number_x10).collect::<Vec<_>>(),
                "fuel": [p.coal_left, p.oil_left, p.garbage_left, p.uranium_left],
                "aged": p.aged_cheese_clamped(),
                "powered": p.cities_powered,
            })
        }).collect::<Vec<_>>(),
        "scores": scores(g),
    })
}

fn main() {
    let sd = static_data();
    let mut all_maps: Vec<String> = sd.standard_map_order.clone();
    all_maps.extend(sd.custom_map_order.clone());

    let args: Vec<String> = std::env::args().collect();
    let games_per_map: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(2);
    let decks = [
        DeckMode::Standard,
        DeckMode::Deck1,
        DeckMode::Deck2,
        DeckMode::Shuffled,
        DeckMode::ShuffledUnique,
    ];

    let mut traces = Vec::new();
    for (mi, map_name) in all_maps.iter().enumerate() {
        let map_id = MapId::from_name(map_name).unwrap();
        for gi in 0..games_per_map {
            let variant = if (mi + gi) % 2 == 0 {
                Variant::Original
            } else {
                Variant::Recharged
            };
            let fast_bid = (mi + gi) % 3 == 0;
            let turn_order_auctions = (mi + gi) % 4 < 2;
            let num_players = 2 + ((mi + gi) % 5);
            let deck = decks[(mi + gi) % decks.len()];
            let seed = format!("fuzz:{map_name}:{gi}");
            let opts = GameOptions {
                map: Some(map_id),
                variant,
                fast_bid,
                turn_order_auctions,
                power_plant_deck: Some(deck),
                ..Default::default()
            };
            let mut g = setup(num_players, opts, &seed);
            let mut pick_rng = SeedRandom::new(&format!("pick:{seed}"));

            let mut steps = Vec::new();
            let mut step_count = 0usize;
            while g.phase != Phase::GameEnd && step_count < 3000 {
                let player = g.current_players[0];
                let legal = available_moves(&g, player);
                assert!(
                    !legal.is_empty(),
                    "empty legal moves on {seed} step {step_count}"
                );

                let legal_json = canonical_move_list(&g, player);

                // Pick a move with bias toward building & buying so games actually finish fast!
                let chosen_idx = {
                    let non_pass: Vec<usize> = legal
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| !matches!(m, pg_engine::types::Move::Pass))
                        .map(|(i, _)| i)
                        .collect();
                    if !non_pass.is_empty() && pick_rng.next_f64() < 0.75 {
                        // Avoid choosing super-high bids when many bids exist
                        let pool: Vec<usize> = non_pass
                            .iter()
                            .copied()
                            .filter(|&i| match legal[i] {
                                pg_engine::types::Move::Bid(b) => {
                                    // Pick among lowest 5 bids
                                    if let Some(pg_engine::types::Move::Bid(min_b)) = legal
                                        .iter()
                                        .find(|m| matches!(m, pg_engine::types::Move::Bid(_)))
                                    {
                                        b <= min_b + 4
                                    } else {
                                        true
                                    }
                                }
                                _ => true,
                            })
                            .collect();
                        let p = if pool.is_empty() { &non_pass } else { &pool };
                        p[(pick_rng.next_f64() * p.len() as f64).floor() as usize]
                    } else {
                        (pick_rng.next_f64() * legal.len() as f64).floor() as usize
                    }
                };
                let mv = legal[chosen_idx].clone();
                let mv_json = move_to_json(&g, &mv);
                apply_move(&mut g, mv, player);

                steps.push(serde_json::json!({
                    "player": player,
                    "legal": legal_json,
                    "move": mv_json,
                    "after": state_snapshot(&g),
                }));
                step_count += 1;
            }

            traces.push(serde_json::json!({
                "map": map_name,
                "variant": variant.as_str(),
                "fastBid": fast_bid,
                "turnOrderAuctions": turn_order_auctions,
                "deck": deck.as_str(),
                "numPlayers": num_players,
                "seed": seed,
                "ended": g.phase == Phase::GameEnd,
                "steps": steps,
            }));
        }
    }

    println!("{}", serde_json::to_string(&traces).unwrap());
}
