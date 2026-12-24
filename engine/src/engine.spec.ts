import { expect } from 'chai';
import 'mocha';
import { dropPlayer } from '../wrapper';
import { availableMoves, computeRegionGraph, regionPickable } from './available-moves';
import {
    addPowerPlant,
    applyAustraliaStep3Shift,
    applyManhattanDepletionOnEmptyDeck,
    applyManhattanMarketLifecycle,
    ended,
    getPowerPlant,
    move,
    moveAI,
    rebuildPlantMarketForChina,
    reconstructState,
    setup,
    stripSecret,
} from './engine';
import ChinaStep3 from './fixtures/ChinaStep3.json';
import GermanyRecharged from './fixtures/GermanyRecharged.json';
import RussiaStep3 from './fixtures/RussiaStep3.json';
import supply from './fixtures/supply.json';
import USAOriginal from './fixtures/USAOriginal.json';
import {
    GameOptions,
    GameState,
    MapName,
    Phase,
    PowerPlant,
    PowerPlantType,
    ResourceType,
    resupplyUraniumMine,
    sellUraniumMine,
    Variant,
} from './gamestate';
import { Cities as ChinaCities, map as chinaMap } from './maps/china';
import { Move, MoveName } from './move';
import { powerPlants } from './powerPlants';
import prices from './prices';

