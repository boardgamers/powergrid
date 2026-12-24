//! Compact, fast-cloning `GameState` and `PlayerState` with 100% parity to `gamestate.ts`.

use crate::board::Board;
use crate::static_data::PlantType;
use crate::types::{
    DeckMode, GameOptions, MAX_CITIES, MAX_PLAYERS, MapId, MarketSide, Phase, Plant, Resource,
    Variant,
};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerState {
    pub id: u8,
    pub power_plants: Vec<Plant>, // Max ~4 plants (+ Australia mines)
    pub coal_capacity: u8,
    pub coal_left: u8,
    pub oil_capacity: u8,
    pub oil_left: u8,
    pub garbage_capacity: u8,
    pub garbage_left: u8,
    /// SwitzerlandCustom: aged cheese count (<= garbage_left).
    pub aged_cheese: u8,
    pub uranium_capacity: u8,
    pub uranium_left: u8,
    pub hybrid_capacity: u8,
    pub garbage_oil_hybrid_capacity: u8,
    pub money: i32,
    pub houses_left: u8,
    /// Bitmask of city IDs owned by this player (O(1) membership & Dijkstra init).
    pub cities_mask: u128,
    pub cities_count: u8,
    /// Plant numbers (x10) not yet fired during Bureaucracy.
    pub power_plants_not_used: Vec<u16>,
    /// ParisCustom: plant numbers (x10) waiting for permit until next round.
    pub permit_plants: Vec<u16>,
    pub bid: u16,
    pub passed: bool,
    pub skip_auction: bool,
    pub cities_powered: u8,
    /// India: forced max cities powered target during Bureaucracy.
    pub target_cities_powered: Option<u8>,
    pub resources_used: Vec<Resource>,
    pub used_free_jump: bool,
    pub is_dropped: bool,
    pub ranking: Option<u8>,
    /// Color index drafted in ColorSelection (if chooseColors).
    pub color: Option<u8>,
}

impl PlayerState {
    pub fn new(id: u8) -> Self {
        Self {
            id,
            power_plants: Vec::with_capacity(5),
            coal_capacity: 0,
            coal_left: 0,
            oil_capacity: 0,
            oil_left: 0,
            garbage_capacity: 0,
            garbage_left: 0,
            aged_cheese: 0,
            uranium_capacity: 0,
            uranium_left: 0,
            hybrid_capacity: 0,
            garbage_oil_hybrid_capacity: 0,
            money: 50,
            houses_left: 22,
            cities_mask: 0,
            cities_count: 0,
            power_plants_not_used: Vec::new(),
            permit_plants: Vec::new(),
            bid: 0,
            passed: false,
            skip_auction: false,
            cities_powered: 0,
            target_cities_powered: None,
            resources_used: Vec::new(),
            used_free_jump: false,
            is_dropped: false,
            ranking: None,
            color: None,
        }
    }

    #[inline]
    pub fn aged_cheese_clamped(&self) -> u8 {
        self.aged_cheese.min(self.garbage_left)
    }

    #[inline]
    pub fn resource_left(&self, r: Resource) -> u8 {
        match r {
            Resource::Coal => self.coal_left,
            Resource::Oil => self.oil_left,
            Resource::Garbage => self.garbage_left,
            Resource::Uranium => self.uranium_left,
        }
    }

    #[inline]
    pub fn resource_left_mut(&mut self, r: Resource) -> &mut u8 {
        match r {
            Resource::Coal => &mut self.coal_left,
            Resource::Oil => &mut self.oil_left,
            Resource::Garbage => &mut self.garbage_left,
            Resource::Uranium => &mut self.uranium_left,
        }
    }

    pub fn recompute_capacities(&mut self, map_id: MapId) {
        self.coal_capacity = 0;
        self.oil_capacity = 0;
        self.garbage_capacity = 0;
        self.uranium_capacity = 0;
        self.hybrid_capacity = 0;
        self.garbage_oil_hybrid_capacity = 0;
        for pp in &self.power_plants {
            if map_id == MapId::Australia && pp.plant_type == PlantType::Uranium {
                continue; // Uranium mines have no fuel storage
            }
            let cap = pp.capacity();
            match pp.plant_type {
                PlantType::Coal => self.coal_capacity += cap,
                PlantType::Oil => self.oil_capacity += cap,
                PlantType::Garbage => self.garbage_capacity += cap,
                PlantType::Uranium => self.uranium_capacity += cap,
                PlantType::Hybrid => self.hybrid_capacity += cap,
                PlantType::GarbageOilHybrid => self.garbage_oil_hybrid_capacity += cap,
                PlantType::Wind | PlantType::Nuclear | PlantType::Step3 => {}
            }
        }
    }

    pub fn max_plant_x10(&self) -> u16 {
        self.power_plants
            .iter()
            .map(|p| p.number_x10)
            .max()
            .unwrap_or(0)
    }

    pub fn non_mine_plant_count(&self, map_id: MapId) -> usize {
        if map_id == MapId::Australia {
            self.power_plants
                .iter()
                .filter(|p| p.plant_type != PlantType::Uranium)
                .count()
        } else {
            self.power_plants.len()
        }
    }
}

