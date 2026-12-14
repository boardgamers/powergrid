import { expect } from 'chai';
import { cloneDeep } from 'lodash';
import * as wrapper from '../wrapper';
import { move as play, setup, stripSecret } from './engine';
import { GameState, Phase } from './gamestate';
import { Move, MoveName } from './move';
import { automation } from './premoves';

const pass: Move = { name: MoveName.Pass, data: true };
const json = (G: unknown) => JSON.parse(JSON.stringify(G));
function first(G: GameState, name: MoveName): Move {
    return { name, data: G.players[G.currentPlayers[0]].availableMoves![name]![0] } as Move;
}
async function send(G: GameState, moves: Move | Move[]) {
    return wrapper.move(cloneDeep(G), moves, G.currentPlayers[0]);
}
async function open(G: GameState) {
    const choose = first(G, MoveName.ChoosePowerPlant);
    return send(G, [choose, { name: MoveName.Bid, data: choose.data as number }]);
}
function safe(before: GameState, after: GameState) {
    const originalBefore = json(before),
        originalAfter = json(after);
    expect(wrapper.canUndoMove(before, after, before.currentPlayers[0])).to.equal(true);
    expect(json(wrapper.replay(after, { to: wrapper.logLength(before) }))).to.deep.equal(originalBefore);
    expect(json(before), 'predicate/replay must not mutate before').to.deep.equal(originalBefore);
    expect(json(after), 'predicate/replay must not mutate after').to.deep.equal(originalAfter);
}
async function resources(): Promise<GameState> {
    let G = await open(setup(2, { map: 'Germany', variant: 'original' }, 'handoff'));
    G = await send(G, pass);
    G = await send(G, first(G, MoveName.ChoosePowerPlant));
    expect(G.phase).to.equal(Phase.Resources);
    return G;
}

