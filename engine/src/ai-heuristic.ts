import { GameState, Phase, Player, PowerPlant, PowerPlantType, ResourceType } from './gamestate';
import { Move, MoveName } from './move';

const PAYMENTS = [10, 22, 33, 44, 54, 64, 73, 82, 90, 98, 105, 112, 118, 124, 129, 134, 138, 142, 145, 148, 150];

function paymentFor(cities: number): number {
    if (cities <= 0) return PAYMENTS[0];
    return PAYMENTS[Math.min(cities, PAYMENTS.length - 1)];
}

function isUraniumMine(G: GameState, pp: PowerPlant): boolean {
    return G.map.name === 'Australia' && pp.type === PowerPlantType.Uranium && pp.cost === 0;
}

function playerPlantLimit(G: GameState): number {
    return G.players.length === 2 ? 4 : 3;
}

function playerTotalCapacity(G: GameState, p: Player): number {
    let cap = 0;
    const permits = new Set(p.permitPlants ?? []);
    for (const pp of p.powerPlants) {
        if (isUraniumMine(G, pp) || permits.has(pp.number)) continue;
        cap += pp.citiesPowered;
    }
    return cap;
}

function marginalFuelPrice(G: GameState, p: Player, res: ResourceType, side?: 'north' | 'south'): number {
    let marketCount = 0;
    let prices: number[] = [];
    if (res === ResourceType.Coal) {
        marketCount = side === 'north' && G.coalMarketNorth != null ? G.coalMarketNorth : G.coalMarket;
        prices = (side === 'north' && G.coalPricesNorth ? G.coalPricesNorth : G.coalPrices) ?? [];
        if (marketCount <= 0) {
            if (G.map.name === 'South Africa' && (G.coalStorage ?? 0) > 0) return 8;
            if (G.map.name === 'USA' && G.options.variant === 'recharged' && G.coalSupply > 0) return 8;
            return 16;
        }
    } else if (res === ResourceType.Oil) {
        marketCount = side === 'north' && G.oilMarketNorth != null ? G.oilMarketNorth : G.oilMarket;
        prices = (side === 'north' && G.oilPricesNorth ? G.oilPricesNorth : G.oilPrices) ?? [];
        if (marketCount <= 0) return 16;
    } else if (res === ResourceType.Garbage) {
        marketCount = side === 'north' && G.garbageMarketNorth != null ? G.garbageMarketNorth : G.garbageMarket;
        prices = (side === 'north' && G.garbagePricesNorth ? G.garbagePricesNorth : G.garbagePrices) ?? [];
        if (marketCount <= 0) return 16;
    } else {
        marketCount = G.uraniumMarket;
        prices = G.uraniumPrices ?? [];
        if (marketCount <= 0) return 16;
    }
    const idx = Math.max(0, Math.min(prices.length - 1, prices.length - marketCount));
    let price = prices[idx] ?? 8;
    if (res === ResourceType.Garbage && G.map.name === 'Central Europe' && p.cities.some((c) => c.name === 'Wien')) {
        price = Math.max(1, price - 1);
    }
    return price;
}

function roundFuelCost(G: GameState, p: Player, pp: PowerPlant): number {
    if (pp.cost <= 0) return 0;
    const c = marginalFuelPrice(G, p, ResourceType.Coal);
    const o = marginalFuelPrice(G, p, ResourceType.Oil);
    const g = marginalFuelPrice(G, p, ResourceType.Garbage);
    const u = marginalFuelPrice(G, p, ResourceType.Uranium);
    switch (pp.type) {
        case PowerPlantType.Coal:
            return pp.cost * c;
        case PowerPlantType.Oil:
            return pp.cost * o;
        case PowerPlantType.Garbage:
            return pp.cost * g;
        case PowerPlantType.Uranium:
            return pp.cost * u;
        case PowerPlantType.Hybrid:
            return pp.cost * Math.min(c, o);
        case PowerPlantType.GarbageOilHybrid:
            return pp.cost * Math.min(g, o);
        default:
            return 0;
    }
}

