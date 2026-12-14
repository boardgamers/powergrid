import { expect } from 'chai';
import {
    EMPTY_PLATFORM_UNDO,
    isPlatformUndoActive,
    listenPlatformUndoMessages,
    mergePlatformUndo,
    nextCountdownTickMs,
    remainingUndoSeconds,
} from '../../src/util/platform-undo';

describe('platform undo countdown', () => {
    const deadline = 1700000060000;

    it('merges protocol callback and parent message in either order; false clears the deadline', () => {
        const fromMessage = mergePlatformUndo(EMPTY_PLATFORM_UNDO, true, deadline);
        expect(mergePlatformUndo(fromMessage, true)).to.deep.equal(fromMessage);
        expect(mergePlatformUndo(mergePlatformUndo(EMPTY_PLATFORM_UNDO, true), true, deadline)).to.deep.equal(
            fromMessage
        );
        expect(mergePlatformUndo(fromMessage, true, null)).to.deep.equal({ available: true, expiresAt: null });
        expect(mergePlatformUndo(fromMessage, false)).to.deep.equal(EMPTY_PLATFORM_UNDO);
        expect(mergePlatformUndo(EMPTY_PLATFORM_UNDO, true, NaN)).to.deep.equal({ available: true, expiresAt: null });
    });

    it('rounds up seconds, expires at the deadline, and leaves untimed solo undo available', () => {
        const timed = mergePlatformUndo(EMPTY_PLATFORM_UNDO, true, deadline);
        expect(isPlatformUndoActive(timed, deadline - 47200)).to.equal(true);
        expect(remainingUndoSeconds(timed, deadline - 47200)).to.equal(48);
        expect(remainingUndoSeconds(timed, deadline - 47000)).to.equal(47);
        expect(nextCountdownTickMs(deadline, deadline - 47200)).to.equal(220);
        expect(nextCountdownTickMs(deadline, deadline - 47000)).to.equal(1020);
        expect(isPlatformUndoActive(timed, deadline)).to.equal(false);
        expect(remainingUndoSeconds(timed, deadline)).to.equal(0);
        expect(nextCountdownTickMs(deadline, deadline)).to.equal(null);
        const untimed = mergePlatformUndo(EMPTY_PLATFORM_UNDO, true);
        expect(isPlatformUndoActive(untimed, deadline + 999999)).to.equal(true);
        expect(remainingUndoSeconds(untimed, deadline)).to.equal(null);
    });

    for (const type of ['undo:available', 'undo:state']) {
        it(`accepts only well-formed parent ${type} messages and removes its listener`, () => {
            const parent = {} as Window;
            let listener: ((event: MessageEvent) => void) | undefined;
            const win = {
                parent,
                addEventListener(_type: string, callback: EventListenerOrEventListenerObject) {
                    listener = callback as (event: MessageEvent) => void;
                },
                removeEventListener(_type: string, callback: EventListenerOrEventListenerObject) {
                    expect(callback).to.equal(listener);
                    listener = undefined;
                },
            };
            const updates: Array<[boolean, number | null | undefined]> = [];
            const stop = listenPlatformUndoMessages(win, (available, expiresAt) =>
                updates.push([available, expiresAt])
            );
            const send = (source: Window, data: unknown) => listener!({ source, data } as MessageEvent);
            send({} as Window, { type, available: true, expiresAt: deadline });
            send(parent, { type: 'else', available: true });
            send(parent, { type, available: 'yes' });
            expect(updates).to.deep.equal([]);
            send(parent, { type, available: true, expiresAt: deadline });
            send(parent, { type, available: true });
            send(parent, { type, available: true, expiresAt: null });
            send(parent, { type, available: false });
            expect(updates).to.deep.equal([
                [true, deadline],
                [true, undefined],
                [true, null],
                [false, null],
            ]);
            stop();
            expect(listener).to.equal(undefined);
        });
    }
});
