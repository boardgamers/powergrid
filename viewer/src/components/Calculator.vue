<template>
    <g class="calculator">
        <rect width="125" height="64" rx="4" />
        <!-- The bids this field accepts. -->
        <text data-bid-range x="62.5" y="56" text-anchor="middle" font-size="12" fill="white">{{ range }}</text>
        <!-- The visor is a field: type a bid, or step it with the arrows. A bid outside
             the legal range turns the visor red and is not sent. -->
        <foreignObject x="10" y="10" width="30" height="30">
            <input
                xmlns="http://www.w3.org/1999/xhtml"
                class="visor"
                :class="{ invalid }"
                type="text"
                inputmode="numeric"
                pattern="[0-9]*"
                maxlength="3"
                aria-label="Bid"
                :aria-invalid="invalid ? 'true' : 'false'"
                :value="text"
                @input="onInput($event.target.value)"
                @focus="$event.target.select()"
                @keydown.enter.prevent="bid()"
                @keydown.up.prevent="add()"
                @keydown.down.prevent="sub()"
            />
        </foreignObject>
        <g :style="value < maxValue ? 'cursor: pointer' : ''" @click="add()">
            <rect x="48" y="7" width="24" height="15" fill="gray" stroke="gray" rx="2" />
            <path d="M52,17 l8,-6 l8,6" fill="none" stroke="white" stroke-width="3" />
        </g>
        <g :style="value > minValue ? 'cursor: pointer' : ''" @click="sub()">
            <rect x="48" y="28" width="24" height="15" fill="gray" stroke="gray" rx="2" />
            <path d="M52,32 l8,6 l8,-6" fill="none" stroke="white" stroke-width="3" />
        </g>
        <g :style="invalid ? '' : 'cursor: pointer'" :opacity="invalid ? 0.5 : 1" @click="bid()">
            <rect class="button" x="80" y="7" width="36" height="36" fill="gray" rx="2" />
            <text x="97" y="25" fill="white" text-anchor="middle">OK</text>
        </g>
    </g>
</template>
<script lang="ts">
import { Vue, Component, Prop, Watch } from 'vue-property-decorator';

@Component({
    created(this: Calculator) {
        this.setValue(Math.min(this.maxValue, Math.max(this.minValue, this.initialValue ?? this.minValue)));
    },
})
export default class Calculator extends Vue {
    @Prop()
    minValue;

    @Prop()
    maxValue;

    @Prop() initialValue?: number;

    value: number = 0;
    // What the visor shows: the typed text, which may not (yet) be a legal bid.
    text = '0';

    get range() {
        return this.maxValue >= this.minValue ? `$${this.minValue}–$${this.maxValue}` : `$${this.minValue}`;
    }

    get invalid() {
        return !/^\d+$/.test(this.text) || this.value < this.minValue || this.value > this.maxValue;
    }

    setValue(value: number) {
        this.value = value;
        this.text = String(value);
    }

    onInput(text: string) {
        this.text = text.trim();
        if (/^\d+$/.test(this.text)) this.value = Number(this.text);
    }

    // The legal floor can rise while the calculator is open (e.g. a rival bid in a
    // classic auction). Lift a stale value to the floor; never lower a dialed-in bid.
    @Watch('minValue')
    onMinValueChanged() {
        if (this.value < this.minValue) this.setValue(this.minValue);
    }

    add() {
        this.setValue(Math.min(this.maxValue, Math.max(this.minValue, this.value + 1)));
    }

    sub() {
        this.setValue(Math.max(this.minValue, Math.min(this.maxValue, this.value - 1)));
    }

    bid() {
        if (this.invalid) return;
        this.$emit('bid', this.value);
    }
}
</script>
<style lang="scss">
.calculator {
    fill: #333;

    .button {
        cursor: pointer;
    }

    .visor {
        box-sizing: border-box;
        width: 30px;
        height: 30px;
        margin: 0;
        padding: 0;
        border: 0;
        border-radius: 2px;
        background: lime;
        color: black;
        font: 16px system-ui;
        text-align: center;
        outline: none;

        &:focus {
            box-shadow: inset 0 0 0 2px #2b7a2b;
        }

        &.invalid {
            background: #ff8a80;
        }
    }
}
</style>
