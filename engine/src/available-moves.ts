import { range } from 'lodash';
import { minimumPlantBid } from './auction-pricing';
import {
    countHeldPowerPlants,
    GameState,
    isUraniumMine,
    Phase,
    Player,
    playerColors,
    PowerPlant,
    PowerPlantType,
    ResourceType,
} from './gamestate';
import { GameMap } from './maps';
import { MoveName } from './move';
import prices from './prices';
import { minBy } from './utils';

/** SwitzerlandCustom: garbage is cheese, and cheese kept in a plant that rests through Bureaucracy ages. */
export function hasCheeseCellar(G: GameState): boolean {
    return G.map.name === 'SwitzerlandCustom';
}

/** The player's aged cheese, never more than the cubes they hold. */
export function agedCheese(player: Player): number {
    return Math.min(player.agedCheese ?? 0, player.garbageLeft);
}

/**
 * The thriftiest way to burn `need` cheese from `fresh` fresh cubes and `aged` aged ones (each worth two):
 * the least value wasted, then the fewest cubes. Undefined when there is not enough.
 */
export function cheeseMix(need: number, fresh: number, aged: number): { aged: number; fresh: number } | undefined {
    let best: { aged: number; fresh: number; waste: number } | undefined;
    for (let a = 0; a <= aged; a++) {
        const f = Math.max(0, need - 2 * a);
        if (f > fresh) continue;
        const waste = 2 * a + f - need;
        if (!best || waste < best.waste || (waste == best.waste && a + f < best.aged + best.fresh))
            best = { aged: a, fresh: f, waste };
        if (2 * a >= need) break;
    }
    return best && { aged: best.aged, fresh: best.fresh };
}

/**
 * SwitzerlandCustom, when a player finishes Bureaucracy: fresh cheese in their cheese plants that rested (did not
 * fire this round) ages. Aged cubes are counted in the plants that fired first, so a resting plant ripens only the
 * room it has left. Returns how many cubes aged.
 */
export function ripenCheese(G: GameState, player: Player): number {
    if (!hasCheeseCellar(G)) return 0;
    const cheesePlants = player.powerPlants.filter((pp) => pp.type == PowerPlantType.Garbage);
    const room = (pps: PowerPlant[]) => pps.reduce((t, pp) => t + 2 * pp.cost, 0);
    const restedRoom = room(cheesePlants.filter((pp) => player.powerPlantsNotUsed.includes(pp.number)));
    if (!restedRoom) return 0;
    const aged = agedCheese(player);
    const agedInRested = Math.max(0, aged - (room(cheesePlants) - restedRoom));
    const ripe = Math.min(player.garbageLeft - aged, restedRoom - agedInRested);
    if (ripe > 0) player.agedCheese = aged + ripe;
    return Math.max(0, ripe);
}

/** SwitzerlandCustom: the plants the Alpine +1 applies to — the green (ecological) plants only, never fusion. */
export function alpineEligible(pp: PowerPlant): boolean {
    return pp.type == PowerPlantType.Wind;
}

/** SwitzerlandCustom: the Alpine cities the player owns. */
export function alpineCitiesOwned(G: GameState, player: Player): number {
    const alpine = new Set(G.map.cities.filter((c) => c.alpine).map((c) => c.name));
    return alpine.size ? player.cities.filter((c) => alpine.has(c.name)).length : 0;
}

/**
 * SwitzerlandCustom, Bureaucracy: how many more ecological plants still get the Alpine +1 this round.
 * Each ecological plant fired powers one more city, up to the number of Alpine cities owned.
 */
export function alpineBonusLeft(G: GameState, player: Player): number {
    const owned = alpineCitiesOwned(G, player);
    if (!owned) return 0;
    const fired = player.powerPlants.filter(
        (pp) => alpineEligible(pp) && !player.powerPlantsNotUsed.includes(pp.number)
    ).length;
    return Math.max(0, owned - fired);
}

// Central Europe: a player whose network includes Wien buys garbage $1 cheaper, but
// never for less than $1 ("his cost per piece may not be 0" — Original and Recharged).
export function garbagePrice(G: GameState, player: Player, printedPrice: number): number {
    if (G.map.name != 'Central Europe' || !player.cities.some((c) => c.name == 'Wien')) {
        return printedPrice;
    }

    return G.options.wienFreeGarbage ? printedPrice - 1 : Math.max(1, printedPrice - 1);
}

export interface AvailableMoves {
    [MoveName.ReopenPowering]?: number[];
    [MoveName.ChoosePowerPlant]?: number[];
    [MoveName.Bid]?: number[];
    [MoveName.DiscardPowerPlant]?: number[];
    [MoveName.DiscardResources]?: ResourceType[];
    [MoveName.BuyResource]?: {
        resource: ResourceType;
        price: number;
        // Korea: which side's market this buy option draws from.
        // Omitted on all other maps.
        side?: 'north' | 'south';
        // South Africa: $8 flat buy from the coal storage pool below the market.
        // Distinct from the regular market buy (which can also be offered alongside).
        fromStorage?: boolean;
    }[];
    [MoveName.Build]?: { name: string; price: number; freeJump?: boolean }[];
    [MoveName.UsePowerPlant]?: {
        powerPlant: number;
        resourcesSpent: ResourceType[];
        citiesPowered: number;
        agedSpent?: number;
    }[];
    [MoveName.ChooseRegion]?: string[];
    [MoveName.ChooseColor]?: string[];
    [MoveName.Pass]?: boolean[];
}

/**
 * Chile, while it has two markets (before Step 3): the market a player with cities must buy from, the one of the
 * grid their cities are in. The grid belongs to each city, not to its region. Undefined on every other map, and for a
 * player with no cities, who chooses a market for the turn as on Korea. Before Step 3 only the gates join the grids,
 * so a player's cities are all in one grid.
 */
