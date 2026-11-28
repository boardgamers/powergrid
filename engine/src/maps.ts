import seedrandom from 'seedrandom';
import { PowerPlant, PowerPlantDeck } from './gamestate';
import { map as america, mapRecharged as americaRecharged } from './maps/america';
import { map as australia } from './maps/australia';
import { map as badenwurttemberg } from './maps/badenwurttemberg';
import { map as benelux } from './maps/benelux';
import { map as brazil } from './maps/brazil';
import { map as bremen } from './maps/bremen';
import { map as centraleurope } from './maps/centraleurope';
import { map as chile } from './maps/chile';
import { map as china } from './maps/china';
import { map as europe } from './maps/europe';
import { map as france } from './maps/france';
import { map as germany, mapRecharged as germanyRecharged } from './maps/germany';
import { map as hawaii } from './maps/hawaii';
import { map as indian } from './maps/indian';
import { map as italy } from './maps/italy';
import { map as japan, mapRecharged as japanRecharged } from './maps/japan';
import { map as korea } from './maps/korea';
import { map as manhattan } from './maps/manhattan';
import { map as middleeast } from './maps/middleeast';
import { map as northamerica } from './maps/northamerica';
import { map as northerneurope } from './maps/northerneurope';
import { map as paris } from './maps/paris';
import { map as quebec } from './maps/quebec';
import { map as russia } from './maps/russia';
import { map as southafrica } from './maps/southafrica';
import { map as spainportugal } from './maps/spainportugal';
import { map as switzerland } from './maps/switzerland';
import { map as ukireland } from './maps/ukireland';

export interface City {
    name: string;
    region: string;
    x: number;
    y: number;
    // Transregional cities (e.g. Strasbourg on Baden-Württemberg) only open in Step 2,
    // and connecting to them costs a fixed price (transregionalConnectionCost on the GameMap)
    // instead of the normal dijkstra path cost.
    transregional?: boolean;
    // Custom per-slot building costs (e.g. Japan). Length also determines total slots.
    // Defaults to [10, 15, 20] if omitted.
    slotCosts?: number[];
    // Max slots open per step [step1, step2, step3].
    // Defaults to [1, 2, 3] (standard Power Grid rules) if omitted.
    stepSlots?: number[];
    // South Africa's six cross-border foreign-country spaces: only one player ever
    // builds here (cap 1 instead of the standard 3), and the build skips the
    // 10+position*5 house-base cost — the dijkstra path cost (the 30-Elektro edge)
    // is the complete cost.
    singleOccupancy?: boolean;
    // In play only with at least this many players (Chile's Tacna and Jujuy: 4).
    minPlayers?: number;
    // UK & Ireland: which physical island this city sits on ('gb' or 'ie'). Used
    // together with GameMap.crossIslandSurcharge to model the two-network mechanic
    // (no sea edges; starting a network on a new island costs a flat surcharge on
    // top of the first-house base cost).
    island?: string;
    // Bremen: flat per-district connection cost. When set, the build-cost
    // pathfinder (dijkstra) charges this district's own cost on entry instead of
    // a per-edge `connection.cost` — so `connections` just encode adjacency and
    // the price lives on the node. Paying the destination's cost on every hop
    // makes links naturally asymmetric (A→B costs B, B→A costs A) and charges
    // transit through unbuilt districts, matching the printed Bremen rules.
    connectionCost?: number;
    // Chile: the grid this city belongs to. Until Step 3 a player with cities buys only from their grid's market
    // (North, or the main market for Central).
    grid?: 'North' | 'Central';
    // SwitzerlandCustom: an Alpine city. Each ecological plant its owner fires powers one more city,
    // up to the number of Alpine cities that player owns (see alpineBonusLeft).
    alpine?: boolean;
    // ParisCustom (la greve): this place's staff can strike. When the power plant with this number is drawn into
    // the market, the place goes on strike next round.
    strike?: number;
    // Purely visual: a small gold crown on the city (ParisCustom's Versailles).
    crown?: boolean;
}

