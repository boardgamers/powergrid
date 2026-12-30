//! Compact, `Copy`-friendly core domain types for the Power Grid Rust engine.

use crate::static_data::PlantType;
use serde::{Deserialize, Serialize};

pub const MAX_PLAYERS: usize = 6;
pub const MAX_CITIES: usize = 96; // Manhattan has 83 cities
pub const MAX_REGIONS: usize = 8; // Europe / North America / Switzerland have 7 regions
pub const MAX_DECK: usize = 140; // Shuffled 3-deck max is 127 cards
pub const MAX_MARKET: usize = 12; // Normal max 8, Benelux/Manhattan can expand

/// Canonical 0..27 map identifier. Switching on `MapId` avoids string compares in hot loops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum MapId {
    Usa = 0,
    Germany = 1,
    Brazil = 2,
    SpainPortugal = 3,
    France = 4,
    India = 5,
    Italy = 6,
    Quebec = 7,
    MiddleEast = 8,
    China = 9,
    Benelux = 10,
    Russia = 11,
    CentralEurope = 12,
    BadenWuerttemberg = 13,
    NorthernEurope = 14,
    Korea = 15,
    Europe = 16,
    NorthAmerica = 17,
    SouthAfrica = 18,
    UkIreland = 19,
    Australia = 20,
    Bremen = 21,
    Manhattan = 22,
    Japan = 23,
    Chile = 24,
    HawaiiCustom = 25,
    SwitzerlandCustom = 26,
    ParisCustom = 27,
}