describe('Engine', () => {
    it('should setup a game correctly', () => {
        const G = setup(5, { fastBid: false }, 'test');

        expect(ended(G)).to.false;
    });

    it('should pick a random map deterministically from the seed', () => {
        const picked = new Set<string>();
        for (const variant of ['original', 'recharged'] as const) {
            for (let i = 0; i < 20; i++) {
                const G = setup(4, { map: 'Random', variant }, `random-${i}`);
                expect(G.options.map).to.not.equal('Random');
                expect(G.options.map).to.equal(G.map.name);
                expect(setup(4, { map: 'Random', variant }, `random-${i}`).map.name).to.equal(G.map.name);
                picked.add(G.map.name);
            }
        }
        expect(picked.size).to.be.greaterThan(1);
    });

    it('should play full game Germany recharged', () => {
        const game = GermanyRecharged;
        const options: GameOptions = {
            fastBid: game.options.fastBid,
            map: game.options.map as MapName,
            showMoney: game.options.showMoney,
            variant: game.options.variant as Variant,
            useNewRechargedSetup: game.options.useNewRechargedSetup,
        };

        expect(options.useNewRechargedSetup).to.be.false;

        let G = setup(game.players.length, options, game.seed);

        for (const item of game.log) {
            if (item.type === 'move') {
                G = move(G, item.move! as Move, item.player!);
            }
        }

        expect(G.currentPlayers).to.deep.equal([]);
        expect(ended(G)).to.be.true;
    });

    it('should replay game Germany recharged', () => {
        const game = GermanyRecharged;

        expect(game.options.useNewRechargedSetup).to.be.false;

        const G = reconstructState(game as any, game.log.length - 1);

        expect(ended(G)).to.be.true;
    });

    it('should replay game without seed Germany recharged', () => {
        const game = GermanyRecharged;
        const options: GameOptions = {
            fastBid: game.options.fastBid,
            map: game.options.map as MapName,
            showMoney: game.options.showMoney,
            variant: game.options.variant as Variant,
            useNewRechargedSetup: game.options.useNewRechargedSetup,
        };

        expect(options.useNewRechargedSetup).to.be.false;

        let G = setup(game.players.length, options, game.seed);

        for (const item of game.log) {
            if (item.type === 'move') {
                G = move(G, item.move! as Move, item.player!);
            }
        }

        expect(G.currentPlayers).to.deep.equal([]);
        expect(ended(G)).to.be.true;

        G.seed = 'secret';
        G = reconstructState(G, G.log.length - 2);

        expect(ended(G)).to.be.false;
    });

    it('should play full game USA original', () => {
        const game = USAOriginal;
        const options: GameOptions = {
            fastBid: game.options.fastBid,
            map: game.options.map as MapName,
            showMoney: game.options.showMoney,
            variant: game.options.variant as Variant,
        };

        let G = setup(game.players.length, options, game.seed);

        for (const item of game.log) {
            if (item.type === 'move') {
                G = move(G, item.move! as Move, item.player!);
            }
        }

        expect(G.currentPlayers).to.deep.equal([]);
        expect(ended(G)).to.be.true;
    });

    it('should replay game USA original', () => {
        const game = USAOriginal;

        const G = reconstructState(game as any, game.log.length - 1);

        expect(ended(G)).to.be.true;
    });

    it('should replay game without seed USA original', () => {
        const game = USAOriginal;
        const options: GameOptions = {
            fastBid: game.options.fastBid,
            map: game.options.map as MapName,
            showMoney: game.options.showMoney,
            variant: game.options.variant as Variant,
        };

        let G = setup(game.players.length, options, game.seed);

        for (const item of game.log) {
            if (item.type === 'move') {
                G = move(G, item.move! as Move, item.player!);
            }
        }

        expect(G.currentPlayers).to.deep.equal([]);
        expect(ended(G)).to.be.true;

        G.seed = 'secret';
        G = reconstructState(G, G.log.length - 2);

        expect(ended(G)).to.be.false;
    });

    it('should replay game supply', () => {
        const game = supply;

        const G = reconstructState(game as any, game.log.length - 1);

        expect(ended(G)).to.be.false;
    });

    // Regression tests for the secret-seed replay prologue (scrubber path). The
    // prologue re-seeds the deck from knownPowerPlantDeck; it used to assume a
    // standard 4+4 market and to alias knownPowerPlantDeckStep3, which broke
    // replays on Russia (3+3 market) / China (numPlayers+0) after the Step-3
    // boundary ("Wrong argument for the command ChoosePowerPlant" — game
    // 3-game). Fixtures are deterministic moveAI games that reach Step 3.
    describe('replay from stripped state (secret seed)', () => {
        const stripAndMoveIndices = (game: any) => {
            const stripped = { ...game, seed: 'secret', powerPlantsDeck: [], hiddenLog: [] };
            const moveIndices = game.log
                .map((item: any, index: number) => ({ item, index }))
                .filter(({ item }: any) => item.type === 'move')
                .map(({ index }: any) => index);
            return { stripped, moveIndices };
        };

        it('should replay every prefix of a Russia game (3+3 market, Step-3 deck swap)', () => {
            const { stripped, moveIndices } = stripAndMoveIndices(RussiaStep3);

            expect(RussiaStep3.step).to.equal(3);
            expect(RussiaStep3.knownPowerPlantDeckStep3).to.not.be.empty;
            // Sanity: this fixture only bites the old bug if the setup market is 3+3.
            // The final market is empty (game end) — check via a fresh setup, which
            // the replay prologue also derives its split sizes from.
            const russiaSetup = setup(3, RussiaStep3.options as GameOptions, 'replay-prologue-check');
            expect(russiaSetup.actualMarket).to.have.lengthOf(3);
            expect(russiaSetup.futureMarket).to.have.lengthOf(3);

            for (const index of moveIndices) {
                // throws on the old 4+4 split or the consumed step-3 deck
                reconstructState(stripped as any, index + 1);
            }
        });

        it('should replay every prefix of a China game (numPlayers+0 market)', () => {
            const { stripped, moveIndices } = stripAndMoveIndices(ChinaStep3);

            const chinaSetup = setup(3, ChinaStep3.options as GameOptions, 'replay-prologue-check');
            expect(chinaSetup.actualMarket).to.have.lengthOf(3);
            expect(chinaSetup.futureMarket).to.have.lengthOf(0);

            for (const index of moveIndices) {
                reconstructState(stripped as any, index + 1);
            }
        });

        it('should not consume knownPowerPlantDeckStep3 across successive replays', () => {
            const { stripped } = stripAndMoveIndices(RussiaStep3);
            const step3Before = RussiaStep3.knownPowerPlantDeckStep3.map((p: PowerPlant) => p.number);

            // Replay past the Step-3 boundary twice (scrubber steps past it, then
            // back and forward again). addPowerPlant() swaps powerPlantsDeck to
            // powerPlantDeckAfterStep3 and shift()s draws off it — without the
            // cloneDeep, the second replay would re-draw already-consumed plants.
            reconstructState(stripped as any, RussiaStep3.log.length);
            reconstructState(stripped as any, RussiaStep3.log.length);

            expect(stripped.knownPowerPlantDeckStep3.map((p: PowerPlant) => p.number)).to.deep.equal(step3Before);
        });
    });

    it('should setup Korea with dual-market populated and players ready to move', () => {
        // Smoke test for the Korea map (PR #74). If a deployed lobby fails to
        // auto-start, setup() is the most likely culprit — this catches that
        // class of bug without needing a recorded game fixture.
        const G = setup(
            2,
            { map: 'Korea', variant: 'recharged', randomizeMap: false, fastBid: false },
            'korea-test-seed'
        );

        expect(ended(G)).to.be.false;
        expect(G.map.name).to.equal('Korea');

        // South-side markets (standard fields, uranium only here)
        expect(G.coalMarket).to.be.greaterThan(0);
        expect(G.oilMarket).to.be.greaterThan(0);
        expect(G.uraniumMarket).to.be.greaterThan(0);

        // North-side markets (Korea-specific, no uranium row)
        expect(G.coalMarketNorth).to.be.greaterThan(0);
        expect(G.oilMarketNorth).to.be.greaterThan(0);
        expect(G.garbageMarketNorth).to.exist;

        // Korea uses parallel per-side price tables
        expect(G.coalPricesNorth).to.be.an('array').that.is.not.empty;
        expect(G.oilPricesNorth).to.be.an('array').that.is.not.empty;

        // At least one player should have available moves (auction phase is live)
        expect(G.players.some((p) => p.availableMoves && Object.keys(p.availableMoves).length > 0)).to.be.true;
    });

    it('should setup Northern Europe and have players ready to move', () => {
        // Smoke test for Northern Europe (PR #74) — parity with Korea test.
        const G = setup(
            2,
            { map: 'Northern Europe', variant: 'recharged', randomizeMap: false, fastBid: false },
            'ne-test-seed'
        );

        expect(ended(G)).to.be.false;
        expect(G.map.name).to.equal('Northern Europe');
        expect(G.players.some((p) => p.availableMoves && Object.keys(p.availableMoves).length > 0)).to.be.true;
    });

    it('should preserve regionalPowerPlants override when chosen for auction', () => {
        // Regression: ChoosePowerPlant previously used getPowerPlant() canonical
        // lookup, losing regionalPowerPlants overrides — Mike reported plants in
        // Northern Europe reverting from regional (e.g. coal/3-cities) to canonical
        // (wind/2-cities) on bid selection.
        const G = setup(
            5,
            { map: 'Northern Europe', variant: 'recharged', randomizeMap: false, fastBid: false },
            'ne-test-seed'
        );

        // Find a regional plant whose values differ from canonical and is currently
        // in the market or deck, then place it into actualMarket[0] so it's choosable.
        const overrides = (G.map as any).regionalPowerPlants as Record<string, PowerPlant[]>;
        const regionsInPlay = new Set(G.map.cities.map((c) => c.region));

        let regional: PowerPlant | undefined;
        for (const region of regionsInPlay) {
            for (const override of overrides[region] ?? []) {
                const canonical = getPowerPlant(override.number);
                if (
                    canonical.type !== override.type ||
                    canonical.citiesPowered !== override.citiesPowered ||
                    canonical.cost !== override.cost
                ) {
                    const found = [...G.actualMarket, ...G.futureMarket, ...G.powerPlantsDeck].find(
                        (p) => p.number === override.number
                    );
                    if (found) {
                        regional = found;
                        break;
                    }
                }
            }
            if (regional) break;
        }

        expect(regional, 'expected at least one regional plant in play with this seed').to.exist;

        // Swap the regional plant into actualMarket[0] and recompute the starting
        // player's available moves so they can choose it.
        G.actualMarket[0] = regional!;
        const startingPlayer = G.currentPlayers[0];
        G.players[startingPlayer].money = 100; // ensure they can afford the plant
        G.players[startingPlayer].availableMoves = availableMoves(G, G.players[startingPlayer]);

        const G2 = move(G, { name: MoveName.ChoosePowerPlant, data: regional!.number } as Move, startingPlayer);

        // Chosen plant must be the regional version, not canonical.
        const canonical = getPowerPlant(regional!.number);
        expect(G2.chosenPowerPlant).to.exist;
        expect(G2.chosenPowerPlant!.number).to.equal(regional!.number);
        expect(G2.chosenPowerPlant!.type).to.equal(regional!.type);
        expect(G2.chosenPowerPlant!.citiesPowered).to.equal(regional!.citiesPowered);
        expect(G2.chosenPowerPlant!.cost).to.equal(regional!.cost);
        // Sanity: the override must actually differ from canonical, otherwise the
        // test wouldn't catch the bug.
        expect(
            G2.chosenPowerPlant!.type !== canonical.type ||
                G2.chosenPowerPlant!.citiesPowered !== canonical.citiesPowered ||
                G2.chosenPowerPlant!.cost !== canonical.cost
        ).to.be.true;
    });

    it('should forbid uranium plants for Northern Europe players with no valid-region cities', () => {
        // Mike's feedback: round 1 has no cities yet, so no player should be able to
        // bid on uranium. More generally, players need at least one city in Sweden
        // (purple/yellow), Finland (brown), or the Baltic States (pink). Norway (red)
        // and Denmark (orange) alone do not qualify.
        const G = setup(
            5,
            { map: 'Northern Europe', variant: 'recharged', randomizeMap: false, fastBid: false },
            'ne-uranium-seed'
        );

        // Inject a uranium plant into the visible market so the test is meaningful
        // regardless of seed (canonical plant 17 is a uranium plant priced 17).
        const uraniumPlant = getPowerPlant(17);
        expect(uraniumPlant.type).to.equal(PowerPlantType.Uranium);
        G.actualMarket[0] = uraniumPlant;

        for (const player of G.players) {
            player.money = 100; // afford filter must not be what hides it
            player.availableMoves = availableMoves(G, player);
            const choosable = (player.availableMoves?.[MoveName.ChoosePowerPlant] ?? []) as number[];
            expect(
                choosable.includes(uraniumPlant.number),
                `player ${player.id} (no cities yet) must not be able to choose a uranium plant`
            ).to.be.false;
        }
    });

    it('should reduce Europe deck with weak/main split for low player counts', () => {
        // Europe (recharged) deck reduction, split plug (<=15) vs socket (>15), per the
        // USA Recharged rulebook and confirmed with Mike: 2P removes 1 plug + 5 socket,
        // 3P removes 2 plug + 6 socket, 4P removes 1 plug + 3 socket, 5+P removes nothing.
        // (The original edition removes 8 at 2P — that's the separate variant == 'original' path.)
        // The engine ships one combined plant set, so "plug" = the low (<=15) band, the
        // same convention the Recharged default setup uses for its initial-market reserve.
        // Total plants = 42 + step3. Opening market draw is 9 (4 actual + 5 future), all
        // from the plug pool; Step 3 is buried at the bottom. Deck length after setup:
        //   2P:   42 - 9 - 6 = 27, plus step3 = 28
        //   3P:   42 - 9 - 8 = 25, plus step3 = 26
        //   4P:   42 - 9 - 4 = 29, plus step3 = 30
        //   5+P:  42 - 9     = 33, plus step3 = 34
        const expectedSize: Record<number, number> = { 2: 28, 3: 26, 4: 30, 5: 34, 6: 34 };
        const expectedWeakRemoved: Record<number, number> = { 2: 1, 3: 2, 4: 1, 5: 0, 6: 0 };
        const expectedMainRemoved: Record<number, number> = { 2: 5, 3: 6, 4: 3, 5: 0, 6: 0 };

        for (const numPlayers of [2, 3, 4, 5, 6]) {
            const G = setup(
                numPlayers,
                { map: 'Europe', variant: 'recharged', randomizeMap: false },
                `eu-trim-${numPlayers}p`
            );

            expect(G.powerPlantsDeck.length, `Europe ${numPlayers}P deck size`).to.equal(expectedSize[numPlayers]);
            expect(G.actualMarket.length).to.equal(4);
            expect(G.futureMarket.length).to.equal(5);
            // Step 3 is the last card in the deck.
            expect(G.powerPlantsDeck[G.powerPlantsDeck.length - 1].type).to.equal(PowerPlantType.Step3);

            // Verify the weak/main split: compare the numbers still visible (market
            // + future + deck) against the canonical set of plant numbers to see
            // which were removed.
            const visibleNumbers = new Set<number>([
                ...G.actualMarket.map((p) => p.number),
                ...G.futureMarket.map((p) => p.number),
                ...G.powerPlantsDeck.map((p) => p.number),
            ]);
            const removed: number[] = [];
            for (const p of powerPlants) {
                if (p.type !== PowerPlantType.Step3 && !visibleNumbers.has(p.number)) {
                    removed.push(p.number);
                }
            }
            const weakRemoved = removed.filter((n) => n <= 15).length;
            const mainRemoved = removed.filter((n) => n > 15).length;
            expect(weakRemoved, `Europe ${numPlayers}P weak cards removed`).to.equal(expectedWeakRemoved[numPlayers]);
            expect(mainRemoved, `Europe ${numPlayers}P main cards removed`).to.equal(expectedMainRemoved[numPlayers]);
        }
    });

    it('should place UK & Ireland Step 3 card third from last with two plants below it', () => {
        // UK & Ireland rules: the Step 3 card (plant 99) goes at deck.length - 3
        // so two plants sit below it, and Step 3 fires two auctions earlier than
        // a standard "Step 3 at the bottom" deck.
        const G = setup(5, { map: 'UK & Ireland', variant: 'recharged', randomizeMap: false }, 'ukireland-test-seed');

        const step3Idx = G.powerPlantsDeck.findIndex((p) => p.number === 99);
        expect(step3Idx).to.equal(G.powerPlantsDeck.length - 3);

        // The two plants below Step 3 are real plants (not another Step 3 card or
        // undefined slots).
        expect(G.powerPlantsDeck[step3Idx + 1]).to.exist;
        expect(G.powerPlantsDeck[step3Idx + 2]).to.exist;
        expect(G.powerPlantsDeck[step3Idx + 1].number).to.not.equal(99);
        expect(G.powerPlantsDeck[step3Idx + 2].number).to.not.equal(99);
    });

    it('should place plant 13 on top of the India original deck', () => {
        // India removes plant 11 from the game, so the pre-#113 splice(2, 1)
        // — written for the standard list where index 2 is plant 13 — landed
        // on plant 14 and pinned IT to the top instead. #113 briefly made the
        // top random; Mike's follow-up ruling restores the printed rule: 13
        // goes on top, now found by number rather than by index. This sweep
        // fails against both prior behaviors (14 on top / random on top).
        for (let seed = 0; seed < 10; seed++) {
            const G = setup(4, { map: 'India', variant: 'original', randomizeMap: false }, `india-top-${seed}`);
            expect(G.powerPlantsDeck[0].number, 'plant 13 on top').to.equal(13);
            expect(
                G.powerPlantsDeck.some((p) => p.number == 11),
                'plant 11 must stay removed'
            ).to.be.false;
            expect(G.powerPlantsDeck[G.powerPlantsDeck.length - 1].number, 'Step 3 stays on the bottom').to.equal(99);
        }
    });

    it('should never strand a UK & Ireland region from the rest of its landmass', () => {
        // The region picker may split Great Britain from Ireland (no sea edge —
        // the cross-island surcharge bridges them), but the regions chosen WITHIN
        // a landmass must stay mutually connected. A region stranded on its own
        // island (e.g. Scotland without N. England) is unreachable for anyone who
        // didn't start there, which soft-locks Step 2 / the end game. Sweep many
        // seeds across player counts and assert each landmass's chosen regions
        // form a single connected component.
        for (let pc = 2; pc <= 6; pc++) {
            for (let s = 0; s < 30; s++) {
                const G = setup(
                    pc,
                    { map: 'UK & Ireland', variant: 'recharged', randomizeMap: false },
                    `uki-conn-${pc}-${s}`
                );
                const cities = G.map.cities;

                const regionIsland: Record<string, string> = {};
                cities.forEach((c) => {
                    if (c.island) regionIsland[c.region] = c.island;
                });

                const regionsInPlay = [...new Set(cities.map((c) => c.region))];
                const adj: Record<string, Set<string>> = {};
                regionsInPlay.forEach((r) => (adj[r] = new Set<string>()));
                G.map.connections.forEach((con) => {
                    const a = cities.find((c) => c.name === con.nodes[0])!.region;
                    const b = cities.find((c) => c.name === con.nodes[1])!.region;
                    if (a !== b) {
                        adj[a].add(b);
                        adj[b].add(a);
                    }
                });

                const byIsland: Record<string, string[]> = {};
                regionsInPlay.forEach((r) => {
                    const isl = regionIsland[r];
                    if (!byIsland[isl]) byIsland[isl] = [];
                    byIsland[isl].push(r);
                });

                for (const isl of Object.keys(byIsland)) {
                    const group = byIsland[isl];
                    const seen = new Set<string>([group[0]]);
                    const queue = [group[0]];
                    while (queue.length) {
                        const cur = queue.shift()!;
                        adj[cur].forEach((nb) => {
                            if (regionIsland[nb] === isl && !seen.has(nb)) {
                                seen.add(nb);
                                queue.push(nb);
                            }
                        });
                    }
                    expect(
                        seen.size,
                        `players=${pc} seed=uki-conn-${pc}-${s} island=${isl} regions=[${group}] not internally connected`
                    ).to.equal(group.length);
                }
            }
        }
    });

    it('should only offer the UK & Ireland cross-island jump into empty cities', () => {
        const G = setup(5, { map: 'UK & Ireland', variant: 'recharged', randomizeMap: false }, 'uki-jump');
        G.phase = Phase.Building;
        G.step = 2; // second houses are open to same-island networks, but NOT to the jump
        const player = G.players[0];
        player.money = 200;

        const gbCity = G.map.cities.find((c) => c.island === 'gb')!;
        const ieCities = G.map.cities.filter((c) => c.island === 'ie');
        player.cities = [{ name: gbCity.name, position: 0 }];
        // Another player already holds a house in one Irish city.
        G.players[1].cities = [{ name: ieCities[0].name, position: 0 }];

        const builds = availableMoves(G, player)[MoveName.Build] as { name: string; price: number }[];
        const priceOf = (name: string) => builds.find((b) => b.name === name)?.price;

        const occupied = priceOf(ieCities[0].name);
        expect(occupied === undefined || occupied === 9999, 'occupied Irish city not jumpable in Step 2').to.be.true;
        // An empty Irish city is jumpable as a first house: 10 + 20 surcharge.
        expect(priceOf(ieCities[1].name), 'empty Irish city jumpable at 30').to.equal(30);
    });

    it('should end a UK & Ireland game nobody can finish, and only that game', () => {
        // not2cool's question (2026-11-04): the island jump needs an EMPTY city, so a player locked
        // on one island tops out at its cities. Here two players fill Great Britain (14 cities) and
        // two fill Ireland (12), Step 3: nobody can build again, and 17 is out of reach for all.
        const base = setup(4, { map: 'UK & Ireland', variant: 'recharged' }, 'stuck-0');
        const lockedOnIslands = (leaveOneOpen: boolean) => {
            const G: GameState = JSON.parse(JSON.stringify(base));
            const gb = G.map.cities.filter((c) => c.island === 'gb');
            const ie = G.map.cities.filter((c) => c.island === 'ie');
            G.step = 3;
            G.phase = Phase.Building;
            G.players.forEach((p, i) => {
                p.cities = (i < 2 ? gb : ie).map((c) => ({ name: c.name, position: i % 2 }));
                p.money = 500; // money is never what stops them
                p.passed = i !== 3;
            });
            if (leaveOneOpen) {
                G.players[1].cities.pop(); // player 1 could still build that GB city's second house
            }
            G.currentPlayers = [3];
            G.players[3].availableMoves = availableMoves(G, G.players[3]);
            return G;
        };

        const stuck = move(lockedOnIslands(false), { name: MoveName.Pass, data: true } as Move, 3);
        expect(stuck.phase, 'nobody can build: the game ends').to.equal(Phase.GameEnd);
        expect(stuck.log.some((l) => l.type === 'event' && /No player can build another city/.test(l.event))).to.be
            .true;

        const open = move(lockedOnIslands(true), { name: MoveName.Pass, data: true } as Move, 3);
        expect(open.phase, 'one player can still build: the game goes on').to.equal(Phase.Bureaucracy);

        // 9999 marks "never": a stuck player who saved that much used to be able to build there.
        const rich = lockedOnIslands(false);
        rich.players[0].money = 20000;
        expect(availableMoves(rich, rich.players[0])[MoveName.Build], 'nothing is ever offered at 9999').to.be
            .undefined;
    });

    it('should remove uranium plant 17 from the Australia deck and keep the five mines', () => {
        // Australia replaces the six uranium plants with mines: plant 17 is removed
        // from the deck entirely, while 11/23/28/34/39 stay in (and behave as
        // uranium mines). Use 5P so no low-player-count deck reduction can randomly
        // drop a mine.
        for (const variant of ['recharged', 'original'] as const) {
            const G = setup(5, { map: 'Australia', variant, randomizeMap: false }, `australia-deck-${variant}`);

            const allNumbers = new Set<number>([
                ...G.actualMarket.map((p) => p.number),
                ...G.futureMarket.map((p) => p.number),
                ...G.powerPlantsDeck.map((p) => p.number),
            ]);

            expect(allNumbers.has(17), `Australia ${variant}: plant 17 removed`).to.be.false;
            for (const mine of [11, 23, 28, 34, 39]) {
                expect(allNumbers.has(mine), `Australia ${variant}: mine ${mine} present`).to.be.true;
            }
        }
    });

    it('should cap Australia connection costs at 20 (general connection), incl. jumps to disconnected regions', () => {
        // Use 5P so all five regions are in play (Red/WA is otherwise droppable).
        const G = setup(5, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-build-cap');
        G.phase = Phase.Building;
        G.step = 1;

        const player = G.players[0];
        player.money = 100;
        player.cities = [{ name: 'Perth', position: 0 }];

        const builds = availableMoves(G, player)[MoveName.Build] as { name: string; price: number }[];
        const priceOf = (name: string) => builds.find((b) => b.name === name)?.price;

        // Reachable within WA: the Perth–Bunbury edge is 4, below the 20 cap, so the
        // real path is paid — 4 connection + 10 first-slot = 14.
        expect(priceOf('Bunbury'), 'Bunbury (cheap, reachable)').to.equal(14);

        // Sydney is in a different region with no inter-region edge to WA, so dijkstra
        // reports it unreachable; the general connection caps the jump at 20 —
        // 20 connection + 10 first-slot = 30.
        expect(priceOf('Sydney 1'), 'Sydney 1 (disconnected, capped)').to.equal(30);
    });

    it('should not count Australia uranium mines toward the 3-power-plant limit', () => {
        const G = setup(5, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-mine-cap');
        G.phase = Phase.Auction;
        const player = G.players[0];

        // 3 real power plants + 2 mines: still only "3 plants" for the hand limit,
        // so no forced discard is offered.
        player.powerPlants = [
            getPowerPlant(3),
            getPowerPlant(4),
            getPowerPlant(5),
            getPowerPlant(11),
            getPowerPlant(23),
        ];
        expect(availableMoves(G, player)[MoveName.DiscardPowerPlant], '3 plants + 2 mines').to.be.undefined;

        // Sanity: 4 real power plants still trips the limit (mines didn't disable it).
        player.powerPlants = [getPowerPlant(3), getPowerPlant(4), getPowerPlant(5), getPowerPlant(6)];
        const discardable = availableMoves(G, player)[MoveName.DiscardPowerPlant];
        expect(discardable, '4 real plants').to.not.be.undefined;
        // And a mine is never a discard candidate.
        player.powerPlants = [
            getPowerPlant(3),
            getPowerPlant(4),
            getPowerPlant(5),
            getPowerPlant(6),
            getPowerPlant(11),
        ];
        expect(availableMoves(G, player)[MoveName.DiscardPowerPlant]).to.not.include(11);
    });

    it('should have moveAI discard a legal candidate when a mine is held first', () => {
        const G = setup(4, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-ai-discard');
        G.phase = Phase.Auction;
        G.currentPlayers = [0];
        const player = G.players[0];

        // Mine 11 bought first, then four real plants: the over-limit discard
        // prompt fires, but neither the mine nor the just-bought plant is a legal
        // candidate. dropPlayer() auto-plays exactly this prompt through moveAI
        // when a player times out, so an illegal AI pick throws in the drop path.
        player.powerPlants = [
            getPowerPlant(11),
            getPowerPlant(19),
            getPowerPlant(20),
            getPowerPlant(22),
            getPowerPlant(25),
        ];
        player.availableMoves = availableMoves(G, player);
        const candidates = player.availableMoves[MoveName.DiscardPowerPlant]!;
        expect(candidates, 'mine and just-bought plant are never candidates').to.deep.equal([19, 20, 22]);

        const after = moveAI(G, 0);
        const remaining = after.players[0].powerPlants.map((p) => p.number);
        expect(remaining, 'discarded the weakest legal candidate').to.deep.equal([11, 20, 22, 25]);
    });

    it('should not let Australia uranium mines power cities in Bureaucracy', () => {
        const G = setup(5, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-mine-power');
        G.phase = Phase.Bureaucracy;
        const player = G.players[0];

        // Two mines, fully fuelled — they must still never be offered as a way to
        // power cities (mines produce uranium for sale instead; that is session 3).
        player.powerPlants = [getPowerPlant(11), getPowerPlant(23)];
        player.powerPlantsNotUsed = [11, 23];
        player.uraniumLeft = 10;
        player.uraniumCapacity = 10;

        const moves = availableMoves(G, player);
        expect(moves[MoveName.UsePowerPlant], 'mines offered to power cities').to.be.undefined;
        expect(moves[MoveName.Pass], 'can still pass Bureaucracy').to.not.be.undefined;
    });

    it('should start the Australia uranium-mine market full and only on Australia', () => {
        const G = setup(5, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-uranium-init');
        expect(G.uraniumMineMarket).to.deep.equal([2, 2, 2, 2, 2, 2]);

        const other = setup(5, { map: 'South Africa', variant: 'recharged', randomizeMap: false }, 'sa-uranium-init');
        expect(other.uraniumMineMarket, 'non-Australia has no uranium-mine market').to.be.undefined;
    });

    it('should pay nothing for Australia uranium while the market is full (round 1)', () => {
        const G = setup(5, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-uranium-full');
        const player = G.players[0];
        player.money = 0;
        player.powerPlants = [getPowerPlant(11), getPowerPlant(23)]; // mines powering 2 + 3

        const sale = sellUraniumMine(G, player);
        expect(sale.income, 'no empty slot to sell into').to.equal(0);
        expect(sale.mines).to.equal(2);
        expect(player.money).to.equal(0);
        expect(G.uraniumMineMarket).to.deep.equal([2, 2, 2, 2, 2, 2]);
    });

    it('should remove Australia uranium tokens from the cheapest filled slots on resupply', () => {
        const G = setup(5, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-uranium-remove');
        // Full market: removing 3 empties the $2 column (2 tokens), then one $3 token.
        expect(resupplyUraniumMine(G, 3)).to.equal(3);
        expect(G.uraniumMineMarket).to.deep.equal([0, 1, 2, 2, 2, 2]);

        // Removal is capped by the tokens actually present.
        G.uraniumMineMarket = [0, 0, 0, 0, 0, 1];
        expect(resupplyUraniumMine(G, 5)).to.equal(1);
        expect(G.uraniumMineMarket).to.deep.equal([0, 0, 0, 0, 0, 0]);
    });

    it('should sell Australia uranium at the highest empty price and place one token per mine', () => {
        const G = setup(5, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-uranium-sell');
        const player = G.players[0];
        player.money = 0;
        // $2 and $3 columns empty, $4–$7 full. Highest empty price is $3.
        G.uraniumMineMarket = [0, 0, 2, 2, 2, 2];
        player.powerPlants = [getPowerPlant(11), getPowerPlant(23)]; // power 2 + 3 = 5 cities

        const sale = sellUraniumMine(G, player);
        expect(sale.price).to.equal(3);
        expect(sale.income, '$3 × 5 cities').to.equal(15);
        expect(player.money).to.equal(15);
        // Two tokens placed on the highest empty slots (both into the $3 column).
        expect(G.uraniumMineMarket).to.deep.equal([0, 2, 2, 2, 2, 2]);
    });

    it('should sell Australia uranium in player order, draining the top price first', () => {
        const G = setup(5, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-uranium-order');
        // Only one empty slot left, at $7.
        G.uraniumMineMarket = [2, 2, 2, 2, 2, 1];

        const first = G.players[0];
        first.money = 0;
        first.powerPlants = [getPowerPlant(34)]; // powers 5
        const firstSale = sellUraniumMine(G, first);
        expect(firstSale.price, 'first seller takes $7').to.equal(7);
        expect(first.money, '$7 × 5').to.equal(35);
        expect(G.uraniumMineMarket).to.deep.equal([2, 2, 2, 2, 2, 2]); // now full

        const second = G.players[1];
        second.money = 0;
        second.powerPlants = [getPowerPlant(39)]; // powers 6
        const secondSale = sellUraniumMine(G, second);
        expect(secondSale.income, 'market full: later seller earns nothing').to.equal(0);
        expect(second.money).to.equal(0);
    });

    it('should apply the Australia Step 3 CO2 tax by shifting resource prices to $3–$10', () => {
        const G = setup(5, { map: 'Australia', variant: 'recharged', randomizeMap: false }, 'australia-co2');
        const shifted = [3, 3, 3, 4, 4, 4, 5, 5, 5, 6, 6, 6, 7, 7, 7, 8, 8, 8, 9, 9, 9, 10, 10, 10];

        expect(G.coalPrices![0], 'standard $1–$8 before Step 3').to.equal(1);

        applyAustraliaStep3Shift(G);
        expect(G.coalPrices).to.deep.equal(shifted);
        expect(G.oilPrices).to.deep.equal(shifted);
        expect(G.garbagePrices).to.deep.equal(shifted);
        // A full coal market now sells its cheapest cube at $3, not $1.
        expect(G.coalPrices![G.coalPrices!.length - G.coalMarket]).to.equal(3);

        // Idempotent: a second call must not double-shift.
        applyAustraliaStep3Shift(G);
        expect(G.coalPrices).to.deep.equal(shifted);

        // Non-Australia maps are untouched.
        const sa = setup(5, { map: 'South Africa', variant: 'recharged', randomizeMap: false }, 'sa-co2');
        applyAustraliaStep3Shift(sa);
        expect(sa.coalPrices![0]).to.equal(1);
    });

    it('should set Bremen Step 2 and end-game thresholds (and set up) for every player count', () => {
        const step2 = [5, 5, 5, 5, 4];
        const endGame = [13, 13, 13, 12, 11];
        for (let pc = 2; pc <= 6; pc++) {
            const G = setup(
                pc,
                { map: 'Bremen', variant: 'recharged', randomizeMap: false },
                `bremen-thresholds-${pc}`
            );
            expect(G.citiesToStep2, `Bremen ${pc}P Step 2`).to.equal(step2[pc - 2]);
            expect(G.citiesToEndGame, `Bremen ${pc}P end game`).to.equal(endGame[pc - 2]);
            expect(
                G.players.some((p) => p.availableMoves && Object.keys(p.availableMoves).length > 0),
                `Bremen ${pc}P ready`
            ).to.be.true;
        }
    });

    it('should remove the Bremen banned plants (incl. all nuclear) and use no uranium', () => {
        const baseBanned = [11, 17, 23, 28, 34, 36, 38, 39, 46];
        // 2–4P additionally box 31 and 50; check a low and a high player count.
        for (const pc of [2, 5]) {
            const G = setup(pc, { map: 'Bremen', variant: 'recharged', randomizeMap: false }, `bremen-deck-${pc}`);
            const allNumbers = new Set<number>([
                ...G.actualMarket.map((p) => p.number),
                ...G.futureMarket.map((p) => p.number),
                ...G.powerPlantsDeck.map((p) => p.number),
            ]);
            for (const n of baseBanned) {
                expect(allNumbers.has(n), `Bremen ${pc}P: plant ${n} removed`).to.be.false;
            }
            if (pc <= 4) {
                expect(allNumbers.has(31), `Bremen ${pc}P: plant 31 removed`).to.be.false;
                expect(allNumbers.has(50), `Bremen ${pc}P: plant 50 removed`).to.be.false;
            }
            // The opening market is drawn from the ≤15 weak pool.
            expect(
                [...G.actualMarket, ...G.futureMarket].every((p) => p.number <= 15),
                `Bremen ${pc}P: market is weak-pool`
            ).to.be.true;
        }
        // No uranium token is ever in play on Bremen.
        const G = setup(5, { map: 'Bremen', variant: 'recharged', randomizeMap: false }, 'bremen-uranium');
        expect(G.map.startingSupply![3], 'Bremen uranium supply').to.equal(0);
        // The printed track holds only two cubes per resource at $7 and $8,
        // so a full market is 22 cubes and coal starts exactly full.
        for (const track of [G.coalPrices!, G.oilPrices!, G.garbagePrices!]) {
            expect(track, 'Bremen $7/$8 hold two cubes').to.deep.equal([
                1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 5, 6, 6, 6, 7, 7, 8, 8,
            ]);
        }
        expect(G.coalMarket, 'Bremen coal market starts full').to.equal(22);
        expect(G.oilMarket, 'Bremen oil fills $3–$8').to.equal(16);
        expect(G.garbageMarket, 'Bremen garbage fills $3–$8').to.equal(16);
    });

    it('should build the Bremen deck: eight low plants to the market, one on top, the rest shuffled in', () => {
        // Players asked whether Bremen was stacking every low ("plug") plant on top of
        // the deck. It follows the recharged setup: eight open the market, one is
        // placed on top of the deck and the leftovers are shuffled into it. This pins
        // that structure — and that the leftovers really do land all over the deck.
        const leftoverPositions = new Set<number>();
        for (const pc of [2, 3, 4, 5, 6]) {
            for (const seed of ['a', 'b', 'c', 'd']) {
                const G = setup(
                    pc,
                    { map: 'Bremen', variant: 'recharged', randomizeMap: false },
                    `bremen-plugs-${pc}-${seed}`
                );
                const market = [...G.actualMarket, ...G.futureMarket];
                const deck = G.powerPlantsDeck.map((p) => p.number);
                expect(market.length, `Bremen ${pc}P: opening market of 8`).to.equal(8);
                expect(
                    market.every((p) => p.number <= 15),
                    `Bremen ${pc}P: market is low plants`
                ).to.be.true;
                expect(deck[deck.length - 1], `Bremen ${pc}P: Step 3 on the bottom`).to.equal(99);
                // No player-count reduction beyond Bremen's own removals (9, plus 31
                // and 50 for 2–4 players).
                expect(market.length + deck.length, `Bremen ${pc}P: deck size`).to.equal(
                    powerPlants.length - (pc <= 4 ? 11 : 9)
                );
                const low = deck.map((n, i) => (n <= 15 ? i : -1)).filter((i) => i >= 0);
                expect(low[0], `Bremen ${pc}P: one low plant guaranteed on top`).to.equal(0);
                low.slice(1).forEach((i) => leftoverPositions.add(i));
            }
        }
        expect(leftoverPositions.size, 'leftover low plants are spread through the deck').to.be.greaterThan(5);
    });

    it('should price Bremen builds by summed district costs (node-weighted, asymmetric)', () => {
        // 5P so all five regions (all 25 districts) are in play.
        const G = setup(5, { map: 'Bremen', variant: 'recharged', randomizeMap: false }, 'bremen-build-cost');
        G.phase = Phase.Building;
        G.step = 1;
        const player = G.players[0];
        player.money = 100;

        // From a network in Seehausen, the rulebook example: connecting Gröpelingen
        // costs 25 — path Seehausen → Höfen (transit, 9) → Gröpelingen (8) = 17 in
        // district costs, plus the first house (8). Höfen itself is a neighbour: 9 + 8.
        player.cities = [{ name: 'Seehausen', position: 0 }];
        let builds = availableMoves(G, player)[MoveName.Build] as { name: string; price: number }[];
        expect(builds.find((b) => b.name === 'Höfen')?.price, 'Seehausen → Höfen').to.equal(17);
        expect(builds.find((b) => b.name === 'Gröpelingen')?.price, 'Seehausen → Gröpelingen (rulebook)').to.equal(25);

        // Asymmetry: from Höfen, connecting Seehausen pays Seehausen's own cost (14) +
        // its first house (8, a small district) = 22, not the 17 of the reverse trip.
        player.cities = [{ name: 'Höfen', position: 0 }];
        builds = availableMoves(G, player)[MoveName.Build] as { name: string; price: number }[];
        expect(builds.find((b) => b.name === 'Seehausen')?.price, 'Höfen → Seehausen (asymmetric)').to.equal(22);
    });

    it('should set Manhattan end-game thresholds, stay in Step 1, and set up for every player count', () => {
        const endGame = [18, 17, 17, 15, 14];
        for (let pc = 2; pc <= 6; pc++) {
            const G = setup(
                pc,
                { map: 'Manhattan', variant: 'recharged', randomizeMap: false },
                `manhattan-thresholds-${pc}`
            );
            expect(G.citiesToEndGame, `Manhattan ${pc}P end game`).to.equal(endGame[pc - 2]);
            expect(G.step, `Manhattan ${pc}P starts in Step 1`).to.equal(1);
            expect(
                G.players.some((p) => p.availableMoves && Object.keys(p.availableMoves).length > 0),
                `Manhattan ${pc}P ready`
            ).to.be.true;
        }
    });

    it('should box the Manhattan Step 3 card + 2–3P plants and keep uranium in play', () => {
        for (const pc of [2, 5]) {
            const G = setup(
                pc,
                { map: 'Manhattan', variant: 'recharged', randomizeMap: false },
                `manhattan-deck-${pc}`
            );
            const allNumbers = new Set<number>([
                ...G.actualMarket.map((p) => p.number),
                ...G.futureMarket.map((p) => p.number),
                ...G.powerPlantsDeck.map((p) => p.number),
            ]);
            // The opening 8-card market is drawn from the ≤15 plug pool.
            expect(
                [...G.actualMarket, ...G.futureMarket].every((p) => p.number <= 15),
                `Manhattan ${pc}P: market is plug-pool`
            ).to.be.true;
            // 2–3 players box plants 20, 22, 37; 4–6 players keep them in the deck.
            for (const n of [20, 22, 37]) {
                expect(allNumbers.has(n), `Manhattan ${pc}P: plant ${n} present?`).to.equal(pc > 3);
            }
        }
        // Manhattan uses uranium (unlike Bremen): the supply is the full 12 cubes.
        const G = setup(5, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-uranium');
        expect(G.map.startingSupply![3], 'Manhattan uranium supply').to.equal(12);
    });

    it('should price Manhattan builds by a flat 5 per transited space + the building cost', () => {
        const G = setup(5, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-build-cost');
        G.phase = Phase.Building;
        G.step = 1;
        const player = G.players[0];
        player.money = 200;

        // Geometry-agnostic: derive cases from the live map graph so the test holds as
        // the Session-3 board is refined. adj = the street-adjacency of every space.
        const cities = G.map.cities;
        const priceOf = (name: string) => cities.find((c) => c.name === name)!.slotCosts![0];
        const adj: Record<string, string[]> = {};
        for (const c of cities) adj[c.name] = [];
        for (const con of G.map.connections) {
            adj[con.nodes[0]].push(con.nodes[1]);
            adj[con.nodes[1]].push(con.nodes[0]);
        }

        // First house: any empty space costs exactly its own building cost.
        player.cities = [];
        let builds = availableMoves(G, player)[MoveName.Build] as { name: string; price: number }[];
        for (const c of cities) {
            expect(builds.find((b) => b.name === c.name)?.price, `first house ${c.name}`).to.equal(priceOf(c.name));
        }

        // Find A - N0 (adjacent) - C (two hops, not itself adjacent to A).
        let A = '';
        let N0 = '';
        let C = '';
        search: for (const a of cities) {
            for (const n of adj[a.name]) {
                const c = adj[n].find((x) => x !== a.name && !adj[a.name].includes(x));
                if (c) {
                    A = a.name;
                    N0 = n;
                    C = c;
                    break search;
                }
            }
        }
        expect(A, 'found an A-N0-C chain in the board graph').to.not.equal('');

        // From a one-space network at A: every direct neighbour costs only its building
        // cost (adjacent, no transit); the two-hop space C costs its building cost + a
        // single flat-5 transit.
        player.cities = [{ name: A, position: 0 }];
        builds = availableMoves(G, player)[MoveName.Build] as { name: string; price: number }[];
        for (const N of adj[A]) {
            expect(builds.find((b) => b.name === N)?.price, `${A} -> ${N} (adjacent)`).to.equal(priceOf(N));
        }
        expect(builds.find((b) => b.name === C)?.price, `${A} -> ${C} (one transit)`).to.equal(priceOf(C) + 5);

        // One house per space: if another player holds neighbour N0, it drops out.
        G.players[1].cities = [{ name: N0, position: 0 }];
        builds = availableMoves(G, player)[MoveName.Build] as { name: string; price: number }[];
        expect(
            builds.find((b) => b.name === N0),
            `${N0} occupied -> not buildable`
        ).to.be.undefined;
    });

    it('should drive the Manhattan market lifecycle through both deck depletions', () => {
        const mkt = (...nums: number[]): PowerPlant[] => nums.map((n) => getPowerPlant(n));
        const nums = (plants: PowerPlant[]): number[] => plants.map((p) => p.number).sort((a, b) => a - b);
        const base = () =>
            setup(4, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-lifecycle');

        // Stage 0: the two highest future-market plants go to the recycle pile (not
        // the box) and the market refills from the deck, staying at eight.
        let G = base();
        G.actualMarket = mkt(3, 4, 5, 6);
        G.futureMarket = mkt(7, 8, 9, 10);
        G.powerPlantsDeck = mkt(11, 12, 13, 14, 15, 16);
        G.manhattanRecyclePile = [];
        G.manhattanDepletion = 0;
        applyManhattanMarketLifecycle(G);
        expect(G.manhattanDepletion, 'stage 0 stays stage 0 while the deck has cards').to.equal(0);
        expect(nums(G.manhattanRecyclePile!), 'two biggest future plants set aside').to.deep.equal([9, 10]);
        expect(G.actualMarket.length + G.futureMarket.length, 'market refilled to 8').to.equal(8);
        expect(G.powerPlantsDeck.length, 'two plants drawn from the deck').to.equal(4);
        expect(
            [...G.actualMarket, ...G.futureMarket].some((p) => p.number === 9 || p.number === 10),
            '9 and 10 are off the market'
        ).to.be.false;

        // First depletion: deck empty + a recycle pile exists → reshuffle the pile
        // into a fresh deck, advance to stage 1, and refill the market.
        G = base();
        G.actualMarket = mkt(3, 4, 5, 6);
        G.futureMarket = mkt(7, 8, 9, 10);
        G.powerPlantsDeck = [];
        G.manhattanRecyclePile = mkt(16, 17, 18);
        G.manhattanDepletion = 0;
        applyManhattanMarketLifecycle(G);
        expect(G.manhattanDepletion, 'first depletion → stage 1').to.equal(1);
        expect(G.manhattanRecyclePile!.length, 'recycle pile emptied into the deck').to.equal(0);
        expect(G.actualMarket.length + G.futureMarket.length, 'market refilled to 8 after reshuffle').to.equal(8);
        // Pile was [16,17,18] + peeled [9,10] = 5 cards; two were drawn to refill.
        expect(G.powerPlantsDeck.length, 'three of the five recycled cards remain').to.equal(3);

        // Stage 1: the single highest future plant rotates to the bottom of the deck.
        G = base();
        G.actualMarket = mkt(3, 4, 5, 6);
        G.futureMarket = mkt(7, 8, 9, 10);
        G.powerPlantsDeck = mkt(20, 21);
        G.manhattanRecyclePile = [];
        G.manhattanDepletion = 1;
        applyManhattanMarketLifecycle(G);
        expect(G.manhattanDepletion, 'stage 1 stays stage 1 while the deck has cards').to.equal(1);
        expect(G.actualMarket.length + G.futureMarket.length, 'market still 8').to.equal(8);
        expect(G.manhattanRecyclePile!.length, 'no recycle pile in stage 1').to.equal(0);
        expect(G.powerPlantsDeck[G.powerPlantsDeck.length - 1].number, 'plant 10 rotated under the deck').to.equal(10);

        // Second depletion: deck empties again → the whole market becomes buyable
        // (everything collapses into the actual market) and we stay in Step 1. The
        // collapse must SORT the combined market: this is the "whole display is now
        // buyable" moment, and a regression that skipped the sort would leave a plant
        // out of order — the live-game symptom that prompted this guard (a smaller
        // plant rendering after a larger one once everything became buyable). Seed an
        // out-of-order input (future 5 behind actual's 8) so the assertion is real.
        G = base();
        G.actualMarket = mkt(3, 4, 8);
        G.futureMarket = mkt(5);
        G.powerPlantsDeck = [];
        G.manhattanRecyclePile = [];
        G.manhattanDepletion = 1;
        applyManhattanMarketLifecycle(G);
        expect(G.manhattanDepletion, 'second depletion → stage 2').to.equal(2);
        expect(G.futureMarket.length, 'no future market once all plants are buyable').to.equal(0);
        expect(
            G.actualMarket.map((p) => p.number),
            'whole market is buyable AND sorted ascending (no out-of-order plant)'
        ).to.deep.equal([3, 4, 5, 8]);
        expect(G.step, 'Manhattan never advances past Step 1').to.equal(1);

        // Stage 2: any straggler left in the future market collapses in (sorted),
        // then the single cheapest plant is boxed for the endgame churn. Seed an
        // out-of-order straggler (future 6 behind actual's 9) to guard the sort here
        // too, and assert the surviving market stays in ascending order.
        G = base();
        G.actualMarket = mkt(3, 4, 5, 9);
        G.futureMarket = mkt(6);
        G.powerPlantsDeck = [];
        G.manhattanDepletion = 2;
        applyManhattanMarketLifecycle(G);
        expect(G.manhattanDepletion, 'stage 2 is terminal').to.equal(2);
        expect(G.futureMarket.length, 'stragglers collapse into the buyable market').to.equal(0);
        expect(
            G.actualMarket.map((p) => p.number),
            'smallest plant (3) boxed; the rest stay sorted ascending'
        ).to.deep.equal([4, 5, 6, 9]);
    });

    it('should start a fresh Manhattan deck mid-round when the draw deck runs dry in an auction', () => {
        const mkt = (...nums: number[]): PowerPlant[] => nums.map((n) => getPowerPlant(n));
        const base = () =>
            setup(5, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-midround-depletion');

        // Reproduces ManhattanJune28 (Mike's report): stage 0, the deck is empty
        // mid-auction with every big plant parked on the recycle pile, the buyable
        // market decayed to three (the "top row") and four sitting in the future market
        // (the "bottom row"). The next post-buy refill must NOT stall: it reshuffles the
        // recycle pile into a fresh deck (first depletion → stage 1), draws the one owed
        // replacement, and restores the cheapest-four-buyable split. Pre-fix addPowerPlant
        // early-returned on the empty deck and left the market frozen — "the new deck
        // should start, but it didn't."
        let G = base();
        G.actualMarket = mkt(19, 22, 23);
        G.futureMarket = mkt(31, 33, 37, 38);
        G.powerPlantsDeck = [];
        G.manhattanRecyclePile = mkt(46, 35, 39, 36, 44, 42, 40, 34, 50, 32);
        G.manhattanDepletion = 0;
        G.plantDiscountActive = false;
        addPowerPlant(G);
        expect(G.manhattanDepletion, 'deck ran dry → first depletion fires mid-round').to.equal(1);
        expect(G.manhattanRecyclePile!.length, 'recycle pile reshuffled into the deck').to.equal(0);
        expect(G.powerPlantsDeck.length, 'fresh deck exists (10 recycled − 1 drawn)').to.equal(9);
        expect(G.actualMarket.length + G.futureMarket.length, 'market refilled to 8').to.equal(8);
        expect(G.actualMarket.length, 'cheapest four are buyable again').to.equal(4);

        // Inert while the deck still has cards — no premature depletion.
        G = base();
        G.actualMarket = mkt(19, 22, 23, 31);
        G.futureMarket = mkt(33, 37, 38);
        G.powerPlantsDeck = mkt(40, 42);
        G.manhattanRecyclePile = mkt(50);
        G.manhattanDepletion = 0;
        applyManhattanDepletionOnEmptyDeck(G);
        expect(G.manhattanDepletion, 'deck still has cards → no depletion').to.equal(0);
        expect(G.powerPlantsDeck.length, 'deck untouched').to.equal(2);
        expect(G.manhattanRecyclePile!.length, 'recycle pile untouched').to.equal(1);

        // Stage 1, empty deck, no recycle pile → second depletion mid-round: noted, but the
        // market does NOT open yet. The rule: "starting with the next round".
        G = base();
        G.actualMarket = mkt(22, 30, 40);
        G.futureMarket = mkt(25);
        G.powerPlantsDeck = [];
        G.manhattanRecyclePile = [];
        G.manhattanDepletion = 1;
        applyManhattanDepletionOnEmptyDeck(G);
        expect(G.manhattanDepletion, 'stage 1 empty deck → second depletion').to.equal(2);
        expect(G.manhattanOpenPending, 'the whole market opens next round').to.equal(true);
        expect(
            G.futureMarket.map((p) => p.number),
            'future market untouched this round'
        ).to.deep.equal([25]);
    });

    it('should open the whole Manhattan market only from the round after the second depletion (ManhattanDec19)', () => {
        const mkt = (...nums: number[]): PowerPlant[] => nums.map((n) => getPowerPlant(n));
        const nums = (ps: PowerPlant[]) => ps.map((p) => p.number);
        const base = () =>
            setup(
                4,
                { map: 'Manhattan', variant: 'recharged', randomizeMap: false },
                'manhattan-dec19-open-next-round'
            );

        // ManhattanDec19, round 10 (the last round), mid-auction: the deck is empty in stage 1
        // and Dadbert has just bought 40 from 27 33 34 40 | 42 44 46 50. Pre-fix, the refill
        // opened the whole market at once (log: "the entire market is now buyable"), so 44,
        // 46 and 50 became buyable in the same round. By the rule they open from the NEXT
        // round, and 42 slides into the buyable four as the market's next plant up.
        let G = base();
        G.actualMarket = mkt(27, 33, 34);
        G.futureMarket = mkt(42, 44, 46, 50);
        G.powerPlantsDeck = [];
        G.manhattanRecyclePile = [];
        G.manhattanDepletion = 1;
        G.plantDiscountActive = false;
        addPowerPlant(G);
        expect(G.manhattanDepletion, 'second depletion').to.equal(2);
        expect(G.manhattanOpenPending, 'opening deferred to next round').to.equal(true);
        expect(nums(G.actualMarket), 'cheapest four buyable: 42 slides in').to.deep.equal([27, 33, 34, 42]);
        expect(nums(G.futureMarket), '44, 46, 50 not buyable this round').to.deep.equal([44, 46, 50]);
        const last = G.log[G.log.length - 1];
        expect(last.type == 'event' && last.event).to.contain('starting with the next round');

        // John then bought 42: the row still slides, still four buyable while plants remain.
        G.actualMarket = mkt(27, 33, 34);
        addPowerPlant(G);
        expect(nums(G.actualMarket), 'next plant up slides in again').to.deep.equal([27, 33, 34, 44]);
        expect(nums(G.futureMarket)).to.deep.equal([46, 50]);

        // That round's Bureaucracy: the whole market opens for the next round, then the
        // stage-2 churn boxes the smallest plant (the same churn as before the fix).
        applyManhattanMarketLifecycle(G);
        expect(G.manhattanOpenPending, 'resolved').to.equal(undefined);
        expect(nums(G.futureMarket), 'no future market').to.deep.equal([]);
        expect(nums(G.actualMarket), 'everything buyable, smallest boxed').to.deep.equal([33, 34, 44, 46, 50]);
        const events = G.log.filter((l) => l.type == 'event').map((l) => (l as { event: string }).event);
        expect(events).to.include('The entire market is now buyable.');

        // A game already in stage 2 from before the fix (no pending flag, market already
        // open): an empty-deck refill leaves the open market alone.
        G = base();
        G.actualMarket = mkt(33, 34, 44, 46, 50);
        G.futureMarket = [];
        G.powerPlantsDeck = [];
        G.manhattanRecyclePile = [];
        G.manhattanDepletion = 2;
        G.plantDiscountActive = false;
        addPowerPlant(G);
        expect(nums(G.actualMarket), 'legacy open market untouched').to.deep.equal([33, 34, 44, 46, 50]);
        expect(G.futureMarket).to.deep.equal([]);
    });

    it('should block Manhattan spaces by player count, transitable but unbuildable', () => {
        // Per-colour cost-tier plan (mirrors manhattan.ts blockSpaces). 4 players
        // block one colour, 2–3 players block two; 5–6 players block nothing.
        const tierTable: Record<number, number> = { 10: 3, 15: 3, 20: 2, 25: 2, 30: 2, 35: 2 };
        const expectedBlocked = (cities: { slotCosts?: number[] }[], colours: number): number => {
            let total = 0;
            for (const [priceStr, perColour] of Object.entries(tierTable)) {
                const avail = cities.filter((c) => c.slotCosts && c.slotCosts[0] === Number(priceStr)).length;
                total += Math.min(perColour * colours, avail);
            }
            return total;
        };

        // 5–6 players: full board, nothing blocked.
        for (const pc of [5, 6]) {
            const G = setup(
                pc,
                { map: 'Manhattan', variant: 'recharged', randomizeMap: false },
                `manhattan-block-${pc}`
            );
            expect(G.blockedCities ?? [], `Manhattan ${pc}P blocks nothing`).to.deep.equal([]);
        }

        // 2–4 players: the right number per the tier plan, all distinct, never the
        // top (40) tier, and two-colour counts (2–3P) at least the one-colour count.
        const counts: Record<number, number> = {};
        for (const pc of [2, 3, 4]) {
            const G = setup(
                pc,
                { map: 'Manhattan', variant: 'recharged', randomizeMap: false },
                `manhattan-block-${pc}`
            );
            const blocked = G.blockedCities ?? [];
            const colours = pc === 4 ? 1 : 2;
            expect(blocked.length, `Manhattan ${pc}P block count`).to.equal(expectedBlocked(G.map.cities, colours));
            expect(new Set(blocked).size, `Manhattan ${pc}P blocked spaces distinct`).to.equal(blocked.length);
            for (const name of blocked) {
                const cost = G.map.cities.find((c) => c.name === name)!.slotCosts![0];
                expect(cost, `Manhattan ${pc}P never blocks the 40 tier`).to.not.equal(40);
            }
            counts[pc] = blocked.length;
        }
        expect(counts[2], '2–3P (two colours) blocks at least as much as 4P').to.be.greaterThan(counts[4]);
        expect(counts[2], '2P and 3P block the same amount').to.equal(counts[3]);

        // Same seed → same blocked set (deterministic for replay).
        const a = setup(3, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-block-det');
        const b = setup(3, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-block-det');
        expect(a.blockedCities).to.deep.equal(b.blockedCities);

        // Transitable but unbuildable: blocking a space B makes B unbuildable, yet a
        // space C two hops away - whose only short path runs through B - stays reachable
        // by paying the flat-5 transit through the blocked B. Derived from the graph so
        // it holds as the board is refined.
        const G = setup(5, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-block-transit');
        G.phase = Phase.Building;
        G.step = 1;
        const cities = G.map.cities;
        const priceOf = (name: string) => cities.find((c) => c.name === name)!.slotCosts![0];
        const adj: Record<string, string[]> = {};
        for (const c of cities) adj[c.name] = [];
        for (const con of G.map.connections) {
            adj[con.nodes[0]].push(con.nodes[1]);
            adj[con.nodes[1]].push(con.nodes[0]);
        }
        // A-B adjacent; C adjacent to B, not to A, and B is the ONLY one of A's
        // neighbours adjacent to C - so C's cheapest route from A (2 hops, +5) transits B.
        let A = '';
        let B = '';
        let C = '';
        chain: for (const a of cities) {
            for (const b of adj[a.name]) {
                const c = adj[b].find(
                    (x) =>
                        x !== a.name &&
                        !adj[a.name].includes(x) &&
                        adj[a.name].filter((n) => adj[n].includes(x)).length === 1
                );
                if (c) {
                    A = a.name;
                    B = b;
                    C = c;
                    break chain;
                }
            }
        }
        expect(A, 'found an A-B-C chain where B is the only 2-hop connector for C').to.not.equal('');
        G.blockedCities = [B];
        const player = G.players[0];
        player.money = 500;
        player.cities = [{ name: A, position: 0 }];
        const builds = availableMoves(G, player)[MoveName.Build] as { name: string; price: number }[];
        expect(
            builds.find((b) => b.name === B),
            `blocked ${B} is unbuildable`
        ).to.be.undefined;
        expect(builds.find((b) => b.name === C)?.price, `${C} reachable transiting blocked ${B}`).to.equal(
            priceOf(C) + 5
        );
    });

    it('should grant a Manhattan discount buyer another purchase this phase (declinable in round 1)', () => {
        let G = setup(2, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-discount-bonus');
        expect(G.phase, 'starts in Auction').to.equal(Phase.Auction);
        expect(G.round, 'round 1').to.equal(1);
        expect(G.plantDiscountActive, 'discount active at setup').to.be.true;

        const buyer = G.currentPlayers[0];
        const other = G.players.find((p) => p.id !== buyer)!.id;
        const discounted = G.actualMarket[0].number;

        // Take the discounted plant: choose it, open at the discount floor of 1,
        // the other player passes the bid -> buyer wins it for 1.
        G = move(G, { name: MoveName.ChoosePowerPlant, data: discounted } as Move, buyer);
        G = move(G, { name: MoveName.Bid, data: 1 } as Move, buyer);
        G = move(G, { name: MoveName.Pass, data: true } as Move, other);

        expect(
            G.players[buyer].powerPlants.map((p) => p.number),
            'buyer got the discounted plant'
        ).to.include(discounted);
        // Buyer is owed the bonus purchase and is NOT yet done with the auction.
        expect(G.discountBonusPlayer, 'buyer owed the bonus').to.equal(buyer);
        expect(G.players[buyer].skipAuction, 'buyer still eligible').to.be.false;
        expect(G.currentPlayers[0], 'buyer acts again').to.equal(buyer);

        // The fix: round 1 normally forces a buy, but the bonus buyer may decline AND
        // may buy another plant.
        const bonusMoves = availableMoves(G, G.players[buyer]);
        expect(bonusMoves[MoveName.Pass], 'bonus is declinable even in round 1').to.not.be.undefined;
        expect(bonusMoves[MoveName.ChoosePowerPlant], 'bonus buyer may buy another plant').to.not.be.undefined;

        // Decline it: buyer is now done, flag clears, the auction moves to the other player.
        G = move(G, { name: MoveName.Pass, data: true } as Move, buyer);
        expect(G.discountBonusPlayer, 'flag cleared on decline').to.be.undefined;
        expect(G.players[buyer].skipAuction, 'buyer done after declining').to.be.true;
        expect(G.currentPlayers[0], 'other player must still buy (round 1)').to.equal(other);
    });

    it('should NOT grant a bonus purchase for a non-discounted Manhattan buy', () => {
        let G = setup(2, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-no-bonus');
        const buyer = G.currentPlayers[0];
        const other = G.players.find((p) => p.id !== buyer)!.id;
        // Choose a plant that is NOT the cheapest -> no discount applies.
        const plant = G.actualMarket[1].number;

        G = move(G, { name: MoveName.ChoosePowerPlant, data: plant } as Move, buyer);
        G = move(G, { name: MoveName.Bid, data: plant } as Move, buyer);
        G = move(G, { name: MoveName.Pass, data: true } as Move, other);

        expect(
            G.players[buyer].powerPlants.map((p) => p.number),
            'buyer got the chosen plant'
        ).to.include(plant);
        expect(G.discountBonusPlayer, 'no bonus for a non-discounted buy').to.be.undefined;
        expect(G.players[buyer].skipAuction, 'buyer done after a normal buy').to.be.true;
    });

    it('should not mistake an ordinary Deck 1 plant numbered 1 for a Manhattan discount purchase', () => {
        let G = setup(
            2,
            { map: 'Manhattan', variant: 'recharged', powerPlantDeck: 'deck1', randomizeMap: false },
            'manhattan-ordinary-plant-one'
        );
        G.round = 2;
        G.plantDiscountActive = false;
        G.actualMarket[0] = getPowerPlant(1, 'Manhattan', 'deck1');
        const buyer = G.currentPlayers[0];
        const other = G.players.find((player) => player.id !== buyer)!.id;
        G.players.forEach((player) => (player.money = 100));
        G.players[buyer].availableMoves = availableMoves(G, G.players[buyer]);

        G = move(G, { name: MoveName.ChoosePowerPlant, data: 1 } as Move, buyer);
        expect(G.minimunBid).to.equal(1);
        G = move(G, { name: MoveName.Bid, data: 1 } as Move, buyer);
        G = move(G, { name: MoveName.Pass, data: true } as Move, other);

        expect(G.players[buyer].powerPlants.map((plant) => plant.number)).to.include(1);
        expect(G.discountBonusPlayer, 'ordinary plant 1 grants no bonus').to.be.undefined;
        expect(G.players[buyer].skipAuction, 'buyer done after ordinary buy').to.be.true;
    });

    it('should not grow the Manhattan market when a discount-bonus buy forces a discard', () => {
        let G = setup(2, { map: 'Manhattan', variant: 'recharged', randomizeMap: false }, 'manhattan-overcap-bonus');
        // Put player 0 at the 2P plant cap (4) with high plants that are NOT in the
        // opening market, and make it their uncontested turn with the discount live.
        // Buying the discounted plant pushes them to 5 -> forced discard.
        const p0 = G.players[0];
        p0.money = 100;
        p0.powerPlants = [getPowerPlant(42), getPowerPlant(44), getPowerPlant(46), getPowerPlant(50)];
        G.players[1].skipAuction = true;
        G.plantDiscountActive = true;
        G.round = 2;
        G.currentPlayers = [0];
        G.chosenPowerPlant = undefined;

        const before = G.actualMarket.length + G.futureMarket.length;
        const discounted = G.actualMarket[0].number;
        G = move(G, { name: MoveName.ChoosePowerPlant, data: discounted } as Move, 0);

        // Over the cap now -> must discard; the bonus is still owed.
        expect(G.discountBonusPlayer, 'still owed the bonus after the discount buy').to.equal(0);
        const discardable = (availableMoves(G, G.players[0])[MoveName.DiscardPowerPlant] ?? []) as number[];
        expect(discardable.length, 'over the cap -> must discard a plant').to.be.greaterThan(0);

        G = move(G, { name: MoveName.DiscardPowerPlant, data: discardable[0] } as Move, 0);

        // The market must NOT have grown: one plant bought + one refilled = net zero.
        // (Regression: the bonus branch used to refill here AND in the discard handler.)
        expect(G.actualMarket.length + G.futureMarket.length, 'market unchanged by buy+discard').to.equal(before);
        expect(G.discountBonusPlayer, 'bonus still owed after discarding').to.equal(0);
    });

    it('should limit Bremen small districts to two networks', () => {
        const G = setup(5, { map: 'Bremen', variant: 'recharged', randomizeMap: false }, 'bremen-small-cap');
        G.phase = Phase.Building;
        G.step = 3; // 3 slots open by step, so only the small district's own 2-slot limit binds
        const player = G.players[0];
        player.money = 100;
        player.cities = [{ name: 'Walle', position: 0 }];
        // Two other players already occupy Findorff (small, 2 slots) and Mitte (full, 3).
        G.players[1].cities = [
            { name: 'Findorff', position: 1 },
            { name: 'Mitte', position: 1 },
        ];
        G.players[2].cities = [
            { name: 'Findorff', position: 2 },
            { name: 'Mitte', position: 2 },
        ];

        const builds = availableMoves(G, player)[MoveName.Build] as { name: string; price: number }[];
        const priceOf = (name: string) => builds.find((b) => b.name === name)?.price;
        // Findorff is full at two networks — no third slot for this player.
        expect(priceOf('Findorff') === undefined || priceOf('Findorff') === 9999, 'Findorff small, full').to.be.true;
        // Mitte still has its third slot (20): connection 1 + 20 = 21.
        expect(priceOf('Mitte'), 'Mitte third slot').to.equal(21);
    });

    it('should draft regions when chooseRegions is set, then start the auction', () => {
        const numPlayers = 5;
        const G0 = setup(numPlayers, { map: 'Germany', chooseRegions: true, fastBid: false }, 'cr-seed');

        // Setup enters the draft holding the FULL map; nothing filtered yet.
        const allRegions = new Set(G0.map.cities.map((c) => c.region));
        const regionsNeeded = G0.regionDraft!.regionsNeeded;
        expect(G0.phase).to.equal(Phase.RegionSelection);
        expect(regionsNeeded).to.equal(5); // 5 players use 5 regions
        expect(allRegions.size).to.be.greaterThan(regionsNeeded); // otherwise no real choice
        expect(G0.currentPlayers).to.deep.equal([0]);

        // The first picker may choose any region.
        const firstMoves = G0.players[0].availableMoves![MoveName.ChooseRegion]!;
        expect(new Set(firstMoves)).to.deep.equal(allRegions);

        // Drive the draft: each current player picks the first legal region.
        let G = G0;
        const picks: string[] = [];
        const pickOrder: number[] = [];
        while (G.phase === Phase.RegionSelection) {
            const picker = G.currentPlayers[0];
            pickOrder.push(picker);
            const options = G.players[picker].availableMoves![MoveName.ChooseRegion]!;
            expect(options.length, 'the current picker always has at least one legal region').to.be.greaterThan(0);
            const region = options[0];
            picks.push(region);
            G = move(G, { name: MoveName.ChooseRegion, data: region } as Move, picker);
        }

        // Draft completed straight into the auction.
        expect(G.phase).to.equal(Phase.Auction);
        expect(G.regionDraft).to.be.undefined;
        expect(picks.length).to.equal(regionsNeeded);

        // Players picked in seating order (5 regions, 5 players -> one each).
        expect(pickOrder).to.deep.equal([0, 1, 2, 3, 4]);

        // Map filtered to exactly the picked regions, and every kept connection lies
        // entirely within them.
        const finalRegions = new Set(G.map.cities.map((c) => c.region));
        expect(finalRegions).to.deep.equal(new Set(picks));
        const cityRegion = new Map(G.map.cities.map((c) => [c.name, c.region]));
        for (const con of G.map.connections) {
            for (const node of con.nodes) {
                expect(finalRegions.has(cityRegion.get(node)!), node).to.be.true;
            }
        }

        // The game is playable: the starting player can act in the auction.
        expect(G.currentPlayers).to.deep.equal([0]);
        expect(G.players[0].availableMoves![MoveName.ChoosePowerPlant]).to.exist;
    });

    it('should draft in seating order, wrapping for 2 players (chooseRegions)', () => {
        const G0 = setup(2, { map: 'Germany', chooseRegions: true, fastBid: false }, 'cr-2p');
        expect(G0.regionDraft!.regionsNeeded).to.equal(3); // 2 players use 3 regions

        let G = G0;
        const pickOrder: number[] = [];
        while (G.phase === Phase.RegionSelection) {
            const picker = G.currentPlayers[0];
            pickOrder.push(picker);
            const region = G.players[picker].availableMoves![MoveName.ChooseRegion]![0];
            G = move(G, { name: MoveName.ChooseRegion, data: region } as Move, picker);
        }

        // First player, second player, then first player again.
        expect(pickOrder).to.deep.equal([0, 1, 0]);
        expect(G.phase).to.equal(Phase.Auction);
        expect(new Set(G.map.cities.map((c) => c.region)).size).to.equal(3);
    });

    it('should restrict region picks to connected regions (chooseRegions)', () => {
        const G0 = setup(3, { map: 'Germany', chooseRegions: true, fastBid: false }, 'cr-seed2');
        expect(G0.phase).to.equal(Phase.RegionSelection);

        // Player 0 picks one region.
        const firstRegion = G0.players[0].availableMoves![MoveName.ChooseRegion]![0];
        const G1 = move(G0, { name: MoveName.ChooseRegion, data: firstRegion } as Move, 0);

        // Player 1's options exclude the picked region and are all legally connected
        // (Germany has no UK/Australia exception).
        const options = G1.players[1].availableMoves![MoveName.ChooseRegion]!;
        expect(options.length).to.be.greaterThan(0);
        expect(options).to.not.include(firstRegion);
        const graph = computeRegionGraph(G1.map);
        for (const region of options) {
            expect(regionPickable('Germany', graph, [firstRegion], region), region).to.be.true;
        }
    });

    it('should replay a chooseRegions draft deterministically', () => {
        const opts: GameOptions = { map: 'Germany', chooseRegions: true, fastBid: false };
        const seed = 'cr-replay';

        // Play the draft, recording each pick.
        let G = setup(4, opts, seed);
        const draftMoves: { player: number; data: string }[] = [];
        while (G.phase === Phase.RegionSelection) {
            const picker = G.currentPlayers[0];
            const region = G.players[picker].availableMoves![MoveName.ChooseRegion]![0];
            draftMoves.push({ player: picker, data: region });
            G = move(G, { name: MoveName.ChooseRegion, data: region } as Move, picker);
        }

        // Re-run setup with the same seed and replay the recorded picks.
        let G2 = setup(4, opts, seed);
        for (const m of draftMoves) {
            G2 = move(G2, { name: MoveName.ChooseRegion, data: m.data } as Move, m.player);
        }

        expect(G2.phase).to.equal(Phase.Auction);
        expect(G2.map.cities.map((c) => c.name).sort()).to.deep.equal(G.map.cities.map((c) => c.name).sort());
    });

    it('should keep the Japan free jump available even when owned cities span multiple network components', () => {
        // 5 players so all five Japan regions are in play (Sapporo sits in Brown).
        const G = setup(5, { map: 'Japan', variant: 'recharged', randomizeMap: false }, 'japan-free-jump');
        G.phase = Phase.Building;
        G.step = 1;
        G.round = 3; // any round past the first, where the free jump becomes a choice
        const player = G.players[0];
        player.money = 100;
        player.usedFreeJump = false;
        // Yokohama and Kofu connect only THROUGH unowned cities (Tokyo, Saitama), so
        // countNetworks() sees two components — the exact shape that used to wrongly hide
        // the free jump even though the player never spent it.
        player.cities = [
            { name: 'Yokohama', position: 0 },
            { name: 'Kofu', position: 0 },
        ];

        const builds = availableMoves(G, player)[MoveName.Build] as {
            name: string;
            price: number;
            freeJump?: boolean;
        }[];
        const sapporoJump = builds.find((b) => b.name === 'Sapporo' && b.freeJump === true);
        expect(sapporoJump, 'Sapporo offered as a free jump').to.not.be.undefined;
        expect(sapporoJump!.price, 'free jump pays the slot cost only (10 in Step 1)').to.equal(10);
    });

    it('should stop offering the Japan free jump once it has been spent', () => {
        const G = setup(5, { map: 'Japan', variant: 'recharged', randomizeMap: false }, 'japan-free-jump-used');
        G.phase = Phase.Building;
        G.step = 1;
        G.round = 3;
        const player = G.players[0];
        player.money = 100;
        player.usedFreeJump = true;
        player.cities = [
            { name: 'Yokohama', position: 0 },
            { name: 'Kofu', position: 0 },
        ];

        const builds = availableMoves(G, player)[MoveName.Build] as {
            name: string;
            price: number;
            freeJump?: boolean;
        }[];
        expect(
            builds.some((b) => b.freeJump === true),
            'no free-jump entries after the jump is used'
        ).to.be.false;
    });

    it('should restrict the Japan first house to a starting city even when the player skipped round 1', () => {
        // Player builds nothing in round 1; in round 2 their first house must still be
        // one of the six starting cities (the cities.length===0 rule is not round-gated).
        const G = setup(5, { map: 'Japan', variant: 'recharged', randomizeMap: false }, 'japan-skip-r1');
        G.phase = Phase.Building;
        G.step = 1;
        G.round = 2;
        const player = G.players[0];
        player.money = 100;
        player.usedFreeJump = false;
        player.cities = [];

        const builds = availableMoves(G, player)[MoveName.Build] as {
            name: string;
            price: number;
            freeJump?: boolean;
        }[];
        expect(builds.map((b) => b.name).sort(), 'only the six starting cities are offered').to.deep.equal(
            ['Fukuoka', 'Kobe', 'Osaka', 'Sapporo', 'Tokyo', 'Yokohama'].sort()
        );
        expect(
            builds.every((b) => b.freeJump !== true),
            'the initial placement is never a free jump'
        ).to.be.true;
    });

    it('should keep then spend the Japan free jump for a player who skipped round 1', () => {
        const G = setup(5, { map: 'Japan', variant: 'recharged', randomizeMap: false }, 'japan-skip-r1-jump');
        G.phase = Phase.Building;
        G.step = 1;
        G.round = 2;
        const player = G.players[0];
        player.money = 100;
        player.usedFreeJump = false;
        player.cities = [];

        // Initial placement in round 2 — must NOT consume the jump.
        G.currentPlayers = [0];
        player.availableMoves = availableMoves(G, player);
        const tokyo = (player.availableMoves[MoveName.Build] as { name: string; price: number }[]).find(
            (b) => b.name === 'Tokyo'
        )!;
        move(G, { name: MoveName.Build, data: tokyo }, 0);
        expect(player.usedFreeJump, 'initial placement keeps the jump').to.be.false;

        // Second build offers the jump into another starting city.
        player.availableMoves = availableMoves(G, player);
        const osaka = (
            player.availableMoves[MoveName.Build] as { name: string; price: number; freeJump?: boolean }[]
        ).find((b) => b.name === 'Osaka' && b.freeJump === true)!;
        expect(osaka, 'free jump offered for the second build').to.not.be.undefined;
        move(G, { name: MoveName.Build, data: osaka }, 0);
        expect(player.usedFreeJump, 'jump consumed on the free-jump build').to.be.true;
    });

    it('should cap Japan round 1 at two houses (initial placement plus the free jump)', () => {
        const G = setup(5, { map: 'Japan', variant: 'recharged', randomizeMap: false }, 'japan-r1-cap');
        G.phase = Phase.Building;
        G.step = 1;
        G.round = 1;
        const player = G.players[0];
        player.money = 100;
        player.usedFreeJump = false;
        player.cities = [];

        // House 1 (initial placement) and house 2 (auto free jump).
        G.currentPlayers = [0];
        player.availableMoves = availableMoves(G, player);
        const h1 = (player.availableMoves[MoveName.Build] as { name: string; price: number }[]).find(
            (b) => b.name === 'Tokyo'
        )!;
        move(G, { name: MoveName.Build, data: h1 }, 0);
        player.availableMoves = availableMoves(G, player);
        const h2 = (player.availableMoves[MoveName.Build] as { name: string; price: number }[]).find(
            (b) => b.name === 'Osaka'
        )!;
        move(G, { name: MoveName.Build, data: h2 }, 0);
        expect(player.usedFreeJump, 'second round-1 build consumes the jump').to.be.true;

        // No third build may be offered in round 1 — the jump is spent.
        const builds3 = availableMoves(G, player)[MoveName.Build];
        expect(builds3, 'no further builds offered in round 1 after the jump is spent').to.be.undefined;
    });

    it('should draft player colors when chooseColors is set, then start the auction', () => {
        const numPlayers = 4;
        const G0 = setup(numPlayers, { map: 'Germany', chooseColors: true, fastBid: false }, 'cc-seed');

        expect(G0.phase).to.equal(Phase.ColorSelection);
        expect(G0.colorDraft!.picked).to.deep.equal([]);
        expect(G0.currentPlayers).to.deep.equal([0]);

        // The first picker sees the full palette.
        const firstOptions = G0.players[0].availableMoves![MoveName.ChooseColor]!;
        expect(firstOptions.length).to.equal(6);

        let G = G0;
        const pickOrder: number[] = [];
        const picks: string[] = [];
        while (G.phase === Phase.ColorSelection) {
            const picker = G.currentPlayers[0];
            pickOrder.push(picker);
            const options = G.players[picker].availableMoves![MoveName.ChooseColor]!;
            // Already-taken colors are never offered again.
            for (const taken of picks) expect(options).to.not.include(taken);
            const color = options[0];
            picks.push(color);
            G = move(G, { name: MoveName.ChooseColor, data: color } as Move, picker);
        }

        // Each player picked exactly once, in seating order.
        expect(pickOrder).to.deep.equal([0, 1, 2, 3]);
        // Colors recorded per player and all distinct.
        expect(G.players.map((p) => p.color)).to.deep.equal(picks);
        expect(new Set(picks).size).to.equal(numPlayers);

        // No region draft -> straight into a playable auction.
        expect(G.phase).to.equal(Phase.Auction);
        expect(G.colorDraft).to.be.undefined;
        expect(G.currentPlayers).to.deep.equal([0]);
        expect(G.players[0].availableMoves![MoveName.ChoosePowerPlant]).to.exist;
    });

    it('should leave colors unset and skip the color draft by default', () => {
        const G = setup(4, { map: 'Germany', fastBid: false }, 'cc-default');
        expect(G.phase).to.equal(Phase.Auction);
        expect(G.colorDraft).to.be.undefined;
        expect(G.players.every((p) => p.color === undefined)).to.be.true;
    });

    it('should run the color draft before the region draft when both options are set', () => {
        const G0 = setup(3, { map: 'Germany', chooseColors: true, chooseRegions: true, fastBid: false }, 'cc-cr');
        expect(G0.phase).to.equal(Phase.ColorSelection);
        expect(G0.regionDraft, 'region draft is pending but inactive during the color draft').to.exist;
        // Capture before play — move() mutates in place, so the draft clears this later.
        const regionsNeeded = G0.regionDraft!.regionsNeeded;
        const allRegions = new Set(G0.map.cities.map((c) => c.region));

        let G = G0;
        // Colors first.
        while (G.phase === Phase.ColorSelection) {
            const picker = G.currentPlayers[0];
            const color = G.players[picker].availableMoves![MoveName.ChooseColor]![0];
            G = move(G, { name: MoveName.ChooseColor, data: color } as Move, picker);
        }

        // Color draft hands off to the region draft, full map still intact.
        expect(G.phase).to.equal(Phase.RegionSelection);
        expect(G.players.every((p) => !!p.color)).to.be.true;
        expect(new Set(G.map.cities.map((c) => c.region))).to.deep.equal(allRegions);

        // Regions next.
        while (G.phase === Phase.RegionSelection) {
            const picker = G.currentPlayers[0];
            const region = G.players[picker].availableMoves![MoveName.ChooseRegion]![0];
            G = move(G, { name: MoveName.ChooseRegion, data: region } as Move, picker);
        }

        expect(G.phase).to.equal(Phase.Auction);
        expect(new Set(G.map.cities.map((c) => c.region)).size).to.equal(regionsNeeded);
        expect(G.players.every((p) => !!p.color)).to.be.true;
    });

    it('should reorder players by plants after a contested round 1 auction (Manhattan)', () => {
        // Regression (reported on ManhattanJune28): round-1 player order is set by the
        // plants bought, but the reorder used to live only in the uncontested
        // ChoosePowerPlant branch. Manhattan's discount-bonus purchase lets round 1
        // finish via the contested/bonus completion path, which skipped the reorder
        // and left the seating order [0,1,2,3,4]. This deterministic auction ends
        // round 1 through that path; the reorder now happens in toResourcesPhase, the
        // single funnel into the resources phase, so it always runs.
        const moves: { player: number; move: Move }[] = [
            { player: 0, move: { name: MoveName.ChoosePowerPlant, data: 3 } },
            { player: 0, move: { name: MoveName.Bid, data: 1 } },
            { player: 1, move: { name: MoveName.Pass, data: true } },
            { player: 2, move: { name: MoveName.Bid, data: 2 } },
            { player: 3, move: { name: MoveName.Bid, data: 3 } },
            { player: 4, move: { name: MoveName.Pass, data: true } },
            { player: 0, move: { name: MoveName.Pass, data: true } },
            { player: 2, move: { name: MoveName.Bid, data: 4 } },
            { player: 3, move: { name: MoveName.Bid, data: 5 } },
            { player: 2, move: { name: MoveName.Pass, data: true } },
            { player: 0, move: { name: MoveName.ChoosePowerPlant, data: 8 } },
            { player: 0, move: { name: MoveName.Bid, data: 8 } },
            { player: 1, move: { name: MoveName.Pass, data: true } },
            { player: 2, move: { name: MoveName.Pass, data: true } },
            { player: 3, move: { name: MoveName.Bid, data: 9 } },
            { player: 4, move: { name: MoveName.Bid, data: 10 } },
            { player: 0, move: { name: MoveName.Pass, data: true } },
            { player: 3, move: { name: MoveName.Bid, data: 11 } },
            { player: 4, move: { name: MoveName.Bid, data: 12 } },
            { player: 3, move: { name: MoveName.Pass, data: true } },
            { player: 0, move: { name: MoveName.ChoosePowerPlant, data: 9 } },
            { player: 0, move: { name: MoveName.Bid, data: 9 } },
            { player: 1, move: { name: MoveName.Bid, data: 10 } },
            { player: 2, move: { name: MoveName.Pass, data: true } },
            { player: 3, move: { name: MoveName.Pass, data: true } },
            { player: 0, move: { name: MoveName.Pass, data: true } },
            { player: 0, move: { name: MoveName.ChoosePowerPlant, data: 7 } },
            { player: 0, move: { name: MoveName.Bid, data: 7 } },
            { player: 2, move: { name: MoveName.Pass, data: true } },
            { player: 3, move: { name: MoveName.Bid, data: 8 } },
            { player: 0, move: { name: MoveName.Bid, data: 9 } },
            { player: 3, move: { name: MoveName.Pass, data: true } },
            { player: 2, move: { name: MoveName.ChoosePowerPlant, data: 10 } },
            { player: 2, move: { name: MoveName.Bid, data: 10 } },
            { player: 3, move: { name: MoveName.Bid, data: 11 } },
            { player: 2, move: { name: MoveName.Bid, data: 12 } },
            { player: 3, move: { name: MoveName.Pass, data: true } },
            { player: 3, move: { name: MoveName.Pass, data: true } },
        ];

        let G = setup(5, { map: 'Manhattan', variant: 'recharged' }, 'cap1');
        for (const m of moves) {
            if (G.phase !== Phase.Auction) break;
            G = move(G, m.move as Move, m.player);
        }

        expect(G.phase).to.equal(Phase.Resources);

        // Round 1: no cities yet, so player order must be by largest plant descending
        // — never the untouched seating order.
        const largestPlant = G.playerOrder.map((id) => Math.max(...G.players[id].powerPlants.map((p) => p.number), -1));
        expect(largestPlant).to.deep.equal([...largestPlant].sort((a, b) => b - a));
        expect(G.playerOrder).to.not.deep.equal([0, 1, 2, 3, 4]);
        expect(G.playerOrder).to.deep.equal([2, 1, 4, 0, 3]);
    });

    // --- per-player clocks -------------------------------------------------

    const MINUTE = 60000;

    // Submits a Bid if one is offered, otherwise a Pass, stamped at time `t`.
    function bidOrPass(G: GameState, playerId: number, t: number): Move {
        const bids = G.players[playerId].availableMoves![MoveName.Bid];
        return bids && bids.length
            ? ({ name: MoveName.Bid, data: bids[0], time: t } as Move)
            : ({ name: MoveName.Pass, data: true, time: t } as Move);
    }

    it('should run every current player clock independently during simultaneous phases', () => {
        let G = setup(3, { map: 'Germany', fastBid: true }, 'clk');

        // With fastBid, opening an auction puts every eligible bidder on the clock
        // at the same instant.
        const plant = G.players[0].availableMoves![MoveName.ChoosePowerPlant]![0];
        G = move(G, { name: MoveName.ChoosePowerPlant, data: plant, time: 0 } as Move, 0);
        expect(G.currentPlayers.length, 'several players on the clock at once').to.be.greaterThan(1);
        expect(G.players.map((p) => p.clockStartedAt)).to.deep.equal([0, 0, 0]);

        // Each bidder answers after a different delay.
        G = move(G, bidOrPass(G, 1, 1 * MINUTE), 1);
        G = move(G, bidOrPass(G, 2, 10 * MINUTE), 2);
        G = move(G, bidOrPass(G, 0, 4 * MINUTE), 0);

        // Each is charged their OWN thinking time, not a share of the window.
        expect(G.players[0].totalTimeUsed).to.equal(4 * MINUTE);
        expect(G.players[1].totalTimeUsed).to.equal(1 * MINUTE);
        expect(G.players[2].totalTimeUsed).to.equal(10 * MINUTE);

        // So the sum legitimately exceeds the 10 minutes of wall clock that passed.
        const total = G.players.reduce((sum, p) => sum + p.totalTimeUsed, 0);
        expect(total).to.equal(15 * MINUTE);
        expect(total).to.be.greaterThan(10 * MINUTE);
    });

    it('should charge a player only for the stretch they were on the clock', () => {
        let G = setup(2, { map: 'Germany' }, 'clk-seq');

        // The opening move has no earlier timestamp to measure against, so it is
        // free — it just starts the clocks.
        const opener = G.currentPlayers[0];
        const plant = G.players[opener].availableMoves![MoveName.ChoosePowerPlant]![0];
        G = move(G, { name: MoveName.ChoosePowerPlant, data: plant, time: 0 } as Move, opener);
        expect(G.players[opener].totalTimeUsed).to.equal(0);

        // Whoever is on the clock now started at 0 and is charged their own delay.
        const next = G.currentPlayers[0];
        expect(G.players[next].clockStartedAt).to.equal(0);
        G = move(G, bidOrPass(G, next, 3 * MINUTE), next);
        expect(G.players[next].totalTimeUsed).to.equal(3 * MINUTE);
    });

    it('should leave the clocks untouched for moves without a timestamp', () => {
        let G = setup(2, { map: 'Germany' }, 'clk-nots');

        const opener = G.currentPlayers[0];
        const plant = G.players[opener].availableMoves![MoveName.ChoosePowerPlant]![0];
        G = move(G, { name: MoveName.ChoosePowerPlant, data: plant } as Move, opener);

        // AI / dropped-player moves carry no time and must not tick any clock.
        expect(G.players.every((p) => p.totalTimeUsed === 0)).to.be.true;
        expect(G.players.every((p) => p.clockStartedAt === undefined)).to.be.true;
    });

    it('should keep the clocks running across auto-played turns', () => {
        // Regression: moveAI used to submit moves without a timestamp, so no clock
        // ever started. Any human waiting after a bot or a dropped player's
        // auto-played turn sat on an un-started clock showing zero.
        let G = setup(3, { map: 'Germany' }, 'clk-ai');

        G = moveAI(G, G.currentPlayers[0]);

        // Whoever is on the clock now has it running, so their timer ticks.
        expect(G.currentPlayers.length).to.be.greaterThan(0);
        for (const id of G.currentPlayers) {
            expect(G.players[id].clockStartedAt, `player ${id} clock started`).to.be.a('number');
        }
    });

    it('should reproduce identical player times when the same moves are replayed', () => {
        // Times come from the moves, never from the system clock, so replaying a log
        // must rebuild exactly the same clocks.
        const playOut = () => {
            let G = setup(3, { map: 'Germany', fastBid: true }, 'clk-replay');
            const plant = G.players[0].availableMoves![MoveName.ChoosePowerPlant]![0];
            G = move(G, { name: MoveName.ChoosePowerPlant, data: plant, time: 0 } as Move, 0);
            G = move(G, bidOrPass(G, 1, 2 * MINUTE), 1);
            G = move(G, bidOrPass(G, 2, 7 * MINUTE), 2);
            G = move(G, bidOrPass(G, 0, 5 * MINUTE), 0);
            return G.players.map((p) => p.totalTimeUsed);
        };

        expect(playOut()).to.deep.equal(playOut());
    });

    // moveAI stopped being an internal-only helper when the platform started driving
    // live bot players through it (engine/index.ts re-export). These guard the two ways
    // it could hurt a real game from that seat.
    it('should let moveAI build for a player holding no power plants', () => {
        // Regression: the capacity sum used reduce() with no initial value, so an empty
        // powerPlants array threw "Reduce of empty array with no initial value" — killing
        // the bot / dropped-player turn instead of scoring zero capacity.
        const G = setup(3, { map: 'Germany' }, 'ai-build-no-plants');
        G.phase = Phase.Building;
        G.currentPlayers = [0];
        const player = G.players[0];
        player.powerPlants = [];
        player.availableMoves = availableMoves(G, player);

        expect(() => moveAI(G, 0)).to.not.throw();
    });

    it('should respect mandatory powering when autoplaying an India analysis seat', () => {
        const G = setup(3, { map: 'India', variant: 'recharged' }, 'india-mandatory-power');
        G.phase = Phase.Bureaucracy;
        G.currentPlayers = [0, 1];
        const player = G.players[0];
        player.isAI = false;
        player.cities = [];
        player.citiesPowered = 0;
        player.targetCitiesPowered = 1;
        player.powerPlants = [getPowerPlant(13)];
        player.powerPlantsNotUsed = [13];
        player.availableMoves = availableMoves(G, player);
        expect(player.availableMoves.Pass).to.be.undefined;
        expect(player.availableMoves.UsePowerPlant).to.have.length(1);
        const after = moveAI(G, 0);
        expect(after.players[0].powerPlantsNotUsed).not.to.include(13);
    });

    it('should not reorder the stored available moves when moveAI picks one', () => {
        // availableMoves lives on the game state and is served to clients; sorting it in
        // place to find the cheapest option silently rewrote what players are shown.
        const G = setup(3, { map: 'Germany' }, 'ai-build-no-sort');
        G.phase = Phase.Building;
        G.currentPlayers = [0];
        const player = G.players[0];
        // A network makes build prices vary with distance; without one every city costs
        // the same opening slot price and an in-place sort would be undetectable.
        player.money = 200;
        player.cities = [{ name: G.map.cities[0].name, position: 0 }];
        // Hold a plant so this test exercises the sort rather than tripping the
        // empty-reduce covered by the test above.
        player.powerPlants = [getPowerPlant(4)];
        player.availableMoves = availableMoves(G, player);

        const stored = player.availableMoves[MoveName.Build]!;
        const before = stored.map((c) => c.name);
        const prices = stored.map((c) => c.price);
        // Without this the test could pass on a list that was already price-ordered.
        expect(
            prices.some((p, i) => i > 0 && p < prices[i - 1]),
            'the natural city order is not already sorted by price, so an in-place sort would show'
        ).to.be.true;

        moveAI(G, 0);

        expect(
            stored.map((c) => c.name),
            'the stored Build list keeps its original order'
        ).to.deep.equal(before);
    });

    it('should finish dropping a player whose turn has no Pass available', async () => {
        // Round 1 forces a purchase, so dropPlayer cannot simply Pass — it auto-plays
        // through moveAI in a loop. Guards that the loop still terminates (it is now
        // bounded by MAX_AUTO_MOVES rather than running forever on a stuck state).
        let G = setup(3, { map: 'Germany' }, 'drop-no-pass');
        const dropped = G.currentPlayers[0];
        expect(G.players[dropped].availableMoves![MoveName.Pass], 'round 1 offers no Pass').to.be.undefined;

        G = await dropPlayer(G, dropped);

        expect(G.currentPlayers, 'the dropped player is no longer on the clock').to.not.include(dropped);
        expect(G.players[dropped].isDropped).to.be.true;
    });

    it('should spell the China cities as the printed board does', () => {
        // Issue #59: seven names were transcribed wrong. Asserted on the map module
        // rather than through setup(), because setup() trims cities by player count
        // and would quietly stop covering whichever names fell out of play.
        const names = chinaMap.cities.map((c) => c.name);

        for (const name of ["Qiqha'er", 'Qingdao', 'Baotou', "Ku'erle", "Xi'an", 'Guiyang', 'Yinchuan']) {
            expect(names, `${name} is on the map`).to.include(name);
        }

        for (const typo of ['Qiqhaer', 'Qingoad', 'Badtou', 'Kuerle', 'Xian', 'Chiyang', 'Yinchjan']) {
            expect(names, `the old spelling ${typo} is gone`).to.not.include(typo);
        }
    });

    it('should price the China Changchun–Jilin connection at 2', () => {
        // Issue #59: the file said 5; the printed board says 2.
        const link = chinaMap.connections.find(
            (c) => c.nodes.includes(ChinaCities.Changchun) && c.nodes.includes(ChinaCities.Jilin)
        );

        expect(link, 'Changchun–Jilin is connected').to.not.be.undefined;
        expect(link!.cost).to.equal(2);
    });

    it('should still set up a full China game after the renames', () => {
        // A rename that missed a reference would leave a connection pointing at a city
        // that no longer exists; region graph and setup both walk that list.
        const G = setup(6, { map: 'China', variant: 'recharged' }, 'china-rename-smoke');

        expect(G.map.name).to.equal('China');
        expect(G.players).to.have.length(6);

        const cityNames = G.map.cities.map((c) => c.name);
        for (const connection of G.map.connections) {
            for (const node of connection.nodes) {
                expect(cityNames, `connection endpoint ${node} exists`).to.include(node);
            }
        }
    });

    it('should stop refilling the two-player China market when the deck is empty or hidden', () => {
        for (const marketSize of [0, 1]) {
            const G = stripSecret(setup(2, { map: 'China', variant: 'original' }, 'china-hidden-deck'), 1);
            G.actualMarket = G.actualMarket.slice(0, marketSize);

            rebuildPlantMarketForChina(G);

            expect(G.actualMarket).to.have.lengthOf(marketSize);
            expect(G.step).to.equal(1);
        }
    });

    it('should draw all remaining plants even if they cannot fill the two-player China market', () => {
        const G = setup(2, { map: 'China', variant: 'original' }, 'china-short-deck');
        G.actualMarket = [];
        G.powerPlantsDeck = [getPowerPlant(7)];

        rebuildPlantMarketForChina(G);

        expect(G.actualMarket.map((p) => p.number)).to.deep.equal([7]);
        expect(G.powerPlantsDeck).to.have.lengthOf(0);
    });

    it('should still fill the two-player China market when cards are available', () => {
        const G = setup(2, { map: 'China', variant: 'original' }, 'china-full-deck');
        G.actualMarket = [];
        G.powerPlantsDeck = [getPowerPlant(7), getPowerPlant(8), getPowerPlant(10)];

        rebuildPlantMarketForChina(G);

        expect(G.actualMarket.map((p) => p.number)).to.deep.equal([7, 8]);
        expect(G.powerPlantsDeck.map((p) => p.number)).to.deep.equal([10]);
    });

    it('should hold the China market at four plants in Step 3 (#67)', () => {
        // RIO 573 China: "in Step 3, there are always 4 power plants in the power plant
        // market regardless of the number of players." Steps 1-2 hold the market at
        // players-1 — five at six players — so the Step 3 branch has to trim down, not
        // only fill up. Six players is the only count that can exceed four.
        const G = setup(6, { map: 'China', variant: 'recharged' }, 'china-step3-trim');
        G.step = 3;
        G.actualMarket = [5, 6, 7, 8, 9].map((n) => getPowerPlant(n));

        rebuildPlantMarketForChina(G);

        expect(G.actualMarket.length, 'Step 3 market is exactly four').to.equal(4);
        expect(
            G.actualMarket.map((p) => p.number),
            'the smallest plant is the one boxed'
        ).to.deep.equal([6, 7, 8, 9]);
    });

    it('should still fill the China Step 3 market up to four when it is short', () => {
        // The trim must not break the existing fill-up direction.
        const G = setup(6, { map: 'China', variant: 'recharged' }, 'china-step3-fill');
        G.step = 3;
        G.actualMarket = [getPowerPlant(5), getPowerPlant(6)];

        rebuildPlantMarketForChina(G);

        expect(G.actualMarket.length, 'topped back up to four').to.equal(4);
    });

    it('should not draw a plant when an over-capacity player discards resources without buying (#67)', () => {
        // The draw at the end of the discard chain is the refill for a PURCHASE. But
        // available-moves offers DiscardResources to any over-capacity player in the
        // auction phase, purchase or not — so a player carrying resources their plants
        // can no longer hold triggers a free plant into the market. On China that shows
        // as a fifth plant in a Step 3 market the rulebook pins at four; on every other
        // map the extra plant inflates the future market instead.
        let G = setup(4, { map: 'China', variant: 'recharged' }, 'china-spurious-refill');
        G.step = 3;
        G.phase = Phase.Auction;
        G.actualMarket = [30, 31, 32, 33].map((n) => getPowerPlant(n));
        G.futureMarket = [];
        G.chosenPowerPlant = undefined;

        // Nobody has bought anything this phase; this player is simply holding a coal
        // cube with no coal capacity left to hold it.
        const idx = G.players[0].id;
        const player = G.players[idx];
        player.coalLeft = 1;
        player.coalCapacity = 0;
        player.oilLeft = 0;
        player.oilCapacity = 0;
        player.hybridCapacity = 0;
        player.skipAuction = false;
        G.currentPlayers = [idx];
        player.availableMoves = availableMoves(G, player);

        expect(player.availableMoves[MoveName.DiscardResources], 'the over-capacity player is asked to discard').to.not
            .be.undefined;

        G = move(G, { name: MoveName.DiscardResources, data: ResourceType.Coal } as Move, idx);

        expect(G.actualMarket.length, 'a discard with no purchase behind it must not draw a plant').to.equal(4);
    });

    it('should not ask a player with no hybrid plant to discard a resource they do not hold', () => {
        // A hybrid plant's capacity is a shared tank, so one resource overflowing eats
        // into the other's headroom — but only if the player owns a hybrid plant.
        // available-moves used to skip that guard while the engine applied it, so a coal
        // overflow made the oil test fail too and offered a discard of oil the player
        // never had. The engine then decremented it past zero.
        const G = setup(3, { map: 'Germany' }, 'no-phantom-oil-discard');
        G.phase = Phase.Auction;

        const player = G.players[0];
        player.coalLeft = 2;
        player.coalCapacity = 0;
        player.oilLeft = 0;
        player.oilCapacity = 0;
        player.hybridCapacity = 0;
        G.currentPlayers = [player.id];

        const offered = availableMoves(G, player)[MoveName.DiscardResources];

        expect(offered, 'the coal overflow is still offered').to.deep.equal([ResourceType.Coal]);
    });

    it('should clear the whole overflow and return the cubes to the supply when auto-discarding', () => {
        // The DiscardResources handler used to step down by a single cube and drop it on
        // the floor. A player over by two stayed over by one, got prompted again later,
        // and that second discard drew a spurious plant (#67).
        let G = setup(3, { map: 'Germany' }, 'auto-discard-clears-overflow');
        G.phase = Phase.Auction;

        const idx = G.players[0].id;
        const player = G.players[idx];
        player.coalLeft = 3;
        player.coalCapacity = 0;
        player.oilLeft = 0;
        player.oilCapacity = 0;
        player.hybridCapacity = 0;
        G.currentPlayers = [idx];
        player.availableMoves = availableMoves(G, player);

        const supplyBefore = G.coalSupply;

        G = move(G, { name: MoveName.DiscardResources, data: ResourceType.Coal } as Move, idx);

        expect(G.players[idx].coalLeft, 'the player is left within capacity, not one cube over').to.equal(0);
        expect(G.coalSupply - supplyBefore, 'every discarded cube goes back to the supply').to.equal(3);
    });
    it('should let an India player pass when they cannot fire anything, target or not', () => {
        // India requires powering as many cities as possible, which was read as "you
        // may not pass below your target". A player who then runs out of fuel short of
        // that target was offered NOTHING: no plant, no pass. Bureaucracy is
        // simultaneous, so the whole table waits on a seat with nothing to click.
        //
        // Both halves need the player to actually OWN a plant that burns something:
        // with an empty hand, or a wind/nuclear plant that needs no fuel, the first
        // assertion would pass for the wrong reason.
        const seatWith = (fuel: number) => {
            const G = setup(2, { map: 'India', variant: 'recharged', randomizeMap: false }, 'india-deadlock');
            G.phase = Phase.Bureaucracy;
            const player = G.players[G.players[0].id];
            G.currentPlayers = [player.id];

            const burner = G.actualMarket
                .concat(G.futureMarket)
                .find((p) => p.type === PowerPlantType.Coal || p.type === PowerPlantType.Oil);
            expect(burner, 'the opening market always holds a coal or oil plant').to.not.be.undefined;

            player.powerPlants = [burner!];
            player.powerPlantsNotUsed = [burner!.number];
            player.coalLeft = fuel;
            player.oilLeft = fuel;
            player.citiesPowered = 0;
            player.targetCitiesPowered = 3;
            player.availableMoves = availableMoves(G, player);
            return player;
        };

        const dry = seatWith(0);
        expect(dry.availableMoves![MoveName.UsePowerPlant], 'no fuel, so its plant cannot be fired').to.be.undefined;
        expect(dry.availableMoves![MoveName.Pass], 'so passing has to be legal, or there is no legal move at all').to
            .not.be.undefined;

        // The requirement still bites while a plant CAN still be fired.
        const fed = seatWith(20);
        expect(fed.availableMoves![MoveName.UsePowerPlant], 'fuelled, so its plant can be fired').to.not.be.undefined;
        expect(fed.availableMoves![MoveName.Pass], 'and while one can, India still refuses the pass').to.be.undefined;
    });

    it('should only offer South Africa storage coal when nothing on the track is cheaper', () => {
        // Mike's ruling, 2026-08-24: you cannot reach past a cheap cube on the printed
        // track to pay $8 for a stored one. The track tops out at $8, so storage opens
        // once the market reaches its last band or empties. Mirrors USA recharged's
        // $8-from-supply, which was already gated on the market being bare.
        const seat = (coalMarket: number) => {
            const G = setup(2, { map: 'South Africa', variant: 'recharged', randomizeMap: false }, 'sa-storage');
            G.phase = Phase.Resources;
            const player = G.players[G.players[0].id];
            G.currentPlayers = [player.id];
            G.coalStorage = 6;
            G.coalMarket = coalMarket;
            player.money = 100;
            player.coalCapacity = 20;
            player.coalLeft = 0;
            player.availableMoves = availableMoves(G, player);
            const buys = player.availableMoves[MoveName.BuyResource] ?? [];
            return {
                storage: buys.some((b) => b.fromStorage),
                market: buys.some((b) => b.resource === ResourceType.Coal && !b.fromStorage),
                price: G.coalPrices
                    ? G.coalPrices[G.coalPrices.length - coalMarket]
                    : prices[ResourceType.Coal][prices[ResourceType.Coal].length - coalMarket],
            };
        };

        // A full track: the next cube is $1, so $8 storage is off the table.
        const cheap = seat(24);
        expect(cheap.price, 'a full track sells its next cube at $1').to.equal(1);
        expect(cheap.market, 'the market itself is buyable').to.be.true;
        expect(cheap.storage, 'and storage is not, while $1 coal is sitting there').to.be.false;

        // Down to the last band, where the track charges $8 too.
        const dear = seat(3);
        expect(dear.price, 'the last three cubes are the $8 band').to.equal(8);
        expect(dear.storage, 'nothing is cheaper now, so storage opens').to.be.true;

        // And an empty track leaves storage as the only coal there is.
        const bare = seat(0);
        expect(bare.market, 'no cubes left on the track').to.be.false;
        expect(bare.storage, 'storage is still there at $8').to.be.true;
    });
});
