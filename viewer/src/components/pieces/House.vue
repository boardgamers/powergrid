<template>
    <g :id="elId" :class="['piece']" :transform="`translate(${currentX}, ${currentY}) scale(${scale})`">
        <!-- <path d="M15 0 L30 10 L30 30 L0 30 L0 10Z" :fill="color" stroke="black" /> -->
        <path
            d="M187.698 263.636V456.017L3 341.204V169.522L80.8579 108.141L187.698 263.636Z"
            :fill="color"
            stroke="#010101"
            stroke-width="12"
            stroke-miterlimit="10"
        />
        <path
            d="M395.724 136.361V300.164L187.698 456.017V263.636L395.724 136.361Z"
            :fill="color"
            stroke="#010101"
            stroke-width="12"
            stroke-miterlimit="10"
        />
        <path
            d="M395.724 136.361L187.698 263.636L80.8579 108.141L304.771 4L395.724 136.361Z"
            :fill="color"
            stroke="#010101"
            stroke-width="12"
            stroke-miterlimit="10"
        />
        <!-- House skins (the owner's shared houseEffect; each watcher can calm or hide others'). Drawn over the
             colour, under the Christmas snow and the colour-blind symbol, which must always stay readable. -->
        <g
            v-if="skin"
            :class="['house-skin', 'skin-' + skin.effect, { moving: skin.moving }]"
            :data-skin="skin.effect"
            pointer-events="none"
        >
            <template v-if="skin.effect === 'chrome'">
                <path
                    d="M395.724 136.361L187.698 263.636L80.8579 108.141L304.771 4L395.724 136.361Z"
                    fill="white"
                    opacity="0.5"
                />
                <path
                    d="M187.698 263.636V456.017L3 341.204V169.522L80.8579 108.141L187.698 263.636Z"
                    fill="white"
                    opacity="0.28"
                />
                <path
                    d="M395.724 136.361V300.164L187.698 456.017V263.636L395.724 136.361Z"
                    fill="black"
                    opacity="0.18"
                />
                <path d="M120 120L200 82L250 320L190 356Z" fill="white" opacity="0.45" />
            </template>
            <g v-else-if="skin.effect === 'breathe'" class="glow">
                <path
                    d="M187.698 263.636V456.017L3 341.204V169.522L80.8579 108.141L187.698 263.636Z"
                    fill="none"
                    stroke="white"
                    stroke-width="44"
                    stroke-linejoin="round"
                />
                <path
                    d="M395.724 136.361V300.164L187.698 456.017V263.636L395.724 136.361Z"
                    fill="none"
                    stroke="white"
                    stroke-width="44"
                    stroke-linejoin="round"
                />
                <path
                    d="M395.724 136.361L187.698 263.636L80.8579 108.141L304.771 4L395.724 136.361Z"
                    fill="none"
                    stroke="white"
                    stroke-width="44"
                    stroke-linejoin="round"
                />
            </g>
            <g v-else-if="skin.effect === 'foil'" class="foil">
                <path
                    d="M395.724 136.361L187.698 263.636L80.8579 108.141L304.771 4L395.724 136.361Z"
                    fill="#4fd1ff"
                    opacity="0.42"
                />
                <path
                    d="M187.698 263.636V456.017L3 341.204V169.522L80.8579 108.141L187.698 263.636Z"
                    fill="#ff5fd2"
                    opacity="0.36"
                />
                <path
                    d="M395.724 136.361V300.164L187.698 456.017V263.636L395.724 136.361Z"
                    fill="#ffe14f"
                    opacity="0.36"
                />
            </g>
            <template v-else-if="skin.effect === 'glitter'">
                <circle
                    v-for="(f, i) in glitter"
                    :key="i"
                    class="fleck"
                    :cx="f.x"
                    :cy="f.y"
                    :r="f.r"
                    :fill="f.gold ? '#ffe9a8' : 'white'"
                    :style="{ animationDelay: f.delay + 's' }"
                />
            </template>
            <template v-if="skin.effect === 'sparkle' || skin.effect === 'sparkleFull'">
                <path
                    v-for="(star, i) in skin.effect === 'sparkle' ? gentleStars : fullStars"
                    :key="'s' + i"
                    class="star"
                    :d="star.d"
                    fill="white"
                    stroke="#fff7c2"
                    stroke-width="4"
                    :style="{ animationDelay: star.delay + 's' }"
                />
            </template>
        </g>
        <!-- Christmas, Dec 1 - Jan 6: snow on the roof (inset, so a rim of the player's
             colour still shows) and a string of lights along the roofline. Drawn under
             the colour-blind symbol, which must always stay readable. -->
        <g v-if="holiday !== 'none'" :class="['house-holiday', holiday]" data-holiday="christmas" pointer-events="none">
            <path
                d="M395.724 136.361L187.698 263.636L80.8579 108.141L304.771 4L395.724 136.361Z"
                fill="#fbfdff"
                stroke="#d7e3ec"
                stroke-width="4"
                transform="translate(242 128) scale(0.8) translate(-242 -128)"
            />
            <polyline :points="rooflinePoints" fill="none" stroke="#24352a" stroke-width="5" stroke-linejoin="round" />
            <circle
                v-for="(bulb, i) in bulbs"
                :key="i"
                :cx="bulb.x"
                :cy="bulb.y"
                r="18"
                :fill="bulb.color"
                stroke="#1b2a20"
                stroke-width="3"
                :class="['bulb', { alternate: bulb.alternate }]"
            />
        </g>
        <g v-if="preferences.colorBlind && owner !== undefined" class="house-owner" pointer-events="none">
            <path
                v-if="ownerSymbolPath"
                :d="ownerSymbolPath"
                transform="translate(-40, -5) scale(20)"
                fill="#17251d"
                stroke="white"
                stroke-width="1.4"
                stroke-linejoin="round"
                paint-order="stroke fill"
            />
            <text
                v-else
                x="200"
                y="235"
                text-anchor="middle"
                dominant-baseline="central"
                stroke="white"
                stroke-width="18"
                stroke-linejoin="round"
                paint-order="stroke fill"
                style="font: bold 480px sans-serif; fill: #17251d"
                >{{ ownerSymbol }}</text
            >
        </g>
        <title>{{ houseTitle }}</title>
    </g>
