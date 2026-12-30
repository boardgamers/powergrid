import { AvailableMoves } from './available-moves';
import { LogItem } from './log';
import { GameMap } from './maps';
import { Move } from './move';
import type { AutomationState } from './premoves';

// The default player palette, indexed by player id. Single source of truth: the
// engine and (via factions / the chooseColors draft) the viewer both fall back to
// this when a player has no explicitly chosen color.
export const playerColors = ['limegreen', 'mediumorchid', 'red', 'dodgerblue', 'yellow', 'brown'];

export type MapName =
    | 'USA'
    | 'Germany'
    | 'Brazil'
    | 'Spain & Portugal'
    | 'France'
    | 'Italy'
    | 'Quebec'
    | 'Middle East'
    | 'India'
    | 'China'
    | 'Benelux'
    | 'Russia'
    | 'Central Europe'
    | 'Baden-Württemberg'
    | 'Northern Europe'
    | 'Korea'
    | 'Europe'
    | 'North America'
    | 'South Africa'
    | 'UK & Ireland'
    | 'Japan'
    | 'Australia'
    | 'Bremen'
    | 'Manhattan'
    | 'Chile'
    | 'HawaiiCustom'
    | 'SwitzerlandCustom'
    | 'ParisCustom';
export type Variant = 'original' | 'recharged';
// 'standard' is the base game's deck; deck1 and deck2 are The New Power Plants
// (Set 1) and Set 2. 'shuffled' plays every plant of all three decks together;
// 'shuffledUnique' keeps one random copy of each plant number. See powerPlants.ts.
export type SingleDeck = 'standard' | 'deck1' | 'deck2';
export type PowerPlantDeck = SingleDeck | 'shuffled' | 'shuffledUnique';

export interface GameOptions {
    fastBid?: boolean;
    // The viewer lists the plants put under the deck. Off, players have to remember them, as at a real table.
    showDeckBottom?: boolean;
    // 'Random' picks one of the maps available for the variant at setup; the
    // resolved map name is what gets stored in the game state's options.
    map?: MapName | 'Random';
    variant?: Variant;
    showMoney?: boolean;
    useNewRechargedSetup?: boolean;
    endPlantDiscountAtStep3?: boolean;
    trackTotalSpent?: boolean;
    randomizeMap?: boolean;
    // When set, the regions in play are drafted by the players at the start of
    // the game (each picks in turn) instead of being chosen randomly at setup.
    chooseRegions?: boolean;
    // When set, each player picks their own color (in turn) at the start of the
    // game instead of colors being assigned by seat. Runs before the region draft.
    chooseColors?: boolean;
    // Legacy: the alternate deck (Deck 2), honoured only on the maps in
    // ALTERNATE_DECK_MAPS. Games created with it keep storing it; new games use
    // powerPlantDeck, which wins when both are given.
    alternatePowerPlants?: boolean;
    // The power plant deck. 'random' picks one of the map's available decks at
    // setup; the resolved deck is what gets stored, and only when it isn't the
    // standard one. A deck the map doesn't support falls back to the standard deck.
    powerPlantDeck?: PowerPlantDeck | 'random';
    // Stored by setup on maps whose starting resources differ by variant. Games
    // created before this existed started Recharged with the Original market, so
    // reconstructing one without the flag keeps that (see reconstructionOptions).
    rechargedStartingResources?: boolean;
    // Stored by setup on every game created since this existed (2026-11-04): a game nobody can
    // finish ends (Step 3, no player could ever build again), and the 9999 "impossible" price is
    // never affordable. Older games have none, so they keep playing and replaying as they did.
    stallEnds?: boolean;
    // Stored by setup on 'shuffled' games created since this existed (2026-11-07): the
    // game deals a standard-sized deck at random from all three decks. Older shuffled
    // games have none and play with every plant of all three decks.
    shuffledSample?: boolean;
    // A Step 3 card drawn in Step 1 first begins Step 2 (with its setup), as the
    // rulebooks say. Stored on new games; older games replay without it.
    step2BeforeStep3?: boolean;
    // Whether fusion plants count as ecological (see FUSION_IS_ECOLOGICAL). Stored by
    // setup on the maps in ECOLOGICAL_RULE_MAPS; older games have none and play as
    // wind-only, except that their Québec deck setup protected fusion too.
    fusionEcological?: boolean;
    // Set only by reconstructionOptions, for games without fusionEcological, so their
    // Québec deck is rebuilt the old way. Never stored.
    legacyEcological?: boolean;
    // Central Europe's Wien discount once let garbage cost $0; both rulebooks say
    // never less than $1. Set only when rebuilding a game whose log already shows a
    // $0 garbage buy, so it replays as it was played (see reconstructionOptions).
    wienFreeGarbage?: boolean;
    // Middle East, as the rulebook says (#183): the first Step 3 card goes back under the
    // reshuffled stack at once and a replacement is drawn, Step 2 begins at the start of
    // the next phase, and the second draw starts Step 3 the way every other map does.
    // Stored on new Middle East games; older ones replay the way they were played.
    middleEastStep3Card?: boolean;
    // Bidding goes round in turn order rather than by seat, starting with the player who
    // chose the plant. In a fastBid auction this decides ties and the price the same way.
    turnOrderAuctions?: boolean;
    // Stored by setup on new games: dropped players (after round 1) stay in play and are
    // played immediately by the built-in heuristic AI (`moveAI`) instead of being skipped.
    // Older games have none, so they replay with the legacy skip-dropped behaviour.
    droppedPlayAI?: boolean;
}

