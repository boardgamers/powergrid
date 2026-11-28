import { expect } from 'chai';
import { availableMoves } from './available-moves';
import { addPowerPlant, applyTribute, calculateMaxCitiesPowered, endAuction, ended, moveAI, setup } from './engine';
import { GameState, Phase, Player, PowerPlant, PowerPlantType } from './gamestate';
import { map as paris } from './maps/paris';
import { MoveName } from './move';

const wind = (number: number, citiesPowered: number): PowerPlant => ({
    number,
    type: PowerPlantType.Wind,
    cost: 0,
    citiesPowered,
});

const offered = (G: GameState, player: Player) =>
    ((availableMoves(G, player)[MoveName.UsePowerPlant] ?? []) as { powerPlant: number }[]).map((m) => m.powerPlant);

/** Player 0 buys `plant` at auction in `step`, then the game moves on to that round's Bureaucracy. */
function buyThenBureaucracy(step: number, mapName = 'ParisCustom'): { G: GameState; player: Player } {
    const G = setup(3, { map: mapName as any, variant: 'original' }, 'permits');
    G.step = step;
    const player = G.players[0];
    player.powerPlants = [wind(13, 1)];
    player.cities = G.map.cities.slice(0, 5).map((c) => ({ name: c.name, position: 0 }));
    G.chosenPowerPlant = wind(27, 2);
    endAuction(G, player, 0);
    G.phase = Phase.Bureaucracy;
    player.powerPlantsNotUsed = player.powerPlants
        .filter((pp) => !player.permitPlants?.includes(pp.number))
        .map((pp) => pp.number);
    return { G, player };
}

