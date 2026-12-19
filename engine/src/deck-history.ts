import { GameState, PowerPlant } from './gamestate';
import { LogItem } from './log';
import { labelledPlant, PLANT_LABEL_PATTERN } from './powerPlants';

/**
 * What the public log says about the deck. `bottom` holds the plants put under the
 * deck, in the order they went there (the last is the very bottom card). `recycled`
 * holds plants that went back into the unknown part of the deck: a later draw consumes
 * a bottom card, and Step 3 shuffles the surviving bottom cards back in.
 */
export function publicDeckHistory(log: LogItem[]): { bottom: number[]; recycled: Set<number> } {
    const bottom: number[] = [];
    const recycled = new Set<number>();
    const recyclePile: number[] = [];
    for (const entry of log) {
        if (entry.type !== 'event') continue;
        const setAside = new RegExp(`Setting Power Plant ${PLANT_LABEL_PATTERN} aside on the recycle pile`).exec(
            entry.event
        );
        if (setAside) recyclePile.push(labelledPlant(setAside[1], setAside[2]));
        if (/reshuffling the recycle pile/.test(entry.event)) {
            recyclePile.forEach((number) => recycled.add(number));
            recyclePile.length = 0;
        }
        if (
            /Step 3 will begin|Starting Step 3|reshuffling the recycle pile|Step 2 will begin next phase, discarding/.test(
                entry.event
            )
        ) {
            bottom.forEach((number) => recycled.add(number));
            bottom.length = 0;
        }
        const rotation = new RegExp(
            `(?:Putting|Sending) Power Plant ${PLANT_LABEL_PATTERN} (?:on|to) the bottom of the deck`
        ).exec(entry.event);
        if (rotation) {
            const number = labelledPlant(rotation[1], rotation[2]);
            const i = bottom.indexOf(number);
            if (i >= 0) bottom.splice(i, 1);
            bottom.push(number);
            recycled.delete(number);
        }
        const drawn = new RegExp(`Power Plant ${PLANT_LABEL_PATTERN} (?:drawn from the deck|discarded\\.)`, 'i').exec(
            entry.event
        );
        if (drawn) {
            const number = labelledPlant(drawn[1], drawn[2]);
            const i = bottom.indexOf(number);
            if (i >= 0) bottom.splice(i, 1);
            recycled.delete(number);
        }
    }
    return { bottom, recycled };
}

/** The plants known to sit at the bottom of the deck, the very bottom card last. */
export function deckBottomPlants(G: GameState): PowerPlant[] {
    // Drawing the Step 3 card shuffles the deck at once, before Step 3 itself begins.
    if (G.step == 3 || G.knownPowerPlantDeck?.some((p) => p.number == 99)) return [];
    const { bottom } = publicDeckHistory(G.log);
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
    return bottom
        .filter((number) => !unavailable.has(number))
        .map((number) => known.find((p) => p.number === number))
        .filter((p): p is PowerPlant => !!p);
}
