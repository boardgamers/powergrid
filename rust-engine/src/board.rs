//! Compiled, immutable-during-rollout Board representation.
//! Stored behind `Arc<Board>` inside `GameState` so cloning a game state for
//! MCTS / rollout search never copies cities, strings, or adjacency tables.

use crate::static_data::{RawCity, RawConnection, RawMap, RawTribute};
use crate::types::{MAX_CITIES, MapId, Plant};
use std::collections::HashMap;

pub const DEFAULT_PAYMENT_TABLE: [u16; 22] = [
    10, 22, 33, 44, 54, 64, 73, 82, 90, 98, 105, 112, 118, 124, 129, 134, 138, 142, 145, 148, 150,
    150,
];

pub const DEFAULT_COAL_PRICES: [u16; 24] = [
    1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 5, 6, 6, 6, 7, 7, 7, 8, 8, 8,
];
pub const DEFAULT_OIL_PRICES: [u16; 24] = DEFAULT_COAL_PRICES;
pub const DEFAULT_GARBAGE_PRICES: [u16; 24] = DEFAULT_COAL_PRICES;
pub const DEFAULT_URANIUM_PRICES: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 14, 16];

/// Default resupply table indexed as `[resource][num_players - 2][step - 1]`.
pub const DEFAULT_RESUPPLY: [[[u8; 3]; 5]; 4] = [
    // Coal
    [[3, 4, 3], [4, 5, 3], [5, 6, 4], [5, 7, 5], [7, 9, 6]],
    // Oil
    [[2, 2, 4], [2, 3, 4], [3, 4, 5], [4, 5, 6], [5, 6, 7]],
    // Garbage
    [[1, 2, 3], [1, 2, 3], [2, 3, 4], [3, 3, 5], [3, 5, 6]],
    // Uranium
    [[1, 1, 1], [1, 1, 1], [1, 2, 2], [2, 3, 2], [2, 3, 3]],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CityGrid {
    None = 0,
    North = 1,
    Central = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CityIsland {
    None = 0,
    Gb = 1,
    Ie = 2,
    Other = 3,
}

#[derive(Debug, Clone)]
pub struct CityInfo {
    pub id: u8,
    pub name: String,
    pub region_id: u8, // 255 for regionless city (Chile's Antofagasta / etc. if region == "")
    pub region_name: String,
    pub transregional: bool,
    /// Per-slot building costs (up to 3 slots; defaults to [10, 15, 20]).
    pub slot_costs: [u16; 3],
    pub num_slots: u8,
    /// Max slots open in Step 1, 2, 3 (defaults to [1, 2, 3]).
    pub step_slots: [u8; 3],
    pub single_occupancy: bool,
    pub min_players: u8,
    pub island: CityIsland,
    /// Bremen node-entry connection cost; u16::MAX if unset.
    pub connection_cost: u16,
    pub grid: CityGrid,
    pub alpine: bool,
    /// ParisCustom strike plant number (printed); 0 if none.
    pub strike_plant: u16,
}

#[derive(Debug, Clone, Copy)]
pub struct Edge {
    pub to: u8,
    pub cost: u16,
}

#[derive(Debug, Clone)]
pub struct TributeInfo {
    pub city_id: u8,
    pub collect: u16,
    pub pay: u16,
}

/// Immutable compiled board for an active game (after region filtering).
#[derive(Debug, Clone)]
pub struct Board {
    pub map_id: MapId,
    pub name: String,
    pub cities: Vec<CityInfo>,
    pub city_by_name: HashMap<String, u8>,
    pub regions: Vec<String>,
    pub region_by_name: HashMap<String, u8>,
    /// Bitmask of active regions in play.
    pub active_regions_mask: u32,
    /// Bitmask of regions in `noUraniumRegions`.
    pub no_uranium_regions_mask: u32,
    /// Bitmask of `startingCities` (Japan).
    pub starting_cities_mask: u128,
    /// Bitmask of cities in `cities` that are currently in play.
    pub num_cities: usize,
    /// CSR adjacency list (normal edges).
    pub adj_offsets: Vec<usize>,
    pub adj_edges: Vec<Edge>,
    /// CSR adjacency list with Step-3 gates included (Chile). None if identical to normal.
    pub step3_adj_offsets: Option<Vec<usize>>,
    pub step3_adj_edges: Option<Vec<Edge>>,
    /// Resupply tables `[resource][num_players - 2][step - 1]`.
    pub resupply: [[[u8; 3]; 5]; 4],
    pub resupply_north: Option<[[[u8; 3]; 5]; 3]>,
    pub uranium_mine_resupply: Option<[[u8; 3]; 5]>,
    /// Price arrays (indexed from cheapest to most expensive, same order as JS `G.coalPrices`).
    pub coal_prices: Vec<u16>,
    pub oil_prices: Vec<u16>,
    pub garbage_prices: Vec<u16>,
    pub uranium_prices: Vec<u16>,
    pub coal_prices_north: Option<Vec<u16>>,
    pub oil_prices_north: Option<Vec<u16>>,
    pub garbage_prices_north: Option<Vec<u16>>,
    pub max_price_available: Option<[u16; 3]>,
    pub cross_island_surcharge: u16,
    pub tribute: Option<TributeInfo>,
    pub payment_table: Vec<u16>,
    /// Whether Bremen node-priced connection costs are active.
    pub uses_node_connection_cost: bool,
    /// Optional regional power plants (Northern Europe) stored for setup reference.
    pub regional_power_plants: HashMap<String, Vec<Plant>>,
}

impl Board {
    /// Build a compiled `Board` from a `RawMap` and the filtered list of active cities & connections.
    pub fn compile(
        map_id: MapId,
        raw: &RawMap,
        active_cities: &[RawCity],
        active_connections: &[RawConnection],
        step3_connections: Option<&[RawConnection]>,
    ) -> Self {
        assert!(active_cities.len() <= MAX_CITIES);
        let mut regions: Vec<String> = Vec::new();
        let mut region_by_name: HashMap<String, u8> = HashMap::new();
        for c in active_cities {
            if !c.region.is_empty() && !region_by_name.contains_key(&c.region) {
                let id = regions.len() as u8;
                region_by_name.insert(c.region.clone(), id);
                regions.push(c.region.clone());
            }
        }

        let mut cities = Vec::with_capacity(active_cities.len());
        let mut city_by_name = HashMap::with_capacity(active_cities.len());
        let mut uses_node_connection_cost = false;

        for (idx, rc) in active_cities.iter().enumerate() {
            let id = idx as u8;
            city_by_name.insert(rc.name.clone(), id);
            let region_id = if rc.region.is_empty() {
                255
            } else {
                region_by_name[&rc.region]
            };
            let (slot_costs, num_slots) = if let Some(ref sc) = rc.slot_costs {
                let mut arr = [10u16, 15, 20];
                for (i, &v) in sc.iter().take(3).enumerate() {
                    arr[i] = v;
                }
                (arr, sc.len().min(3) as u8)
            } else {
                ([10, 15, 20], 3)
            };
            let step_slots = if let Some(ref ss) = rc.step_slots {
                [
                    ss.first().copied().unwrap_or(1),
                    ss.get(1).copied().unwrap_or(2),
                    ss.get(2).copied().unwrap_or(3),
                ]
            } else {
                [1, 2, 3]
            };
            let island = match rc.island.as_deref() {
                Some("gb") => CityIsland::Gb,
                Some("ie") => CityIsland::Ie,
                Some(_) => CityIsland::Other,
                None => CityIsland::None,
            };
            let grid = match rc.grid.as_deref() {
                Some("North") => CityGrid::North,
                Some("Central") => CityGrid::Central,
                _ => CityGrid::None,
            };
            let connection_cost = rc.connection_cost.unwrap_or(u16::MAX);
            if connection_cost != u16::MAX {
                uses_node_connection_cost = true;
            }
            cities.push(CityInfo {
                id,
                name: rc.name.clone(),
                region_id,
                region_name: rc.region.clone(),
                transregional: rc.transregional,
                slot_costs,
                num_slots,
                step_slots,
                single_occupancy: rc.single_occupancy,
                min_players: rc.min_players.unwrap_or(0),
                island,
                connection_cost,
                grid,
                alpine: rc.alpine,
                strike_plant: rc.strike.unwrap_or(0),
            });
        }

        let build_csr = |conns: &[RawConnection]| -> (Vec<usize>, Vec<Edge>) {
            let n = cities.len();
            let mut lists: Vec<Vec<Edge>> = vec![Vec::new(); n];
            for conn in conns {
                if let (Some(&u), Some(&v)) = (
                    city_by_name.get(&conn.nodes[0]),
                    city_by_name.get(&conn.nodes[1]),
                ) {
                    let cost_uv = if cities[v as usize].connection_cost != u16::MAX {
                        cities[v as usize].connection_cost
                    } else {
                        conn.cost
                    };
                    let cost_vu = if cities[u as usize].connection_cost != u16::MAX {
                        cities[u as usize].connection_cost
                    } else {
                        conn.cost
                    };
                    lists[u as usize].push(Edge {
                        to: v,
                        cost: cost_uv,
                    });
                    lists[v as usize].push(Edge {
                        to: u,
                        cost: cost_vu,
                    });
                }
            }
            let mut offsets = Vec::with_capacity(n + 1);
            let mut edges = Vec::new();
            offsets.push(0);
            for list in lists {
                edges.extend(list);
                offsets.push(edges.len());
            }
            (offsets, edges)
        };

        let (adj_offsets, adj_edges) = build_csr(active_connections);
        let (step3_adj_offsets, step3_adj_edges) = if let Some(extra) = step3_connections {
            let mut combined = active_connections.to_vec();
            combined.extend_from_slice(extra);
            let (o, e) = build_csr(&combined);
            (Some(o), Some(e))
        } else {
            (None, None)
        };

        let mut no_uranium_regions_mask = 0u32;
        for rname in &raw.no_uranium_regions {
            if let Some(&rid) = region_by_name.get(rname) {
                no_uranium_regions_mask |= 1u32 << rid;
            }
        }

        let mut starting_cities_mask = 0u128;
        if let Some(ref sc) = raw.starting_cities {
            for cname in sc {
                if let Some(&cid) = city_by_name.get(cname) {
                    starting_cities_mask |= 1u128 << cid;
                }
            }
        }

        let active_regions_mask = if regions.len() == 32 {
            u32::MAX
        } else {
            (1u32 << regions.len()) - 1
        };

        let mut resupply = DEFAULT_RESUPPLY;
        if let Some(ref r) = raw.resupply {
            for (res_i, mat) in r.iter().take(4).enumerate() {
                for (p_i, row) in mat.iter().take(5).enumerate() {
                    for (s_i, &v) in row.iter().take(3).enumerate() {
                        resupply[res_i][p_i][s_i] = v;
                    }
                }
            }
        }

        let resupply_north = raw.resupply_north.as_ref().map(|r| {
            let mut out = [[[0u8; 3]; 5]; 3];
            for (res_i, mat) in r.iter().take(3).enumerate() {
                for (p_i, row) in mat.iter().take(5).enumerate() {
                    for (s_i, &v) in row.iter().take(3).enumerate() {
                        out[res_i][p_i][s_i] = v;
                    }
                }
            }
            out
        });

        let uranium_mine_resupply = raw.uranium_mine_resupply.as_ref().map(|r| {
            let mut out = [[0u8; 3]; 5];
            for (p_i, row) in r.iter().take(5).enumerate() {
                for (s_i, &v) in row.iter().take(3).enumerate() {
                    out[p_i][s_i] = v;
                }
            }
            out
        });

        let max_price_available = raw.max_price_available.as_ref().map(|v| {
            [
                v.first().copied().unwrap_or(99),
                v.get(1).copied().unwrap_or(99),
                v.get(2).copied().unwrap_or(99),
            ]
        });

        let tribute = raw.tribute.as_ref().and_then(|t: &RawTribute| {
            city_by_name.get(&t.city).map(|&city_id| TributeInfo {
                city_id,
                collect: t.collect,
                pay: t.pay,
            })
        });

        let mut regional_power_plants = HashMap::new();
        if let Some(ref rpp) = raw.regional_power_plants {
            for (reg, list) in rpp {
                let plants = list
                    .iter()
                    .map(|p| {
                        Plant::from_f64_number(
                            p.number,
                            crate::static_data::PlantType::from_u8(p.plant_type),
                            p.cost,
                            p.cities_powered,
                            p.storage,
                        )
                    })
                    .collect();
                regional_power_plants.insert(reg.clone(), plants);
            }
        }

        Self {
            map_id,
            name: raw.name.clone(),
            num_cities: cities.len(),
            cities,
            city_by_name,
            regions,
            region_by_name,
            active_regions_mask,
            no_uranium_regions_mask,
            starting_cities_mask,
            adj_offsets,
            adj_edges,
            step3_adj_offsets,
            step3_adj_edges,
            resupply,
            resupply_north,
            uranium_mine_resupply,
            coal_prices: raw
                .coal_prices
                .clone()
                .unwrap_or_else(|| DEFAULT_COAL_PRICES.to_vec()),
            oil_prices: raw
                .oil_prices
                .clone()
                .unwrap_or_else(|| DEFAULT_OIL_PRICES.to_vec()),
            garbage_prices: raw
                .garbage_prices
                .clone()
                .unwrap_or_else(|| DEFAULT_GARBAGE_PRICES.to_vec()),
            uranium_prices: raw
                .uranium_prices
                .clone()
                .unwrap_or_else(|| DEFAULT_URANIUM_PRICES.to_vec()),
            coal_prices_north: raw.coal_prices_north.clone(),
            oil_prices_north: raw.oil_prices_north.clone(),
            garbage_prices_north: raw.garbage_prices_north.clone(),
            max_price_available,
            cross_island_surcharge: raw.cross_island_surcharge.unwrap_or(0),
            tribute,
            payment_table: raw
                .payment_table
                .clone()
                .unwrap_or_else(|| DEFAULT_PAYMENT_TABLE.to_vec()),
            uses_node_connection_cost,
            regional_power_plants,
        }
    }

    /// Zero-allocation stack Dijkstra from a bitmask of source cities owned by a player.
    /// Returns shortest path cost to every city (`9999` if unreachable, matching JS engine).
    pub fn dijkstra_from_mask(
        &self,
        owned_mask: u128,
        step3_gates_open: bool,
        max_budget: u16,
    ) -> [u16; MAX_CITIES] {
        let mut dist = [9999u16; MAX_CITIES];
        let mut visited = 0u128;
        let n = self.num_cities;

        let (offsets, edges) = if step3_gates_open {
            if let (Some(o), Some(e)) = (&self.step3_adj_offsets, &self.step3_adj_edges) {
                (o.as_slice(), e.as_slice())
            } else {
                (self.adj_offsets.as_slice(), self.adj_edges.as_slice())
            }
        } else {
            (self.adj_offsets.as_slice(), self.adj_edges.as_slice())
        };

        // Initialize all owned cities to distance 0.
        let mut m = owned_mask;
        while m != 0 {
            let cid = m.trailing_zeros() as usize;
            m &= m - 1;
            if cid < n {
                dist[cid] = 0;
            }
        }

        // For N <= 83 cities, simple O(N^2) Dijkstra on stack arrays beats BinaryHeap
        // because there are zero heap allocations and full L1 cache locality (~300ns!).
        for _ in 0..n {
            let mut u = usize::MAX;
            let mut best = 9999u16;
            for i in 0..n {
                if ((visited >> i) & 1) == 0 && dist[i] < best {
                    best = dist[i];
                    u = i;
                }
            }
            if u == usize::MAX || best > max_budget {
                break;
            }
            visited |= 1u128 << u;
            let start = offsets[u];
            let end = offsets[u + 1];
            for edge in &edges[start..end] {
                let v = edge.to as usize;
                if ((visited >> v) & 1) == 0 {
                    let nd = if ((owned_mask >> v) & 1) == 1 {
                        0
                    } else {
                        best.saturating_add(edge.cost)
                    };
                    if nd < dist[v] {
                        dist[v] = nd;
                    }
                }
            }
        }

        dist
    }
}