export function marketSideOf(G: GameState, player: Player): 'north' | 'south' | undefined {
    if (G.map.name != 'Chile' || G.coalResupplyNorth === undefined || player.cities.length == 0) return undefined;
    const inNorth = player.cities.some((pc) => G.map.cities.find((c) => c.name == pc.name)?.grid == 'North');
    return inNorth ? 'north' : 'south';
}

/**
 * Which of coal and oil the player is holding more of than they can store.
 *
 * A hybrid plant's capacity is a shared tank, so an overflow of one resource eats into
 * the other's headroom — but only when the player actually owns a hybrid plant. This
 * file used to compute that overflow unguarded while the two discard handlers in
 * engine.ts guarded it, so a player with no hybrid plant who was over on coal got
 * offered an *oil* discard — oil they might not hold at all, which the handler then
 * decremented past zero. Both sides read this now, so the moves offered and the moves
 * executed cannot disagree.
 */
export function coalOilOverCapacity(player: Player): ResourceType[] {
    const over: ResourceType[] = [];

    // `> 0` because an oversubscribed shared tank fails BOTH tests: a player drowning in
    // oil trips the coal test too, and used to be offered a coal discard while holding
    // no coal — the handler then decremented it to -1. You can only discard what you
    // hold, and whichever resource actually caused the overflow is still offered.
    const oilOverflow = player.hybridCapacity > 0 ? Math.max(0, player.oilLeft - player.oilCapacity) : 0;
    if (player.coalLeft > 0 && player.coalCapacity + player.hybridCapacity < player.coalLeft + oilOverflow) {
        over.push(ResourceType.Coal);
    }

    const coalOverflow = player.hybridCapacity > 0 ? Math.max(0, player.coalLeft - player.coalCapacity) : 0;
    if (player.oilLeft > 0 && player.oilCapacity + player.hybridCapacity < player.oilLeft + coalOverflow) {
        over.push(ResourceType.Oil);
    }

    return over;
}

/**
 * Whether the player owns a garbage/oil hybrid plant (alternate deck only). Every
 * storage check below is only used when this is true, so games without such a plant
 * keep the exact coal/oil logic above.
 */
export function hasGarbageOilHybrid(player: Player): boolean {
    return (player.garbageOilHybridCapacity ?? 0) > 0;
}

/**
 * Whether the player can store these amounts of coal, oil and garbage. Each
 * resource fills its own plants first; overflow coal can only go into the coal/oil
 * hybrid tank, overflow garbage only into the garbage/oil hybrid tank, and overflow
 * oil into whatever room is left in either hybrid tank.
 */
export function canStoreFuel(player: Player, coal: number, oil: number, garbage: number): boolean {
    const coalOilTank = player.hybridCapacity;
    const garbageOilTank = player.garbageOilHybridCapacity ?? 0;
    const coalOverflow = Math.max(0, coal - player.coalCapacity);
    const oilOverflow = Math.max(0, oil - player.oilCapacity);
    const garbageOverflow = Math.max(0, garbage - player.garbageCapacity);

    return (
        coalOverflow <= coalOilTank &&
        garbageOverflow <= garbageOilTank &&
        oilOverflow <= coalOilTank - coalOverflow + garbageOilTank - garbageOverflow
    );
}

/** Whether the player has room for one more cube of this resource. */
export function canStoreOneMore(player: Player, resource: ResourceType): boolean {
    return canStoreFuel(
        player,
        player.coalLeft + (resource == ResourceType.Coal ? 1 : 0),
        player.oilLeft + (resource == ResourceType.Oil ? 1 : 0),
        player.garbageLeft + (resource == ResourceType.Garbage ? 1 : 0)
    );
}

/**
 * Garbage/oil hybrid counterpart of coalOilOverCapacity: when the player's coal, oil
 * and garbage don't fit, the resources partly held in a hybrid tank. Discarding one
 * of those frees room; a resource that fits in its own plants is never offered.
 */
export function fuelOverCapacity(player: Player): ResourceType[] {
    if (canStoreFuel(player, player.coalLeft, player.oilLeft, player.garbageLeft)) {
        return [];
    }

    const over: ResourceType[] = [];
    if (player.coalLeft > player.coalCapacity) {
        over.push(ResourceType.Coal);
    }
    if (player.oilLeft > player.oilCapacity) {
        over.push(ResourceType.Oil);
    }
    if (player.garbageLeft > player.garbageCapacity) {
        over.push(ResourceType.Garbage);
    }

    return over;
}

/** The most of `resource` the player can keep, holding the other fuels as they are. */
export function maxStorable(player: Player, resource: ResourceType): number {
    const held = { coal: player.coalLeft, oil: player.oilLeft, garbage: player.garbageLeft };
    let amount = held[resource];
    while (amount > 0) {
        const fuel = { ...held, [resource]: amount };
        if (canStoreFuel(player, fuel.coal, fuel.oil, fuel.garbage)) {
            break;
        }
        amount--;
    }

    return amount;
}

