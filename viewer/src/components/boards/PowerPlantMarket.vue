<template>
    <g>
        <!-- Desktop keeps room for the auction and bid controls throughout the
             round, including before they appear and after the market shrinks. -->
        <g v-if="reserveLayout" visibility="hidden" aria-hidden="true" pointer-events="none">
            <rect
                x="160"
                y="0"
                :width="actualMarketWidth + 125 - 160"
                :height="Math.max(144, 80 + futureMarketRows * 50)"
            />
            <text :x="actualMarketWidth" y="14" font-weight="600">Current Auction</text>
            <text x="165" y="80" font-weight="600">Future Market</text>
        </g>
        <!-- The draw pile is rendered by Game.vue as its own group, not here: it is
             static reference art next to three interactive markets, so the portrait
             layout needs to be able to place it on a different row. -->
        <text x="165" y="14" font-weight="600" fill="black">Actual Market</text>
        <template v-for="(card, i) in actualMarketCards">
            <Card
                :key="card.id"
                :targetState="{ x: card.x, y: card.y }"
                :powerPlant="card.powerPlant"
                :class="{
                    'unavailable-plant':
                        canChoose && !(chooseablePowerPlants && chooseablePowerPlants.includes(card.powerPlant.number)),
                }"
                :data-market-plant="card.powerPlant.number"
                :canClick="canChoose && chooseablePowerPlants && chooseablePowerPlants.includes(card.powerPlant.number)"
                :hasDiscount="plantDiscountActive && i == 0"
                @click="choosePowerPlant(card.powerPlant)"
            />
        </template>

        <template v-if="futureMarketCards.length > 0">
            <text x="165" y="80" font-weight="600" fill="black">Future Market</text>
            <template v-for="card in futureMarketCards">
                <Card :key="card.id" :targetState="{ x: card.x, y: card.y }" :powerPlant="card.powerPlant" />
            </template>
        </template>

        <template v-if="chosenPowerPlant">
            <text :x="actualMarketWidth" y="14" font-weight="600" fill="black">Current Auction</text>
            <Card
                :key="chosenPowerPlant.id"
                :targetState="{ x: chosenPowerPlant.x, y: chosenPowerPlant.y }"
                :powerPlant="chosenPowerPlant.powerPlant"
            />
            <!-- Keyed per plant so every auction gets a fresh calculator: a reused
                 instance would keep displaying the previous auction's bid floor. The
                 draft key also resets a bid dialled before the game was rewound. -->
            <Calculator
                v-if="canBid"
                :key="'calc' + chosenPowerPlant.powerPlant.number + (editingBid ? '-edit' : '') + '-' + draftKey"
                :transform="`translate(${actualMarketWidth}, 80)`"
                :minValue="minBid"
                :maxValue="maxBid"
                :initialValue="initialBid"
                @bid="bid($event)"
            />
        </template>

        <!-- Keep the active market grouped; unavailable choices are muted individually. -->
        <rect
            v-if="canChoose && hasAvailablePlant"
            data-market-highlight
            x="160"
            y="5"
            :width="marketHighlightWidth"
            :height="marketHighlightHeight"
            fill="none"
            stroke="blue"
            stroke-width="2"
            rx="2"
            pointer-events="none"
            aria-hidden="true"
        />
    </g>
</template>

<script lang="ts">
import type { GameState } from 'powergrid-engine';
import { PowerPlant } from 'powergrid-engine/src/gamestate';
import { Vue, Component, Prop, Inject } from 'vue-property-decorator';
import { Card } from './../pieces';
import { Piece, Preferences } from '../../types/ui-data';
import Calculator from './../Calculator.vue';

@Component({
    components: {
        Card,
        Calculator,
    },
})
export default class PowerPlantMarket extends Vue {
    @Prop() cardsLeft?: number;
    @Prop() nextCardWeak?: boolean;
    @Prop() plantDiscountActive?: boolean;
    @Prop({ default: false }) reserveLayout!: boolean;
    @Prop({ default: 1 }) futureMarketRows!: number;
    @Prop() canBid?: boolean;
    @Prop() canChoose?: boolean;
    @Prop() chooseablePowerPlants?: number[];
    @Prop() minBid?: number;
    @Prop() maxBid?: number;
    @Prop() initialBid?: number;
    @Prop() editingBid?: boolean;
    @Prop({ default: 0 }) draftKey!: number;

    @Inject() preferences!: Preferences;

    actualMarketCards: Piece[] = [];
    futureMarketCards: Piece[] = [];
    chosenPowerPlant: Piece | null = null;
    actualMarketWidth: number = 430;
    get hasAvailablePlant(): boolean {
        return this.actualMarketCards.some((card) => this.chooseablePowerPlants?.includes(card.powerPlant!.number));
    }

    get marketHighlightWidth(): number {
        return Math.max(...this.actualMarketCards.map((card) => card.x + 65)) - 160;
    }

    get marketHighlightHeight(): number {
        return Math.max(...this.actualMarketCards.map((card) => card.y + 46)) - 5;
    }

    createPieces(gameState: GameState) {
        this.actualMarketWidth = gameState.map.actualMarketWidth ?? 430;
        this.actualMarketCards = [];
        // Step 3 holds at most 6 plants (3+3), but Manhattan's second-depletion
        // "whole market buyable" state keeps up to 8 in the actual market — wrap
        // at 4 per row there so cards 7 and 8 don't paint on top of the second row.
        const actualPerRow = gameState.actualMarket.length > 6 ? 4 : 3;

        gameState.actualMarket.forEach((card, i) => {
            if (gameState.futureMarket.length > 0) {
                if (card.number != gameState.chosenPowerPlant?.number) {
                    this.actualMarketCards.push({
                        id: 'actual_' + i,
                        x: 165 + i * 65,
                        y: 24,
                        powerPlant: card,
                    });
                }
            } else {
                if (card.number != gameState.chosenPowerPlant?.number) {
                    this.actualMarketCards.push({
                        id: 'actual_' + i,
                        x: 165 + (i % actualPerRow) * 65,
                        y: 24 + Math.floor(i / actualPerRow) * 56,
                        powerPlant: card,
                    });
                }
            }
        });

        this.futureMarketCards = [];
        gameState.futureMarket.forEach((card, i) => {
            if (card.number != gameState.chosenPowerPlant?.number) {
                // Europe step 1 has 5 plants in the future market; the 5th would
                // sit under the bid calculator at x=actualMarketWidth, so wrap
                // to a second row.
                this.futureMarketCards.push({
                    id: 'future_' + i,
                    x: 165 + (i % 4) * 65,
                    y: 90 + Math.floor(i / 4) * 50,
                    powerPlant: card,
                });
            }
        });

        if (gameState.chosenPowerPlant) {
            this.chosenPowerPlant = {
                id: 'chosen',
                x: this.actualMarketWidth + 30,
                y: 30,
                powerPlant: gameState.chosenPowerPlant,
            };
        } else {
            this.chosenPowerPlant = null;
        }
    }

    choosePowerPlant(powerPlant: PowerPlant) {
        this.$emit('choosePowerPlant', powerPlant);
    }

    bid(bid: number) {
        this.$emit('bid', bid);
    }
}
</script>

<style scoped>
.unavailable-plant {
    filter: grayscale(0.85);
    opacity: 0.45;
}
</style>
