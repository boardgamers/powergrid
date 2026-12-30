import { completedPhases } from '@/util/round-plan';
import { expect } from 'chai';
import { MoveName, Phase, setup } from 'powergrid-engine';
// Use source types so the app can type-check before the engine build. Unit tests run the compiled engine.
const {
    planMove,
    startRoundPlan,
}: typeof import('powergrid-engine/src/planning') = require('powergrid-engine/dist/src/planning');

describe('round planner queue selection', () => {
    it('queues complete fuel, building and powering phases with the fuel cap, excluding assumed plant purchases', () => {
        const base = setup(3, { map: 'Germany' }, 'budget');
        base.players[0].money = 70;
        let plan = startRoundPlan(base, 0);
        plan = planMove(plan, { name: MoveName.ChoosePowerPlant, data: 3 });
        plan = planMove(plan, { name: MoveName.Bid, data: 15 });
        const buy = plan.state.players[0].availableMoves!.BuyResource!.find((m) => m.resource === 'oil')!;
        plan = planMove(plan, { name: MoveName.BuyResource, data: { resource: buy.resource } });
        plan = planMove(plan, { name: MoveName.BuyResource, data: { resource: buy.resource } });
        const resources = 55 - plan.state.players[0].money;
        plan = planMove(plan, { name: MoveName.Pass, data: true });
        const city = plan.state.players[0].availableMoves!.Build![0];
        plan = planMove(plan, { name: MoveName.Build, data: city });
        expect(completedPhases(plan, resources)).to.deep.equal([
            {
                phase: Phase.Resources,
                moves: plan.entries.filter((e) => e.phase === Phase.Resources).map((e) => e.move),
                maxSpend: resources,
            },
        ]);
        plan = planMove(plan, { name: MoveName.Pass, data: true });
        expect(completedPhases(plan).map((p) => p.phase)).to.deep.equal([Phase.Resources, Phase.Building]);
        const use = plan.state.players[0].availableMoves!.UsePowerPlant![0];
        plan = planMove(plan, { name: MoveName.UsePowerPlant, data: use });
        plan = planMove(plan, { name: MoveName.Pass, data: true });
        expect(plan.state.players[0].money).to.equal(67 - resources);
        expect(completedPhases(plan).map((p) => p.phase)).to.deep.equal([
            Phase.Resources,
            Phase.Building,
            Phase.Bureaucracy,
        ]);
        expect(base.players[0].money).to.equal(70);
    });
});