export function availableMoves(G: GameState, player: Player): AvailableMoves {
    const moves = {};
    if (G.cancelled) return moves;

    switch (G.phase) {
        case Phase.Auction: {
            if (countHeldPowerPlants(G, player) > 4 || (G.players.length > 2 && countHeldPowerPlants(G, player) > 3)) {
                // Candidates exclude the just-bought plant (last) and Australia's
                // mines (discarding a mine wouldn't lower the counted plants, so it
                // could never resolve the over-limit condition).
                moves[MoveName.DiscardPowerPlant] = player.powerPlants
                    .filter((pp, i) => i != player.powerPlants.length - 1 && !isUraniumMine(G, pp))
                    .map((pp) => pp.number);
            } else {
                const toDiscard: ResourceType[] = hasGarbageOilHybrid(player)
                    ? fuelOverCapacity(player)
                    : coalOilOverCapacity(player);

                if (!hasGarbageOilHybrid(player) && player.garbageCapacity < player.garbageLeft) {
                    toDiscard.push(ResourceType.Garbage);
                }

                if (player.uraniumCapacity < player.uraniumLeft) {
                    toDiscard.push(ResourceType.Uranium);
                }

                if (toDiscard.length > 0) {
                    moves[MoveName.DiscardResources] = toDiscard;
                } else {
                    if (G.chosenPowerPlant == undefined) {
                        let canBid = G.actualMarket.filter((p) => player.money >= minimumPlantBid(G, p));

                        // No nuclear plants for Portugal
                        if (G.map.name == 'Spain & Portugal') {
                            const playerCities = player.cities.map(
                                (c) => G.map.cities.find((c_) => c_.name == c.name)!
                            );
                            if (playerCities.every((c) => c.region == 'yellow')) {
                                canBid = canBid.filter((p) => p.type != PowerPlantType.Uranium);
                            }
                        }

                        // Nuclear plants for Central Europe are only allowed for players with cities in:
                        // Czechia (green), Slovakia (brown), Hungary (purple)
                        if (G.map.name == 'Central Europe') {
                            const validCities = player.cities
                                .map((c) => G.map.cities.find((c_) => c_.name == c.name)!)
                                .filter((c) => c.region == 'green' || c.region == 'brown' || c.region == 'purple');

                            if (validCities.length == 0) {
                                canBid = canBid.filter((p) => p.type != PowerPlantType.Uranium);
                            }
                        }

                        // No nuclear plants for Republic of Ireland (Green region) on UK&I.
                        // The restriction lifts as soon as the player has any non-Green city
                        // (Scotland/Wales/England/Northern Ireland = Brown/Yellow/Red/Pink/Orange).
                        if (G.map.name == 'UK & Ireland') {
                            const playerCities = player.cities.map(
                                (c) => G.map.cities.find((c_) => c_.name == c.name)!
                            );
                            if (playerCities.every((c) => c.region == 'green')) {
                                canBid = canBid.filter((p) => p.type != PowerPlantType.Uranium);
                            }
                        }

                        // Nuclear plants for Northern Europe are only allowed for players with
                        // cities in Sweden (purple/yellow), Finland (brown), or the Baltic
                        // States (pink). Players with cities only in Norway (red) or Denmark
                        // (orange) — and players in round 1 with no cities yet — may not bid.
                        if (G.map.name == 'Northern Europe') {
                            const validCities = player.cities
                                .map((c) => G.map.cities.find((c_) => c_.name == c.name)!)
                                .filter(
                                    (c) =>
                                        c.region == 'purple' ||
                                        c.region == 'yellow' ||
                                        c.region == 'brown' ||
                                        c.region == 'pink'
                                );

                            if (validCities.length == 0) {
                                canBid = canBid.filter((p) => p.type != PowerPlantType.Uranium);
                            }
                        }

                        if (canBid.length > 0) {
                            moves[MoveName.ChoosePowerPlant] = canBid.map((p) => p.number);
                        }

                        // Round 1 forces every player to buy a plant — except a
                        // Manhattan discount-bonus buyer, who may decline their extra
                        // purchase (and must be able to, e.g. when nothing is affordable).
                        if (G.round > 1 || G.discountBonusPlayer == player.id) {
                            moves[MoveName.Pass] = [true];
                        }
                    } else {
                        if (G.options.fastBid) {
                            if (G.minimunBid <= player.money) {
                                moves[MoveName.Bid] = range(G.minimunBid, player.money + 1);
                            }
                        } else {
                            if (G.currentBid) {
                                if (G.currentBid < player.money) {
                                    moves[MoveName.Bid] = range(G.currentBid + 1, player.money + 1);
                                }
                            } else {
                                moves[MoveName.Bid] = range(G.minimunBid, player.money + 1);
                            }
                        }

                        // No nuclear plants for Portugal
                        if (G.map.name == 'Spain & Portugal') {
                            const playerCities = player.cities.map(
                                (c) => G.map.cities.find((c_) => c_.name == c.name)!
                            );
                            if (
                                playerCities.every((c) => c.region == 'yellow') &&
                                G.chosenPowerPlant.type == PowerPlantType.Uranium
                            ) {
                                moves[MoveName.Bid] = undefined;
                            }
                        }

                        // Nuclear plants for Central Europe are only allowed for players with cities in:
                        // Czechia (green), Slovakia (brown), Hungary (purple)
                        if (G.map.name == 'Central Europe') {
                            const validCities = player.cities
                                .map((c) => G.map.cities.find((c_) => c_.name == c.name)!)
                                .filter((c) => c.region == 'green' || c.region == 'brown' || c.region == 'purple');

                            if (validCities.length == 0 && G.chosenPowerPlant.type == PowerPlantType.Uranium) {
                                moves[MoveName.Bid] = undefined;
                            }
                        }

                        // No nuclear plants for Republic of Ireland (Green region) on UK&I.
                        if (G.map.name == 'UK & Ireland') {
                            const playerCities = player.cities.map(
                                (c) => G.map.cities.find((c_) => c_.name == c.name)!
                            );
                            if (
                                playerCities.every((c) => c.region == 'green') &&
                                G.chosenPowerPlant.type == PowerPlantType.Uranium
                            ) {
                                moves[MoveName.Bid] = undefined;
                            }
                        }

                        // Northern Europe nuclear restriction — mirror of the ChoosePowerPlant
                        // filter above, applied to active-auction bids.
                        if (G.map.name == 'Northern Europe') {
                            const validCities = player.cities
                                .map((c) => G.map.cities.find((c_) => c_.name == c.name)!)
                                .filter(
                                    (c) =>
                                        c.region == 'purple' ||
                                        c.region == 'yellow' ||
                                        c.region == 'brown' ||
                                        c.region == 'pink'
                                );

                            if (validCities.length == 0 && G.chosenPowerPlant.type == PowerPlantType.Uranium) {
                                moves[MoveName.Bid] = undefined;
                            }
                        }

                        if (G.options.fastBid) {
                            if (player.id != G.auctioningPlayer) {
                                moves[MoveName.Pass] = [true];
                            }
                        } else {
                            if (G.currentBid != null) {
                                moves[MoveName.Pass] = [true];
                            }
                        }
                    }
                }
            }

            break;
        }

        case Phase.Resources: {
            if (G.map.name == 'India' && G.chosenResource !== undefined) {
                moves[MoveName.Pass] = [true];
                break;
            }

            const toBuy: { resource: ResourceType; side?: 'north' | 'south'; fromStorage?: boolean }[] = [];
            let maxPriceAvailable: number;
            if (G.map.maxPriceAvailable) {
                maxPriceAvailable = G.map.maxPriceAvailable[G.step - 1];
            } else {
                maxPriceAvailable = 16;
            }

            // Korea: each side is offered separately, tagged with the side. The
            // player's chosenSide locks them to one side once they make a buy.
            const isKorea = G.coalResupplyNorth !== undefined;
            // Chile (until Step 3, while it has two markets): a player with cities buys only from their grid's market.
            const side = (isKorea && marketSideOf(G, player)) || G.chosenSide;
            const allowSouth = !isKorea || side !== 'north';
            const allowNorth = isKorea && side !== 'south';

            // Room for one more cube. A garbage/oil hybrid shares oil with a second
            // tank, so its owner goes through the general check; everyone else keeps
            // the original coal/oil test.
            const garbageOilHybrid = hasGarbageOilHybrid(player);
            const coalRoom = (hybridCapacityUsed: number) =>
                garbageOilHybrid
                    ? canStoreOneMore(player, ResourceType.Coal)
                    : player.coalCapacity + player.hybridCapacity > hybridCapacityUsed + player.coalLeft;
            const oilRoom = (hybridCapacityUsed: number) =>
                garbageOilHybrid
                    ? canStoreOneMore(player, ResourceType.Oil)
                    : player.oilCapacity + player.hybridCapacity > hybridCapacityUsed + player.oilLeft;
            const garbageRoom = () =>
                garbageOilHybrid
                    ? canStoreOneMore(player, ResourceType.Garbage)
                    : player.garbageCapacity > player.garbageLeft;

            if (allowSouth && G.coalMarket > 0) {
                const hybridCapacityUsed =
                    player.hybridCapacity > 0 ? Math.max(0, player.oilLeft - player.oilCapacity) : 0;
                const coalPrices = G.coalPrices ?? prices[ResourceType.Coal];
                const price = coalPrices[coalPrices.length - G.coalMarket];

                if (player.money >= price && coalRoom(hybridCapacityUsed) && price <= maxPriceAvailable) {
                    toBuy.push(
                        isKorea ? { resource: ResourceType.Coal, side: 'south' } : { resource: ResourceType.Coal }
                    );
                }
            } else if (allowSouth) {
                if (G.options.variant == 'recharged' && G.map.name == 'USA' && G.coalSupply > 0) {
                    const hybridCapacityUsed =
                        player.hybridCapacity > 0 ? Math.max(0, player.oilLeft - player.oilCapacity) : 0;
                    if (player.money >= 8 && coalRoom(hybridCapacityUsed)) {
                        toBuy.push({ resource: ResourceType.Coal });
                    }
                }
            }

            // South Africa: $8 flat coal from the storage pool below the market.
            // Only on offer while the market has no coal going cheaper — you cannot
            // reach past a $4 cube on the track to pay $8 for a stored one (Mike's
            // ruling, 2026-08-24). The printed track tops out at $8, so in practice
            // storage opens once the market reaches its last price band or empties.
            // This mirrors USA recharged's $8-from-supply, which was already gated on
            // the market being bare.
            if (allowSouth && G.coalStorage !== undefined && G.coalStorage > 0) {
                const hybridCapacityUsed =
                    player.hybridCapacity > 0 ? Math.max(0, player.oilLeft - player.oilCapacity) : 0;
                const coalPrices = G.coalPrices ?? prices[ResourceType.Coal];
                const marketPrice =
                    G.coalMarket > 0 ? coalPrices[coalPrices.length - G.coalMarket] : Number.POSITIVE_INFINITY;
                if (player.money >= 8 && coalRoom(hybridCapacityUsed) && 8 <= maxPriceAvailable && marketPrice >= 8) {
                    toBuy.push({ resource: ResourceType.Coal, fromStorage: true });
                }
            }

            if (allowNorth && G.coalMarketNorth! > 0) {
                const hybridCapacityUsed =
                    player.hybridCapacity > 0 ? Math.max(0, player.oilLeft - player.oilCapacity) : 0;
                const coalPrices = G.coalPricesNorth!;
                const price = coalPrices[coalPrices.length - G.coalMarketNorth!];

                if (player.money >= price && coalRoom(hybridCapacityUsed) && price <= maxPriceAvailable) {
                    toBuy.push({ resource: ResourceType.Coal, side: 'north' });
                }
            }

            if (allowSouth && G.oilMarket > 0) {
                const hybridCapacityUsed =
                    player.hybridCapacity > 0 ? Math.max(0, player.coalLeft - player.coalCapacity) : 0;
                const oilPrices = G.oilPrices ?? prices[ResourceType.Oil];
                const price = oilPrices[oilPrices.length - G.oilMarket];

                if (player.money >= price && oilRoom(hybridCapacityUsed) && price <= maxPriceAvailable) {
                    toBuy.push(
                        isKorea ? { resource: ResourceType.Oil, side: 'south' } : { resource: ResourceType.Oil }
                    );
                }
            }

            if (allowNorth && G.oilMarketNorth! > 0) {
                const hybridCapacityUsed =
                    player.hybridCapacity > 0 ? Math.max(0, player.coalLeft - player.coalCapacity) : 0;
                const oilPrices = G.oilPricesNorth!;
                const price = oilPrices[oilPrices.length - G.oilMarketNorth!];

                if (player.money >= price && oilRoom(hybridCapacityUsed) && price <= maxPriceAvailable) {
                    toBuy.push({ resource: ResourceType.Oil, side: 'north' });
                }
            }

            // Middle East: no garbage in Step 1. Only Deck 2's garbage/oil hybrids could
            // burn it then, since garbage plants leave the Step 1 market.
            const garbageClosed = G.map.name == 'Middle East' && G.step == 1;
            if (allowSouth && G.garbageMarket > 0 && !garbageClosed) {
                const garbagePrices = G.garbagePrices ?? prices[ResourceType.Garbage];
                const price = garbagePrice(G, player, garbagePrices[garbagePrices.length - G.garbageMarket]);

                if (player.money >= price && garbageRoom() && price <= maxPriceAvailable) {
                    toBuy.push(
                        isKorea ? { resource: ResourceType.Garbage, side: 'south' } : { resource: ResourceType.Garbage }
                    );
                }
            }

            if (allowNorth && G.garbageMarketNorth! > 0) {
                const garbagePrices = G.garbagePricesNorth!;
                const price = garbagePrices[garbagePrices.length - G.garbageMarketNorth!];

                if (player.money >= price && garbageRoom() && price <= maxPriceAvailable) {
                    toBuy.push({ resource: ResourceType.Garbage, side: 'north' });
                }
            }

            // Uranium is South only (or non-Korea maps).
            if (allowSouth && G.uraniumMarket > 0) {
                const uraniumPrices = G.uraniumPrices ?? prices[ResourceType.Uranium];
                const price = uraniumPrices[uraniumPrices.length - G.uraniumMarket];
                if (
                    player.money >= price &&
                    player.uraniumCapacity > player.uraniumLeft &&
                    price <= maxPriceAvailable
                ) {
                    toBuy.push(
                        isKorea ? { resource: ResourceType.Uranium, side: 'south' } : { resource: ResourceType.Uranium }
                    );
                }
            }

            if (toBuy.length > 0) {
                moves[MoveName.BuyResource] = toBuy;
            }

            moves[MoveName.Pass] = [true];

            break;
        }

        case Phase.Building: {
            // 9999 marks a city that can never be built in; before stallEnds a player who saved
            // that much in a stuck game could build there anyway (across the sea, into a full city).
            const toBuild = buildOptions(G, player).filter(
                (c) => c.price <= player.money && (!G.options.stallEnds || c.price < 9999)
            );

            if (toBuild.length > 0) {
                moves[MoveName.Build] = toBuild;
            }

            moves[MoveName.Pass] = [true];

            break;
        }

        case Phase.Bureaucracy: {
            const toUse: {
                powerPlant: number;
                resourcesSpent: ResourceType[];
                citiesPowered: number;
                agedSpent?: number;
            }[] = [];

            player.powerPlants.forEach((powerPlant) => {
                // Australia: uranium mines never power cities. They produce uranium
                // for the separate uranium market during Bureaucracy (session 3), so
                // they are never offered as a city-powering option here.
                if (isUraniumMine(G, powerPlant)) {
                    return;
                }
                if (player.powerPlantsNotUsed.includes(powerPlant.number)) {
                    switch (powerPlant.type) {
                        case PowerPlantType.Coal: {
                            if (player.coalLeft >= powerPlant.cost) {
                                toUse.push({
                                    powerPlant: powerPlant.number,
                                    resourcesSpent: new Array(powerPlant.cost).fill(ResourceType.Coal),
                                    citiesPowered: powerPlant.citiesPowered,
                                });
                            }

                            break;
                        }

                        case PowerPlantType.Oil: {
                            if (player.oilLeft >= powerPlant.cost) {
                                toUse.push({
                                    powerPlant: powerPlant.number,
                                    resourcesSpent: new Array(powerPlant.cost).fill(ResourceType.Oil),
                                    citiesPowered: powerPlant.citiesPowered,
                                });
                            }

                            break;
                        }

                        case PowerPlantType.Garbage: {
                            if (hasCheeseCellar(G)) {
                                // SwitzerlandCustom: the engine picks the thriftiest mix of aged and fresh cheese.
                                const aged = agedCheese(player);
                                const mix = cheeseMix(powerPlant.cost, player.garbageLeft - aged, aged);
                                if (mix) {
                                    toUse.push({
                                        powerPlant: powerPlant.number,
                                        resourcesSpent: new Array(mix.aged + mix.fresh).fill(ResourceType.Garbage),
                                        citiesPowered: powerPlant.citiesPowered,
                                        ...(mix.aged ? { agedSpent: mix.aged } : {}),
                                    });
                                }
                                break;
                            }
                            if (player.garbageLeft >= powerPlant.cost) {
                                toUse.push({
                                    powerPlant: powerPlant.number,
                                    resourcesSpent: new Array(powerPlant.cost).fill(ResourceType.Garbage),
                                    citiesPowered: powerPlant.citiesPowered,
                                });
                            }

                            break;
                        }

                        case PowerPlantType.Uranium: {
                            if (player.uraniumLeft >= powerPlant.cost) {
                                toUse.push({
                                    powerPlant: powerPlant.number,
                                    resourcesSpent: new Array(powerPlant.cost).fill(ResourceType.Uranium),
                                    citiesPowered: powerPlant.citiesPowered,
                                });
                            }

                            break;
                        }

                        case PowerPlantType.Wind:
                        case PowerPlantType.Nuclear:
                            toUse.push({
                                powerPlant: powerPlant.number,
                                resourcesSpent: [],
                                citiesPowered:
                                    powerPlant.citiesPowered +
                                    (alpineEligible(powerPlant) && alpineBonusLeft(G, player) > 0 ? 1 : 0),
                            });

                            break;

                        case PowerPlantType.Hybrid: {
                            if (player.coalLeft + player.oilLeft >= powerPlant.cost) {
                                let resourcesSpentArr: ResourceType[][];
                                if (powerPlant.cost == 1) {
                                    resourcesSpentArr = [[ResourceType.Coal], [ResourceType.Oil]];
                                } else if (powerPlant.cost == 2) {
                                    resourcesSpentArr = [
                                        [ResourceType.Coal, ResourceType.Coal],
                                        [ResourceType.Coal, ResourceType.Oil],
                                        [ResourceType.Oil, ResourceType.Oil],
                                    ];
                                } else {
                                    resourcesSpentArr = [
                                        [ResourceType.Coal, ResourceType.Coal, ResourceType.Coal],
                                        [ResourceType.Coal, ResourceType.Coal, ResourceType.Oil],
                                        [ResourceType.Coal, ResourceType.Oil, ResourceType.Oil],
                                        [ResourceType.Oil, ResourceType.Oil, ResourceType.Oil],
                                    ];
                                }

                                resourcesSpentArr.forEach((resourcesSpent) => {
                                    if (
                                        resourcesSpent.filter((r) => r == ResourceType.Coal).length <=
                                            player.coalLeft &&
                                        resourcesSpent.filter((r) => r == ResourceType.Oil).length <= player.oilLeft
                                    ) {
                                        toUse.push({
                                            powerPlant: powerPlant.number,
                                            resourcesSpent: resourcesSpent,
                                            citiesPowered: powerPlant.citiesPowered,
                                        });
                                    }
                                });
                            }

                            break;
                        }

                        case PowerPlantType.GarbageOilHybrid: {
                            // Every garbage/oil split the player can afford, garbage first
                            // (the viewer sorts the chosen resources the same way).
                            for (let garbage = powerPlant.cost; garbage >= 0; garbage--) {
                                const oil = powerPlant.cost - garbage;
                                if (garbage <= player.garbageLeft && oil <= player.oilLeft) {
                                    toUse.push({
                                        powerPlant: powerPlant.number,
                                        resourcesSpent: new Array<ResourceType>(garbage)
                                            .fill(ResourceType.Garbage)
                                            .concat(new Array<ResourceType>(oil).fill(ResourceType.Oil)),
                                        citiesPowered: powerPlant.citiesPowered,
                                    });
                                }
                            }

                            break;
                        }
                    }
                }
            });

            if (toUse.length > 0) {
                moves[MoveName.UsePowerPlant] = toUse;
            }

            // For India map, players must power as many cities as possible — but "as
            // many as possible" is already satisfied once there is nothing left that
            // CAN be fired. Without that last clause a player who runs out of fuel
            // short of their target is offered no move at all: not a plant, not Pass.
            // Bureaucracy is simultaneous, so the whole table then waits on a seat with
            // nothing to click. Bots never hit it (isAI is an escape here), which is
            // why it only ever bites humans.
            if (
                G.map.name != 'India' ||
                player.citiesPowered >= player.targetCitiesPowered! ||
                player.isAI ||
                toUse.length === 0
            ) {
                moves[MoveName.Pass] = [true];
            }
            break;
        }

        case Phase.RegionSelection: {
            // Drafting in-play regions (chooseRegions option). G.map still holds the
            // full, unfiltered map, so its cities/connections describe every region.
            const picked = G.regionDraft?.picked ?? [];
            const graph = computeRegionGraph(G.map);
            moves[MoveName.ChooseRegion] = graph.regions.filter((region) =>
                regionPickable(G.map.name, graph, picked, region)
            );
            break;
        }

        case Phase.ColorSelection: {
            // Drafting player colors (chooseColors option): offer every palette
            // color not already taken by an earlier picker.
            const taken = G.colorDraft?.picked ?? [];
            moves[MoveName.ChooseColor] = playerColors.filter((color) => !taken.includes(color));
            break;
        }
    }

    return moves;
}