/** Exact max cities `p` can power right now with its held fuel across `plants`. */
function maxPowerableWithFuel(G: GameState, p: Player, maxCities: number): number {
    const plants = p.powerPlants.filter((pp) => !isUraniumMine(G, pp) && !(p.permitPlants ?? []).includes(pp.number));
    let best = 0;
    const dfs = (idx: number, coal: number, oil: number, gar: number, ura: number, pow: number) => {
        if (pow > best) best = pow;
        if (best >= maxCities || idx >= plants.length) return;
        // Skip plant
        dfs(idx + 1, coal, oil, gar, ura, pow);
        const pp = plants[idx];
        const cost = pp.cost;
        if (cost === 0) {
            dfs(idx + 1, coal, oil, gar, ura, pow + pp.citiesPowered);
        } else if (pp.type === PowerPlantType.Coal && coal >= cost) {
            dfs(idx + 1, coal - cost, oil, gar, ura, pow + pp.citiesPowered);
        } else if (pp.type === PowerPlantType.Oil && oil >= cost) {
            dfs(idx + 1, coal, oil - cost, gar, ura, pow + pp.citiesPowered);
        } else if (pp.type === PowerPlantType.Garbage && gar >= cost) {
            dfs(idx + 1, coal, oil, gar - cost, ura, pow + pp.citiesPowered);
        } else if (pp.type === PowerPlantType.Uranium && ura >= cost) {
            dfs(idx + 1, coal, oil, gar, ura - cost, pow + pp.citiesPowered);
        } else if (pp.type === PowerPlantType.Hybrid && coal + oil >= cost) {
            const maxC = Math.min(coal, cost);
            for (let useC = 0; useC <= maxC; useC++) {
                const useO = cost - useC;
                if (useO <= oil) dfs(idx + 1, coal - useC, oil - useO, gar, ura, pow + pp.citiesPowered);
            }
        } else if (pp.type === PowerPlantType.GarbageOilHybrid && gar + oil >= cost) {
            const maxG = Math.min(gar, cost);
            for (let useG = 0; useG <= maxG; useG++) {
                const useO = cost - useG;
                if (useO <= oil) dfs(idx + 1, coal, oil - useO, gar - useG, ura, pow + pp.citiesPowered);
            }
        }
    };
    dfs(0, p.coalLeft, p.oilLeft, p.garbageLeft, p.uraniumLeft, 0);
    return Math.min(best, maxCities);
}

function portfolioValue(G: GameState, p: Player, plants: PowerPlant[], progress: number): number {
    const target = Math.max(1, G.citiesToEndGame);
    let cap = 0;
    let fuelCost = 0;
    const permits = new Set(p.permitPlants ?? []);
    for (const pp of plants) {
        if (isUraniumMine(G, pp)) {
            cap += 0.5;
            continue;
        }
        if (!permits.has(pp.number)) cap += pp.citiesPowered;
        fuelCost += roundFuelCost(G, p, pp);
    }
    let ecoBonus = 0;
    for (const pp of plants) {
        if (pp.type === PowerPlantType.Wind || pp.type === PowerPlantType.Nuclear) ecoBonus += 3.0;
    }
    const usefulCap = Math.min(cap, target + 1);
    const capWeight = 9.0 * (1 - progress) + 18.0 * progress;
    const covered = Math.min(p.cities.length, cap);
    return usefulCap * capWeight + covered * 10.0 + ecoBonus - fuelCost * 1.45 * (1 - 0.5 * progress);
}

function maxWillingBid(G: GameState, p: Player, plant: PowerPlant): number {
    const target = Math.max(1, G.citiesToEndGame);
    const maxC = Math.max(0, ...G.players.map((pl) => pl.cities.length));
    const progress = Math.min(1, maxC / target);
    const base = portfolioValue(G, p, p.powerPlants, progress);
    const nonMines = p.powerPlants.filter((pp) => !isUraniumMine(G, pp));
    const limit = playerPlantLimit(G);

    let bestAfter = -Infinity;
    if (nonMines.length >= limit && !isUraniumMine(G, plant)) {
        for (let i = 0; i < p.powerPlants.length; i++) {
            if (isUraniumMine(G, p.powerPlants[i])) continue;
            const next = p.powerPlants.filter((_, j) => j !== i).concat(plant);
            const v = portfolioValue(G, p, next, progress);
            if (v > bestAfter) bestAfter = v;
        }
    } else {
        bestAfter = portfolioValue(G, p, p.powerPlants.concat(plant), progress);
    }

    const cashScale = 0.9 * (1 - progress) + 0.5 * progress;
    let willing = Math.floor(((bestAfter - base) / cashScale) * 0.72);
    // Keep liquidity floor for fuel & building whenever we already have plants covering our cities
    if (p.powerPlants.length > 0 && progress < 0.8) {
        const cap = playerTotalCapacity(G, p);
        const reserve = cap > p.cities.length ? 22 : 12;
        willing = Math.min(willing, Math.max(0, p.money - reserve));
    }
    return Math.max(0, Math.min(p.money, willing));
}

