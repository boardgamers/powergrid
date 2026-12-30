import Calculator from '@/components/Calculator.vue';
import Game from '@/components/Game.vue';
import { entriesAfterUndo, powerFreePlants } from '@/util/round-plan';
import { mount } from '@vue/test-utils';
import { expect } from 'chai';
import { MoveName, Phase, setup } from 'powergrid-engine';
import { PowerPlantType } from 'powergrid-engine/src/gamestate';
import de from '../../src/localization/de.json';
import fr from '../../src/localization/fr.json';
import { createTranslator } from '../../src/localization/runtime.js';
const {
    planMove,
    startRoundPlan,
}: typeof import('powergrid-engine/src/planning') = require('powergrid-engine/dist/src/planning');

const options = (Game as any).options;

describe('final ranking', () => {
    const ranking = (players: any[]) =>
        players.map((player) => options.methods.finalRanking.call({ G: { players } }, player));
    const player = (id: number, citiesPowered: number, money: number, cities: number) => ({
        id,
        citiesPowered,
        money,
        cities: new Array(cities),
    });

    it('shares a place between players level on powered cities, money and cities', () => {
        expect(
            ranking([player(0, 15, 20, 17), player(1, 16, 3, 17), player(2, 15, 20, 17), player(3, 15, 20, 16)])
        ).to.deep.equal([
            { ranking: 2, tied: true },
            { ranking: 1, tied: false },
            { ranking: 2, tied: true },
            { ranking: 4, tied: false },
        ]);
    });

    it('labels places for the final score table', () => {
        const players = [player(0, 15, 20, 17), player(1, 16, 3, 17), player(2, 15, 20, 17), player(3, 15, 20, 16)];
        const context: any = { G: { players } };
        context.finalRanking = (p: any) => options.methods.finalRanking.call(context, p);
        expect(players.map((p) => options.methods.placeLabel.call(context, p))).to.deep.equal([
            'Tied 2nd',
            '1st',
            'Tied 2nd',
            '4th',
        ]);
    });

    it('translates the status after a player name, and the places', () => {
        const t = createTranslator({ de, fr }, 'de');
        expect(t.translate('(Tied 2nd)')).to.equal('(geteilter 2.)');
        expect(t.translate('(Tied 5th)')).to.equal('(geteilter 5.)');
        expect(t.translate('(Bid: $13)')).to.equal('(Gebot: $13)');
        expect(t.translate('Tied 4th')).to.equal('geteilter 4.');
        expect(createTranslator({ fr }, 'fr').translate('(4th)')).to.equal('(4e)');
    });
});

describe('bid field', () => {
    it('sends a typed bid and refuses one below the minimum or above the money', async () => {
        const wrapper = mount(Calculator, { propsData: { minValue: 5, maxValue: 30 } });
        const input = wrapper.find('input');
        for (const [text, sent] of [
            ['4', false],
            ['31', false],
            ['', false],
            ['1x', false],
            ['12', true],
        ] as const) {
            input.setValue(text);
            await wrapper.vm.$nextTick();
            expect(input.classes('invalid'), text).to.equal(!sent);
            await input.trigger('keydown.enter');
        }
        expect(wrapper.emitted('bid')).to.deep.equal([[12]]);
        wrapper.destroy();
    });

    it('steps a typed bid with the arrows, back into the legal range', async () => {
        const wrapper = mount(Calculator, { propsData: { minValue: 5, maxValue: 30 } });
        wrapper.find('input').setValue('3');
        (wrapper.vm as any).add();
        expect((wrapper.vm as any).text).to.equal('5');
        wrapper.destroy();
    });
});

describe('round planner green plants', () => {
    function planToPowering() {
        const base = setup(3, { map: 'Germany', variant: 'recharged' }, 'green');
        const me = base.players[0];
        me.powerPlants = [
            { number: 13, type: PowerPlantType.Wind, cost: 0, citiesPowered: 1 },
            { number: 4, type: PowerPlantType.Coal, cost: 2, citiesPowered: 1, storage: 4 },
        ];
        me.coalCapacity = 4;
        me.coalLeft = 2;
        base.phase = Phase.Building;
        let plan = startRoundPlan(base, 0);
        plan = planMove(plan, { name: MoveName.Build, data: plan.state.players[0].availableMoves!.Build![0] });
        const built = plan;
        plan = powerFreePlants(planMove(plan, { name: MoveName.Pass, data: true }));
        return { built, plan };
    }

    it('powers fuel-free plants on reaching Bureaucracy, leaving the others to the player', () => {
        const { plan } = planToPowering();
        expect(plan.state.phase).to.equal(Phase.Bureaucracy);
        const used = plan.entries.filter((e) => e.move.name === MoveName.UsePowerPlant);
        expect(used.map((e) => (e.move.data as any).powerPlant)).to.deep.equal([13]);
        expect(plan.state.players[0].powerPlantsNotUsed).to.deep.equal([4]);
    });

    it('undoes the move that reached Bureaucracy together with the green plants it powered', () => {
        const { built, plan } = planToPowering();
        expect(entriesAfterUndo(plan.entries)).to.deep.equal(built.entries);
        const coal = plan.state.players[0].availableMoves!.UsePowerPlant![0];
        const fired = planMove(plan, { name: MoveName.UsePowerPlant, data: coal });
        expect(entriesAfterUndo(fired.entries)).to.deep.equal(plan.entries);
    });
});

describe('game stats', () => {
    // A finished 3-player Russia game, 14 rounds.
    const state: any = require('../../../engine/src/fixtures/RussiaStep3.json');
    const { replayStats, revenueShare, returnOnPlantSpend } = require('@/util/game-stats');
    const stats = replayStats(state);

    it('counts every plant won at auction', () => {
        const wins = state.log.filter((i: any) => i.type === 'event' && / wins the bid and pays /.test(i.event));
        expect(stats.plantsBought.reduce((a: number, b: number) => a + b, 0)).to.equal(wins.length);
        state.players.forEach((p: any, i: number) =>
            expect(stats.plantsBought[i]).to.be.at.least(p.powerPlants.length)
        );
    });

    it('splits the income into shares and relates it to plant and fuel spending', () => {
        state.players.forEach((p: any) => expect(revenueShare(state, p)).to.match(/^\d+\.\d%$/));
        const shares = state.players.map((p: any) => parseFloat(revenueShare(state, p)));
        expect(Math.abs(shares.reduce((a: number, b: number) => a + b, 0) - 100)).to.be.at.most(0.2);
        const p = state.players[0];
        expect(returnOnPlantSpend(p)).to.equal(
            (p.totalIncome / (p.totalSpentPlants + p.totalSpentResources)).toFixed(2) + '×'
        );
    });

    it('gets the same numbers from the public state the viewer receives', () => {
        const { stripSecret } = require('powergrid-engine/dist/index.js');
        expect(replayStats(JSON.parse(JSON.stringify(stripSecret(state))))).to.deep.equal(stats);
    });

    it('averages each seat’s place in turn order over every round', () => {
        expect(stats.averageTurnOrder).to.have.length(3);
        stats.averageTurnOrder.forEach((a: number) => expect(a).to.be.within(1, 3));
        expect(stats.averageTurnOrder.reduce((a: number, b: number) => a + b, 0)).to.be.closeTo(6, 1e-9);
    });
});