describe('BGS async handoff undo', () => {
    it('restores color picks exactly, including later wrapper increments', async () => {
        let before = setup(3, { chooseColors: true, map: 'Germany' }, 'handoff');
        for (let i = 0; i < 2; i++) {
            const after = await send(before, first(before, MoveName.ChooseColor));
            safe(before, after);
            before = after;
        }
    });

    it('restores region picks exactly', async () => {
        let before = setup(3, { chooseRegions: true, map: 'Germany' }, 'handoff');
        for (let i = 0; i < 2; i++) {
            const after = await send(before, first(before, MoveName.ChooseRegion));
            safe(before, after);
            before = after;
        }
    });

    it('accepts a buffered opening bid, an ordinary bid and a non-resolving auction pass', async () => {
        const initial = setup(3, { map: 'Germany', variant: 'original' }, 'handoff');
        const opened = await open(initial);
        safe(initial, opened);
        const bid = await send(opened, first(opened, MoveName.Bid));
        safe(opened, bid);
        const passed = await send(bid, pass);
        expect(passed.powerPlantsDeck).to.deep.equal(bid.powerPlantsDeck);
        safe(bid, passed);
    });

    it('accepts resource buys plus Pass and a non-refilling building handoff', async () => {
        let before = await resources();
        const after = await send(before, [first(before, MoveName.BuyResource), pass]);
        safe(before, after);
        before = await send(after, pass);
        expect(before.phase).to.equal(Phase.Building);
        const built = await send(before, [first(before, MoveName.Build), pass]);
        safe(before, built);
    });

    it('accepts a non-refilling phase pass and retains another player’s queued choices', async () => {
        const before = await resources();
        const other = 1 - before.currentPlayers[0];
        // Queue editing is private and not logged. This future choice must survive
        // rollback byte-for-byte, including request/revision bookkeeping.
        automation(before).plans[other] = {
            round: before.round,
            revision: 3,
            requestId: 'private-plan',
            phases: [{ phase: Phase.Building, moves: [pass] }],
        };
        const after = await send(before, pass);
        safe(before, after);
        expect(wrapper.replay(after, { to: before.log.length }).automation!.plans[other]).to.deep.equal(
            before.automation!.plans[other]
        );
        // Historical sandboxes must not inherit these live queues. Their adapter
        // explicitly removes automation even at an otherwise undoable boundary.
        expect(wrapper.createAnalysis(after, { to: before.log.length, sourceEnded: false }).automation).to.equal(
            undefined
        );
    });

    it('refuses queue changes, unlogged changes, changed prefixes, and tentative moves', async () => {
        const before = await resources();
        const after = await send(before, pass);
        for (const change of [
            (G: GameState) => {
                automation(G).plans[0] = { round: G.round, revision: 0, requestId: 'new', phases: [] };
            },
            (G: GameState) => {
                G.players[0].money++;
            },
            (G: GameState) => {
                G.log[0] = { type: 'event', event: 'changed history' };
            },
            (G: GameState) => {
                G.newTurn = false;
            },
            (G: GameState) => {
                G.seed = 'another game';
            },
        ]) {
            const altered = cloneDeep(after);
            change(altered);
            expect(wrapper.canUndoMove(before, altered, before.currentPlayers[0])).to.equal(false);
        }
        const tentative = await send(before, first(before, MoveName.BuyResource));
        expect(wrapper.toSave(tentative)).to.equal(undefined);
        expect(wrapper.canUndoMove(before, tentative, before.currentPlayers[0])).to.equal(false);
    });

    it('fails closed for malformed, stripped, finished or non-handoff inputs', async () => {
        const before = setup(3, { chooseColors: true }, 'handoff');
        const player = before.currentPlayers[0];
        const after = await send(before, first(before, MoveName.ChooseColor));
        for (const value of [
            null,
            undefined,
            {},
            { ...before, players: [] },
            stripSecret(before, player),
            { ...before, phase: Phase.GameEnd },
            { ...before, hiddenLog: undefined },
            { ...before, currentPlayers: [player, (player + 1) % 3] },
        ]) {
            expect(wrapper.canUndoMove(value as GameState, after, player)).to.equal(false);
        }
        for (const value of [
            null,
            {},
            stripSecret(after, player),
            { ...after, phase: Phase.GameEnd },
            { ...after, players: after.players.slice(1) },
            { ...after, currentPlayers: [] },
            { ...after, currentPlayers: [player] },
        ]) {
            expect(wrapper.canUndoMove(before, value as GameState, player)).to.equal(false);
        }
        for (const seat of [-1, 3, 0.5, NaN, Infinity])
            expect(wrapper.canUndoMove(before, after, seat)).to.equal(false);
        expect(wrapper.canUndoMove(before, before, player)).to.equal(false);
        expect(wrapper.canUndoMove(after, before, player)).to.equal(false);
    });

    it('rejects any hidden-log auction, including a singleton final sealed bidder', async () => {
        const before = setup(3, { fastBid: true, map: 'Germany' }, 'handoff');
        let G = await send(before, first(before, MoveName.ChoosePowerPlant));
        expect(wrapper.canUndoMove(before, G, before.currentPlayers[0])).to.equal(false);
        while (G.currentPlayers.length > 1) G = await send(G, first(G, MoveName.Bid));
        expect(G.hiddenLog.length).to.be.greaterThan(0);
        const after = await send(G, first(G, MoveName.Bid));
        expect(wrapper.canUndoMove(G, after, G.currentPlayers[0])).to.equal(false);
        const cleanBefore = setup(3, { chooseColors: true }, 'hidden');
        const cleanAfter = await send(cleanBefore, first(cleanBefore, MoveName.ChooseColor));
        for (const target of ['before', 'after']) {
            const a = cloneDeep(cleanBefore),
                b = cloneDeep(cleanAfter);
            (target === 'before' ? a : b).hiddenLog.push({ type: 'event', event: 'sealed' });
            expect(wrapper.canUndoMove(a, b, a.currentPlayers[0])).to.equal(false);
        }
    });

    it('rejects opponent auto-passes and dropped-seat auto-play inside a saved turn', async () => {
        const before = setup(3, { chooseColors: true }, 'auto');
        const next = before.playerOrder[1];
        before.players[next].isDropped = true;
        const after = await send(before, first(before, MoveName.ChooseColor));
        expect(
            after.log.slice(before.log.length).some((entry) => entry.type === 'move' && entry.player === next)
        ).to.equal(true);
        expect(wrapper.canUndoMove(before, after, before.currentPlayers[0])).to.equal(false);
    });

    it('checks intermediate transitions rather than accepting a forged unchanged deck endpoint', async () => {
        const before = await open(setup(2, { map: 'Germany', variant: 'original' }, 'handoff'));
        const after = await send(before, pass);
        expect(after.powerPlantsDeck).not.to.deep.equal(before.powerPlantsDeck);
        // Hide the endpoint evidence, remove generated events: the re-execution
        // still sees the resolving Pass draw and rejects it.
        for (const key of [
            'powerPlantsDeck',
            'actualMarket',
            'futureMarket',
            'cardsLeft',
            'knownPowerPlantDeck',
        ] as const)
            (after as any)[key] = cloneDeep(before[key]);
        after.log = [...before.log, ...after.log.slice(before.log.length).filter((entry) => entry.type === 'move')];
        expect(wrapper.canUndoMove(before, after, before.currentPlayers[0])).to.equal(false);
    });

    it('does not grant multiplayer undo to an analysis handoff', async () => {
        const source = setup(3, { chooseColors: true }, 'analysis-handoff');
        const before = wrapper.createAnalysis(source, { to: source.log.length, sourceEnded: false });
        const after = await wrapper.analysisMove(before, first(before, MoveName.ChooseColor), before.currentPlayers[0]);
        expect(wrapper.canUndoMove(before, after, before.currentPlayers[0])).to.equal(false);
    });

    it('also supports deterministic engine-only states without wrapper bookkeeping', () => {
        const before = setup(3, { chooseColors: true }, 'engine-only');
        const after = play(cloneDeep(before), first(before, MoveName.ChooseColor), before.currentPlayers[0]);
        safe(before, after);
    });
});