function chooseBestBureaucracyMove(G: GameState, p: Player): Move {
    const avail = p.availableMoves;
    const uses = avail?.UsePowerPlant;
    if (!uses || uses.length === 0) return { name: MoveName.Pass, data: true };

    const endgame = G.players.some((pl) => pl.cities.length >= G.citiesToEndGame);
    const target = Math.max(1, G.citiesToEndGame);
    const maxC = Math.max(0, ...G.players.map((pl) => pl.cities.length));
    const progress = Math.min(1, maxC / target);
    const fuelW = endgame ? 0 : 0.75 * (1 - 0.35 * progress);

    const coalP = Math.min(10, marginalFuelPrice(G, p, ResourceType.Coal));
    const oilP = Math.min(10, marginalFuelPrice(G, p, ResourceType.Oil));
    const garP = Math.min(10, marginalFuelPrice(G, p, ResourceType.Garbage));
    const uraP = Math.min(16, marginalFuelPrice(G, p, ResourceType.Uranium));
    const isCheese = G.map.name === 'SwitzerlandCustom';

    // Group options by plant number so subset DFS never fires the same plant twice
    const byPlant = new Map<number, typeof uses>();
    for (const u of uses) {
        let list = byPlant.get(u.powerPlant);
        if (!list) {
            list = [];
            byPlant.set(u.powerPlant, list);
        }
        list.push(u);
    }
    const plantIds = [...byPlant.keys()];

    const evalLeaf = (pow: number, coal: number, oil: number, gar: number, ura: number): number => {
        const capped = Math.min(p.cities.length, pow);
        const inc = paymentFor(capped);
        if (endgame) return capped * 1000 + inc;
        const fuelVal = coal * coalP + oil * oilP + gar * garP + ura * uraP;
        return inc + fuelVal * fuelW;
    };

    let bestScore = avail?.Pass
        ? evalLeaf(p.citiesPowered, p.coalLeft, p.oilLeft, p.garbageLeft, p.uraniumLeft)
        : -Infinity;
    let bestMove: Move = { name: MoveName.Pass, data: true };

    const search = (
        idx: number,
        pow: number,
        coal: number,
        oil: number,
        gar: number,
        ura: number,
        firstPick: typeof uses[number] | null
    ) => {
        const leaf = evalLeaf(pow, coal, oil, gar, ura);
        if (firstPick !== null && leaf > bestScore) {
            bestScore = leaf;
            bestMove = { name: MoveName.UsePowerPlant, data: firstPick };
        }
        if (idx >= plantIds.length) return;
        // Skip this plant
        search(idx + 1, pow, coal, oil, gar, ura, firstPick);
        const opts = byPlant.get(plantIds[idx])!;
        for (const opt of opts) {
            let dc = 0,
                doil = 0,
                dg = 0,
                du = 0;
            for (const r of opt.resourcesSpent) {
                if (r === ResourceType.Coal) dc++;
                else if (r === ResourceType.Oil) doil++;
                else if (r === ResourceType.Garbage) dg++;
                else if (r === ResourceType.Uranium) du++;
            }
            if (dc <= coal && doil <= oil && dg <= gar && du <= ura) {
                const cheeseBonus = isCheese && opt.agedSpent ? 0.25 : 0;
                const nextPow = pow + opt.citiesPowered;
                if (cheeseBonus > 0 && firstPick === null) {
                    const s = evalLeaf(nextPow, coal - dc, oil - doil, gar - dg, ura - du) + cheeseBonus;
                    if (s > bestScore) {
                        bestScore = s;
                        bestMove = { name: MoveName.UsePowerPlant, data: opt };
                    }
                }
                search(idx + 1, nextPow, coal - dc, oil - doil, gar - dg, ura - du, firstPick ?? opt);
            }
        }
    };

    search(0, p.citiesPowered, p.coalLeft, p.oilLeft, p.garbageLeft, p.uraniumLeft, null);
    return bestMove;
}

/**
 * Value-table base heuristic for Power Grid (ported from `rust-engine/src/bot.rs`).
 * Zero external dependencies, sub-millisecond per call, 100% legal across all 28 maps & 5 decks.
 */
