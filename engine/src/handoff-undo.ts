import { cloneDeep, isEqual } from 'lodash';
import { move } from './engine';
import { GameState, Phase } from './gamestate';

/** Only serialized state matters: optional undefined properties disappear in BGS storage. */
const savedState = (G: GameState): GameState => JSON.parse(JSON.stringify(G));

function validGame(G: GameState): boolean {
    return (
        !!G &&
        !G.achievementAnalysis &&
        !G.analysisMoney &&
        typeof G.seed === 'string' &&
        G.seed !== 'secret' &&
        Array.isArray(G.players) &&
        G.players.length >= 2 &&
        G.players.length <= 6 &&
        G.players.every((p, i) => p && p.id === i && Number.isFinite(p.money) && p.money >= 0) &&
        Array.isArray(G.currentPlayers) &&
        G.currentPlayers.length > 0 &&
        new Set(G.currentPlayers).size === G.currentPlayers.length &&
        G.currentPlayers.every((p) => Number.isInteger(p) && !!G.players[p]) &&
        Object.values(Phase).includes(G.phase) &&
        G.phase !== Phase.GameEnd &&
        Array.isArray(G.log) &&
        Array.isArray(G.hiddenLog) &&
        G.hiddenLog.length === 0 &&
        Array.isArray(G.powerPlantsDeck) &&
        Array.isArray(G.actualMarket) &&
        Array.isArray(G.futureMarket) &&
        !!G.options &&
        !!G.map &&
        G.newTurn !== false
    );
}

/** A whole committed handoff, never a partial buffer or a simultaneous response. */
function isHandoff(before: GameState, after: GameState, player: number): boolean {
    return (
        validGame(before) &&
        validGame(after) &&
        Number.isInteger(player) &&
        !!before.players[player] &&
        before.players.length === after.players.length &&
        before.currentPlayers.length === 1 &&
        before.currentPlayers[0] === player &&
        !after.currentPlayers.includes(player) &&
        after.currentPlayers.some((p) => !after.players[p].isAI && !after.players[p].isDropped) &&
        after.log.length > before.log.length &&
        isEqual(before.log, after.log.slice(0, before.log.length)) &&
        after.log.slice(before.log.length).some((entry) => entry.type === 'move') &&
        after.log.slice(before.log.length).every((entry) => entry.type === 'move' && entry.player === player)
    );
}

/**
 * Deliberately conservative: even moving a public card between markets disqualifies
 * the window. Compare ordered decks, not just their lengths (upkeep can draw and
 * put a card back). There is no mutable RNG state: shuffles derive from seed/decks.
 */
function information(G: GameState) {
    return [
        G.seed,
        G.powerPlantsDeck,
        G.actualMarket,
        G.futureMarket,
        G.step,
        G.cardsLeft,
        G.knownPowerPlantDeck,
        G.knownPowerPlantDeckStep3,
        G.powerPlantDeckAfterStep3,
        G.setAsidePlants,
        G.heldPowerPlants,
        G.manhattanRecyclePile,
        G.manhattanDepletion,
        G.manhattanOpenPending,
    ];
}

/** Restore only bookkeeping that a single saved turn can have changed reversibly. */
export function restoreHandoffAutomation(before: GameState, after: GameState): void {
    const player = before.currentPlayers[0];
    if (!after.automation || !isHandoff(before, after, player) || !isEqual(information(before), information(after)))
        return;
    const restored = cloneDeep(after.automation);
    if (!Number.isInteger(restored.increments[player]) || restored.increments[player] <= 0) return;
    restored.increments[player]--;
    // Queue edits are not logged. Retain the current queues; canUndoMove's exact
    // comparison rejects consumption, reconciliation or any other queue changes.
    // At setup the wrapper has not initialized automation yet.
    if (
        !before.log.some((entry) => entry.type === 'move') &&
        !Object.keys(restored.plans).length &&
        restored.increments.every((n) => n === 0) &&
        !restored.liveUpdate
    )
        return;
    before.automation = restored;
}

export function canUndoHandoff(
    before: GameState,
    after: GameState,
    player: number,
    replay: (G: GameState, options: { to: number }) => GameState
): boolean {
    try {
        if (!isHandoff(before, after, player) || !isEqual(information(before), information(after))) return false;
        // Validate the entire buffer, including intermediate states: a later move
        // must never hide an earlier draw or sealed bid by restoring an endpoint.
        let cursor = cloneDeep(before);
        for (const entry of after.log.slice(before.log.length)) {
            if (entry.type !== 'move') return false;
            cursor = move(cursor, cloneDeep(entry.move), player);
            if (cursor.hiddenLog.length || !isEqual(information(before), information(cursor))) return false;
        }
        // Unlogged gameplay mutations are not a valid transition. Automation alone
        // is wrapper-owned and is checked against the rollback below instead.
        const simulated = savedState(cursor);
        const actual = savedState(after);
        delete simulated.automation;
        delete actual.automation;
        if (!isEqual(simulated, actual)) return false;
        return isEqual(savedState(before), savedState(replay(cloneDeep(after), { to: before.log.length })));
    } catch {
        // Host hooks must fail closed for malformed, stripped or legacy states.
        return false;
    }
}
