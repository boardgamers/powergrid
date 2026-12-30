use pg_engine::available_moves::available_moves;
use pg_engine::setup::setup;
use pg_engine::static_data::static_data;
use pg_engine::step::{apply_move, players_sorted_by_score, scores};
use pg_engine::types::{DeckMode, GameOptions, MapId, Move, Phase, Variant};

#[test]
fn all_28_maps_play_to_completion_in_both_variants_and_modes() {
    let sd = static_data();
    let all_maps: Vec<MapId> = sd
        .standard_map_order
        .iter()
        .chain(sd.custom_map_order.iter())
        .map(|n| MapId::from_name(n).unwrap())
        .collect();
    assert_eq!(all_maps.len(), 28);

    let mut rng: u64 = 0x1234_5678_9ABC_DEF0;
    let mut next = || {
        rng ^= rng >> 12;
        rng ^= rng << 25;
        rng ^= rng >> 27;
        rng.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };

    for (i, &map_id) in all_maps.iter().enumerate() {
        let variant = if i % 2 == 0 {
            Variant::Original
        } else {
            Variant::Recharged
        };
        let fast_bid = i % 3 == 0;
        let num_players = 2 + (i % 5);
        let deck = match i % 5 {
            0 => DeckMode::Standard,
            1 => DeckMode::Deck1,
            2 => DeckMode::Deck2,
            3 => DeckMode::Shuffled,
            _ => DeckMode::ShuffledUnique,
        };
        let mut g = setup(
            num_players,
            GameOptions {
                map: Some(map_id),
                variant,
                fast_bid,
                power_plant_deck: Some(deck),
                ..Default::default()
            },
            &format!("unit-test:{i}"),
        );
        let mut steps = 0usize;
        while g.phase != Phase::GameEnd && steps < 2500 {
            let p = g.current_players[0];
            let legal = available_moves(&g, p);
            assert!(!legal.is_empty(), "empty legal moves on {:?}", map_id);
            let mut idx = (next() as usize) % legal.len();
            if legal.len() > 1 && (next() % 4) != 0 && matches!(legal[idx], Move::Pass) {
                idx = (idx + 1) % legal.len();
            }
            apply_move(&mut g, legal[idx].clone(), p);
            steps += 1;
        }
        assert_eq!(g.phase, Phase::GameEnd, "game on {:?} did not end", map_id);
        let sc = scores(&g);
        assert_eq!(sc.len(), num_players);
        let order = players_sorted_by_score(&g);
        assert_eq!(order.len(), num_players);
    }
}

#[test]
fn fast_auction_ignores_dropped_bids_and_cancels_without_eligible_bidders() {
    let mut g = setup(
        3,
        GameOptions {
            map: Some(MapId::Germany),
            fast_bid: true,
            dropped_play_ai: false,
            ..Default::default()
        },
        "fast-auction-drops",
    );
    g.round = 2;

    let auctioneer = g.current_players[0];
    let plant = match available_moves(&g, auctioneer)
        .into_iter()
        .find(|m| matches!(m, Move::ChoosePowerPlant(_)))
        .unwrap()
    {
        Move::ChoosePowerPlant(number) => number,
        _ => unreachable!(),
    };
    apply_move(&mut g, Move::ChoosePowerPlant(plant), auctioneer);
    let minimum_bid = g.minimum_bid;
    apply_move(&mut g, Move::Bid(minimum_bid), auctioneer);

    let high_bidder = g.current_players[0];
    apply_move(&mut g, Move::Bid(50), high_bidder);
    g.players[high_bidder as usize].is_dropped = true;
    let final_bidder = g.current_players[0];
    apply_move(&mut g, Move::Pass, final_bidder);

    assert!(
        g.players[auctioneer as usize]
            .power_plants
            .iter()
            .any(|p| p.number_x10 == plant)
    );
    assert_eq!(
        g.players[auctioneer as usize].money,
        50 - minimum_bid as i32
    );
    assert_eq!(g.players[high_bidder as usize].money, 50);
    assert!(g.players.iter().all(|p| p.bid == 0));

    let mut g = setup(
        3,
        GameOptions {
            map: Some(MapId::Germany),
            fast_bid: true,
            dropped_play_ai: false,
            ..Default::default()
        },
        "fast-auction-no-eligible-bidders",
    );
    g.round = 2;
    let auctioneer = g.current_players[0];
    let plant = match available_moves(&g, auctioneer)
        .into_iter()
        .find(|m| matches!(m, Move::ChoosePowerPlant(_)))
        .unwrap()
    {
        Move::ChoosePowerPlant(number) => number,
        _ => unreachable!(),
    };
    apply_move(&mut g, Move::ChoosePowerPlant(plant), auctioneer);
    let market = g.actual_market.clone();
    let final_bidder = g
        .current_players
        .iter()
        .copied()
        .find(|&seat| seat != auctioneer)
        .unwrap();
    let remaining = (0..3)
        .find(|&seat| seat != auctioneer && seat != final_bidder)
        .unwrap();
    apply_move(&mut g, Move::Pass, remaining);
    g.players[auctioneer as usize].is_dropped = true;
    g.players[final_bidder as usize].is_dropped = true;
    g.current_players.retain(|&seat| seat == final_bidder);
    apply_move(&mut g, Move::Pass, final_bidder);

    assert_eq!(g.chosen_power_plant, None);
    assert_eq!(g.current_bid, None);
    assert_eq!(g.auctioning_player, None);
    assert_eq!(g.actual_market, market);
    assert!(g.players.iter().all(|p| p.bid == 0));
    assert_eq!(g.players[remaining as usize].is_dropped, false);
}

