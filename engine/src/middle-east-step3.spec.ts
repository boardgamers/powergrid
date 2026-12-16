import { expect } from 'chai';
import 'mocha';
import * as wrapper from '../wrapper';
import {
    addPowerPlant,
    getPowerPlant,
    MIDDLE_EAST_STEP3_CARD_FIRST,
    MIDDLE_EAST_STEP3_CARD_SECOND,
    reconstructionOptions,
    reconstructState,
    setup,
} from './engine';
import MiddleEast20261215 from './fixtures/MiddleEast20261215.json';
import MiddleEastStep3Card from './fixtures/MiddleEastStep3Card.json';
import { GameOptions, GameState, Phase, PowerPlantType } from './gamestate';
import { Move, MoveName } from './move';

// #183. The Middle East rulebook: "After drawing the Step 3 card for the first time, Step 2 will
// begin at the start of the next phase ... Shuffle the power plant stack with the remaining power
// plants and place the Step 3 card again face down below that stack. Continue with the actual
// phase by drawing a new power plant if necessary." And: "After drawing the Step 3 card for the
// second time, Step 3 will begin at the start of the next phase."

const pass: Move = { name: MoveName.Pass, data: true };
const STEP_3 = 99;
const numbers = (plants: { number: number }[]) => plants.map((p) => p.number);
const isGarbageOrUranium = (type: PowerPlantType) => type == PowerPlantType.Garbage || type == PowerPlantType.Uranium;

// Eric's Dec 4 game (MidEastAltD12326): Middle East, Deck 1, 6 players, created before the rule.
const live = MiddleEastStep3Card as unknown as GameState;
const withRule = { ...live, options: { ...live.options, middleEastStep3Card: true } } as GameState;
const LOG_FIRST_DRAW = 482; // the purchase whose replacement draw turns up the Step 3 card
const LOG_GARBAGE_UNDER = 501; // later in that auction: two garbage plants removed while still in Step 1

function lastPlayerIn(phase: Phase, step: 1 | 2): GameState {
    const G = setup(3, { map: 'Middle East', variant: 'recharged' }, 'middle-east-step-3');
    G.round = 5;
    G.step = step;
    G.phase = phase;
    G.currentPlayers = [0];
    G.players.forEach((p) => {
        p.passed = p.id !== 0;
        p.skipAuction = p.id !== 0;
        p.availableMoves = { [MoveName.Pass]: [true] };
    });
    // Only big coal plants on top, so the market around the card is easy to follow.
    const top = G.powerPlantsDeck.filter((p) => p.number != STEP_3 && !isGarbageOrUranium(p.type));
    G.powerPlantsDeck = [getPowerPlant(STEP_3), ...top];
    return G;
}