export enum ResourceType {
    Coal = 'coal',
    Oil = 'oil',
    Garbage = 'garbage',
    Uranium = 'uranium',
}

export enum PowerPlantType {
    Coal,
    Oil,
    Garbage,
    Uranium,
    Hybrid,
    Wind,
    Nuclear,
    Step3,
    // Alternate deck only: burns any mix of garbage and oil, with one shared
    // storage tank (the garbage/oil counterpart of the coal/oil Hybrid). Appended
    // last so the numeric values of the existing types never change.
    GarbageOilHybrid,
}

export interface PowerPlant {
    number: number;
    type: PowerPlantType;
    cost: number;
    citiesPowered: number;
    storage?: number;
}

export interface CityPosition {
    name: string;
    position: number;
}

export interface PlayerSettings {
    /** Opt in to revealing inability to afford an auction when money is hidden. */
    autoPassBids?: boolean;
    /** Private opt-ins to reveal inability to afford actions in these phases. */
    autoPassResources?: boolean;
    autoPassBuilding?: boolean;
}

export interface Player {
    id: number;
    settings?: PlayerSettings;
    name?: string;
    powerPlants: PowerPlant[];
    coalCapacity: number;
    coalLeft: number;
    oilCapacity: number;
    oilLeft: number;
    garbageCapacity: number;
    garbageLeft: number;
    // SwitzerlandCustom (the cheese cellar): how many of garbageLeft are AGED cheese. An aged cube burns as two.
    // Read it through agedCheese(player), which never exceeds garbageLeft (cubes lost to storage go aged-first).
    agedCheese?: number;
    uraniumCapacity: number;
    uraniumLeft: number;
    hybridCapacity: number;
    // Shared garbage/oil tank of the player's GarbageOilHybrid plants. Only present
    // in games using the alternate power plant deck.
    garbageOilHybridCapacity?: number;
    money: number;
    housesLeft: number;
    cities: CityPosition[];
    powerPlantsNotUsed: number[];
    // ParisCustom (permits): plants bought this round from Step 2 on. They wait for their permit and power
    // nothing until next round. Cleared when the round ends.
    permitPlants?: number[];
    availableMoves: AvailableMoves | null;
    lastMove: Move | null;
    isDropped: boolean;
    bid: number;
    isAI: boolean;
    passed: boolean;
    skipAuction: boolean;
    citiesPowered: number;
    targetCitiesPowered?: number;
    resourcesUsed: ResourceType[];
    totalIncome: number;
    totalSpentCities: number;
    totalSpentConnections: number;
    totalSpentPlants: number;
    totalSpentResources: number;
    ranking?: number;
    usedFreeJump?: boolean;
    // chooseColors: the color this player drafted. When unset, rendering falls
    // back to the default palette entry for this player's id (playerColors[id]).
    color?: string;
    // Total time this player has been on the clock, in milliseconds. A player's
    // clock runs exactly while they are a current player, so during simultaneous
    // phases every waiting player accrues time independently.
    totalTimeUsed: number;
    // Timestamp (ms since epoch) at which this player's clock started, or undefined
    // when it is not running. Time still on this running clock is not yet included
    // in totalTimeUsed — see playerTimeUsed().
    clockStartedAt?: number;
}

