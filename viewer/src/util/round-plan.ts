import type { Move } from 'powergrid-engine';
import { MoveName, Phase } from 'powergrid-engine';
import type { PlannedMove, RoundPlan } from 'powergrid-engine/src/planning';
import { planMove } from 'powergrid-engine/src/planning';
import type { PhasePlan } from 'powergrid-engine/src/premoves';

/** The finished phases of a plan, ready to queue. Queued fuel carries its spending cap. */
export function completedPhases(plan: RoundPlan, fuelCap = 0): PhasePlan[] {
    return [Phase.Resources, Phase.Building, Phase.Bureaucracy].flatMap((phase): PhasePlan[] => {
        const moves = plan.entries.filter((e) => e.phase === phase).map((e) => e.move);
        if (!moves.length || moves[moves.length - 1].name !== MoveName.Pass) return [];
        return phase === Phase.Resources
            ? [{ phase: Phase.Resources as const, moves, maxSpend: fuelCap }]
            : [{ phase: phase as Phase.Building | Phase.Bureaucracy, moves }];
    });
}

const isFreePlant = (entry: PlannedMove) =>
    entry.phase === Phase.Bureaucracy &&
    entry.move.name === MoveName.UsePowerPlant &&
    (entry.move.data as { resourcesSpent: unknown[] }).resourcesSpent.length === 0;

/**
 * Power every fuel-free (green) plant the plan offers, as the live game does when
 * Bureaucracy starts. Each offer is read after the previous plant fires: it can change.
 */
export function powerFreePlants(plan: RoundPlan): RoundPlan {
    for (;;) {
        if (plan.finished || plan.state.phase !== Phase.Bureaucracy) return plan;
        const data = (plan.state.players[plan.seat].availableMoves?.UsePowerPlant || []).find(
            (offer) => offer.resourcesSpent.length === 0
        );
        if (!data) return plan;
        plan = planMove(plan, { name: MoveName.UsePowerPlant, data } as Move);
    }
}

/**
 * The entries left after one undo. Green plants powered on entering Bureaucracy go
 * with the move that entered it, so undo never just switches a green plant off.
 */
export function entriesAfterUndo(entries: PlannedMove[]): PlannedMove[] {
    let end = entries.length;
    while (end > 0 && isFreePlant(entries[end - 1])) end--;
    if (end === entries.length || (end > 0 && entries[end - 1].phase === Phase.Bureaucracy)) {
        return entries.slice(0, entries.length - 1);
    }
    return entries.slice(0, Math.max(0, end - 1));
}
