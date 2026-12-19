import { expect } from 'chai';
import 'mocha';
import seedrandom from 'seedrandom';
import { createAnalysisScenario } from './analysis';
import { deckBottomPlants, deckBottomShuffled } from './deck-history';
import { ended, moveAI, reconstructState, setup, stripSecret } from './engine';
import { GameState } from './gamestate';
import { maps } from './maps';
const clone = (s: GameState): GameState => JSON.parse(JSON.stringify(s));
describe('ongoing analysis scenarios', function () {
    this.timeout(120000);
    for (const n of [2, 3, 4, 6])
        for (const map of maps)
            for (const variant of ['original', 'recharged'] as const) {
                it(`${n}p ${map.name} ${variant} preserves information and remains playable`, () => {
                    let live = setup(n, { map: map.name as any, variant, fastBid: true }, 'source');
                    for (let step = 0; step < 250 && !ended(live); step++) {
                        if (step % 25 === 0) {
                            const before = clone(live);
                            const other = clone(live);
                            other.seed = 'different';
                            other.powerPlantsDeck = [];
                            other.powerPlantDeckAfterStep3 = [];
                            other.hiddenLog = [];
                            delete other.automation;
                            for (const p of other.players)
                                if (p.id !== 0) {
                                    p.money += 500;
                                    p.bid += 100;
                                    p.lastMove = null;
                                }
                            const scenario = createAnalysisScenario(live, { player: 0, seed: 'fake' });
                            expect(scenario).to.deep.equal(createAnalysisScenario(other, { player: 0, seed: 'fake' }));
                            expect(clone(live)).to.deep.equal(before);
                            expect(scenario.players.map((p) => p.money)).to.deep.equal(
                                live.players.map((p) => p.money)
                            );
                            expect(scenario.powerPlantsDeck.length).to.equal(live.cardsLeft);
                            expect(new Set(scenario.powerPlantsDeck.map((p) => p.number)).size).to.equal(
                                scenario.cardsLeft
                            );
                            let branch = scenario;
                            for (let j = 0; j < 40 && !ended(branch); j++)
                                branch = moveAI(branch, branch.currentPlayers[0]);
                        }
                        live = moveAI(live, live.currentPlayers[0]);
                    }
                });
            }
});

describe('analysis information boundaries', () => {
    it('keeps only the requester bid and replaces every secret for a spectator', () => {
        let s = setup(3, { fastBid: true }, 'real-rng');
        s = moveAI(s, s.currentPlayers[0]);
        s = moveAI(s, s.currentPlayers[0]);
        const other = clone(s);
        other.seed = 'private-seed';
        other.powerPlantsDeck = [];
        other.hiddenLog = [];
        other.players.forEach((p) => {
            p.bid += 37;
            p.money += 1000;
            p.lastMove = null;
        });
        expect(createAnalysisScenario(s, { seed: 'simulation' })).to.deep.equal(
            createAnalysisScenario(other, { seed: 'simulation' })
        );
        const own = createAnalysisScenario(s, { player: 0, seed: 'simulation' });
        expect(own.players[0].bid).to.equal(s.players[0].bid);
        expect(own.players[0].money).to.equal(s.players[0].money);
        expect(own.hiddenLog).to.deep.equal([]);
        expect(own.automation).to.equal(undefined);
        expect(createAnalysisScenario(s, { seed: 'another' }).powerPlantsDeck).not.to.deep.equal(own.powerPlantsDeck);
    });
});

describe('public replay of shuffled decks', function () {
    this.timeout(120000);
    // A sampled deck's size varies with the deal, so the replay must not size it from a placeholder deal.
    for (const deck of ['shuffled', 'shuffledUnique'] as const)
        it(`China ${deck} replays with the real deck size through Step 3`, () => {
            const random = Math.random;
            Math.random = seedrandom('china-' + deck);
            try {
                for (const seed of ['a', 'b']) {
                    let live = setup(
                        3,
                        { map: 'China', variant: 'original', fastBid: true, powerPlantDeck: deck },
                        seed
                    );
                    for (let step = 0; step < 700 && !ended(live); step++) {
                        if (step % 20 === 19) {
                            const replay = reconstructState(clone(stripSecret(live, 0)));
                            expect(replay.cardsLeft).to.equal(live.cardsLeft);
                            expect(replay.actualMarket.map((p) => p.number)).to.deep.equal(
                                live.actualMarket.map((p) => p.number)
                            );
                            createAnalysisScenario(live, { player: 0, seed: 'branch' });
                        }
                        live = moveAI(live, live.currentPlayers[0]);
                    }
                }
            } finally {
                Math.random = random;
            }
        });
});

describe('deck bottom plants', () => {
    it('lists the plants put under the deck, in plant order once Step 3 shuffles them in', () => {
        const random = Math.random;
        let seenBottom = false;
        let seenShuffled = false;
        try {
            for (const seed of ['bottom', 'bottom2', 'bottom3', 'bottom4']) {
                Math.random = seedrandom(seed);
                let live = setup(4, { map: 'Germany', variant: 'recharged', fastBid: true }, seed);
                for (let step = 0; step < 900 && !ended(live); step++) {
                    const bottom = deckBottomPlants(live).map((p) => p.number);
                    const physical = live.powerPlantsDeck.map((p) => p.number);
                    if (deckBottomShuffled(live)) {
                        // Still in the deck, at no known place.
                        expect(bottom).to.deep.equal([...bottom].sort((a, b) => a - b));
                        bottom.forEach((n) => expect(physical).to.include(n));
                        seenShuffled = seenShuffled || bottom.length > 0;
                    } else {
                        // The real bottom of the deck, in order.
                        expect(physical.slice(physical.length - bottom.length)).to.deep.equal(bottom);
                        seenBottom = seenBottom || bottom.length > 0;
                    }
                    live = moveAI(live, live.currentPlayers[0]);
                }
            }
        } finally {
            Math.random = random;
        }
        expect(seenBottom).to.equal(true);
        expect(seenShuffled).to.equal(true);
    });
});
