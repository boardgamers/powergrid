import { playerSymbolGlyph } from '@boardgamers/protocol/player-symbols';
type ColorPreferences = {
    colorBlind?: boolean;
    preferredPlayerColors?: unknown;
    bgs?: { playerColors?: unknown };
};
const namedColors: Record<string, string> = {
    limegreen: '#32cd32',
    mediumorchid: '#ba55d3',
    red: '#ff0000',
    dodgerblue: '#1e90ff',
    yellow: '#ffff00',
    brown: '#a52a2a',
};
const hexColor = (color: unknown): string | undefined =>
    typeof color === 'string'
        ? namedColors[color] ?? (/^#[a-f0-9]{6}$/i.test(color) ? color.toLowerCase() : undefined)
        : undefined;
// The colours BGS offers by name, as fallbacks once the game's own run out.
const bgsPresets = ['#da4a47', '#e68b32', '#e8c844', '#42a06a', '#4595d1', '#9868c5', '#da73aa', '#e8e7de', '#414955'];

const channels = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const linear = (hex: string) =>
    channels(hex).map((channel) => {
        const value = channel / 255;
        return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
    });
/** Near-identical colours: the two differ by less than 24 across red, green and blue together. */
const nearlyEqual = (first: string, second: string) => {
    const [a, b] = [channels(first), channels(second)];
    return a.reduce((sum, value, i) => sum + (value - b[i]) ** 2, 0) < 24 ** 2;
};

/** Lightness, colourfulness and hue angle as the eye judges them (OKLCH). */
function oklch(hex: string): { l: number; c: number; h: number } {
    const [r, g, b] = linear(hex);
    const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    const a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    const yb = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
    return {
        l: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        c: Math.hypot(a, yb),
        h: (Math.atan2(yb, a) * 180) / Math.PI,
    };
}

/**
 * Whether players would call two colours by the same name ("my green and your green"):
 * two greys of similar lightness, or two colours within 22° of hue. The colours a game or
 * BGS offers side by side are 29° or more apart; a same-named pair is at most 15° apart.
 */
export function sameColourFamily(first: string, second: string): boolean {
    const a = oklch(first);
    const b = oklch(second);
    const grey = 0.04;
    if (a.c < grey || b.c < grey) return a.c < grey && b.c < grey && Math.abs(a.l - b.l) < 0.2;
    const turn = Math.abs(a.h - b.h);
    return Math.min(turn, 360 - turn) < 22;
}

/**
 * Whether two colours would be confused on the board: nearly the same colour, or of one
 * family. A game's own palette is a deliberate set (its red and brown share a hue), so two
 * of its colours are never held to the family test.
 */
export function coloursClash(first: string, second: string, palette: string[] = []): boolean {
    const a = hexColor(first);
    const b = hexColor(second);
    if (!a || !b) return first === second;
    const own = palette.map(hexColor);
    return nearlyEqual(a, b) || (!(own.includes(a) && own.includes(b)) && sameColourFamily(a, b));
}

/** The custom colours players bring, by seat: BGS's live preferences, else what setup recorded. */
export function customPlayerColors(
    preferences?: ColorPreferences,
    recorded?: (string | null)[]
): (string | undefined)[] {
    if (preferences?.colorBlind) return [];
    const live = preferences?.preferredPlayerColors;
    return (Array.isArray(live) ? live : recorded ?? []).map((color) =>
        typeof color === 'string' && /^#[a-f0-9]{6}$/i.test(color) ? color.toLowerCase() : undefined
    );
}

export function resolvePlayerColors(
    defaults: string[],
    players: { id: number; color?: string }[],
    preferences?: ColorPreferences,
    viewerIndex?: number
): string[] {
    const colors = [...defaults];
    for (const player of players) if (player.color) colors[player.id] = player.color;

    if (preferences?.colorBlind) return colors;
    const custom = preferences?.preferredPlayerColors;
    if (Array.isArray(custom)) {
        const chosen: (string | undefined)[] = colors.map(() => undefined);
        const palette = [...colors, ...defaults];
        const clash = (first: string, second: string) => coloursClash(first, second, palette);
        const distinct = (color: string) => chosen.every((other) => !other || !clash(color, other));
        const order = colors.map((_, i) => i);
        if (
            viewerIndex !== undefined &&
            Number.isInteger(viewerIndex) &&
            viewerIndex >= 0 &&
            viewerIndex < colors.length
        ) {
            order.splice(viewerIndex, 1);
            order.unshift(viewerIndex);
        }
        for (const i of order) {
            const color =
                typeof custom[i] === 'string' && /^#[a-f0-9]{6}$/i.test(custom[i]) ? hexColor(custom[i]) : undefined;
            if (color && distinct(color)) chosen[i] = color;
        }
        // Only a seat with a player holds a colour: an empty seat's colour stays free to hand out.
        const seats = players.length ? players.map((player) => player.id) : colors.map((_, i) => i);
        for (const i of seats) if (!chosen[i] && distinct(colors[i])) chosen[i] = colors[i];
        // A player moved off their colour takes one nobody holds, because the Journal still paints
        // every name in its seat colour: the game's spare colours first, then BGS's. A colour
        // another player gave up comes last.
        const held = (color: string, seat: number) => seats.some((i) => i !== seat && clash(color, colors[i]));
        for (const i of seats) {
            if (chosen[i]) continue;
            chosen[i] =
                [...defaults, ...bgsPresets].find((color) => distinct(color) && !held(color, i)) ??
                [...colors, ...defaults, ...bgsPresets].find(distinct) ??
                colors[i];
        }
        return colors.map((color, i) => chosen[i] ?? color);
    }

    // Older hosts send a whole default-filled palette; it cannot safely override a draft.
    const preferred = preferences?.bgs?.playerColors;
    if (!players.some((player) => player.color) && Array.isArray(preferred)) {
        preferred.slice(0, colors.length).forEach((color, i) => {
            if (typeof color === 'string' && /^#[a-f0-9]{6}$/i.test(color)) colors[i] = color;
        });
    }
    return colors;
}

export function colorText(color = ''): string {
    const hex = namedColors[color] ?? color;
    if (!/^#[a-f0-9]{6}$/i.test(hex)) return '#111';
    const [r, g, b] = linear(hex);
    return r * 0.2126 + g * 0.7152 + b * 0.0722 > 0.179 ? '#000' : '#fff';
}

export function playerSymbol(index: number, preferences: { bgs?: { playerSymbols?: string[] } }): string {
    return playerSymbolGlyph(preferences.bgs?.playerSymbols?.[index], String(index + 1));
}
