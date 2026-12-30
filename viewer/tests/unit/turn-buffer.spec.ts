import {
    bufferedBuyCounts,
    buySourceKey,
    engineRefusedIt,
    lastBuyIndex,
    matchesTurnBuffer,
    moveMatches,
    rebaseTurnBuffer,
    replayTurnBuffer,
    shouldAdoptLogState,
} from '@/util/turn-buffer';
import { expect } from 'chai';
import type { GameState, Move } from 'powergrid-engine';
import { availableMoves, move as engineMove, moveAI, MoveName, Phase, setup, stripSecret } from 'powergrid-engine';

describe('turn-buffer', () => {
    const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value));

    /** Committed 2-player opening state plus the acting player's first two moves. */
    function fixture() {
        const committed = setup(2, {}, 'turn-buffer-test');
        const player = committed.currentPlayers[0];
        const plants = committed.players[player].availableMoves![MoveName.ChoosePowerPlant]!;
        const choose: Move = { name: MoveName.ChoosePowerPlant, data: Math.min(...plants), time: 1000 };
        const bid: Move = { name: MoveName.Bid, data: choose.data as number, time: 2000 };

        return { committed, player, choose, bid };
    }

    it('replays Done after the last China building turn without trying to fill a hidden deck', () => {
        const committed = setup(2, { map: 'China', variant: 'original' }, 'china-done');
        committed.phase = Phase.Building;
        committed.playerOrder = [1, 0];
        committed.currentPlayers = [1];
        committed.players[0].passed = true;
        committed.players[1].passed = false;
        committed.actualMarket = [];
        committed.players[1].availableMoves = availableMoves(committed, committed.players[1]);
        const build: Move = {
            name: MoveName.Build,
            data: committed.players[1].availableMoves.Build![0],
            time: 1000,
        };
        const pass: Move = { name: MoveName.Pass, data: true, time: 2000 };
        const stripped = stripSecret(clone(committed), 1);
        const building = replayTurnBuffer(stripped, [build], 1);
        expect(building.state.newTurn).to.be.false;

        const done = replayTurnBuffer(stripped, [build, pass], 1);
        expect(done.failure).to.equal(undefined);
        expect(done.applied).to.deep.equal([build, pass]);
        expect(done.state.phase).to.equal(Phase.Bureaucracy);
        expect(done.state.newTurn).to.be.true;
        expect(stripped.players[1].cities).to.have.lengthOf(0);

        const server = engineMove(engineMove(clone(committed), build, 1), pass, 1);
        expect(server.actualMarket).to.have.lengthOf(2);
        expect(server.players[1].cities).to.deep.equal(done.state.players[1].cities);
    });

    it('shouldAdoptLogState only adopts a state while it is tentative', () => {
        const { committed, player, choose } = fixture();
        const tentative = engineMove(clone(committed), choose, player);

        // The one thing the gamelog state channel exists for
        expect(shouldAdoptLogState(tentative), "a tentative state is the acting player's own").to.be.true;

        // A committed state on this channel may have come from the plain log fetch,
        // which is not logged-in: stripSecret blanks every player's availableMoves when
        // the player index is -1, so adopting it kills the board until the game is
        // re-entered. Refetch instead.
        expect(shouldAdoptLogState(committed), 'a committed state is refetched').to.be.false;
        const blanked = {
            ...clone(committed),
            players: committed.players.map((pl) => ({ ...pl, availableMoves: {} })),
        };
        expect(shouldAdoptLogState(blanked as GameState), 'especially a blanked one').to.be.false;

        // Engine >= 2.0.1 omits state entirely when it cannot attribute it
        expect(shouldAdoptLogState(undefined), 'no state at all').to.be.false;
        expect(shouldAdoptLogState(null), 'null state').to.be.false;
    });

    it('moveMatches ignores engine annotations but not payload or time stamp', () => {
        const { choose } = fixture();
        const logged = { ...choose, usedPlantDiscount: true } as Move;

        expect(moveMatches(logged, choose)).to.be.true;
        expect(moveMatches(logged, { ...choose, time: 9999 })).to.be.false;
        expect(moveMatches(logged, { ...choose, data: (choose.data as number) + 1 } as Move)).to.be.false;
        expect(moveMatches(logged, undefined)).to.be.false;
    });

    it('matchesTurnBuffer accepts the echo of exactly the current buffer and rejects stale ones', () => {
        const { committed, player, choose } = fixture();
        const tentative = engineMove(clone(committed), choose, player);
        expect(tentative.newTurn).to.be.false;

        // Exact echo of the one-move buffer: valid preview
        expect(matchesTurnBuffer(tentative, committed, [choose], player)).to.be.true;

        // The buffer has since been undone to empty, or grown: the echo is stale
        expect(matchesTurnBuffer(tentative, committed, [], player)).to.be.false;
        expect(matchesTurnBuffer(tentative, committed, [choose, choose], player)).to.be.false;

        // Different buffered move (undo + different action): stale
        const other: Move = { ...choose, time: 1 };
        expect(matchesTurnBuffer(tentative, committed, [other], player)).to.be.false;

        // No committed base yet (fresh viewer): never treat a tentative state as ours
        expect(matchesTurnBuffer(tentative, null, [choose], player)).to.be.false;
    });

    it('rebaseTurnBuffer strips our own committed prefix and empties the buffer on a full echo', () => {
        const { committed, player, choose, bid } = fixture();
        let next: GameState = engineMove(clone(committed), choose, player);
        next = engineMove(next, bid, player);
        expect(next.newTurn, 'the opening bid commits the turn').to.be.true;

        // The whole buffer came back committed: nothing left to replay
        expect(rebaseTurnBuffer(next, committed.log, [choose, bid], player)).to.deep.equal([]);

        // A racing extra move is scrapped when the commit ends our turn — the bid
        // handed the auction to the other player, so nothing of ours can replay on
        // the new base. (Previously it was kept and only died in the replay's
        // illegal-move error path.)
        const racing: Move = { name: MoveName.Pass, data: true, time: 3000 };
        expect(next.currentPlayers).to.not.include(player);
        expect(rebaseTurnBuffer(next, committed.log, [choose, bid, racing], player)).to.deep.equal([]);
    });

    it('rebaseTurnBuffer scraps a leftover fastBid bid whose effect committed to the hidden log', () => {
        const committed = setup(2, { fastBid: true }, 'turn-buffer-fastbid');
        const player = committed.currentPlayers[0];
        const plants = committed.players[player].availableMoves![MoveName.ChoosePowerPlant]!;
        const choose: Move = { name: MoveName.ChoosePowerPlant, data: Math.min(...plants), time: 1000 };
        const bid: Move = { name: MoveName.Bid, data: choose.data as number, time: 2000 };

        let next: GameState = engineMove(clone(committed), choose, player);
        expect(next.newTurn, 'the chooser is still on the clock to bid').to.be.false;
        next = engineMove(next, bid, player);
        expect(next.newTurn, 'a fastBid bid commits immediately').to.be.true;

        // The bid went to the HIDDEN log: the committed echo extends the visible log
        // by the choose alone. The leftover [bid] is nonetheless already reflected in
        // the state — the mover left currentPlayers — so the rebase scraps it cleanly
        // instead of leaving it to be rejected (noisily) by the replay.
        expect(next.log.length).to.equal(committed.log.length + 1);
        expect(next.currentPlayers).to.not.include(player);
        expect(rebaseTurnBuffer(next, committed.log, [choose, bid], player)).to.deep.equal([]);
    });

    it("rebaseTurnBuffer keeps the buffer across another player's commit and scraps it on a mismatch", () => {
        const { committed, player, choose, bid } = fixture();
        const other = 1 - player;
        let next: GameState = engineMove(clone(committed), choose, player);
        next = engineMove(next, bid, player);

        // From the OTHER player's perspective the appended moves are foreign: their
        // (hypothetical) tentative buffer survives untouched, to be replayed on the
        // new base — the simultaneous-Bureaucracy rebase case.
        const foreignBuffer: Move[] = [{ name: MoveName.Pass, data: true, time: 5000 }];
        expect(rebaseTurnBuffer(next, committed.log, foreignBuffer, other)).to.deep.equal(foreignBuffer);

        // But if the appended moves are OURS and do not match the buffer (our turn was
        // superseded, e.g. auto-played after a drop), the buffer is scrapped.
        const mismatched: Move[] = [{ ...choose, time: 42 }];
        expect(rebaseTurnBuffer(next, committed.log, mismatched, player)).to.deep.equal([]);

        // A log that did not grow monotonically (replay scrubbing, reload) also scraps it.
        expect(rebaseTurnBuffer(committed, next.log, foreignBuffer, other)).to.deep.equal([]);
    });

    it('preserves another player’s tentative powering when a submitted choice is reopened', () => {
        let base = setup(2, {}, 'rebase-powering');
        for (let i = 0; base.phase !== Phase.Bureaucracy && i < 200; i++) base = moveAI(base, base.currentPlayers[0]);
        expect(base.phase).to.equal(Phase.Bureaucracy);
        const [A, B] = base.currentPlayers;
        const completed = engineMove(clone(base), { name: MoveName.Pass, data: true, time: 1000 }, A);
        const buffer: Move[] = [
            {
                name: MoveName.UsePowerPlant,
                data: completed.players[B].availableMoves![MoveName.UsePowerPlant]![0],
                time: 2000,
            },
        ];
        expect(buffer[0].data).not.to.equal(undefined);
        const reopened = engineMove(
            clone(completed),
            { name: MoveName.ReopenPowering, data: base.round, time: 3000 },
            A
        );
        expect(reopened.log.length).to.be.lessThan(completed.log.length);
        const rebased = rebaseTurnBuffer(reopened, completed.log, buffer, B);
        expect(rebased).to.deep.equal(buffer);
        expect(replayTurnBuffer(stripSecret(clone(reopened), B), rebased, B).failure).to.equal(undefined);
        expect(rebaseTurnBuffer(reopened, completed.log, buffer, A)).to.deep.equal([]);
    });

    it('replayTurnBuffer previews the buffer and drops a now-illegal tail gracefully', () => {
        const { committed, player, choose, bid } = fixture();

        const ok = replayTurnBuffer(committed, [choose], player);
        expect(ok.applied).to.deep.equal([choose]);
        expect(ok.state.chosenPowerPlant!.number).to.equal(choose.data);
        expect(ok.state.newTurn).to.be.false;

        // Choosing a second plant mid-auction is illegal: the tail is dropped, the
        // legal prefix survives and still previews
        const truncated = replayTurnBuffer(committed, [choose, choose], player);
        expect(truncated.applied).to.deep.equal([choose]);
        expect(truncated.state.chosenPowerPlant!.number).to.equal(choose.data);

        // The full legal turn previews as committed
        const full = replayTurnBuffer(committed, [choose, bid], player);
        expect(full.applied).to.deep.equal([choose, bid]);
        expect(full.state.newTurn).to.be.true;

        // The input state is never mutated by a preview
        expect(committed.chosenPowerPlant).to.be.undefined;
    });

    // The reason the viewer previews a move locally BEFORE sending it (Game.vue
    // sendMove). These two tests describe the bug that motivated it: eric-hu's #131,
    // "Wrong argument for the command BuyResource" at the end of a game.
    it('previewing a move advances availableMoves, which is what disables the next illegal click', () => {
        const { committed, player, choose } = fixture();

        // The viewer used to judge every click against the last state the SERVER sent.
        // A click made before the reply landed was therefore built from a stale list.
        expect(
            committed.players[player].availableMoves![MoveName.ChoosePowerPlant],
            'the stale list still offers a plant to choose'
        ).to.include(choose.data as number);

        // Sending both is what the platform rejects: it replays the WHOLE buffer.
        expect(() => {
            let s = engineMove(clone(committed), choose, player);
            engineMove(s, { ...choose, time: 2000 } as Move, player);
        }, 'the platform replays the buffer and throws').to.throw();

        // Previewing the buffer locally moves the board on, so the second click is
        // never offered — the illegal buffer cannot be built in the first place.
        const { state } = replayTurnBuffer(committed, [choose], player);
        expect(state.players[player].availableMoves![MoveName.ChoosePowerPlant]).to.be.undefined;
    });

    it('preserves public deck counters while previewing purchases on a secret deck', () => {
        let G: GameState = setup(4, { variant: 'recharged' }, 'turn-buffer-resources');
        for (let i = 0; i < 4000; i++) {
            const seat = G.players.findIndex((p) => p.availableMoves);
            if (seat < 0) break;
            const buys = G.players[seat].availableMoves![MoveName.BuyResource];
            if (G.phase === Phase.Resources && buys && buys.length) {
                const stripped = stripSecret(clone(G), seat);
                expect(stripped.powerPlantsDeck).to.deep.equal([]);
                expect(stripped.cardsLeft).to.be.greaterThan(0);
                const buy: Move = { name: MoveName.BuyResource, data: buys[0], time: 1000 };
                const preview = replayTurnBuffer(stripped, [buy], seat);
                expect(preview.failure).to.equal(undefined);
                expect(preview.state.newTurn).to.equal(false);
                expect(preview.state.cardsLeft).to.equal(stripped.cardsLeft);
                expect(preview.state.nextCardWeak).to.equal(stripped.nextCardWeak);
                const server = stripSecret(engineMove(clone(G), buy, seat), seat);
                expect(preview.state.cardsLeft).to.equal(server.cardsLeft);
                expect(preview.state.nextCardWeak).to.equal(server.nextCardWeak);
                expect(replayTurnBuffer(stripped, [], seat).state.cardsLeft).to.equal(stripped.cardsLeft);
                return;
            }
            G = moveAI(G, seat);
        }
        expect.fail('never reached a resource purchase');
    });

    it('a preview after every buy stops a resource click going past storage capacity', () => {
        // Drive a real game to a seat that can buy resources.
        let G: GameState = setup(4, {}, 'turn-buffer-resources');
        for (let i = 0; i < 4000; i++) {
            const seat = G.players.findIndex((p) => p.availableMoves);
            if (seat < 0) break;
            if (G.phase === Phase.Resources && G.players[seat].availableMoves![MoveName.BuyResource]) {
                const stale = G.players[seat].availableMoves![MoveName.BuyResource]!;
                const target = stale[0];

                // How many of that resource fit? Buy until the engine stops offering it.
                let previewed: GameState = clone(G);
                const buffer: Move[] = [];
                for (let n = 0; n < 40; n++) {
                    // No optional chaining in this file: webpack 4 parses the unit-test
                    // bundle and rejects it (same note as util/turn-buffer.ts).
                    const moves = previewed.players[seat].availableMoves;
                    const fresh = moves ? moves[MoveName.BuyResource] : undefined;
                    if (!fresh || !fresh.some((m) => JSON.stringify(m) === JSON.stringify(target))) break;
                    const buy: Move = { name: MoveName.BuyResource, data: target, time: 1000 + n };
                    buffer.push(buy);
                    previewed = replayTurnBuffer(G, buffer, seat).state;
                }
                expect(buffer.length, 'the seat can buy at least one cube').to.be.greaterThan(0);

                // WITHOUT a preview the cube stays clickable, so one more click is
                // buffered and the platform rejects the whole turn.
                const oneTooMany = [...buffer, { name: MoveName.BuyResource, data: target, time: 9999 } as Move];
                expect(() => {
                    let s: GameState = clone(G);
                    for (const m of oneTooMany) s = engineMove(s, m, seat);
                }, 'this is the state eric-hu got stuck in').to.throw(/BuyResource/);

                // WITH a preview, the extra click is never offered, and even if one
                // races in the replay truncates it rather than sending it on.
                expect(replayTurnBuffer(G, oneTooMany, seat).applied).to.deep.equal(buffer);
                return;
            }
            G = moveAI(G, seat);
        }
        expect.fail('never reached a seat that could buy resources');
    });

    // #127 — eric-hu's decrement. A purchase made this turn is taken back by dropping
    // it from the buffer and replaying the rest; there is no Undo move to disagree with.
    it('bufferedBuyCounts counts cubes per source, keeping the two sides and the pool apart', () => {
        const buy = (data: unknown, time: number): Move => ({ name: MoveName.BuyResource, data, time } as Move);
        const buffer: Move[] = [
            buy({ resource: 'coal' }, 1),
            buy({ resource: 'coal' }, 2),
            buy({ resource: 'coal', fromStorage: true }, 3),
            buy({ resource: 'coal', side: 'north' }, 4),
            buy({ resource: 'oil' }, 5),
            { name: MoveName.Build, data: { name: 'somewhere', price: 10 }, time: 6 } as Move,
        ];

        const counts = bufferedBuyCounts(buffer);

        expect(counts[buySourceKey({ resource: 'coal' })], 'two off the printed track').to.equal(2);
        expect(
            counts[buySourceKey({ resource: 'coal', fromStorage: true })],
            "South Africa's pool is its own source"
        ).to.equal(1);
        expect(
            counts[buySourceKey({ resource: 'coal', side: 'north' })],
            "Korea's north table is its own source"
        ).to.equal(1);
        expect(counts[buySourceKey({ resource: 'oil' })]).to.equal(1);
        expect(counts[buySourceKey({ resource: 'garbage' })], 'nothing bought, nothing to give back').to.be.undefined;
    });

    it('lastBuyIndex finds the newest buy from that source, and only that source', () => {
        const buy = (data: unknown, time: number): Move => ({ name: MoveName.BuyResource, data, time } as Move);
        const buffer: Move[] = [
            buy({ resource: 'coal' }, 1),
            buy({ resource: 'oil' }, 2),
            buy({ resource: 'coal' }, 3),
            buy({ resource: 'coal', fromStorage: true }, 4),
        ];

        // Cubes leave a track cheapest-first, so the LAST buy is the one the market
        // hands back — not the first one, and not a same-resource buy from elsewhere.
        expect(lastBuyIndex(buffer, { resource: 'coal' })).to.equal(2);
        expect(lastBuyIndex(buffer, { resource: 'coal', fromStorage: true })).to.equal(3);
        expect(lastBuyIndex(buffer, { resource: 'oil' })).to.equal(1);
        expect(lastBuyIndex(buffer, { resource: 'garbage' }), 'nothing to take back').to.equal(-1);
    });

    it('dropping a buy from the buffer replays to the state where it was never made', () => {
        let G: GameState = setup(4, {}, 'turn-buffer-unbuy');
        for (let i = 0; i < 4000; i++) {
            const seat = G.players.findIndex((p) => p.availableMoves);
            if (seat < 0) break;
            if (G.phase === Phase.Resources && G.players[seat].availableMoves![MoveName.BuyResource]) {
                const target = G.players[seat].availableMoves![MoveName.BuyResource]![0];

                // Buy three cubes of the same source, previewing as the viewer does.
                let previewed: GameState = clone(G);
                const buffer: Move[] = [];
                for (let n = 0; n < 3; n++) {
                    const moves = previewed.players[seat].availableMoves;
                    const fresh = moves ? moves[MoveName.BuyResource] : undefined;
                    if (!fresh || !fresh.some((m) => JSON.stringify(m) === JSON.stringify(target))) break;
                    buffer.push({ name: MoveName.BuyResource, data: target, time: 1000 + n } as Move);
                    previewed = replayTurnBuffer(G, buffer, seat).state;
                }
                if (buffer.length < 2) {
                    G = moveAI(G, seat);
                    continue;
                }

                const index = lastBuyIndex(buffer, target);
                expect(index, 'the newest buy of that source').to.equal(buffer.length - 1);

                const shortened = buffer.filter((_, at) => at !== index);
                const after = replayTurnBuffer(G, shortened, seat);

                // Nothing is left behind: the whole shortened buffer replays, and the
                // state is the one where that cube was never bought.
                expect(after.applied.length, 'the rest of the turn still replays').to.equal(shortened.length);
                expect(after.state).to.deep.equal(replayTurnBuffer(G, buffer.slice(0, -1), seat).state);
                return;
            }
            G = moveAI(G, seat);
        }
        expect.fail('never reached a seat that could buy resources');
    });

    // A move can fail to replay for two completely different reasons, and the viewer
    // sends or swallows it on that difference.
    it('engineRefusedIt tells a refusal from a state that could not carry the move', () => {
        // Node stamps a code; the browser build of assert does not. Only the name
        // survives both, and checking the code alone passed every test here while
        // letting illegal moves through in the bundle.
        expect(engineRefusedIt({ name: 'AssertionError', code: 'ERR_ASSERTION' }), 'node').to.be.true;
        expect(engineRefusedIt({ name: 'AssertionError', operator: '==' }), 'browser').to.be.true;
        expect(engineRefusedIt(new TypeError("Cannot read properties of undefined (reading 'id')"))).to.be.false;
        expect(engineRefusedIt(undefined)).to.be.false;
    });

    it('a fastBid pass that resolves the auction cannot be replayed on the player own copy', () => {
        // The bug behind it: bots answer instantly, so the human is nearly always the
        // last to respond, and their Pass is the move that RESOLVES the auction —
        // which reaches for the other players' sealed bids. Those are stripped out of
        // the copy that player holds, so the replay throws. Treating that as "the
        // engine refused it" silently swallowed the move with the button still lit.
        let G: GameState = setup(4, { map: 'Korea', variant: 'recharged', fastBid: true } as never, '1');

        for (let i = 0; i < 40000; i++) {
            const seat = G.players.findIndex((p) => p.availableMoves);
            if (seat < 0) break;
            const moves = G.players[seat].availableMoves;
            const chosen = G as unknown as { chosenPowerPlant?: unknown; auctioningPlayer?: number };

            if (
                G.phase === Phase.Auction &&
                chosen.chosenPowerPlant &&
                moves &&
                moves[MoveName.Pass] &&
                chosen.auctioningPlayer !== seat &&
                G.currentPlayers.length === 1
            ) {
                const pass: Move = { name: MoveName.Pass, data: true, time: 1000 } as Move;

                // The server holds the whole state, and it is a perfectly legal move.
                expect(() => engineMove(clone(G), pass, seat), 'legal on the full state').to.not.throw();

                // The player's own copy cannot preview it faithfully, and NOT because it
                // is illegal. Two engine behaviours meet the same requirement: the move
                // must be sent, and no preview of it may be shown.
                const mine = stripSecret(clone(G), seat);
                const { state, applied, failure } = replayTurnBuffer(mine, [pass], seat);

                if (applied.length === 0) {
                    // Engines before 2.0.45 threw while reaching for the stripped bids.
                    expect(engineRefusedIt(failure), 'the engine never refused it').to.be.false;
                } else {
                    // Since 2.0.45 a nomination with no remaining bidder is cancelled, and
                    // with the bids stripped this copy sees none, so it "cancels" an
                    // auction the server will award. That preview commits, and the viewer
                    // only adopts tentative previews, so it waits for the server instead.
                    expect(applied, 'the replay carries only the pass').to.deep.equal([pass]);
                    expect(state.newTurn, 'the bogus preview commits, so it is never shown').to.not.equal(false);
                }
                return;
            }
            G = moveAI(G, seat);
        }
        expect.fail('never reached a fastBid auction awaiting one last response');
    });
});