describe('ParisCustom', () => {
    it('is never dealt by Random', () => {
        for (let s = 0; s < 300; s++) {
            for (const variant of ['original', 'recharged'] as const) {
                expect(setup(3, { map: 'Random', variant }, 'r' + s).map.name).to.not.equal('ParisCustom');
            }
        }
    });

    it('has 42 places in six regions, every place linked, no duplicate links', () => {
        const byRegion = new Map<string, number>();
        paris.cities.forEach((c) => byRegion.set(c.region, (byRegion.get(c.region) ?? 0) + 1));
        expect(paris.cities.length).to.equal(42);
        expect([...byRegion.values()].sort()).to.deep.equal([6, 6, 7, 7, 8, 8]);
        const names = new Set(paris.cities.map((c) => c.name));
        const seen = new Set<string>();
        const degree = new Map<string, number>();
        for (const l of paris.connections) {
            l.nodes.forEach((n) => expect(names.has(n), n).to.equal(true));
            const k = [...l.nodes].sort().join('|');
            expect(seen.has(k), k).to.equal(false);
            seen.add(k);
            l.nodes.forEach((n) => degree.set(n, (degree.get(n) ?? 0) + 1));
        }
        for (const n of names) expect(degree.get(n) ?? 0, n).to.be.at.least(1);
        expect(degree.get('Versailles')).to.equal(1);
    });

    describe('permits', () => {
        it('in Step 1 a plant bought powers the same round', () => {
            const { G, player } = buyThenBureaucracy(1);
            expect(player.permitPlants ?? []).to.deep.equal([]);
            expect(offered(G, player)).to.include(27);
            expect(calculateMaxCitiesPowered(G, player)).to.equal(3);
        });

        it('from Step 2 a plant bought waits for its permit: not offered, not counted', () => {
            for (const step of [2, 3]) {
                const { G, player } = buyThenBureaucracy(step);
                expect(player.permitPlants).to.deep.equal([27]);
                expect(offered(G, player)).to.deep.equal([13]);
                expect(calculateMaxCitiesPowered(G, player)).to.equal(1);
            }
        });

        it('only on Paris', () => {
            const { G, player } = buyThenBureaucracy(2, 'Germany');
            expect(player.permitPlants).to.equal(undefined);
            expect(offered(G, player)).to.include(27);
        });

        it('every permit is granted when the round ends, and full games still finish', () => {
            // The bots use unseeded randomness, so a single game may never see a permit: count across all of them.
            let permitsSeen = 0;
            for (const players of [2, 3, 4, 5, 6]) {
                for (const seed of ['a', 'b']) {
                    let G = setup(players, { map: 'ParisCustom', variant: 'original' }, seed);
                    let round = G.round;
                    for (let n = 0; n < 50000 && !ended(G); n++) {
                        const idx = G.players.findIndex((p) => p.availableMoves);
                        expect(idx, `stuck ${players}p ${seed}`).to.be.at.least(0);
                        G = moveAI(G, idx);
                        if (G.round != round) {
                            round = G.round;
                            for (const p of G.players) expect(p.permitPlants, `round ${round}`).to.equal(undefined);
                        }
                        if (G.phase == Phase.Bureaucracy) {
                            for (const p of G.players) {
                                for (const num of p.permitPlants ?? []) {
                                    permitsSeen++;
                                    expect(p.powerPlantsNotUsed).to.not.include(num);
                                }
                            }
                        }
                    }
                    expect(ended(G), `${players}p ${seed} ended`).to.equal(true);
                }
            }
            expect(permitsSeen, 'permits seen across all games').to.be.greaterThan(0);
        }).timeout(120000);
    });

    describe('la grève', () => {
        it('every staffed place carries a different drawable plant number; calm places and Versailles none', () => {
            const numbered = paris.cities.filter((c) => c.strike !== undefined);
            expect(numbered.length).to.equal(26);
            expect(new Set(numbered.map((c) => c.strike)).size).to.equal(26);
            expect(paris.cities.find((c) => c.name === 'Versailles')!.strike).to.equal(undefined);
            expect(paris.cities.find((c) => c.name === 'Place des Vosges')!.strike).to.equal(undefined);
        });

        it('a drawn plant puts its place on notice, and the notice becomes a strike next round', () => {
            const G = setup(6, { map: 'ParisCustom', variant: 'recharged' }, 'greve');
            const place = G.map.cities.find((c) => c.strike !== undefined)!;
            const at = G.powerPlantsDeck.findIndex((p) => Math.floor(p.number) === place.strike);
            expect(at, 'plant in deck').to.be.at.least(0);
            G.powerPlantsDeck.unshift(...G.powerPlantsDeck.splice(at, 1));
            addPowerPlant(G);
            expect(G.strikeNotice).to.deep.equal([place.name]);
            expect(G.strikes ?? []).to.deep.equal([]);
        });

        it('a place on strike takes no new houses, but the road through it stays open', () => {
            const G = setup(6, { map: 'ParisCustom', variant: 'original' }, 'greve-build');
            G.map = JSON.parse(JSON.stringify(paris));
            G.phase = Phase.Building;
            const player = G.players[0];
            G.currentPlayers = [player.id];
            player.money = 500;
            player.cities = [{ name: 'Louvre', position: 0 }];
            G.strikes = ['Sainte-Chapelle'];
            const builds = (availableMoves(G, player)[MoveName.Build] ?? []) as { name: string; price: number }[];
            expect(builds.find((b) => b.name === 'Sainte-Chapelle')).to.equal(undefined);
            // Notre-Dame is reached THROUGH Sainte-Chapelle (Louvre - Sainte-Chapelle 7 + the island road 5).
            const nd = builds.find((b) => b.name === 'Notre-Dame')!;
            expect(nd.price).to.equal(10 + 7 + 5);
        });

        it('in full games strikes happen, and nobody ever builds where the staff are out', () => {
            let struck = 0;
            for (const players of [3, 5]) {
                for (const seed of ['a', 'b', 'c']) {
                    let G = setup(players, { map: 'ParisCustom', variant: 'original' }, 'g' + seed);
                    let round = G.round;
                    for (let n = 0; n < 50000 && !ended(G); n++) {
                        const idx = G.players.findIndex((p) => p.availableMoves);
                        const before = new Set(G.players[idx].cities.map((c) => c.name));
                        const strikes = G.strikes ?? [];
                        G = moveAI(G, idx);
                        for (const c of G.players[idx].cities) {
                            if (!before.has(c.name))
                                expect(strikes, `${c.name} built during a strike`).to.not.include(c.name);
                        }
                        if (G.round != round) {
                            round = G.round;
                            struck += (G.strikes ?? []).length;
                        }
                    }
                    expect(ended(G)).to.equal(true);
                }
            }
            expect(struck, 'strikes across all games').to.be.greaterThan(0);
        }).timeout(120000);
    });

    describe('the Versailles tribute', () => {
        function court(step: number) {
            const G = setup(3, { map: 'ParisCustom', variant: 'original' }, 'tribute');
            G.map.tribute = { city: 'Versailles', collect: 2, pay: 2 };
            G.step = step;
            const [owner, a, b] = G.players;
            owner.cities = [{ name: 'Versailles', position: 0 }];
            owner.money = 50;
            a.money = 10;
            b.money = 1;
            return { G, owner, a, b };
        }

        it('is on the Paris map: Versailles, $2 in, $2 out', () => {
            expect(paris.tribute).to.deep.equal({ city: 'Versailles', collect: 2, pay: 2 });
        });

        it('in Step 1 the court collects $2 from each player, never more than they have', () => {
            const { G, owner, a, b } = court(1);
            applyTribute(G);
            expect([owner.money, a.money, b.money]).to.deep.equal([53, 8, 0]);
        });

        it('from Step 2 the Revolution: the owner pays $2 to each player', () => {
            for (const step of [2, 3]) {
                const { G, owner, a, b } = court(step);
                applyTribute(G);
                expect([owner.money, a.money, b.money]).to.deep.equal([46, 12, 3]);
            }
        });

        it('a broke owner pays only what they have, and nobody owns Versailles = nothing moves', () => {
            const { G, owner, a, b } = court(2);
            owner.money = 3;
            applyTribute(G);
            expect([owner.money, a.money, b.money]).to.deep.equal([0, 12, 2]);
            const quiet = court(1);
            quiet.owner.cities = [];
            applyTribute(quiet.G);
            expect([quiet.owner.money, quiet.a.money, quiet.b.money]).to.deep.equal([50, 10, 1]);
        });

        it('only maps with a tribute', () => {
            const G = setup(3, { map: 'Germany', variant: 'original' }, 'no-tribute');
            const before = G.players.map((p) => p.money);
            G.players[0].cities = [{ name: G.map.cities[0].name, position: 0 }];
            applyTribute(G);
            expect(G.players.map((p) => p.money)).to.deep.equal(before);
        });
    });
});
