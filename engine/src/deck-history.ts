import { GameState, PowerPlant } from './gamestate';
import { LogItem } from './log';
import { labelledPlant, PLANT_LABEL_PATTERN } from './powerPlants';

// Each pattern matches a whole line: some lines start with a player's name, which must not read as a deck
// event. Older games' lines have no final period, or a lowercase "power plant".
const plantLine = (before: string, after: string) =>
    new RegExp(`^${before}Power Plant ${PLANT_LABEL_PATTERN}${after}\\.?$`, 'i');
const SET_ASIDE = plantLine('Setting ', ' aside on the recycle pile');
const TO_BOTTOM = plantLine('(?:Putting|Sending) ', ' (?:on|to) the bottom of the deck');
const DRAWN = plantLine('', ' (?:drawn from the deck(?: and discarded)?|discarded)');
const RECYCLE_RESHUFFLE = /^The draw deck is empty \u2014 reshuffling the recycle pile into a new deck\.$/;
const STACK_SHUFFLE = new RegExp(
    '^(?:' +
        [
            'Step 3 will begin next phase, power plant .* discarded',
            'Starting Step 3(?:, power plant .* discarded)?',
            'The Step 3 card is drawn for the second time: the stack is shuffled\\. Step 3 will begin next phase',
            'Step 2 will begin next phase, discarding two (?:power plants|lowest plants)',
        ].join('|') +
        ')\\.?$',
    'i'
);

/**
 * What the public log says about the deck. `bottom` holds the plants put under the
 * deck, in the order they went there (the last is the very bottom card). `recycled`
 * holds plants that went back into the unknown part of the deck: a later draw consumes
 * a bottom card, and Step 3 shuffles the surviving bottom cards back in. `shuffledIn`
 * holds the bottom cards the Step 3 shuffle mixed in that have not been drawn since.
 */
export function publicDeckHistory(log: LogItem[]): { bottom: number[]; recycled: Set<number>; shuffledIn: number[] } {
    const bottom: number[] = [];
    const recycled = new Set<number>();
    const shuffledIn: number[] = [];
    const recyclePile: number[] = [];
    for (const entry of log) {
        if (entry.type !== 'event') continue;
        const setAside = SET_ASIDE.exec(entry.event);
        if (setAside) recyclePile.push(labelledPlant(setAside[1], setAside[2]));
        const reshuffled = RECYCLE_RESHUFFLE.test(entry.event);
        const stackShuffled = STACK_SHUFFLE.test(entry.event);
        if (reshuffled) {
            recyclePile.forEach((number) => recycled.add(number));
            recyclePile.length = 0;
        }
        if (stackShuffled) shuffledIn.push(...bottom);
        if (reshuffled || stackShuffled) {
            bottom.forEach((number) => recycled.add(number));
            bottom.length = 0;
        }
        const rotation = TO_BOTTOM.exec(entry.event);
        if (rotation) {
            const number = labelledPlant(rotation[1], rotation[2]);
            const i = bottom.indexOf(number);
            if (i >= 0) bottom.splice(i, 1);
            bottom.push(number);
            recycled.delete(number);
            remove(shuffledIn, number);
        }
        const drawn = DRAWN.exec(entry.event);
        if (drawn) {
            const number = labelledPlant(drawn[1], drawn[2]);
            const i = bottom.indexOf(number);
            if (i >= 0) bottom.splice(i, 1);
            recycled.delete(number);
            remove(shuffledIn, number);
        }
    }
    return { bottom, recycled, shuffledIn };
}

function remove(list: number[], number: number) {
    const i = list.indexOf(number);
    if (i >= 0) list.splice(i, 1);
}

/** Drawing the Step 3 card shuffles the deck at once, before Step 3 itself begins. */
export function deckBottomShuffled(G: GameState): boolean {
    return G.step == 3 || !!G.knownPowerPlantDeck?.some((p) => p.number == 99);
}

/**
 * The plants known to sit at the bottom of the deck, the very bottom card last. Once the
 * Step 3 shuffle mixes them in, they are still in the deck but in no known place, so they
 * come in plant order.
 */
export function deckBottomPlants(G: GameState): PowerPlant[] {
    const { bottom, shuffledIn } = publicDeckHistory(G.log);
    const listed = deckBottomShuffled(G) ? [...shuffledIn, ...bottom].sort((a, b) => a - b) : bottom;
    const unavailable = new Set(
        [
            ...G.actualMarket,
            ...G.futureMarket,
            ...G.players.reduce((all, p) => all.concat(p.powerPlants), [] as PowerPlant[]),
            ...(G.manhattanRecyclePile || []),
        ].map((p) => p.number)
    );
    // Every bottomed plant was drawn into the market first, so the draw record has its card.
    const known = [...(G.knownPowerPlantDeck || []), ...(G.knownPowerPlantDeckStep3 || [])];
    return listed
        .filter((number) => !unavailable.has(number))
        .map((number) => known.find((p) => p.number === number))
        .filter((p): p is PowerPlant => !!p);
}
