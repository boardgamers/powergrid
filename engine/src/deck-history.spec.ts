import { expect } from 'chai';
import 'mocha';
import seedrandom from 'seedrandom';
import { deckBottomPlants, deckBottomShuffled, publicDeckHistory } from './deck-history';
import { ended, moveAI, setup } from './engine';
import { LogItem } from './log';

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

    const bottomOf = (...events: string[]) =>
        publicDeckHistory(events.map((event) => ({ type: 'event', event } as LogItem))).bottom;

    it('does not read a player name as a deck event', () => {
        const name = 'Putting Power Plant 12 on the bottom of the deck';
        expect(bottomOf(`${name} wins the bid and pays $5.`)).to.deep.equal([]);
        expect(bottomOf(`Ada ${name}. wins the bid and pays $5.`)).to.deep.equal([]);
        expect(bottomOf(`${name}.`, 'Starting Step 3 wins the bid and pays $5.')).to.deep.equal([12]);
        expect(bottomOf(`${name}.`, 'Power Plant 12 discarded. wins the bid and pays $5.')).to.deep.equal([12]);
    });

    it('reads the wording of older games', () => {
        expect(bottomOf('Putting Power Plant 12 on the bottom of the deck')).to.deep.equal([12]);
        expect(
            bottomOf(
                'Putting Power Plant 12 on the bottom of the deck.',
                'Step 3 will begin next phase, power plant 5 discarded.'
            )
        ).to.deep.equal([]);
        expect(bottomOf('Putting Power Plant 12 on the bottom of the deck.', 'Starting Step 3')).to.deep.equal([]);
    });

    it('stores the option to list them only when it is on', () => {
        expect(setup(3, { map: 'Germany' }, 'a').options).not.to.have.property('showDeckBottom');
        expect(setup(3, { map: 'Germany', showDeckBottom: false }, 'a')).to.deep.equal(
            setup(3, { map: 'Germany' }, 'a')
        );
        expect(setup(3, { map: 'Germany', showDeckBottom: true }, 'a').options.showDeckBottom).to.equal(true);
    });
});