#[test]
fn fast_auction_dropped_bid_does_not_change_second_price_scan() {
    fn resolve(dropped_bid: u16) -> pg_engine::state::GameState {
        let mut g = setup(
            4,
            GameOptions {
                map: Some(MapId::Germany),
                fast_bid: true,
                dropped_play_ai: false,
                ..Default::default()
            },
            "fast-auction-second-price-scan",
        );
        g.round = 2;
        let auctioneer = g.current_players[0];
        let plant = match available_moves(&g, auctioneer)
            .into_iter()
            .find(|m| matches!(m, Move::ChoosePowerPlant(_)))
            .unwrap()
        {
            Move::ChoosePowerPlant(number) => number,
            _ => unreachable!(),
        };
        apply_move(&mut g, Move::ChoosePowerPlant(plant), auctioneer);
        for (seat, bid) in [(auctioneer, 3), (1, 15), (2, 10)] {
            apply_move(&mut g, Move::Bid(bid), seat);
        }
        g.players[1].is_dropped = true;
        g.players[1].bid = dropped_bid;
        let final_bidder = g.current_players[0];
        apply_move(&mut g, Move::Pass, final_bidder);
        g
    }

    let with_dropped_bid = resolve(10);
    let without_dropped_bid = resolve(0);
    assert_eq!(with_dropped_bid.players[2].money, 46);
    assert_eq!(without_dropped_bid.players[2].money, 46);
}

#[test]
fn turn_order_auctions_follow_player_order() {
    // Seat 0 chooses a plant, and turn order runs against the seats: 0, 2, 1.
    fn nominate(fast_bid: bool, turn_order_auctions: bool) -> pg_engine::state::GameState {
        let mut g = setup(
            3,
            GameOptions {
                map: Some(MapId::Germany),
                fast_bid,
                turn_order_auctions,
                ..Default::default()
            },
            "turn-order-auctions",
        );
        g.round = 2;
        g.player_order = vec![0, 2, 1];
        g.current_players = vec![0];
        let plant = g.actual_market[0].number_x10;
        apply_move(&mut g, Move::ChoosePowerPlant(plant), 0);
        g
    }

    for (turn_order, next) in [(false, 1), (true, 2)] {
        let mut g = nominate(false, turn_order);
        let opening = g.minimum_bid;
        apply_move(&mut g, Move::Bid(opening), 0);
        assert_eq!(g.current_players, vec![next]);
    }

    // The first of the tied players wins. Without a tie, the winner pays the second-highest
    // bid, or $1 more when that bidder comes first. Expected money: seats 1 and 2.
    for (turn_order, bids, money) in [
        (false, [20, 20], [30, 50]),
        (true, [20, 20], [50, 30]),
        (false, [15, 20], [50, 34]),
        (true, [15, 20], [50, 35]),
    ] {
        let mut g = nominate(true, turn_order);
        let opening = g.minimum_bid;
        apply_move(&mut g, Move::Bid(opening), 0);
        apply_move(&mut g, Move::Bid(bids[0]), 1);
        apply_move(&mut g, Move::Bid(bids[1]), 2);
        assert_eq!([g.players[1].money, g.players[2].money], money);
    }
}

