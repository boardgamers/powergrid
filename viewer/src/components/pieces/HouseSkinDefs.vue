<template>
    <!-- What the chrome, glitter and foil house skins fill their faces with, drawn ONCE per board and shared by every
         house: chrome's gradient, and a glitter/foil tile for each player colour that wears one, blended with that
         colour here (see bakedTileDataUrl). Each has a moving version and a still copy for Calm and "reduce motion".
         Lives inside the board's own SVG: kept in a separate hidden SVG, John's iPhone only showed the drift after he
         panned (11-29), and keeping the textures beside the houses is the likely cure. The look comes from the 11-08
         House textures page. -->
    <defs class="house-skin-defs">
        <!-- chrome: a bright band of light sliding across the house, in its own colour (moved by drift()) -->
        <linearGradient
            id="pg-skin-chrome"
            data-drift="chrome"
            gradientUnits="userSpaceOnUse"
            x1="-200"
            y1="0"
            x2="200"
            y2="460"
            gradientTransform="translate(-260 0)"
        >
            <stop v-for="(stop, i) in chromeStops" :key="i" v-bind="stop" />
        </linearGradient>
        <linearGradient
            id="pg-skin-chrome-still"
            gradientUnits="userSpaceOnUse"
            x1="-200"
            y1="0"
            x2="200"
            y2="460"
            gradientTransform="translate(190 0)"
        >
            <stop v-for="(stop, i) in chromeStops" :key="i" v-bind="stop" />
        </linearGradient>

        <!-- glitter and foil: the rainbow drifts across the house (moved by drift() below) -->
        <pattern
            v-for="t in baked"
            :id="t.id"
            :key="t.id"
            :data-drift="t.moving ? t.effect : undefined"
            patternUnits="userSpaceOnUse"
            :width="tile"
            :height="tile"
        >
            <image :href="t.url" :width="tile" :height="tile" />
        </pattern>
    </defs>
</template>
<script lang="ts">
import { Component, Prop, Vue } from 'vue-property-decorator';
import type { Preferences } from '../../types/ui-data';
import {
    bakedTileDataUrl,
    bakedTilesNeeded,
    chromeSweep,
    foilDrift,
    glitterDrift,
    TILE,
    texturePatternId,
} from '../../util/house-effects';

const FRAME_MS = 50; // ~20 updates a second: the drift is slow, so more would only cost

// Baked once per page per (effect, colour), whichever board asks first.
const cache = new Map<string, string | undefined>();

@Component
export default class HouseSkinDefs extends Vue {
    @Prop() readonly preferences?: Preferences;
    @Prop({ default: () => [] }) readonly colors!: string[];
    /** The viewer's own colour while their skin picker is open: its glitter and foil previews need tiles too. */
    @Prop() readonly previewColor?: string;

    readonly tile = TILE;
    readonly chromeStops = [
        { offset: '0', 'stop-color': '#000', 'stop-opacity': '.55' },
        { offset: '.38', 'stop-color': '#000', 'stop-opacity': '.15' },
        { offset: '.47', 'stop-color': '#fff', 'stop-opacity': '.95' },
        { offset: '.53', 'stop-color': '#fff', 'stop-opacity': '.95' },
        { offset: '.62', 'stop-color': '#000', 'stop-opacity': '.1' },
        { offset: '1', 'stop-color': '#000', 'stop-opacity': '.5' },
    ];

    // Set in mounted(). (The loop's state lives in that closure, not in class fields: a class-field arrow function
    // loses `this` in these Vue class components, which silently kept the pause below from ever pausing.)
    private stop: (() => void) | null = null;

    mounted() {
        let frame = 0;
        let last = 0;
        let elapsed = 0; // seconds of drift so far: it only advances while nobody drags, so it resumes where it stopped
        let pressed = false;
        let wheelUntil = 0;
        // The shimmer holds still while the board is being dragged, pinched or wheeled: nobody watches it then, and a
        // pan frame then costs what a plain board costs (moving textures made pan frames 2-3x slower, 11-29).
        const onDown = () => (pressed = true);
        const onUp = () => (pressed = false);
        const onWheel = () => (wheelUntil = performance.now() + 400);
        window.addEventListener('pointerdown', onDown, true);
        window.addEventListener('pointerup', onUp, true);
        window.addEventListener('pointercancel', onUp, true);
        window.addEventListener('wheel', onWheel, { capture: true, passive: true });
        const tick = (now: number) => {
            frame = requestAnimationFrame(tick);
            const dt = now - last;
            if (dt < FRAME_MS) return;
            last = now;
            if (pressed || now < wheelUntil) return;
            elapsed += Math.min(dt, 250) / 1000;
            this.drift(elapsed);
        };
        frame = requestAnimationFrame(tick);
        this.stop = () => {
            cancelAnimationFrame(frame);
            window.removeEventListener('pointerdown', onDown, true);
            window.removeEventListener('pointerup', onUp, true);
            window.removeEventListener('pointercancel', onUp, true);
            window.removeEventListener('wheel', onWheel, true);
        };
    }

    beforeDestroy() {
        this.stop?.();
    }

    /** Moves every moving texture (the still copies carry no data-drift, so Calm and reduce motion stay put). */
    drift(seconds: number) {
        for (const el of (this.$el as Element).querySelectorAll('[data-drift]')) {
            const kind = el.getAttribute('data-drift');
            if (kind === 'chrome') {
                el.setAttribute('gradientTransform', `translate(${chromeSweep(seconds).toFixed(1)} 0)`);
            } else {
                const [x, y] = kind === 'glitter' ? glitterDrift(seconds) : foilDrift(seconds);
                el.setAttribute('patternTransform', `translate(${x.toFixed(1)} ${y.toFixed(1)})`);
            }
        }
    }

    /** Two patterns (moving + still) per (effect, colour) in use at this table. */
    get baked(): { id: string; url: string; effect: string; moving: boolean }[] {
        return bakedTilesNeeded(this.preferences, this.colors, this.previewColor).flatMap(({ effect, color }) => {
            const key = effect + ':' + color;
            if (!cache.has(key)) cache.set(key, bakedTileDataUrl(effect, color));
            const url = cache.get(key);
            if (!url) return [];
            return [true, false].map((moving) => ({
                id: texturePatternId(effect, moving, color),
                url,
                effect,
                moving,
            }));
        });
    }
}
</script>
