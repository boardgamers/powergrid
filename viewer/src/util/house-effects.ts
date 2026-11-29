import type { Preferences } from '../types/ui-data';

/**
 * House skins: each player picks one for their own houses (a BGS *shared* preference named `houseEffect`, so the
 * platform sends every seat's choice to every viewer), and every watcher decides how others' skins look for them.
 * The platform already turns a supporter-only choice into "plain" for non-supporters, so the viewer just draws.
 */
export type HouseEffect = 'plain' | 'sparkle' | 'chrome' | 'breathe' | 'sparkleFull' | 'glitter' | 'foil';
export const HOUSE_EFFECTS: HouseEffect[] = ['plain', 'sparkle', 'chrome', 'breathe', 'sparkleFull', 'glitter', 'foil'];

/** The watcher's own setting for OTHER players' skins. Absent = on. */
export type OthersHouseEffects = 'on' | 'calm' | 'off';

const NEXT: Record<OthersHouseEffects, OthersHouseEffects> = { on: 'calm', calm: 'off', off: 'on' };
export function nextOthersHouseEffects(current: OthersHouseEffects | undefined): OthersHouseEffects {
    return NEXT[current ?? 'on'];
}

function prefersReducedMotion(): boolean {
    return typeof window !== 'undefined' && !!window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
}

/** The skin a seat chose, or undefined for plain / nothing / something this viewer doesn't know. */
export function chosenHouseEffect(
    preferences: Preferences | undefined,
    seat: number | undefined
): HouseEffect | undefined {
    if (seat === undefined) return undefined;
    const value = preferences?.bgs?.players?.[seat]?.sharedPreferences?.houseEffect;
    return typeof value === 'string' && value !== 'plain' && (HOUSE_EFFECTS as string[]).includes(value)
        ? (value as HouseEffect)
        : undefined;
}

/**
 * How this viewer draws the house of `owner`: which skin, and whether it may move. Your own skin always shows (you
 * chose it); others' follow your On / Calm / Off. "Reduce motion" on the device always means still.
 */
export function houseEffectLook(
    preferences: Preferences | undefined,
    owner: number | undefined,
    viewer: number | undefined,
    reducedMotion: boolean = prefersReducedMotion()
): { effect: HouseEffect; moving: boolean } | undefined {
    const effect = chosenHouseEffect(preferences, owner);
    if (!effect) return undefined;
    const setting = owner === viewer ? 'on' : preferences?.othersHouseEffects ?? 'on';
    if (setting === 'off') return undefined;
    return { effect, moving: setting === 'on' && !reducedMotion };
}

/** Whether anyone at this table other than the viewer wears a skin (the board button only shows then). */
export function othersWearSkins(
    preferences: Preferences | undefined,
    seats: number,
    viewer: number | undefined
): boolean {
    for (let seat = 0; seat < seats; seat++) if (seat !== viewer && chosenHouseEffect(preferences, seat)) return true;
    return false;
}

// ---- Shapes, in the house's own coordinates (House.vue: about 400 x 456) ----

/** A four-point star centred on (x, y). */
export function starPath(x: number, y: number, r: number): string {
    const k = r * 0.28;
    return `M${x} ${y - r}L${x + k} ${y - k}L${x + r} ${y}L${x + k} ${y + k}L${x} ${y + r}L${x - k} ${y + k}L${
        x - r
    } ${y}L${x - k} ${y - k}Z`;
}

export interface Star {
    d: string;
    delay: number;
}

const GENTLE: [number, number, number][] = [
    [304, 18, 52],
    [96, 150, 40],
    [372, 250, 36],
];
const FULL: [number, number, number][] = [...GENTLE, [190, 120, 44], [60, 300, 34], [250, 360, 40], [395, 150, 30]];

export const GENTLE_STARS: Star[] = GENTLE.map(([x, y, r], i) => ({ d: starPath(x, y, r), delay: i * 1.1 }));
export const FULL_STARS: Star[] = FULL.map(([x, y, r], i) => ({ d: starPath(x, y, r), delay: i * 0.37 }));

// The three faces (the same triangles House.vue fills), split into triangles for scattering glitter evenly.
const TRIANGLES: [number, number][][] = [
    [
        [187.7, 263.6],
        [187.7, 456],
        [3, 341.2],
    ],
    [
        [187.7, 263.6],
        [3, 341.2],
        [3, 169.5],
    ],
    [
        [187.7, 263.6],
        [3, 169.5],
        [80.9, 108.1],
    ],
    [
        [395.7, 136.4],
        [395.7, 300.2],
        [187.7, 456],
    ],
    [
        [395.7, 136.4],
        [187.7, 456],
        [187.7, 263.6],
    ],
    [
        [395.7, 136.4],
        [187.7, 263.6],
        [80.9, 108.1],
    ],
    [
        [395.7, 136.4],
        [80.9, 108.1],
        [304.8, 4],
    ],
];

export interface Fleck {
    x: number;
    y: number;
    r: number;
    gold: boolean;
    delay: number;
}

/** Glitter: a fixed scatter of small flecks over the faces (the same for every house, so it costs nothing to compute). */
export const GLITTER: Fleck[] = (() => {
    let seed = 1128;
    const rnd = () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646;
    const flecks: Fleck[] = [];
    for (let i = 0; i < 42; i++) {
        const [a, b, c] = TRIANGLES[i % TRIANGLES.length];
        let u = rnd();
        let v = rnd();
        if (u + v > 1) [u, v] = [1 - u, 1 - v];
        flecks.push({
            x: a[0] + u * (b[0] - a[0]) + v * (c[0] - a[0]),
            y: a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]),
            r: 6 + rnd() * 6,
            gold: i % 3 === 0,
            delay: rnd() * 2.4,
        });
    }
    return flecks;
})();
