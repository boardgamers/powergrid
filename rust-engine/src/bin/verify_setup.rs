use pg_engine::setup::setup;
use pg_engine::static_data::static_data;
use pg_engine::types::{DeckMode, GameOptions, MapId, Variant};

fn main() {
    let sd = static_data();
    let mut all_maps: Vec<String> = sd.standard_map_order.clone();
    all_maps.extend(sd.custom_map_order.clone());
    let variants = [Variant::Original, Variant::Recharged];
    let decks = [
        DeckMode::Standard,
        DeckMode::Deck1,
        DeckMode::Deck2,
        DeckMode::Shuffled,
        DeckMode::ShuffledUnique,
    ];

    let mut out = Vec::new();
    for map_name in &all_maps {
        let map_id = MapId::from_name(map_name).unwrap();
        for &variant in &variants {
            for &deck in &decks {
                for num_players in 2..=6 {
                    let seed = format!(
                        "parity:{map_name}:{}:{}:{num_players}",
                        variant.as_str(),
                        deck.as_str()
                    );
                    let opts = GameOptions {
                        map: Some(map_id),
                        variant,
                        power_plant_deck: Some(deck),
                        ..Default::default()
                    };
                    let g = setup(num_players, opts, &seed);
                    let cities: Vec<&str> =
                        g.board.cities.iter().map(|c| c.name.as_str()).collect();
                    let blocked: Vec<&str> = g
                        .board
                        .cities
                        .iter()
                        .filter(|c| ((g.blocked_cities >> c.id) & 1) == 1)
                        .map(|c| c.name.as_str())
                        .collect();
                    out.push(serde_json::json!({
                        "map": map_name,
                        "variant": variant.as_str(),
                        "deck": deck.as_str(),
                        "numPlayers": num_players,
                        "seed": seed,
                        "cities": cities,
                        "blocked": blocked,
                        "actual": g.actual_market.iter().map(|p| p.number_x10).collect::<Vec<_>>(),
                        "future": g.future_market.iter().map(|p| p.number_x10).collect::<Vec<_>>(),
                        "deckCards": g.power_plants_deck.iter().map(|p| p.number_x10).collect::<Vec<_>>(),
                        "setAside": g.set_aside_plants.iter().map(|p| p.number_x10).collect::<Vec<_>>(),
                        "held": g.held_power_plants.iter().map(|p| p.number_x10).collect::<Vec<_>>(),
                        "markets": [g.coal_market, g.oil_market, g.garbage_market, g.uranium_market],
                        "supplies": [g.coal_supply, g.oil_supply, g.garbage_supply, g.uranium_supply],
                        "northMarkets": g.coal_market_north.map(|c| [c, g.oil_market_north.unwrap(), g.garbage_market_north.unwrap()]),
                        "step2": g.cities_to_step2,
                        "endGame": g.cities_to_end_game,
                        "discount": g.plant_discount_active,
                    }));
                }
            }
        }
    }
    println!("{}", serde_json::to_string(&out).unwrap());
}
