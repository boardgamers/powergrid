/**
 * Foldable phones get the phone layout at every size: folded or open, upright or
 * sideways. An open Galaxy Z Fold is nearly square and can be wider than the
 * portrait test's 900 css px, so that test alone hands it the desktop layout.
 *
 * Two signals, either one enough:
 *  - the model, from the user agent or (where Chrome reduces that to "K") from
 *    User-Agent Client Hints;
 *  - a touch screen whose sides are within 25% of each other. Phones are taller
 *    than that and tablets wider (iPads are 4:3 or more), so only an open
 *    book-style foldable is that square.
 * Once seen, the answer is remembered, so folding the phone shut keeps the layout.
 */

const MODELS = [
    /\bSM-F[79]\d\d/i, // Samsung Galaxy Z Fold and Z Flip
    /\bSM-W20\d\d/i, // Samsung W (China) Fold editions
    /\bPixel (?:\d+ )?(?:Pro )?Fold\b/i, // Pixel Fold, Pixel 9 Pro Fold, ...
    /\bCPH2551\b/i, // OnePlus Open
    /\brazr\b/i, // Motorola razr
];

const STORAGE_KEY = 'powergrid-foldable';

let foldable: boolean | null = null;

export function isFoldableModel(model: string | undefined): boolean {
    return !!model && MODELS.some((pattern) => pattern.test(model));
}

function isSquareTouchScreen(): boolean {
    if (typeof window === 'undefined' || !window.matchMedia?.('(pointer: coarse)').matches) return false;
    const { width, height } = window.screen ?? {};
    if (!width || !height) return false;
    return Math.max(width, height) / Math.min(width, height) < 1.25;
}

function remember(): true {
    foldable = true;
    try {
        window.localStorage.setItem(STORAGE_KEY, '1');
    } catch {
        // Storage can be blocked in an iframe; the answer still holds for this page.
    }
    return true;
}

/** Whether this device is a foldable phone, from what is known right now. */
export function isFoldablePhone(): boolean {
    if (foldable) return true;
    if (typeof window === 'undefined') return false;
    try {
        if (window.localStorage.getItem(STORAGE_KEY) === '1') return remember();
    } catch {
        // See remember().
    }
    if (isFoldableModel(window.navigator.userAgent) || isSquareTouchScreen()) return remember();
    return false;
}

/**
 * Asks User-Agent Client Hints for the model, which Chrome leaves out of the user
 * agent. Resolves true when that newly shows a foldable, so the caller can lay out again.
 */
export async function detectFoldableModel(): Promise<boolean> {
    if (isFoldablePhone()) return false;
    const data = (window.navigator as any).userAgentData;
    if (!data?.mobile || typeof data.getHighEntropyValues !== 'function') return false;
    try {
        const { model } = await data.getHighEntropyValues(['model']);
        if (isFoldableModel(model)) return remember();
    } catch {
        // Not allowed here; the screen-shape check still applies.
    }
    return false;
}

/** For tests: forget what was detected. */
export function resetFoldableDetection(): void {
    foldable = null;
    try {
        window.localStorage.removeItem(STORAGE_KEY);
    } catch {
        // See remember().
    }
}