</template>
<script lang="ts">
import { playerSymbol } from '../../player-colors';
import { BULBS, holidayLook, ROOFLINE_POINTS } from '../../util/holiday';
import { FULL_STARS, GENTLE_STARS, GLITTER, houseEffectLook } from '../../util/house-effects';
import { isPlayerSymbol, PLAYER_SYMBOLS } from '@boardgamers/protocol/player-symbols';
import { PieceType, Preferences } from './../../types/ui-data';
import { Component, Inject, InjectReactive, Mixins, Prop } from 'vue-property-decorator';
import Piece from './Piece.vue';

@Component({
    created(this: House) {
        this.pieceType = PieceType.House;
    },
})
export default class House extends Mixins(Piece) {
    @Inject() readonly preferences!: Preferences;

    @InjectReactive()
    readonly player!: number;

    @Prop()
    color?: string;

    @Prop({ default: 0.035 })
    scale!: number;

    @Prop()
    owner?: number;

    @Prop()
    ownerName?: string;

    readonly bulbs = BULBS;
    readonly rooflinePoints = ROOFLINE_POINTS;
    readonly gentleStars = GENTLE_STARS;
    readonly fullStars = FULL_STARS;
    readonly glitter = GLITTER;

    get skin() {
        return houseEffectLook(this.preferences, this.owner, this.player);
    }

    get holiday() {
        return holidayLook(this.preferences);
    }

    get ownerSymbol() {
        return playerSymbol(this.owner!, this.preferences);
    }

    get ownerSymbolPath() {
        const symbol = this.preferences.bgs?.playerSymbols?.[this.owner!];
        return isPlayerSymbol(symbol) ? PLAYER_SYMBOLS[symbol].path : undefined;
    }

    get houseTitle() {
        if (this.owner !== undefined && this.owner === this.player) return 'Your House';
        if (this.ownerName) return `${this.ownerName}'s House`;
        return this.owner === undefined ? 'House' : `Player ${this.owner + 1}'s House`;
    }
}
</script>

<style>
.house-holiday.lively .bulb {
    animation: house-bulb-blink 1.6s steps(1, end) infinite;
}

.house-holiday.lively .bulb.alternate {
    animation-delay: 0.8s;
}

@keyframes house-bulb-blink {
    0% {
        opacity: 1;
    }
    50% {
        opacity: 0.3;
    }
}

.house-skin.skin-breathe .glow {
    opacity: 0.35;
}
.house-skin.skin-breathe.moving .glow {
    animation: house-skin-breathe 2.8s ease-in-out infinite;
}
.house-skin.skin-sparkle.moving .star {
    animation: house-skin-twinkle 3.3s ease-in-out infinite;
}
.house-skin.skin-sparkleFull.moving .star {
    animation: house-skin-twinkle 1.6s ease-in-out infinite;
}
.house-skin.skin-glitter .fleck {
    opacity: 0.85;
}
.house-skin.skin-glitter.moving .fleck {
    animation: house-skin-twinkle 2.4s ease-in-out infinite;
}
/* Foil: the colours slowly drift round the wheel (6 s: slow on purpose, for older eyes). */
.house-skin.skin-foil.moving .foil {
    animation: house-skin-foil 6s linear infinite;
}

@keyframes house-skin-breathe {
    0%,
    100% {
        opacity: 0.08;
    }
    50% {
        opacity: 0.6;
    }
}

@keyframes house-skin-twinkle {
    0%,
    100% {
        opacity: 1;
    }
    50% {
        opacity: 0.15;
    }
}

@keyframes house-skin-foil {
    from {
        filter: hue-rotate(0deg);
    }
    to {
        filter: hue-rotate(360deg);
    }
}

@media (prefers-reduced-motion: reduce) {
    .house-holiday .bulb,
    .house-skin * {
        animation: none !important;
    }
}
</style>