export function chooseHeuristicMove(G: GameState, playerNumber: number): Move {
    const p = G.players[playerNumber];
    const avail = p.availableMoves;
    const pass: Move = { name: MoveName.Pass, data: true };
    if (!avail) return pass;

    switch (G.phase) {
        case Phase.RegionSelection: {
            if (avail.ChooseRegion && avail.ChooseRegion.length > 0) {
                return { name: MoveName.ChooseRegion, data: avail.ChooseRegion[0] };
            }
            return pass;
        }

        case Phase.ColorSelection: {
            if (avail.ChooseColor && avail.ChooseColor.length > 0) {
                return { name: MoveName.ChooseColor, data: avail.ChooseColor[0] };
            }
            return pass;
        }

        case Phase.Auction: {
            if (avail.ChoosePowerPlant && avail.ChoosePowerPlant.length > 0) {
                let bestNum = avail.ChoosePowerPlant[0];
                let bestEdge = -Infinity;
                for (const num of avail.ChoosePowerPlant) {
                    const pp = G.actualMarket.find((x) => x.number === num);
                    if (!pp) continue;
                    const minBid =
                        G.plantDiscountActive && G.actualMarket[0]?.number === num ? 1 : Math.floor(pp.number);
                    const edge = maxWillingBid(G, p, pp) - minBid;
                    if (edge > bestEdge) {
                        bestEdge = edge;
                        bestNum = num;
                    }
                }
                if (!avail.Pass || bestEdge >= 0) {
                    return { name: MoveName.ChoosePowerPlant, data: bestNum };
                }
                return pass;
            }

            if (avail.Bid && avail.Bid.length > 0) {
                const chosen = G.chosenPowerPlant;
                const minB = avail.Bid[0];
                const maxB = avail.Bid[avail.Bid.length - 1];
                const willing = chosen ? maxWillingBid(G, p, chosen) : minB;
                if (!avail.Pass) {
                    if (G.options.fastBid) {
                        const targetBid = Math.max(minB, Math.min(maxB, willing));
                        const legalBid = avail.Bid.find((b) => b >= targetBid) ?? minB;
                        return { name: MoveName.Bid, data: legalBid };
                    }
                    return { name: MoveName.Bid, data: minB };
                }
                if (willing >= minB) {
                    if (G.options.fastBid) {
                        const targetBid = Math.max(minB, Math.min(maxB, willing));
                        const legalBid = avail.Bid.find((b) => b >= targetBid) ?? minB;
                        return { name: MoveName.Bid, data: legalBid };
                    }
                    return { name: MoveName.Bid, data: minB };
                }
                return pass;
            }

            if (avail.DiscardPowerPlant && avail.DiscardPowerPlant.length > 0) {
                const target = Math.max(1, G.citiesToEndGame);
                const maxC = Math.max(0, ...G.players.map((pl) => pl.cities.length));
                const progress = Math.min(1, maxC / target);
                let bestDiscard = avail.DiscardPowerPlant[0];
                let bestRemain = -Infinity;
                for (const num of avail.DiscardPowerPlant) {
                    const remain = p.powerPlants.filter((pp) => pp.number !== num);
                    const v = portfolioValue(G, p, remain, progress);
                    if (v > bestRemain) {
                        bestRemain = v;
                        bestDiscard = num;
                    }
                }
                return { name: MoveName.DiscardPowerPlant, data: bestDiscard };
            }

            if (avail.DiscardResources && avail.DiscardResources.length > 0) {
                let cheapest = avail.DiscardResources[0];
                let cheapestPrice = Infinity;
                for (const r of avail.DiscardResources) {
                    const pr = marginalFuelPrice(G, p, r);
                    if (pr < cheapestPrice) {
                        cheapestPrice = pr;
                        cheapest = r;
                    }
                }
                return { name: MoveName.DiscardResources, data: cheapest };
            }
            return pass;
        }

        case Phase.Resources: {
            if (!avail.BuyResource || avail.BuyResource.length === 0) return pass;
            // Compute exact per-resource single-round burn demand across non-permit plants
            const demand: Record<ResourceType, number> = {
                [ResourceType.Coal]: 0,
                [ResourceType.Oil]: 0,
                [ResourceType.Garbage]: 0,
                [ResourceType.Uranium]: 0,
            };
            const permits = new Set(p.permitPlants ?? []);
            for (const pp of p.powerPlants) {
                if (isUraniumMine(G, pp) || permits.has(pp.number) || pp.cost <= 0) continue;
                if (pp.type === PowerPlantType.Coal) demand[ResourceType.Coal] += pp.cost;
                else if (pp.type === PowerPlantType.Oil) demand[ResourceType.Oil] += pp.cost;
                else if (pp.type === PowerPlantType.Garbage) demand[ResourceType.Garbage] += pp.cost;
                else if (pp.type === PowerPlantType.Uranium) demand[ResourceType.Uranium] += pp.cost;
                else if (pp.type === PowerPlantType.Hybrid) {
                    const cP = marginalFuelPrice(G, p, ResourceType.Coal);
                    const oP = marginalFuelPrice(G, p, ResourceType.Oil);
                    demand[cP <= oP ? ResourceType.Coal : ResourceType.Oil] += pp.cost;
                } else if (pp.type === PowerPlantType.GarbageOilHybrid) {
                    const gP = marginalFuelPrice(G, p, ResourceType.Garbage);
                    const oP = marginalFuelPrice(G, p, ResourceType.Oil);
                    demand[gP <= oP ? ResourceType.Garbage : ResourceType.Oil] += pp.cost;
                }
            }
            const held: Record<ResourceType, number> = {
                [ResourceType.Coal]: p.coalLeft,
                [ResourceType.Oil]: p.oilLeft,
                [ResourceType.Garbage]: p.garbageLeft,
                [ResourceType.Uranium]: p.uraniumLeft,
            };
            const maxC = Math.max(0, ...G.players.map((pl) => pl.cities.length));
            const endgameNear = maxC >= G.citiesToEndGame - 3;

            let bestBuy: typeof avail.BuyResource[number] | null = null;
            let bestScore = 0;
            for (const opt of avail.BuyResource) {
                const r = opt.resource;
                const price = marginalFuelPrice(G, p, r, opt.side);
                if (price > p.money) continue;
                const neededNow = Math.max(0, demand[r] - held[r]);
                let score = 0;
                if (neededNow > 0) {
                    // Strong priority to cover this round's burn demand
                    score = 18.0 - price;
                    if (endgameNear) score += 10.0;
                } else if (!endgameNear && held[r] < demand[r] * 2 && price <= 4 && p.money - price >= 25) {
                    // Cheap stock-up for next round when cash is healthy
                    score = 5.5 - price;
                }
                if (score > bestScore) {
                    bestScore = score;
                    bestBuy = opt;
                }
            }
            if (bestBuy) return { name: MoveName.BuyResource, data: bestBuy };
            return avail.Pass ? pass : { name: MoveName.BuyResource, data: avail.BuyResource[0] };
        }

        case Phase.Building: {
            if (!avail.Build || avail.Build.length === 0) return pass;
            const endgameTriggered = G.players.some((pl) => pl.cities.length >= G.citiesToEndGame);
            const sorted = [...avail.Build].sort((a, b) => a.price - b.price);

            // Exact final-round Building solver once endgame is already triggered
            if (endgameTriggered) {
                const maxPowFuel = maxPowerableWithFuel(G, p, G.citiesToEndGame + 5);
                if (p.cities.length < maxPowFuel && sorted[0].price <= p.money) {
                    return { name: MoveName.Build, data: sorted[0] };
                }
                return avail.Pass ? pass : { name: MoveName.Build, data: sorted[0] };
            }

            const totalCap = playerTotalCapacity(G, p);
            const curPow = maxPowerableWithFuel(G, p, p.cities.length + 1);
            const bestOppPow = Math.max(
                0,
                ...G.players.filter((pl) => pl.id !== p.id).map((pl) => maxPowerableWithFuel(G, pl, pl.cities.length))
            );
            const target = Math.max(1, G.citiesToEndGame);
            const progress = Math.min(1, Math.max(0, ...G.players.map((pl) => pl.cities.length)) / target);

            let bestBuild: typeof sorted[number] | null = null;
            let bestVal = 0;
            for (const b of sorted) {
                if (b.price > p.money) continue;
                const nextCities = p.cities.length + 1;
                // Avoid building far beyond plant capacity (> cap + 3) unless cash-rich late game
                if (nextCities > totalCap + 3 && p.money < 65 && G.round < 12) continue;
                // Suicide-trigger guard: don't voluntarily end the game early if clearly behind in powered cities
                if (nextCities >= target && curPow + 2 <= bestOppPow && G.round < 13) continue;

                const covered = nextCities <= totalCap;
                const step1Boost = G.step === 1 && p.cities.length < G.citiesToStep2 ? 6.0 : 0.0;
                const cityVal =
                    (covered ? 32.0 + progress * 8.0 : nextCities <= totalCap + 3 ? 20.0 - progress * 3.0 : 16.0) +
                    step1Boost;
                const specialBonus = b.name === 'Wien' || b.name === 'Versailles' ? 4.0 : 0;
                const winTriggerBonus = nextCities >= target && curPow > bestOppPow ? 60.0 : 0;
                const val = cityVal + specialBonus + winTriggerBonus - b.price;
                if (val > bestVal) {
                    bestVal = val;
                    bestBuild = b;
                }
            }
            if (bestBuild) return { name: MoveName.Build, data: bestBuild };
            return avail.Pass ? pass : { name: MoveName.Build, data: sorted[0] };
        }

        case Phase.Bureaucracy: {
            return chooseBestBureaucracyMove(G, p);
        }

        default:
            return pass;
    }
}