#[test]
fn cancelled_nomination_restores_prior_flags_and_live_json_snapshots() {
    let mut g = setup(
        3,
        GameOptions {
            map: Some(MapId::Germany),
            variant: Variant::Recharged,
            fast_bid: true,
            ..Default::default()
        },
        "cancel-prior-flags",
    );
    g.card39_bought = true;
    let auctioneer = g.current_players[0];
    let plant = match available_moves(&g, auctioneer)
        .into_iter()
        .find(|m| matches!(m, Move::ChoosePowerPlant(_)))
        .unwrap()
    {
        Move::ChoosePowerPlant(number) => number,
        _ => unreachable!(),
    };
    apply_move(&mut g, Move::ChoosePowerPlant(plant), auctioneer);
    assert_eq!(g.auction_previous_card39_bought, true);
    assert_eq!(g.auction_used_plant_discount, true);
    assert_eq!(g.plant_discount_active, false);

    let other: Vec<u8> = g
        .current_players
        .iter()
        .copied()
        .filter(|&seat| seat != auctioneer)
        .collect();
    for &seat in &other[..other.len() - 1] {
        apply_move(&mut g, Move::Pass, seat);
    }
    let final_bidder = other[other.len() - 1];
    g.players[auctioneer as usize].is_dropped = true;
    g.players[final_bidder as usize].is_dropped = true;
    g.current_players.retain(|&seat| seat == final_bidder);
    let market = g.actual_market.clone();
    apply_move(&mut g, Move::Pass, final_bidder);

    assert_eq!(g.card39_bought, true);
    assert_eq!(g.plant_discount_active, true);
    assert_eq!(g.actual_market, market);
    assert_eq!(g.chosen_power_plant, None);

    let live: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/live-auction.json")).unwrap();
    let mut rng = 1;
    let loaded = pg_engine::live_state::from_live_state_json(&live, 0, &mut rng).unwrap();
    assert_eq!(loaded.auction_used_plant_discount, true);
    assert_eq!(loaded.auction_previous_plant_discount_active, true);
    assert_eq!(loaded.auction_previous_card39_bought, true);
    assert_eq!(loaded.plant_discount_active, false);
    assert_eq!(loaded.card39_bought, true);
}

#[test]
fn legacy_live_json_recovers_manhattan_discount_without_snapshots() {
    let live: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/legacy-live-manhattan.json")).unwrap();
    let mut rng = 1;
    let mut g = pg_engine::live_state::from_live_state_json(&live, 0, &mut rng).unwrap();
    assert_eq!(g.auction_used_plant_discount, true);
    assert_eq!(g.auction_previous_plant_discount_active, true);

    let buyer = g.auctioning_player.unwrap();
    let other = (0..2).find(|&seat| seat != buyer).unwrap();
    let minimum_bid = g.minimum_bid;
    apply_move(&mut g, Move::Bid(minimum_bid), buyer);
    apply_move(&mut g, Move::Pass, other);
    assert_eq!(g.discount_bonus_player, Some(buyer));
    assert_eq!(g.players[buyer as usize].skip_auction, false);
}

#[test]
fn legacy_live_json_preserves_unused_discount_on_cancellation() {
    let live: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/legacy-unused-discount.json")).unwrap();
    let mut rng = 1;
    let mut g = pg_engine::live_state::from_live_state_json(&live, 0, &mut rng).unwrap();
    assert_eq!(g.auction_used_plant_discount, false);
    assert_eq!(g.auction_previous_plant_discount_active, true);
    assert_eq!(g.plant_discount_active, true);

    let auctioneer = g.auctioning_player.unwrap();
    let other: Vec<u8> = g
        .current_players
        .iter()
        .copied()
        .filter(|&seat| seat != auctioneer)
        .collect();
    for &seat in &other[..other.len() - 1] {
        apply_move(&mut g, Move::Pass, seat);
    }
    let final_bidder = other[other.len() - 1];
    g.players[auctioneer as usize].is_dropped = true;
    g.players[final_bidder as usize].is_dropped = true;
    g.current_players.retain(|&seat| seat == final_bidder);
    apply_move(&mut g, Move::Pass, final_bidder);
    assert_eq!(g.plant_discount_active, true);
}