export interface RegionGraph {
    // Distinct region names, in first-appearance order.
    regions: string[];
    // For each region (parallel to `regions`), the regions directly connected to it.
    regionConnections: string[][];
    // Region name -> landmass id. Only UK & Ireland tags cities with an `island`;
    // empty for every other map.
    regionIsland: Record<string, string>;
}

// Builds the region adjacency graph used by region selection (both the random
// setup picker and the chooseRegions draft). Single source of truth so the two
// paths can never diverge on what "connected" means.
export function computeRegionGraph(map: Pick<GameMap, 'cities' | 'connections'>): RegionGraph {
    // A city in no region (Chile's Salta) is not a play area.
    const regions = map.cities
        .filter((c, i) => c.region && map.cities.findIndex((cc) => cc.region == c.region) == i)
        .map((c) => c.region);
    // A link flagged ignoreForRegions (HawaiiCustom's ferry) never makes two regions
    // neighbours, so it can't be the only bridge holding a dealt region set together.
    const connections = map.connections
        .filter((con) => !con.ignoreForRegions)
        .map((con) => con.nodes.map((n) => map.cities.find((city) => city.name == n)!.region));
    const regionConnections = regions.map((region) =>
        regions.filter(
            (area2) => region != area2 && connections.some((con) => con.includes(region) && con.includes(area2))
        )
    );
    const regionIsland: Record<string, string> = {};
    for (const c of map.cities) {
        if (c.island && regionIsland[c.region] === undefined) {
            regionIsland[c.region] = c.island;
        }
    }
    return { regions, regionConnections, regionIsland };
}