export enum Phase {
    ColorSelection = 'Color Selection',
    RegionSelection = 'Region Selection',
    Order = 'Order',
    Auction = 'Auction',
    Resources = 'Resources',
    Building = 'Building',
    Bureaucracy = 'Bureaucracy',
    GameEnd = 'Game End',
}

export interface GameState {
    /** Early-drop cancellation is distinct from a natural GameEnd. */
    cancelled?: true;
    /** Analysis/simulation branches are never eligible for achievements. */
    achievementAnalysis?: true;
    /** Interactive sandbox cash, initialized once; never attached to live games. */
    analysisMoney?: 'hypothetical';
    /** Seats whose sandbox cash starts from known money rather than an assumption. */
    analysisKnownMoney?: number[];
    poweringChoices?: Record<number, import('./choice-revisions').PoweringChoice>;
    revisedPowering?: Record<number, number>;
    pendingMessages?: string[];
    automation?: AutomationState;
    map: GameMap;
    players: Player[];
    playerOrder: number[];
    currentPlayers: number[];
    powerPlantsDeck: PowerPlant[];
    coalSupply: number;
    oilSupply: number;
    garbageSupply: number;
    uraniumSupply: number;
    // South Africa: coal used to power plants returns here instead of coalSupply.
    // Market refills draw from this pool first, then fall back to coalSupply.
    // Players can always buy a coal cube from here for $8 (on top of the normal
    // market). Undefined on non-SA maps.
    coalStorage?: number;
    coalMarket: number;
    oilMarket: number;
    garbageMarket: number;
    uraniumMarket: number;
    // Australia: the separate 12-slot uranium "mine" market. Six price columns
    // ($2–$7), two slots each, indexed 0→$2 … 5→$7. Each entry is the number of
    // uranium tokens (0–2) in that column. Undefined on every other map.
    uraniumMineMarket?: number[];
    coalResupply?: number[][];
    oilResupply?: number[][];
    garbageResupply?: number[][];
    uraniumResupply?: number[][];
    // Korea: parallel North-side markets and resupply tables. The primary
    // `*Market`/`*Resupply` fields above act as the South side. The supply pools
    // (`coalSupply` etc.) are SHARED — used cubes return there and both sides
    // restock from the same pool, with North restocking first.
    // North has no uranium track (nuclear plants are banned on the North side).
    coalMarketNorth?: number;
    oilMarketNorth?: number;
    garbageMarketNorth?: number;
    coalResupplyNorth?: number[][];
    oilResupplyNorth?: number[][];
    garbageResupplyNorth?: number[][];
    // Korea: per-side price arrays. Each side's market has different slot counts
    // per price space, so the price arrays differ. (No uranium on the North side.)
    coalPricesNorth?: number[];
    oilPricesNorth?: number[];
    garbagePricesNorth?: number[];
    coalPrices?: number[];
    oilPrices?: number[];
    garbagePrices?: number[];
    uraniumPrices?: number[];
    actualMarket: PowerPlant[];
    futureMarket: PowerPlant[];
    // Chile: the ecological plants set aside at setup; emptied onto the draw stack when Step 3 begins.
    setAsidePlants?: PowerPlant[];
    chosenPowerPlant: PowerPlant | undefined;
    chosenResource?: ResourceType | undefined; // Used for India map, where only one resource can be bought at a time.
    // Korea: locked to the side a player bought their first resource from this turn.
    // All subsequent buys this turn must be from the same side. Cleared when the player passes.
    chosenSide?: 'north' | 'south';
    currentBid: number | undefined;
    auctioningPlayer: number | undefined;
    step: number;
    phase: Phase;
    // Present only while phase == RegionSelection (chooseRegions option). Tracks
    // how many regions must be drafted and which have been picked so far. Cleared
    // once the draft completes and the map is filtered to the chosen regions.
    // With chooseColors also on, this is populated at setup but stays inactive
    // until the color draft finishes and the phase flips to RegionSelection.
    regionDraft?: { regionsNeeded: number; picked: string[] };
    // Present only while phase == ColorSelection (chooseColors option). `picked`
    // is the colors taken so far, in pick order; its length is also the seating
    // index of the next picker. Cleared once every player has a color.
    colorDraft?: { picked: string[] };
    // Snapshot from the host at setup; replay must not depend on later profile changes.
    setupPlayerColors?: (string | null)[];
    options: GameOptions;
    log: LogItem[];
    hiddenLog: LogItem[];
    seed: string;
    round: number;
    auctionSkips: number;
    citiesToStep2: number;
    citiesToEndGame: number;
    citiesBuiltInCurrentRound?: number; // In India, if the players build too many cities in a single round, a power outage will occur.
    resourceResupply: string[];
    resourceResupplyNorth?: string[]; // Korea: per-step North resupply, parallel to resourceResupply (no uranium).
    paymentTable: number[];
    minimunBid: number;
    plantDiscountActive: boolean;
    /** Server-derived state for the current nomination; never accepted from a move payload. */
    auctionUsedPlantDiscount?: boolean;
    /** Values to restore if every bidder drops before this nomination completes. */
    auctionPreviousPlantDiscountActive?: boolean;
    auctionPreviousCard39Bought?: boolean;
    discountBonusPlayer?: number; // Manhattan: id of the player who bought the discounted plant and may purchase one more this phase.
    pendingMarketRefill?: boolean; // A purchase is owed its replacement plant. Set in endAuction, consumed by whichever path finishes the purchase (#67).
    discardSmallestPlant: boolean; // For Benelux map, there are times when we remove the smallest plant.
    nextCardWeak: boolean;
    cardsLeft: number;
    card39Bought: boolean;
    knownPowerPlantDeck: PowerPlant[];
    knownPowerPlantDeckStep3: PowerPlant[];
    powerPlantDeckAfterStep3: PowerPlant[] | undefined;
    // Spain & Portugal with the shuffled decks: the held-back copies that were dealt,
    // set aside in the open until Step 2 puts them on top of the deck.
    heldPowerPlants?: PowerPlant[];
    // Manhattan market lifecycle (see applyManhattanMarketLifecycle in engine.ts).
    // The "separate pile" of plants set aside from the future market each round —
    // recyclable (reshuffled into a new deck at the first depletion), NOT boxed.
    manhattanRecyclePile?: PowerPlant[];
    // Which deck-depletion stage Manhattan's market is in: 0 = before the first
    // depletion (peel two to the recycle pile each round), 1 = between the first
    // and second depletions (rotate one to the deck bottom each round), 2 = after
    // the second depletion (whole market buyable, box the smallest each round).
    manhattanDepletion?: number;
    // Manhattan: the deck ran dry for the second time mid-round. The whole market opens
    // "starting with the next round", at this round's Bureaucracy; until then the
    // cheapest four stay the only buyable plants. Absent in games from before the rule fix.
    manhattanOpenPending?: boolean;
    // Middle East: the Step 3 card has been drawn once, so Step 2 begins at the start
    // of the next phase (see options.middleEastStep3Card).
    middleEastStep2Next?: boolean;
    // Names of building spaces blocked at setup (Manhattan player-count scaling).
    // Blocked spaces stay in the connection graph — they are transitable (flat-5
    // per space) but can never hold a house. Chosen by GameMap.blockSpaces.
    blockedCities?: string[];
    // ParisCustom (la greve): places on strike THIS round (no new houses; still transitable, owners unaffected),
    // and the strike notice for NEXT round (a strike place's plant number was drawn into the market this round).
    strikes?: string[];
    strikeNotice?: string[];
    /**
     * Tentative-turn marker. `true` (or `undefined`, for robustness with states saved
     * before this flag existed) when the state is committed: the last mover can no
     * longer undo and the state can be persisted. `false` while a player's turn is
     * still in progress — mid-turn moves are undone by the viewer replaying a
     * shortened turn buffer from the last committed state, never by an engine move.
     */
    newTurn?: boolean;
}