describe('Middle East Step 3 card (#183)', () => {
    it('is stored on new Middle East games only, and absent means the old behaviour', () => {
        expect(setup(4, { map: 'Middle East' }, 's').options.middleEastStep3Card).to.equal(true);
        expect(setup(4, { map: 'USA' }, 's').options.middleEastStep3Card).to.equal(undefined);
        expect(reconstructionOptions({ map: 'Middle East' } as GameOptions).middleEastStep3Card).to.equal(false);
        expect(live.options.middleEastStep3Card).to.equal(undefined);
    });

    it('replays a game created before the rule exactly as it was played', () => {
        const replayed = reconstructState(live, live.log.length);
        expect(replayed.log).to.deep.equal(live.log);
        expect(numbers(replayed.actualMarket)).to.deep.equal(numbers(live.actualMarket));
        expect(numbers(replayed.powerPlantsDeck)).to.deep.equal(numbers(live.powerPlantsDeck));
        // The old quirk is still there for this game: the card went back under in Step 2.
        expect(
            replayed.log.some(
                (l) => l.type == 'event' && l.event == 'Putting Power Plant 99 on the bottom of the deck.'
            )
        ).to.equal(true);
    });

    it("first draw in the auction: the card goes under the shuffled stack and a replacement is drawn (Eric's game)", () => {
        const before = reconstructState(withRule, LOG_FIRST_DRAW);
        expect(before.powerPlantsDeck[0].number).to.equal(STEP_3);

        const G = reconstructState(withRule, LOG_FIRST_DRAW + 1);
        expect(G.step).to.equal(1);
        expect(G.middleEastStep2Next).to.equal(true);
        expect(numbers([...G.actualMarket, ...G.futureMarket])).to.not.include(STEP_3);
        expect(G.actualMarket.length + G.futureMarket.length).to.equal(8);
        expect(G.powerPlantsDeck[G.powerPlantsDeck.length - 1].number).to.equal(STEP_3);
        // The stack under the card was the plants sent under during Step 1, shuffled.
        expect(numbers(G.powerPlantsDeck).slice(0, -1).sort()).to.deep.equal(
            numbers(before.powerPlantsDeck)
                .slice(1)
                .filter((n) => !numbers([...G.actualMarket, ...G.futureMarket]).includes(n))
                .sort()
        );
    });

    it('until Step 2 begins, garbage and uranium plants removed from the market go below the card', () => {
        const G = reconstructState(withRule, LOG_GARBAGE_UNDER + 1);
        expect(G.step).to.equal(1);
        const deck = G.powerPlantsDeck;
        const card = deck.findIndex((p) => p.number == STEP_3);
        const below = deck.slice(card + 1);
        expect(below.length).to.be.greaterThan(0);
        expect(below.every((p) => isGarbageOrUranium(p.type))).to.equal(true);
    });

    it('Step 2 begins when the auction ends: the two smallest plants leave, a plant drawn after each', async () => {
        const G = lastPlayerIn(Phase.Auction, 1);
        G.actualMarket.shift();
        addPowerPlant(G);
        expect(G.step).to.equal(1);
        expect(G.middleEastStep2Next).to.equal(true);
        G.plantDiscountActive = false; // the Recharged discount discard would come first
        const smallest = numbers(G.actualMarket).slice(0, 2);

        const result = await wrapper.move(G, pass, 0);
        expect(result.step).to.equal(2);
        expect(result.middleEastStep2Next).to.equal(undefined);
        const events = result.log.filter((l) => l.type == 'event').map((l) => (l.type == 'event' ? l.event : ''));
        expect(events).to.include.members(smallest.map((n) => `Power Plant ${n} discarded to start step 2.`));
        expect(result.actualMarket.length + result.futureMarket.length).to.equal(8);
        expect(numbers(result.actualMarket)).to.not.include.members(smallest);
        expect(result.powerPlantsDeck[result.powerPlantsDeck.length - 1].number).to.equal(STEP_3);
    });

    it('first draw in Bureaucracy: Step 2 begins with the next round', async () => {
        const G = lastPlayerIn(Phase.Bureaucracy, 1);
        const result = await wrapper.move(G, pass, 0);
        expect(result.step).to.equal(2);
        expect(result.phase).to.equal(Phase.Auction);
        expect(numbers([...result.actualMarket, ...result.futureMarket])).to.not.include(STEP_3);
        expect(result.powerPlantsDeck[result.powerPlantsDeck.length - 1].number).to.equal(STEP_3);
    });

    it('second draw in Step 2 Bureaucracy: Step 3 next phase, and the card never goes back under', async () => {
        const G = lastPlayerIn(Phase.Bureaucracy, 2);
        const result = await wrapper.move(G, pass, 0);
        expect(result.step).to.equal(3);
        expect(numbers([...result.actualMarket, ...result.futureMarket, ...result.powerPlantsDeck])).to.not.include(
            STEP_3
        );
        expect(
            result.log.some((l) => l.type == 'event' && l.event == 'Putting Power Plant 99 on the bottom of the deck.')
        ).to.equal(false);
        // Step 2's Bureaucracy took the biggest plant under; after the card turned up there is no second one.
        expect(
            result.log.filter((l) => l.type == 'event' && /on the bottom of the deck/.test(l.event))
        ).to.have.lengthOf(1);
    });

    it('second draw in the Step 2 auction: the card waits as the biggest plant, then Step 3 begins', async () => {
        const G = lastPlayerIn(Phase.Auction, 2);
        G.actualMarket.shift();
        addPowerPlant(G);
        expect(G.step).to.equal(2);
        expect(G.futureMarket[G.futureMarket.length - 1].number).to.equal(STEP_3);
        expect(numbers(G.actualMarket)).to.not.include(STEP_3);

        const result = await wrapper.move(G, pass, 0);
        expect(result.step).to.equal(3);
        expect(numbers([...result.actualMarket, ...result.futureMarket, ...result.powerPlantsDeck])).to.not.include(
            STEP_3
        );
    });

    it('both draws are logged, the second one too while the card waits in the auction', () => {
        const G = lastPlayerIn(Phase.Auction, 1);
        G.actualMarket.shift();
        addPowerPlant(G);
        expect(eventsOf(G).filter((e) => e == MIDDLE_EAST_STEP3_CARD_FIRST)).to.have.lengthOf(1);
        expect(eventsOf(G)).to.not.include(MIDDLE_EAST_STEP3_CARD_SECOND);

        const second = lastPlayerIn(Phase.Auction, 2);
        second.actualMarket.shift();
        addPowerPlant(second);
        expect(numbers(second.futureMarket)).to.include(STEP_3);
        expect(eventsOf(second).filter((e) => e == MIDDLE_EAST_STEP3_CARD_SECOND)).to.have.lengthOf(1);
        // The table chat keeps announcing step changes only (step-messages.spec.ts).
        expect(wrapper.messages(second).messages).to.deep.equal([]);
    });

    // Eric and Elliot's Dec 15 game (MiddleEast20261215), 6 players, under the rule. The pile
    // above the card ran out in the last Step 1 auction, so the card came up again at the start of
    // Step 2, between its two removals, and Step 3 followed at once. Only the log was silent.
    it("Eric and Elliot's game: the second draw is now in the log, and nothing else changes", () => {
        const game = MiddleEast20261215 as unknown as GameState;
        expect(game.options.middleEastStep3Card).to.equal(true);
        const replayed = reconstructState(game, game.log.length);

        const second = replayed.log.findIndex((l) => l.type == 'event' && l.event == MIDDLE_EAST_STEP3_CARD_SECOND);
        expect(second).to.be.greaterThan(0);
        const around = replayed.log.slice(second - 2, second + 4).map((l) => (l.type == 'event' ? l.event : 'move'));
        expect(around).to.deep.equal([
            'Starting Step 2, discarding the two smallest power plants.',
            'Power Plant 20 discarded to start step 2.',
            MIDDLE_EAST_STEP3_CARD_SECOND,
            'Power Plant 31 discarded to start step 2.',
            'Power Plant 38 drawn from the deck.',
            'Starting Step 3, Power Plant 36 discarded.',
        ]);

        // Without that one line, the replay is the game exactly as it was played.
        expect(replayed.log.filter((_, i) => i != second)).to.deep.equal(game.log);
        expect(numbers(replayed.actualMarket)).to.deep.equal(numbers(game.actualMarket));
        expect(replayed.step).to.equal(game.step);
        expect(eventsOf(replayed).filter((e) => e == MIDDLE_EAST_STEP3_CARD_FIRST)).to.have.lengthOf(1);
    });
});

function eventsOf(G: GameState): string[] {
    return G.log.map((l) => (l.type == 'event' ? l.event : '')).filter((e) => e);
}