// Whether `region` may be added to the already-`picked` set under the region
// connectivity rules. The first pick is always allowed; subsequent picks must
// connect to an already-picked region, with two map-specific exceptions:
//   - UK & Ireland: a region may open a fresh landmass (no picked region shares
//     its island), since the two islands have no sea edges between them.
//   - Australia: regions need not be adjacent (the 20-Elektro general connection
//     reaches any city), so any region is allowed.
export function regionPickable(mapName: string, graph: RegionGraph, picked: string[], region: string): boolean {
    const pickedSet = new Set(picked);
    if (pickedSet.has(region)) return false;
    if (pickedSet.size == 0) return true;

    const idx = graph.regions.indexOf(region);
    if (idx == -1) return false;
    if (graph.regionConnections[idx].some((con) => pickedSet.has(con))) return true;

    if (mapName === 'UK & Ireland') {
        const startedIslands = new Set([...pickedSet].map((r) => graph.regionIsland[r]));
        if (!startedIslands.has(graph.regionIsland[region])) return true;
    }
    if (mapName === 'Australia') return true;

    return false;
}

export function countNetworks(connections: { nodes: string[] }[], cityNames: string[]): number {
    const citySet = new Set(cityNames);
    const visited = new Set<string>();
    let count = 0;
    for (const city of cityNames) {
        if (visited.has(city)) continue;
        count++;
        const stack = [city];
        while (stack.length > 0) {
            const current = stack.pop()!;
            if (visited.has(current)) continue;
            visited.add(current);
            for (const conn of connections) {
                if (conn.nodes.includes(current)) {
                    const neighbor = conn.nodes.find((n) => n !== current)!;
                    if (citySet.has(neighbor) && !visited.has(neighbor)) {
                        stack.push(neighbor);
                    }
                }
            }
        }
    }
    return count;
}