/// Pending sealed bid in `fastBid` mode (mirrors entries stored in `G.hiddenLog` in JS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealedAuctionMove {
    Bid(u16),
    Pass,
}

#[derive(Debug, Clone)]
pub struct RegionDraftState {
    pub regions_needed: u8,
    pub picked: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ColorDraftState {
    pub picked: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct GameState {
    pub board: Arc<Board>,
    pub map_id: MapId,
    pub variant: Variant,
    pub deck_mode: DeckMode,
    pub options: GameOptions,
    pub seed: String,

    pub players: Vec<PlayerState>,
    pub player_order: Vec<u8>,
    pub current_players: Vec<u8>,

    /// Number of houses built in each city (0..=3).
    pub city_occupancy: [u8; MAX_CITIES],
    /// Manhattan blocked cities bitmask.
    pub blocked_cities: u128,

    // Power plant decks & markets
    pub power_plants_deck: Vec<Plant>,
    pub actual_market: Vec<Plant>,
    pub future_market: Vec<Plant>,
    pub set_aside_plants: Vec<Plant>,
    pub held_power_plants: Vec<Plant>,
    pub known_power_plant_deck: Vec<Plant>,
    pub known_power_plant_deck_step3: Vec<Plant>,
    pub power_plant_deck_after_step3: Option<Vec<Plant>>,
    pub manhattan_recycle_pile: Vec<Plant>,

    // Resource supplies & markets (main / South)
    pub coal_supply: u8,
    pub oil_supply: u8,
    pub garbage_supply: u8,
    pub uranium_supply: u8,
    pub coal_market: u8,
    pub oil_market: u8,
    pub garbage_market: u8,
    pub uranium_market: u8,

    // Special resource pools
    /// South Africa coal storage pool (`None` on non-SA maps).
    pub coal_storage: Option<u8>,
    /// Australia uranium mine market: 6 columns ($2..$7), 0..=2 tokens each.
    pub uranium_mine_market: Option<[u8; 6]>,
    /// Korea & Chile North markets.
    pub coal_market_north: Option<u8>,
    pub oil_market_north: Option<u8>,
    pub garbage_market_north: Option<u8>,

    /// Live resource price tracks (mutable for Australia Step 3, Chile Step 3, Middle East oil shift).
    pub coal_prices: Vec<u16>,
    pub oil_prices: Vec<u16>,
    pub garbage_prices: Vec<u16>,
    pub uranium_prices: Vec<u16>,
    pub coal_prices_north: Option<Vec<u16>>,
    pub oil_prices_north: Option<Vec<u16>>,
    pub garbage_prices_north: Option<Vec<u16>>,

    // Phase & auction state
    pub step: u8,
    pub phase: Phase,
    pub round: u16,
    pub new_turn: bool,
    pub chosen_power_plant: Option<Plant>,
    pub chosen_resource: Option<Resource>,
    pub chosen_side: Option<MarketSide>,
    pub current_bid: Option<u16>,
    pub auctioning_player: Option<u8>,
    pub highest_bidders: Vec<u8>,
    pub auction_skips: u8,
    pub minimum_bid: u16,
    pub plant_discount_active: bool,
    /// Set by the current nomination, not inferred from its numeric minimum bid.
    pub auction_used_plant_discount: bool,
    /// Values to restore if every bidder drops before this nomination completes.
    pub auction_previous_plant_discount_active: bool,
    pub auction_previous_card39_bought: bool,
    pub discount_bonus_player: Option<u8>,
    pub pending_market_refill: bool,
    pub discard_smallest_plant: bool,
    pub next_card_weak: bool,
    pub cards_left: u16,
    pub card39_bought: bool,

    // Sealed fastBid state (per-seat pending bid/pass for current auction)
    pub fast_bid_moves: [Option<SealedAuctionMove>; MAX_PLAYERS],
    /// Order of sealed bids (kept for exact parity when needed, though reveal is in seat order).
    pub fast_bid_count: u8,

    // Thresholds & special map counters
    pub cities_to_step2: u8,
    pub cities_to_end_game: u8,
    pub cities_built_in_current_round: u8,
    pub manhattan_depletion: u8,
    pub manhattan_open_pending: bool,
    pub middle_east_step2_next: bool,
    /// Middle East: whether the Step-3 card has already been drawn once.
    pub middle_east_step3_drawn_once: bool,
    /// ParisCustom strikes this round & next round bitmasks.
    pub strikes_mask: u128,
    pub strike_notice_mask: u128,

    // Optional setup drafts (chooseColors / chooseRegions)
    pub region_draft: Option<RegionDraftState>,
    pub color_draft: Option<ColorDraftState>,
}

impl GameState {
    #[inline]
    pub fn num_players(&self) -> usize {
        self.players.len()
    }

    #[inline]
    pub fn is_uranium_mine(&self, plant: Plant) -> bool {
        self.map_id == MapId::Australia && plant.plant_type == PlantType::Uranium
    }

    #[inline]
    pub fn ended(&self) -> bool {
        self.phase == Phase::GameEnd
    }

    #[inline]
    pub fn step3_gates_open(&self) -> bool {
        self.step >= 3 && self.map_id == MapId::Chile
    }
}
