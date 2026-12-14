<template>
    <g
        :class="['button', { enabled, highlightButton }]"
        :data-board-control="control"
        role="button"
        :aria-label="text"
        :aria-describedby="countdown !== null ? countdownDescriptionId : undefined"
        :tabindex="enabled ? 0 : -1"
        :aria-disabled="!enabled"
        @click="enabled && $emit('click')"
        @keydown.enter.prevent="enabled && $emit('click')"
        @keydown.space.prevent="enabled && $emit('click')"
    >
        <rect
            class="undo-background board-control-border turn-action-border"
            :width="width"
            :height="height"
            fill="gainsboro"
            stroke="black"
            rx="4"
        />
        <ActionLabel v-if="showText" :text="text" :width="width" :height="height" />
        <image
            v-else-if="icon === 'undo'"
            data-action-icon
            :x="width / 2 - 10"
            :y="height / 2 - 10"
            width="20"
            height="20"
            href="../../icons/undo.svg"
            aria-hidden="true"
        />
        <path
            v-else
            data-action-icon
            d="M-7 -7L7 7 M7 -7L-7 7"
            :transform="`translate(${width / 2}, ${height / 2})`"
            stroke="black"
            stroke-width="2"
            stroke-linecap="round"
            aria-hidden="true"
        />
        <g v-if="countdown !== null" class="undo-countdown" aria-hidden="true">
            <rect :x="width - 39" y="2" width="36" height="15" rx="3" fill="#287448" />
            <text :x="width - 21" y="13" text-anchor="middle" fill="white" font-size="11" font-weight="bold">
                {{ countdown }}s
            </text>
        </g>
        <title>{{ text }}</title>
        <desc v-if="countdown !== null" :id="countdownDescriptionId">{{ countdown }} seconds remaining</desc>
    </g>
</template>
<script lang="ts">
import { Vue, Component, Prop } from 'vue-property-decorator';
import ActionLabel from './ActionLabel.vue';

let nextCountdownDescriptionId = 0;

@Component({ components: { ActionLabel } })
export default class UndoButton extends Vue {
    readonly countdownDescriptionId = `powergrid-undo-countdown-${++nextCountdownDescriptionId}`;
    @Prop({ default: 'Undo last move' }) text!: string;
    @Prop() enabled!: boolean;
    @Prop() highlightButton!: boolean;
    @Prop({ default: 'undo' }) control!: string;
    @Prop({ default: 'undo' }) icon!: 'undo' | 'cancel';
    @Prop({ default: false }) showText!: boolean;
    @Prop({ default: null }) countdown!: number | null;
    @Prop({ default: 80 }) width!: number;
    @Prop({ default: 26 }) height!: number;
}
</script>
