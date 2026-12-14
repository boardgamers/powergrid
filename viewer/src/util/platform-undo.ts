export interface PlatformUndoState {
    available: boolean;
    expiresAt: number | null;
}

export const EMPTY_PLATFORM_UNDO: PlatformUndoState = { available: false, expiresAt: null };

/** The protocol callback only carries a boolean; preserve a deadline delivered by postMessage. */
export function mergePlatformUndo(
    current: PlatformUndoState,
    available: boolean,
    expiresAt?: number | null
): PlatformUndoState {
    if (!available) return EMPTY_PLATFORM_UNDO;
    return {
        available: true,
        expiresAt:
            typeof expiresAt === 'number' && Number.isFinite(expiresAt)
                ? expiresAt
                : expiresAt === null
                ? null
                : current.available
                ? current.expiresAt
                : null,
    };
}

export function isPlatformUndoActive(undo: PlatformUndoState, now = Date.now()): boolean {
    return undo.available && (undo.expiresAt === null || undo.expiresAt > now);
}

export function remainingUndoSeconds(undo: PlatformUndoState, now = Date.now()): number | null {
    if (!undo.available) return 0;
    if (undo.expiresAt === null) return null;
    return Math.max(0, Math.ceil((undo.expiresAt - now) / 1000));
}

/** Wake just after the next displayed whole-second boundary (or expiry). */
export function nextCountdownTickMs(expiresAt: number, now = Date.now()): number | null {
    const left = expiresAt - now;
    if (left <= 0) return null;
    return (left % 1000 || 1000) + 20;
}

function parsePlatformUndoMessage(data: unknown): { available: boolean; expiresAt?: number | null } | null {
    if (!data || typeof data !== 'object') return null;
    const message = data as Record<string, unknown>;
    if ((message.type !== 'undo:available' && message.type !== 'undo:state') || typeof message.available !== 'boolean')
        return null;
    if (!message.available) return { available: false, expiresAt: null };
    if (message.expiresAt === null) return { available: true, expiresAt: null };
    if (typeof message.expiresAt === 'number' && Number.isFinite(message.expiresAt)) {
        return { available: true, expiresAt: message.expiresAt };
    }
    return { available: true };
}

/** Accept raw BGS messages only from the embedding parent (self in an unframed viewer). */
export function listenPlatformUndoMessages(
    win: Pick<Window, 'parent' | 'addEventListener' | 'removeEventListener'>,
    onUpdate: (available: boolean, expiresAt?: number | null) => void
): () => void {
    const listener = (event: MessageEvent) => {
        if (event.source !== win.parent) return;
        const update = parsePlatformUndoMessage(event.data);
        if (update) onUpdate(update.available, update.expiresAt);
    };
    win.addEventListener('message', listener);
    return () => win.removeEventListener('message', listener);
}