function dijkstra(G: GameState, player: Player): { name: string; price: number }[] {
    const nodes = G.map.cities.map((c) => ({
        name: c.name,
        price: player.cities.find((city) => city.name == c.name) ? 0 : 9999,
        visited: false,
    }));

    const start = nodes.find((n) => n.name == player.cities[0].name);
    if (!start) {
        // Player's first city is not in the current map — return all cities as unreachable.
        return nodes;
    }
    start.price = 0;

    let currentNode: typeof start = start;
    // eslint-disable-next-line no-constant-condition
    while (true) {
        const currentConnections = G.map.connections.filter((c) => c.nodes.includes(currentNode.name));
        currentConnections.forEach((connection) => {
            const otherName = connection.nodes.filter((n) => n != currentNode.name)[0];
            const otherNode = nodes.find((n) => n.name == otherName)!;
            // Bremen charges the cost of the district you enter (node-weighted),
            // not the edge; `connectionCost` falls back to the per-edge cost for
            // every other map. 0 is a valid free entry, so only undefined falls back.
            const otherCity = G.map.cities.find((c) => c.name == otherName);
            const stepCost = otherCity?.connectionCost ?? connection.cost;
            const price = player.cities.find((c) => c.name == otherNode.name) ? 0 : currentNode.price + stepCost;
            if (!otherNode.visited && otherNode.price > price) {
                otherNode.price = price;
            }
        });

        currentNode.visited = true;

        // Pick the cheapest still-reachable unvisited node; stop if there is
        // none, or if it would already cost more than the player can afford.
        const unvisited = nodes.filter((n) => !n.visited);
        const next = minBy(unvisited, (n) => n.price);
        if (!next || next.price > player.money) {
            break;
        }
        currentNode = next;
    }

    return nodes;
}