#[test]
fn legacy_live_json_keeps_phase_out_when_nominator_drops_then_other_wins() {
    let live: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/legacy-nominator-drop-win.json")).unwrap();
    let mut rng = 1;
    let mut g = pg_engine::live_state::from_live_state_json(&live, 0, &mut rng).unwrap();
    assert_eq!(g.auction_previous_card39_bought, true);
    assert_eq!(g.card39_bought, true);

    let auctioneer = g.auctioning_player.unwrap();
    let other: Vec<u8> = g
        .current_players
        .iter()
        .copied()
        .filter(|&seat| seat != auctioneer)
        .collect();
    for &seat in &other[..other.len() - 1] {
        apply_move(&mut g, Move::Pass, seat);
    }
    let final_bidder = other[other.len() - 1];
    g.players[auctioneer as usize].is_dropped = true;
    g.players[final_bidder as usize].is_dropped = true;
    g.current_players.retain(|&seat| seat == final_bidder);
    apply_move(&mut g, Move::Pass, final_bidder);
    assert_eq!(g.card39_bought, true);
}

#[test]
fn ordinary_deck1_plant_one_does_not_grant_manhattan_discount_bonus() {
    use pg_engine::deck::plant_catalogue;

    let mut g = setup(
        2,
        GameOptions {
            map: Some(MapId::Manhattan),
            variant: Variant::Recharged,
            fast_bid: true,
            power_plant_deck: Some(DeckMode::Deck1),
            ..Default::default()
        },
        "manhattan-ordinary-plant-one",
    );
    g.round = 2;
    g.plant_discount_active = false;
    g.actual_market[0] = plant_catalogue(MapId::Manhattan, DeckMode::Deck1)
        .into_iter()
        .find(|plant| plant.number_x10 == 10)
        .unwrap();
    let buyer = g.current_players[0];
    let other = (0..2).find(|&seat| seat != buyer).unwrap();
    for player in &mut g.players {
        player.money = 100;
    }

    apply_move(&mut g, Move::ChoosePowerPlant(10), buyer);
    assert_eq!(g.minimum_bid, 1);
    assert_eq!(g.auction_used_plant_discount, false);
    apply_move(&mut g, Move::Bid(1), buyer);
    apply_move(&mut g, Move::Pass, other);

    assert!(
        g.players[buyer as usize]
            .power_plants
            .iter()
            .any(|plant| plant.number_x10 == 10)
    );
    assert_eq!(g.discount_bonus_player, None);
    assert_eq!(g.players[buyer as usize].skip_auction, true);
}

#[test]
fn choose_regions_and_choose_colors_flow() {
    let mut g = setup(
        4,
        GameOptions {
            map: Some(MapId::Germany),
            variant: Variant::Recharged,
            choose_regions: true,
            choose_colors: true,
            ..Default::default()
        },
        "draft-test",
    );
    assert_eq!(g.phase, Phase::ColorSelection);
    for _ in 0..4 {
        let p = g.current_players[0];
        let legal = available_moves(&g, p);
        assert!(matches!(legal[0], Move::ChooseColor(_)));
        apply_move(&mut g, legal[0].clone(), p);
    }
    assert_eq!(g.phase, Phase::RegionSelection);
    for _ in 0..4 {
        let p = g.current_players[0];
        let legal = available_moves(&g, p);
        assert!(matches!(legal[0], Move::ChooseRegion(_)));
        apply_move(&mut g, legal[0].clone(), p);
    }
    assert_eq!(g.phase, Phase::Auction);
    assert_eq!(g.board.num_cities, 28); // 4 regions × 7 cities on Germany
}