// Australia: the uranium power plants are replaced by "uranium mines". They are
// bought in the normal auctions but do not power cities and do not count toward
// the 3-power-plant hand limit (they DO still count for player order). On
// Australia every remaining uranium-type plant is a mine (plant 17 is removed at
// deck setup), so the type check alone identifies them.
export function isUraniumMine(G: GameState, plant: PowerPlant): boolean {
    return G.map.name === 'Australia' && plant.type === PowerPlantType.Uranium;
}

// ParisCustom (permits): a plant bought from Step 2 on waits for its permit and powers nothing until next round.
export function awaitsPermit(player: Player, plant: PowerPlant): boolean {
    return !!player.permitPlants?.includes(plant.number);
}

// Total time a player has spent on the clock, in milliseconds, including the clock
// that is currently running (if any). `now` is the wall-clock time to measure a
// running clock against — pass Date.now() for a live display. Without it, only
// time already banked into totalTimeUsed is returned.
export function playerTimeUsed(player: Player, now?: number): number {
    const running =
        player.clockStartedAt != undefined && now != undefined ? Math.max(0, now - player.clockStartedAt) : 0;
    return (player.totalTimeUsed ?? 0) + running;
}

// Number of a player's plants that count toward the 3-plant hand limit — i.e.
// excluding Australia's uranium mines. On every other map this equals
// powerPlants.length.
export function countHeldPowerPlants(G: GameState, player: Player): number {
    return player.powerPlants.filter((pp) => !isUraniumMine(G, pp)).length;
}

