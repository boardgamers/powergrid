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

export function prefersReducedMotion(): boolean {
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

// ---- Choosing your own skin, from the board (the house button on the second row of board options) ----

/** Skins open to supporters only. The platform enforces it too (a non-supporter's pick comes back plain). */
export const SUPPORTER_EFFECTS: HouseEffect[] = ['breathe', 'sparkleFull', 'glitter', 'foil'];

export const HOUSE_EFFECT_NAMES: Record<HouseEffect, string> = {
    plain: 'Plain',
    sparkle: 'Sparkle',
    chrome: 'Chrome',
    breathe: 'Breathe',
    sparkleFull: 'Full sparkle',
    glitter: 'Glitter',
    foil: 'Foil',
};

export interface HouseLookChoice {
    effect: HouseEffect;
    current: boolean;
    /** False for a supporter skin when this seat is not a supporter. */
    allowed: boolean;
    supporterOnly: boolean;
}

/** The skins a seat can pick from, in order, marking the one it wears and the ones it may not. */
export function houseLookChoices(preferences: Preferences | undefined, seat: number): HouseLookChoice[] {
    const current = chosenHouseEffect(preferences, seat) ?? 'plain';
    const supporter = !!preferences?.bgs?.players?.[seat]?.pro;
    return HOUSE_EFFECTS.map((effect) => {
        const supporterOnly = SUPPORTER_EFFECTS.includes(effect);
        return { effect, current: effect === current, allowed: supporter || !supporterOnly, supporterOnly };
    });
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

// ---- Glitter and foil: texture tiles, generated by code (no outside images) ----
// Ported from the 11-08 "House textures" page that was approved: a seamless 300-unit tile of rainbow dots, laid over
// the player's colour with an overlay blend, its hue slowly turning and the tile drifting. The tiles are drawn once per
// board (HouseSkinDefs.vue) and every house shares them, so a hundred houses still cost one tile each.

export const TILE = 300;

export interface Dot {
    x: number;
    y: number;
    rx: number;
    ry: number;
    color: string;
}

function rng(seed: number) {
    return () => (seed = (seed * 16807) % 2147483647) / 2147483647;
}

/** A smooth rainbow field with the tile's own period, so the colours meet across the seams. */
function hueField(x: number, y: number): number {
    const a = (2 * Math.PI) / TILE;
    return (200 + 120 * Math.sin(a * x + 1.3) + 90 * Math.cos(a * y * 2 - 0.7) + 60 * Math.sin(a * (x + y))) % 360;
}

/** Holographic glitter paper: dense rainbow dots over a dark base. */
export const GLITTER_BASE = '#2a2230';
export function glitterDots(): Dot[] {
    const r = rng(42);
    const dots: Dot[] = [];
    for (let i = 0; i < 5200; i++) {
        const x = r() * TILE;
        const y = r() * TILE;
        const rad = 1.1 + r() * 2.2;
        const h = (hueField(x, y) + r() * 40) % 360;
        dots.push({ x, y, rx: rad, ry: rad, color: `hsl(${h.toFixed(1)}, 95%, ${(48 + r() * 30).toFixed(1)}%)` });
    }
    return dots;
}

/** Holographic foil: a tight dot grid with rainbow bands rolling through. */
export const FOIL_BASE = '#1a1622';
export function foilDots(): Dot[] {
    const step = 6;
    const dots: Dot[] = [];
    for (let y = 0; y < TILE; y += step) {
        for (let x = (y / step) % 2 ? step / 2 : 0; x < TILE; x += step) {
            const band = (Math.sin((2 * Math.PI * (x + 1.6 * y)) / TILE) + 1) / 2;
            const light = (45 + band * 30).toFixed(1);
            dots.push({ x, y, rx: 2.1, ry: 2.6, color: `hsl(${hueField(x, y).toFixed(1)}, 90%, ${light}%)` });
        }
    }
    return dots;
}

/** Paints a tile; every dot is also drawn one tile over in each direction, so the tile repeats without a seam. */
export function paintTile(ctx: CanvasRenderingContext2D, base: string, dots: Dot[], tilt = 0): void {
    ctx.fillStyle = base;
    ctx.fillRect(0, 0, TILE, TILE);
    for (const d of dots) {
        ctx.fillStyle = d.color;
        for (const dx of [-TILE, 0, TILE]) {
            for (const dy of [-TILE, 0, TILE]) {
                ctx.beginPath();
                ctx.ellipse(d.x + dx, d.y + dy, d.rx, d.ry, tilt, 0, 2 * Math.PI);
                ctx.fill();
            }
        }
    }
}

/**
 * How strongly glitter and foil sit over the player's colour. HARD-light, not overlay: overlay leaves a channel at exactly
 * 0 or 1 untouched, so on the game's pure colours (red #ff0000, yellow #ffff00, white) the texture vanished. Hard-light
 * lets the texture lead and every colour still reads as itself (all seven checked, 11-29).
 */
export const TEXTURE_STRENGTH = 0.5;

export type BakedEffect = 'glitter' | 'foil';
const rawTiles: Partial<Record<BakedEffect, HTMLCanvasElement>> = {};

function newCanvas(): CanvasRenderingContext2D | undefined {
    if (typeof document === 'undefined') return undefined;
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = TILE;
    return canvas.getContext?.('2d') ?? undefined;
}

function rawTile(effect: BakedEffect): HTMLCanvasElement | undefined {
    if (!rawTiles[effect]) {
        const ctx = newCanvas();
        if (!ctx) return undefined;
        if (effect === 'glitter') paintTile(ctx, GLITTER_BASE, glitterDots());
        else paintTile(ctx, FOIL_BASE, foilDots(), 0.5);
        rawTiles[effect] = ctx.canvas;
    }
    return rawTiles[effect];
}

/**
 * The texture tile already blended with one player's colour, as a PNG data URL (undefined where there is no canvas).
 * Blended here, once, instead of letting the browser blend every house on every frame: the live blend made panning a
 * textured board about 4x slower (17 ms -> 67 ms a frame at phone-like speed, 11-29).
 */
export function bakedTileDataUrl(effect: BakedEffect, color: string): string | undefined {
    const raw = rawTile(effect);
    const ctx = raw && newCanvas();
    if (!raw || !ctx) return undefined;
    ctx.fillStyle = color;
    ctx.fillRect(0, 0, TILE, TILE);
    ctx.globalAlpha = TEXTURE_STRENGTH;
    ctx.globalCompositeOperation = 'hard-light';
    ctx.drawImage(raw, 0, 0);
    return ctx.canvas.toDataURL('image/png');
}

export type TexturedEffect = 'chrome' | BakedEffect;
export const TEXTURED: TexturedEffect[] = ['chrome', 'glitter', 'foil'];

/** A colour as it can appear inside an SVG id ("#A52A2A" -> "a52a2a", "brown" -> "brown"). */
export function colorKey(color: string): string {
    return color.toLowerCase().replace(/[^a-z0-9]/g, '');
}

/**
 * What a textured skin fills its faces with: chrome's one shared gradient, or the glitter/foil tile baked for this
 * colour; the still copy for Calm and "reduce motion".
 */
export function texturePatternId(effect: TexturedEffect, moving: boolean, color = ''): string {
    const forColor = effect === 'chrome' ? '' : '-' + colorKey(color);
    return `pg-skin-${effect}${forColor}${moving ? '' : '-still'}`;
}

/**
 * The (effect, colour) tiles a table needs: one per seat wearing glitter or foil, plus both for `previewColor` (the
 * viewer's own colour while their skin picker is open, so its glitter and foil houses have something to show).
 */
export function bakedTilesNeeded(
    preferences: Preferences | undefined,
    colors: string[],
    previewColor?: string
): { effect: BakedEffect; color: string }[] {
    const needed = new Map<string, { effect: BakedEffect; color: string }>();
    const add = (effect: BakedEffect, color: string) => needed.set(effect + colorKey(color), { effect, color });
    colors.forEach((color, seat) => {
        const effect = chosenHouseEffect(preferences, seat);
        if ((effect === 'glitter' || effect === 'foil') && color) add(effect, color);
    });
    if (previewColor) {
        add('glitter', previewColor);
        add('foil', previewColor);
    }
    return [...needed.values()];
}

// ---- Motion, driven by one small loop (HouseSkinDefs.vue) rather than SVG <animateTransform>: WebKit (Safari, every
// iPhone browser) does not repaint a pattern or gradient animated that way, so skins sat frozen there (checked 11-29).
// The drift is slow (about a pixel a second at board size), so ~20 updates a second is plenty and cheaper than 60.

/** Glitter wanders out and back (16 s). */
export function glitterDrift(seconds: number): [number, number] {
    const p = (seconds % 16) / 16;
    const f = p < 0.5 ? p * 2 : 2 - p * 2;
    return [150 * f, 100 * f];
}

/** Foil rolls down one whole tile (9 s), so it loops without a seam. */
export function foilDrift(seconds: number): [number, number] {
    return [0, (TILE * (seconds % 9)) / 9];
}

/** Chrome's band sweeps across in 2.5 s, then rests off the house for 2 s. */
export function chromeSweep(seconds: number): number {
    const p = (seconds % 4.5) / 4.5;
    return p < 0.55 ? -260 + (720 * p) / 0.55 : 460;
}