#[test]
fn seat_rotated_arena_is_symmetric_and_lookahead_beats_value_table() {
    use pg_engine::arena::{ArenaConfig, run_arena};
    // Symmetry check: 4 identical ValueTableBots must score exactly 25% each under seat rotation.
    let sym = run_arena(&ArenaConfig {
        map: "Germany".into(),
        num_players: 4,
        variant: "recharged".into(),
        fast_bid: false,
        deck: "standard".into(),
        num_seeds: 4,
        seat_rotated: true,
        bots: vec!["value".into(); 4],
        custom_weights: None,
        nn_weights_path: None,
        v3_weights_path: None,
    });
    assert_eq!(sym.ended_games, 16);
    for b in &sym.bots {
        assert!((b.win_rate - 0.25).abs() < 1e-6);
    }

    // Strength check: LookaheadBot beats 3x EngineHeuristicBot cleanly.
    let match_res = run_arena(&ArenaConfig {
        map: "Germany".into(),
        num_players: 4,
        variant: "recharged".into(),
        fast_bid: false,
        deck: "standard".into(),
        num_seeds: 4,
        seat_rotated: true,
        bots: vec![
            "lookahead".into(),
            "engine".into(),
            "engine".into(),
            "engine".into(),
        ],
        custom_weights: None,
        nn_weights_path: None,
        v3_weights_path: None,
    });
    assert_eq!(match_res.ended_games, 16);
    assert!(match_res.bots[0].win_rate > 0.65);
}

#[test]
fn unified_features_are_finite_across_all_28_maps() {
    use pg_engine::features::{FLAT_STATE_DIM, encode_flat_state, extract_state_features};
    let sd = static_data();
    for map_name in sd
        .standard_map_order
        .iter()
        .chain(sd.custom_map_order.iter())
    {
        let map_id = MapId::from_name(map_name).unwrap();
        let g = setup(
            4,
            GameOptions {
                map: Some(map_id),
                variant: Variant::Recharged,
                fast_bid: true,
                ..Default::default()
            },
            &format!("feat:{map_name}"),
        );
        let sf = extract_state_features(&g);
        for pid in 0..4 {
            let flat = encode_flat_state(&sf, pid);
            assert_eq!(flat.len(), FLAT_STATE_DIM);
            assert!(
                flat.iter().all(|x| x.is_finite()),
                "non-finite feature on {map_name}"
            );
        }
    }
}

#[test]
fn determinize_preserves_public_invariants_and_hides_secret_fastbids() {
    use pg_engine::search::determinize;
    let mut g = setup(
        4,
        GameOptions {
            map: Some(MapId::Germany),
            variant: Variant::Recharged,
            fast_bid: true,
            ..Default::default()
        },
        "det-fairness",
    );
    // Nominate a plant and have p0 submit a secret fastBid
    let legal = available_moves(&g, 0);
    apply_move(&mut g, legal[0].clone(), 0);
    let bid_mv = available_moves(&g, 0)
        .into_iter()
        .find(|m| matches!(m, Move::Bid(_)))
        .unwrap();
    apply_move(&mut g, bid_mv, 0);
    assert!(g.fast_bid_moves[0].is_some());

    // From p1's perspective, determinize must scrub p0's secret bid AND preserve deck size + Step 3 at bottom!
    let mut rng = 42u64;
    let world = determinize(&g, 1, &mut rng);
    assert!(
        world.fast_bid_moves[0].is_none(),
        "must not peek at p0 secret fastBid"
    );
    assert!(world.current_players.contains(&0));
    assert_eq!(world.power_plants_deck.len(), g.power_plants_deck.len());
    assert!(world.power_plants_deck.last().unwrap().is_step3());
    assert!(world.power_plants_deck[0].is_plug(world.deck_mode));
}

#[test]
fn expert_search_beats_strong_and_value_on_germany_fastbid() {
    use pg_engine::arena::{ArenaConfig, run_arena};
    let res = run_arena(&ArenaConfig {
        map: "Germany".into(),
        num_players: 4,
        variant: "recharged".into(),
        fast_bid: true,
        deck: "standard".into(),
        num_seeds: 2,
        seat_rotated: true,
        bots: vec![
            "expert".into(),
            "strong".into(),
            "value".into(),
            "engine".into(),
        ],
        custom_weights: None,
        nn_weights_path: None,
        v3_weights_path: None,
    });
    assert_eq!(res.ended_games, 8);
    assert!(res.bots[0].mean_rank < res.bots[3].mean_rank);
}