// Australia uranium "mine" market. Six price columns ($2–$7), two slots each.
// The board starts full ([2,2,2,2,2,2]); selling PLACES tokens on the highest
// empty slots, the resource refill REMOVES them from the cheapest filled slots.
export const URANIUM_MINE_PRICES = [2, 3, 4, 5, 6, 7];

// Index of the highest-priced column that still has an empty slot, or -1 if the
// market is completely full.
function highestEmptyUraniumSlot(market: number[]): number {
    for (let i = market.length - 1; i >= 0; i--) {
        if (market[i] < 2) {
            return i;
        }
    }
    return -1;
}

// Sell one player's uranium-mine output during Bureaucracy. The player earns the
// highest available (empty-slot) price times the total cities their mines could
// power — using each mine card's PRINTED power number, not the player's actual
// built network — then places one token per mine on the highest empty slots
// (top-down). Returns income/price/mine-count/cities for logging. No-op (income 0)
// when the player holds no mines or the market is already full. The
// `uraniumMineMarket` guard restricts this to Australia — undefined on other maps.
export function sellUraniumMine(
    G: GameState,
    player: Player
): { income: number; price: number; mines: number; cities: number } {
    if (!G.uraniumMineMarket) {
        return { income: 0, price: 0, mines: 0, cities: 0 };
    }
    const mines = player.powerPlants.filter((pp) => isUraniumMine(G, pp));
    if (mines.length === 0) {
        return { income: 0, price: 0, mines: 0, cities: 0 };
    }
    const totalCities = mines.reduce((sum, mine) => sum + mine.citiesPowered, 0);
    const slot = highestEmptyUraniumSlot(G.uraniumMineMarket);
    if (slot < 0) {
        // Market full — no empty slot to sell into this round.
        return { income: 0, price: 0, mines: mines.length, cities: totalCities };
    }
    const price = URANIUM_MINE_PRICES[slot];
    const income = price * totalCities;
    player.money += income;
    if (G.options.trackTotalSpent) {
        player.totalIncome += income;
    }
    // Place one token per mine on the highest empty slots, filling top-down.
    for (let placed = 0; placed < mines.length; placed++) {
        const target = highestEmptyUraniumSlot(G.uraniumMineMarket);
        if (target < 0) {
            break;
        }
        G.uraniumMineMarket[target]++;
    }
    return { income, price, mines: mines.length, cities: totalCities };
}

// The resource refill REMOVES `count` uranium tokens from the cheapest filled
// slots first. Returns the number actually removed (capped by tokens present).
export function resupplyUraniumMine(G: GameState, count: number): number {
    if (!G.uraniumMineMarket) {
        return 0;
    }
    let removed = 0;
    for (let k = 0; k < count; k++) {
        let idx = -1;
        for (let i = 0; i < G.uraniumMineMarket.length; i++) {
            if (G.uraniumMineMarket[i] > 0) {
                idx = i;
                break;
            }
        }
        if (idx < 0) {
            break;
        }
        G.uraniumMineMarket[idx]--;
        removed++;
    }
    return removed;
}