// Every city this player could build in now, priced, BEFORE the money filter: a city they
// can never build in (taken, blocked, unreachable, a jump into an occupied city) is priced 9999.
// Shared by availableMoves (which then filters by money) and noPlayerCanBuild.
export function buildOptions(G: GameState, player: Player): { name: string; price: number; freeJump?: boolean }[] {
    if (player.cities.length >= 21) {
        return [];
    }
    const isJapan = G.map.name === 'Japan';
    const japanStartingCities = isJapan ? new Set(G.map.startingCities ?? []) : new Set<string>();

    let toBuild: { name: string; price: number; freeJump?: boolean }[];
    if (player.cities.length == 0) {
        // Japan: first house must go in one of the 6 designated starting cities.
        const candidates = isJapan ? G.map.cities.filter((c) => japanStartingCities.has(c.name)) : G.map.cities;
        toBuild = candidates.map((c) => ({ name: c.name, price: 0 }));
    } else if (isJapan && G.round === 1) {
        // Japan round 1: the only legal builds are starting cities, and a player
        // may place at most two houses — the initial placement plus the one free
        // jump. The jump is auto-consumed on the second starting-city build, so
        // once it is spent no further round-1 builds are offered (players cannot
        // extend to adjacent non-starting cities until round 2 either way).
        toBuild = player.usedFreeJump
            ? []
            : G.map.cities.filter((c) => japanStartingCities.has(c.name)).map((c) => ({ name: c.name, price: 0 }));
    } else {
        toBuild = dijkstra(G, player).map((c) => ({ name: c.name, price: c.price }));

        // Japan: while the player still holds their one free jump, they may
        // start a house in any available starting city paying only the slot
        // cost (no connection fee). We add a freeJump:true entry at connection
        // cost 0 for each such city, alongside any normal-price entry, so the
        // player can explicitly choose to spend the jump or pay full price.
        // Availability is tracked solely by player.usedFreeJump — never inferred
        // from network topology: owned cities connect *through* unowned ones, so a
        // single intended network routinely looks like several components.
        if (isJapan && !player.usedFreeJump) {
            const freeJumpEntries: { name: string; price: number; freeJump?: boolean }[] = [];
            japanStartingCities.forEach((cityName) => {
                if (!player.cities.find((c) => c.name === cityName)) {
                    freeJumpEntries.push({ name: cityName, price: 0, freeJump: true });
                }
            });
            toBuild = [...toBuild, ...freeJumpEntries];
        }
    }

    toBuild.forEach((city) => {
        const cityData = G.map.cities.find((c) => c.name == city.name);
        if (!cityData) {
            // City not found in map (stale game state / map update mismatch) — skip it.
            city.price = 9999;
            return;
        }

        // Manhattan: blocked spaces are transitable but never buildable.
        // They remain in the connection graph (so dijkstra still routes
        // through them at the flat-5 transit cost) but can never hold a
        // house. Blocking is fixed per game by player count at setup.
        if (G.blockedCities?.includes(city.name)) {
            city.price = 9999;
            return;
        }
        // ParisCustom (la greve): a place on strike takes no new houses this round. It stays transitable.
        if (G.strikes?.includes(city.name)) {
            city.price = 9999;
            return;
        }
        const othersCount = G.players.filter((p) => p.cities.find((c) => city.name == c.name)).length;

        // Transregional cities (e.g. Strasbourg on Baden-Württemberg) are only open
        // in Step 2 onward. The slot fee is replaced by a flat 15 (Step 2) or 20
        // (Step 3); the dijkstra connection cost from the player's existing network
        // is still paid on top.
        if (cityData.transregional) {
            if (G.step < 2) {
                city.price = 9999;
                return;
            }

            const trSlotCosts = cityData.slotCosts;
            const trMaxSlots = cityData.stepSlots ? cityData.stepSlots[G.step - 1] : G.step;
            const trTotalSlots = trSlotCosts ? trSlotCosts.length : 3;

            if (othersCount >= trMaxSlots || othersCount >= trTotalSlots) {
                city.price = 9999;
            } else {
                city.price += trSlotCosts ? trSlotCosts[othersCount] : G.step == 3 ? 20 : 15;
            }

            if (player.cities.find((c) => c.name == city.name)) {
                city.price = 9999;
            }
            return;
        }

        // UK & Ireland: starting a network on an island where the player has
        // no city yet pays the first-house base + crossIslandSurcharge. There
        // is no sea edge so dijkstra reports the target city as unreachable
        // (price=9999); we override here. The first build ever (player.cities
        // empty) goes through the normal first-build path and pays no surcharge.
        // The jump can only START a city — an empty one (first house). Cities
        // already holding a house are not reachable via the jump, even in
        // Steps 2/3 when their later slots are open to same-island networks.
        if (cityData.island && G.map.crossIslandSurcharge !== undefined && player.cities.length > 0) {
            const playerIslands = new Set(
                player.cities
                    .map((c) => G.map.cities.find((mc) => mc.name == c.name)?.island)
                    .filter((i): i is string => !!i)
            );
            if (!playerIslands.has(cityData.island)) {
                city.price = othersCount > 0 ? 9999 : 10 + G.map.crossIslandSurcharge;
                return;
            }
        }

        // South Africa's cross-border foreign-country spaces: cap at 1 occupant
        // ever, and the dijkstra path cost (30 via the cross-border edge) is the
        // complete cost — no 10+position*5 house base is added. Players cannot
        // start in one of these (you have to build INTO South Africa first).
        if (cityData.singleOccupancy) {
            if (player.cities.length == 0) {
                city.price = 9999;
                return;
            }
            if (othersCount >= 1) {
                city.price = 9999;
                return;
            }
            if (player.cities.find((c) => c.name == city.name)) {
                city.price = 9999;
                return;
            }
            // Chile's border spaces also pay a house ($10), given as their one slot cost. South Africa's spaces
            // have no slot costs and stay connection-only.
            city.price += cityData.slotCosts?.[0] ?? 0;
            return;
        }

        // Australia "general connection": any single build may connect a
        // city for a flat 20 Elektro instead of its shortest-path cost,
        // including cities not (yet) reachable from the player's network
        // (dijkstra reports those as 9999). The slot/house base is still
        // added below, and the capped connection cost flows to
        // totalSpentConnections via the engine's price-minus-base split.
        if (G.map.name == 'Australia' && player.cities.length > 0) {
            city.price = Math.min(city.price, 20);
        }

        // Manhattan: connections cost a flat 5 Elektro per space transited
        // (not per edge). connectionCost:5 on every space makes the dijkstra
        // charge 5 on entry — including the target, which we refund here
        // because you BUILD on the target (paying its building cost below),
        // you don't transit it. Adjacent target: 5 → 0; +5 per extra hop.
        if (G.map.name == 'Manhattan' && player.cities.length > 0) {
            city.price = Math.max(0, city.price - 5);
        }

        const slotCosts = cityData.slotCosts;
        const maxSlotsThisStep = cityData.stepSlots ? cityData.stepSlots[G.step - 1] : G.step;
        const totalSlots = slotCosts ? slotCosts.length : 3;

        if (othersCount >= maxSlotsThisStep || othersCount >= totalSlots) {
            city.price = 9999;
        } else {
            city.price += slotCosts ? slotCosts[othersCount] : 10 + othersCount * 5;
        }

        if (player.cities.find((c) => c.name == city.name)) {
            city.price = 9999;
        }
    });

    return toBuild;
}