#[test]
fn pgvn_binary_roundtrip_and_neural_evaluator_finite() {
    use pg_engine::features::FLAT_STATE_DIM;
    use pg_engine::nn::{NeuralEvaluator, PGValueNet};
    use pg_engine::search::Evaluator;
    let hidden = 8usize;
    let mid = 4usize;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"PGVN");
    let res_blocks = 2usize;
    for v in [
        2u32,
        FLAT_STATE_DIM as u32,
        hidden as u32,
        mid as u32,
        res_blocks as u32,
    ] {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    let floats_needed = FLAT_STATE_DIM * 2
        + (FLAT_STATE_DIM * hidden + hidden)
        + (hidden * hidden + hidden) * (2 * res_blocks)
        + (hidden * mid + mid)
        + (mid * 3 + 3);
    for _ in 0..floats_needed {
        bytes.extend_from_slice(&0.01f32.to_le_bytes());
    }
    let net = PGValueNet::from_bytes(&bytes).expect("valid synthetic PGVN");
    let ev = NeuralEvaluator::new(net);
    let g = setup(4, GameOptions::default(), "nn-unit");
    let preds = ev.net.predict_all_seats(&g);
    let wp_sum: f32 = (0..4).map(|i| preds[i].win_prob).sum();
    assert!((wp_sum - 1.0).abs() < 1e-4);
    assert!(ev.eval_relative(&g, 0).is_finite());
}

#[test]
fn pgv3_binary_roundtrip_and_mcts_legal_move() {
    use pg_engine::bot::Bot;
    use pg_engine::features::{CANDIDATE_DIM, FLAT_STATE_DIM, MARKET_PLANT_DIM, OPP_SEAT_DIM};
    use pg_engine::mcts::{MctsBot, PolicyV3Bot};
    use pg_engine::nn_v3::{NeuralV3Evaluator, PGNetV3};
    use pg_engine::search::Evaluator;
    use std::sync::Arc;

    let set_dim = 4usize;
    let hidden = 8usize;
    let mid = 4usize;
    let res_blocks = 2usize;
    let pol_dim = 4usize;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"PGV3");
    for v in [
        1u32,
        FLAT_STATE_DIM as u32,
        set_dim as u32,
        hidden as u32,
        mid as u32,
        res_blocks as u32,
        pol_dim as u32,
    ] {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    let trunk_in = FLAT_STATE_DIM + 4 * set_dim;
    let floats_needed = FLAT_STATE_DIM * 2
        + (MARKET_PLANT_DIM * set_dim + set_dim)
        + (OPP_SEAT_DIM * set_dim + set_dim)
        + (trunk_in * hidden + hidden)
        + (hidden * hidden + hidden) * (2 * res_blocks)
        + (hidden * mid + mid)
        + (mid * 3 + 3)
        + (hidden * pol_dim + pol_dim)
        + ((pol_dim + CANDIDATE_DIM) * pol_dim + pol_dim)
        + (pol_dim * 1 + 1);
    for _ in 0..floats_needed {
        bytes.extend_from_slice(&0.01f32.to_le_bytes());
    }
    let net = Arc::new(PGNetV3::from_bytes(&bytes).expect("valid synthetic PGV3"));
    let g = setup(
        4,
        GameOptions {
            fast_bid: true,
            ..Default::default()
        },
        "v3-unit",
    );
    let preds = net.predict_all_seats(&g);
    let wp_sum: f32 = (0..4).map(|i| preds[i].win_prob).sum();
    assert!((wp_sum - 1.0).abs() < 1e-4);
    let ev = NeuralV3Evaluator::new((*net).clone(), 0.15);
    assert!(ev.eval_relative(&g, 0).is_finite());

    let p = g.current_players[0];
    let legal = available_moves(&g, p);
    let mut rng = 42u64;
    let pol_mv = PolicyV3Bot::new("pol", net.clone()).choose_move(&g, p, &mut rng);
    assert!(legal.contains(&pol_mv));
    let mcts_mv = MctsBot::new("mcts", net, 2, 12).choose_move(&g, p, &mut rng);
    assert!(legal.contains(&mcts_mv));
}
