//! Static map and power plant definitions embedded at compile time from
//! `rust-engine/data/static_data.json` (exported directly from `engine/dist/`).

use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

const STATIC_DATA_JSON: &str = include_str!("../data/static_data.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PlantType {
    Coal = 0,
    Oil = 1,
    Garbage = 2,
    Uranium = 3,
    Hybrid = 4,
    Wind = 5,
    Nuclear = 6,
    Step3 = 7,
    GarbageOilHybrid = 8,
}

impl PlantType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => PlantType::Coal,
            1 => PlantType::Oil,
            2 => PlantType::Garbage,
            3 => PlantType::Uranium,
            4 => PlantType::Hybrid,
            5 => PlantType::Wind,
            6 => PlantType::Nuclear,
            7 => PlantType::Step3,
            8 => PlantType::GarbageOilHybrid,
            _ => panic!("unknown PowerPlantType: {v}"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawPowerPlant {
    pub number: f64,
    #[serde(rename = "type")]
    pub plant_type: u8,
    pub cost: u8,
    pub cities_powered: u8,
    pub storage: Option<u8>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawCity {
    pub name: String,
    pub region: String,
    pub transregional: bool,
    pub slot_costs: Option<Vec<u16>>,
    pub step_slots: Option<Vec<u8>>,
    pub single_occupancy: bool,
    pub min_players: Option<u8>,
    pub island: Option<String>,
    pub connection_cost: Option<u16>,
    pub grid: Option<String>,
    pub alpine: bool,
    pub strike: Option<u16>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawConnection {
    pub nodes: [String; 2],
    pub cost: u16,
    pub ignore_for_regions: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawTribute {
    pub city: String,
    pub collect: u16,
    pub pay: u16,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawMap {
    pub name: String,
    pub variant: String,
    pub is_custom: bool,
    pub cities: Vec<RawCity>,
    pub connections: Vec<RawConnection>,
    pub step3_connections: Option<Vec<RawConnection>>,
    pub no_uranium_regions: Vec<String>,
    pub fixed_regions: Vec<String>,
    pub resupply: Option<Vec<Vec<Vec<u8>>>>,
    pub resupply_north: Option<Vec<Vec<Vec<u8>>>>,
    pub starting_resources_original: Option<Vec<u8>>,
    pub starting_resources_recharged: Option<Vec<u8>>,
    pub starting_resources_north: Option<Vec<u8>>,
    pub starting_supply: Option<Vec<u8>>,
    pub uranium_mine_resupply: Option<Vec<Vec<u8>>>,
    pub coal_prices: Option<Vec<u16>>,
    pub oil_prices: Option<Vec<u16>>,
    pub garbage_prices: Option<Vec<u16>>,
    pub uranium_prices: Option<Vec<u16>>,
    pub coal_prices_north: Option<Vec<u16>>,
    pub oil_prices_north: Option<Vec<u16>>,
    pub garbage_prices_north: Option<Vec<u16>>,
    pub max_price_available: Option<Vec<u16>>,
    pub cross_island_surcharge: Option<u16>,
    pub tribute: Option<RawTribute>,
    pub starting_cities: Option<Vec<String>>,
    pub payment_table: Option<Vec<u16>>,
    pub regional_power_plants: Option<HashMap<String, Vec<RawPowerPlant>>>,
    pub has_setup_deck: bool,
    pub has_block_spaces: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawDecks {
    pub standard: Vec<RawPowerPlant>,
    pub deck1: Vec<RawPowerPlant>,
    pub deck2: Vec<RawPowerPlant>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StaticData {
    pub schema: String,
    pub engine_version: String,
    pub standard_map_order: Vec<String>,
    pub custom_map_order: Vec<String>,
    pub decks: RawDecks,
    pub maps: Vec<RawMap>,
}

static INSTANCE: OnceLock<StaticData> = OnceLock::new();

pub fn static_data() -> &'static StaticData {
    INSTANCE.get_or_init(|| {
        serde_json::from_str(STATIC_DATA_JSON).expect("valid embedded static_data.json")
    })
}

impl StaticData {
    pub fn find_map(&self, name: &str, variant: &str) -> Option<&RawMap> {
        if variant == "recharged" {
            if let Some(m) = self
                .maps
                .iter()
                .find(|m| m.name == name && m.variant == "recharged")
            {
                return Some(m);
            }
        }
        self.maps
            .iter()
            .find(|m| m.name == name && m.variant == "original")
    }
}