impl MapId {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "USA" => Self::Usa,
            "Germany" => Self::Germany,
            "Brazil" => Self::Brazil,
            "Spain & Portugal" => Self::SpainPortugal,
            "France" => Self::France,
            "India" => Self::India,
            "Italy" => Self::Italy,
            "Quebec" => Self::Quebec,
            "Middle East" => Self::MiddleEast,
            "China" => Self::China,
            "Benelux" => Self::Benelux,
            "Russia" => Self::Russia,
            "Central Europe" => Self::CentralEurope,
            "Baden-Württemberg" => Self::BadenWuerttemberg,
            "Northern Europe" => Self::NorthernEurope,
            "Korea" => Self::Korea,
            "Europe" => Self::Europe,
            "North America" => Self::NorthAmerica,
            "South Africa" => Self::SouthAfrica,
            "UK & Ireland" => Self::UkIreland,
            "Australia" => Self::Australia,
            "Bremen" => Self::Bremen,
            "Manhattan" => Self::Manhattan,
            "Japan" => Self::Japan,
            "Chile" => Self::Chile,
            "HawaiiCustom" => Self::HawaiiCustom,
            "SwitzerlandCustom" => Self::SwitzerlandCustom,
            "ParisCustom" => Self::ParisCustom,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Usa => "USA",
            Self::Germany => "Germany",
            Self::Brazil => "Brazil",
            Self::SpainPortugal => "Spain & Portugal",
            Self::France => "France",
            Self::India => "India",
            Self::Italy => "Italy",
            Self::Quebec => "Quebec",
            Self::MiddleEast => "Middle East",
            Self::China => "China",
            Self::Benelux => "Benelux",
            Self::Russia => "Russia",
            Self::CentralEurope => "Central Europe",
            Self::BadenWuerttemberg => "Baden-Württemberg",
            Self::NorthernEurope => "Northern Europe",
            Self::Korea => "Korea",
            Self::Europe => "Europe",
            Self::NorthAmerica => "North America",
            Self::SouthAfrica => "South Africa",
            Self::UkIreland => "UK & Ireland",
            Self::Australia => "Australia",
            Self::Bremen => "Bremen",
            Self::Manhattan => "Manhattan",
            Self::Japan => "Japan",
            Self::Chile => "Chile",
            Self::HawaiiCustom => "HawaiiCustom",
            Self::SwitzerlandCustom => "SwitzerlandCustom",
            Self::ParisCustom => "ParisCustom",
        }
    }

    pub fn is_custom(self) -> bool {
        matches!(
            self,
            Self::HawaiiCustom | Self::SwitzerlandCustom | Self::ParisCustom
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Variant {
    Original = 0,
    Recharged = 1,
}

impl Variant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Recharged => "recharged",
        }
    }

    pub fn from_str(s: &str) -> Self {
        if s == "recharged" {
            Self::Recharged
        } else {
            Self::Original
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum DeckMode {
    Standard = 0,
    Deck1 = 1,
    Deck2 = 2,
    Shuffled = 3,
    ShuffledUnique = 4,
}

impl DeckMode {
    pub fn is_shuffled(self) -> bool {
        matches!(self, Self::Shuffled | Self::ShuffledUnique)
    }

    pub fn from_str(s: &str) -> Option<Self> {
        Some(match s {
            "standard" => Self::Standard,
            "deck1" => Self::Deck1,
            "deck2" => Self::Deck2,
            "shuffled" => Self::Shuffled,
            "shuffledUnique" => Self::ShuffledUnique,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Deck1 => "deck1",
            Self::Deck2 => "deck2",
            Self::Shuffled => "shuffled",
            Self::ShuffledUnique => "shuffledUnique",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Resource {
    Coal = 0,
    Oil = 1,
    Garbage = 2,
    Uranium = 3,
}

impl Resource {
    pub const ALL: [Resource; 4] = [Self::Coal, Self::Oil, Self::Garbage, Self::Uranium];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Coal => "coal",
            Self::Oil => "oil",
            Self::Garbage => "garbage",
            Self::Uranium => "uranium",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        Some(match s {
            "coal" => Self::Coal,
            "oil" => Self::Oil,
            "garbage" => Self::Garbage,
            "uranium" => Self::Uranium,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum MarketSide {
    South = 0,
    North = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Phase {
    ColorSelection = 0,
    RegionSelection = 1,
    Order = 2,
    Auction = 3,
    Resources = 4,
    Building = 5,
    Bureaucracy = 6,
    GameEnd = 7,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ColorSelection => "Color Selection",
            Self::RegionSelection => "Region Selection",
            Self::Order => "Order",
            Self::Auction => "Auction",
            Self::Resources => "Resources",
            Self::Building => "Building",
            Self::Bureaucracy => "Bureaucracy",
            Self::GameEnd => "Game End",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        Some(match s {
            "Color Selection" => Self::ColorSelection,
            "Region Selection" => Self::RegionSelection,
            "Order" => Self::Order,
            "Auction" => Self::Auction,
            "Resources" => Self::Resources,
            "Building" => Self::Building,
            "Bureaucracy" => Self::Bureaucracy,
            "Game End" => Self::GameEnd,
            _ => return None,
        })
    }
}

/// PowerPlant stored in 8 bytes.
/// `number_x10` stores exact tenths (e.g. 46 -> 460, 46.1 -> 461, 46.2 -> 462, Step3 99 -> 990)
/// so duplicate shuffled-deck cards compare, sort, and hash with exact integer arithmetic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Plant {
    pub number_x10: u16,
    pub plant_type: PlantType,
    pub cost: u8,
    pub cities_powered: u8,
    /// Explicit storage override (India garbage); 0 means default `2 * cost`.
    pub storage: u8,
}

impl Plant {
    pub fn from_f64_number(
        number: f64,
        plant_type: PlantType,
        cost: u8,
        cities_powered: u8,
        storage: Option<u8>,
    ) -> Self {
        Self {
            number_x10: (number * 10.0).round() as u16,
            plant_type,
            cost,
            cities_powered,
            storage: storage.unwrap_or(0),
        }
    }

    #[inline]
    pub fn printed_number(self) -> u16 {
        self.number_x10 / 10
    }

    #[inline]
    pub fn copy_index(self) -> u8 {
        (self.number_x10 % 10) as u8
    }

    #[inline]
    pub fn to_f64_number(self) -> f64 {
        (self.number_x10 as f64) / 10.0
    }

    #[inline]
    pub fn capacity(self) -> u8 {
        if self.storage > 0 {
            self.storage
        } else {
            self.cost * 2
        }
    }

    #[inline]
    pub fn is_step3(self) -> bool {
        self.plant_type == PlantType::Step3
    }

    #[inline]
    pub fn is_plug(self, deck: DeckMode) -> bool {
        let from_deck1 = deck == DeckMode::Deck1 || (deck.is_shuffled() && self.copy_index() == 1);
        self.printed_number() <= if from_deck1 { 16 } else { 15 }
    }

    #[inline]
    pub fn is_ecological(self, fusion_ecological: bool) -> bool {
        self.plant_type == PlantType::Wind
            || (fusion_ecological && self.plant_type == PlantType::Nuclear)
    }
}

/// Compact runtime options mirroring `GameOptions` in `engine/src/gamestate.ts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameOptions {
    pub map: Option<MapId>, // None means "Random" before resolution
    pub variant: Variant,
    pub fast_bid: bool,
    pub turn_order_auctions: bool,
    pub dropped_play_ai: bool,
    pub show_money: bool,
    pub use_new_recharged_setup: bool,
    pub end_plant_discount_at_step3: bool,
    pub track_total_spent: bool,
    pub randomize_map: bool,
    pub choose_regions: bool,
    pub choose_colors: bool,
    pub alternate_power_plants: bool,
    pub power_plant_deck: Option<DeckMode>, // None = default/legacy resolution
    pub random_deck: bool,                  // powerPlantDeck === 'random'
    pub recharged_starting_resources: bool,
    pub stall_ends: bool,
    pub shuffled_sample: bool,
    pub step2_before_step3: bool,
    pub fusion_ecological: bool,
    pub legacy_ecological: bool,
    pub wien_free_garbage: bool,
    pub middle_east_step3_card: bool,
    /// Bitmask of seats that have a preconfigured custom BGS profile color (skip manual ChooseColor).
    pub setup_player_colors_mask: u8,
}

impl Default for GameOptions {
    fn default() -> Self {
        Self {
            map: Some(MapId::Germany),
            variant: Variant::Original,
            fast_bid: false,
            turn_order_auctions: false,
            dropped_play_ai: true,
            show_money: true,
            use_new_recharged_setup: true,
            end_plant_discount_at_step3: false,
            track_total_spent: true,
            randomize_map: false,
            choose_regions: false,
            choose_colors: false,
            alternate_power_plants: false,
            power_plant_deck: None,
            random_deck: false,
            recharged_starting_resources: true,
            stall_ends: true,
            shuffled_sample: true,
            step2_before_step3: true,
            fusion_ecological: false,
            legacy_ecological: false,
            wien_free_garbage: false,
            middle_east_step3_card: true,
            setup_player_colors_mask: 0,
        }
    }
}

/// Compact representation of all 11 Power Grid moves.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Move {
    ChoosePowerPlant(u16), // plant number_x10
    Bid(u16),
    DiscardPowerPlant {
        plant_x10: u16,
        /// Optional extra fuel discards (`extra` array on DiscardPowerPlant)
        extra: [u8; 4],
    },
    DiscardResources(Resource),
    BuyResource {
        resource: Resource,
        side: Option<MarketSide>,
        from_storage: bool,
    },
    Build {
        city_id: u8,
        price: u16,
        free_jump: bool,
    },
    UsePowerPlant {
        plant_x10: u16,
        /// Counts of [coal, oil, garbage, uranium] spent
        spent: [u8; 4],
        cities_powered: u8,
        aged_spent: u8,
    },
    ChooseRegion(u8), // region_id
    ChooseColor(u8),  // color index
    Pass,
    ReopenPowering(u8), // player seat
}