export interface Connection {
    nodes: string[];
    cost: number;
    // Purely visual: when set, the viewer draws this link as a curve bending toward
    // this control point (map coords) instead of a straight line. Pricing is unchanged.
    via?: [number, number];
    // Purely visual: a sea crossing, drawn as a dashed blue line. Pricing is unchanged.
    sea?: boolean;
    // Purely visual: an air link (SwitzerlandCustom's helicopters), drawn dotted. Pricing is unchanged.
    air?: boolean;
    // Purely visual: a railway (SwitzerlandCustom's Glacier Express), drawn as red rails with ties. Pricing is unchanged.
    rail?: boolean;
    // Purely visual: the rails' colour, when not the Swiss red (ParisCustom's RER C to Versailles is gold).
    railColor?: string;
    // Does not count when deciding which regions are neighbours (region selection).
    // The link itself still exists whenever both of its cities are in play.
    ignoreForRegions?: boolean;
}

export interface Polygon {
    region: string;
    points: number[][];
}

export interface GameMap {
    name: string;
    cities: City[];
    connections: Connection[];
    polygons?: Polygon[];
    // Regions where nuclear (uranium) plants may never be used. The physical board
    // prints a struck-through nuclear plant in each such region; the viewer renders
    // that marker at the region's centre. The auction restriction itself is enforced
    // per-map in available-moves (this list is the visual counterpart).
    noUraniumRegions?: string[];
    layout?: 'Portrait' | 'Landscape';
    adjustRatio?: [number, number];
    viewBox?: [number, number];
    playerOrderPosition?: [number, number];
    cityCountPosition?: [number, number];
    powerPlantMarketPosition?: [number, number];
    actualMarketWidth?: number;
    mapPosition?: [number, number];
    // Optional rotation in degrees (clockwise) applied around the centroid of
    // the city coordinates. Useful for fitting non-rectangular maps into the
    // viewBox (e.g., Europe).
    mapRotation?: number;
    // The point mapRotation turns around, in board coordinates (after adjustRatio). Without it, the centre of the
    // cities in play; with it, the board sits still whichever regions are in play (Chile).
    mapRotationCenter?: [number, number];
    // The turn in the viewer's stacked layout (tall screens), in place of mapRotation there (Chile: north up).
    mapRotationPortrait?: number;
    buttonsPosition?: [number, number];
    playerBoardsPosition?: [number, number];
    supplyPosition?: [number, number];
    roundInfoPosition?: [number, number];
    resupply?: number[][][];
    // [coal, oil, garbage, uranium] in the market at the start. Give both variants
    // when their rulebooks differ (France and Brazil: Recharged fills garbage 6–8).
    startingResources?: number[] | { original: number[]; recharged: number[] };
    startingSupply?: number[];
    // Australia: per-step removal counts for the separate uranium-mine market,
    // indexed [playerCount-2][step-1]. Each resource refill removes this many
    // uranium tokens from the cheapest filled slots. (The main-market uranium
    // row in `resupply[3]` stays zeroed — uranium lives only in this market.)
    uraniumMineResupply?: number[][];
    // Korea: parallel North-side resupply / starting tables. Indexed as
    // [resource][playerCount-2][step-1] for resupplyNorth, and [coal, oil, garbage]
    // for the starting arrays (no uranium row — North bans nuclear).
    resupplyNorth?: number[][][];
    startingResourcesNorth?: number[];
    // Regions always in play (Chile: the two northern regions). The others are picked, or drafted, as usual.
    fixedRegions?: string[];
    coalPricesNorth?: number[];
    oilPricesNorth?: number[];
    garbagePricesNorth?: number[];
    maxPriceAvailable?: number[]; // For India, only limited sections of the supply are available in step 1 and 2.
    coalPrices?: number[];
    oilPrices?: number[];
    garbagePrices?: number[];
    uraniumPrices?: number[];
    // `deck` is the power plant deck in play (see deckChanges.ts for the plant numbers
    // map rules name per deck). `fusionEcological` is the game's ruling, for maps
    // that protect ecological plants. `sampleShuffled` deals a 'shuffled' game a
    // standard-sized deck (see dealtCatalogue).
    setupDeck?: (
        numPlayers: number,
        variant: string,
        rng: seedrandom.prng,
        deck?: PowerPlantDeck,
        fusionEcological?: boolean,
        sampleShuffled?: boolean
    ) => {
        actualMarket: PowerPlant[];
        futureMarket: PowerPlant[];
        powerPlantsDeck: PowerPlant[];
        // Chile: the plants set aside until Step 3.
        setAsidePlants?: PowerPlant[];
        // Spain & Portugal with the shuffled decks: the held-back copies dealt.
        heldPowerPlants?: PowerPlant[];
    };
    // Manhattan: with fewer players some building spaces are blocked at setup —
    // transitable (you still pay the flat-5 to route through them) but never
    // buildable. Returns the names of the spaces to block for this player count;
    // empty for full-board player counts. The printed rule has players mutually
    // choose which spaces to block, so the selection is random within cost tiers.
    blockSpaces?: (numPlayers: number, cities: City[], rng: seedrandom.prng) => string[];
    regionalPowerPlants?: Record<string, PowerPlant[]>;
    // Chile: connections that open when Step 3 begins (the gates between the grids). Until then they are kept out of
    // `connections`, so no build or path uses them.
    step3Connections?: Connection[];
    // UK & Ireland: extra Elektro paid to start a network on an island where the
    // player has no city yet. Builds on the new island skip the dijkstra path
    // cost (there is no sea edge) and pay 10+position*5 + this surcharge.
    crossIslandSurcharge?: number;
    mapSpecificRules?: string;
    // ParisCustom (the Versailles tribute): at the end of each round, every owner of this city collects `collect`
    // from each other player while the game is in Step 1; from Step 2 on (the Revolution) every owner PAYS `pay`
    // to each other player. Nobody pays more than they have.
    tribute?: { city: string; collect: number; pay: number };
    // Cities where a player's first house (or second network) must be placed.
    // Used by Japan: only the 6 designated starting cities are valid first builds,
    // and a second disconnected network can only begin in one of these cities.
    startingCities?: string[];
    // Dev-only: when set, the viewer renders an `<image>` backdrop behind the
    // map and logs click positions (in local SVG coords) to the console as
    // ready-to-paste `{ name, region, x, y }` lines. Intended for authoring
    // city coordinates against a photo of the printed board. Set `adjustRatio`
    // to [1,1] and `mapRotation` to 0 while picking so the logged coords are
    // in the same space you'll save them in.
    devBackdrop?: { src: string; width: number; height: number; opacity?: number };
    // Map-specific payout table (cities powered -> Elektro). Defaults to the standard table.
    paymentTable?: number[];
    // A house-price key drawn on the board (map coords), one row per named region.
    // For maps whose slotCosts differ by region.
    houseLegend?: { position: [number, number]; names: Record<string, string> };
}

// Community custom maps: selectable by name, never drawn by 'Random'.
export const customMaps: GameMap[] = [hawaii, switzerland, paris];

export const maps: GameMap[] = [
    america,
    germany,
    brazil,
    spainportugal,
    france,
    indian,
    italy,
    quebec,
    middleeast,
    china,
    benelux,
    russia,
    centraleurope,
    badenwurttemberg,
    northerneurope,
    korea,
    europe,
    northamerica,
    southafrica,
    ukireland,
    australia,
    bremen,
    manhattan,
    japan,
    chile,
];

export const mapsRecharged: GameMap[] = [
    americaRecharged,
    germanyRecharged,
    brazil,
    spainportugal,
    france,
    indian,
    italy,
    quebec,
    middleeast,
    china,
    benelux,
    russia,
    centraleurope,
    badenwurttemberg,
    northerneurope,
    korea,
    europe,
    northamerica,
    southafrica,
    ukireland,
    australia,
    bremen,
    manhattan,
    // china,
    japanRecharged,
    chile,
];
