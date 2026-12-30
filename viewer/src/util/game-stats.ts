import type { GameState, Player } from 'powergrid-engine';
import { Phase, reconstructState } from 'powergrid-engine';

/** A player's share of all the income paid out over the game, as a percentage to one decimal. */
export function revenueShare(G: GameState, player: Player): string {
    const total = G.players.reduce((sum, p) => sum + p.totalIncome, 0);
    return total ? `${((100 * player.totalIncome) / total).toFixed(1)}%` : '-';
}

/** Income over the game for each dollar spent on plants and fuel. */
export function returnOnPlantSpend(player: Player): string {
    const spent = player.totalSpentPlants + player.totalSpentResources;
    return spent ? `${(player.totalIncome / spent).toFixed(2)}×` : '-';
}

export interface ReplayStats {
    /** Plants each seat bought over the game. */
    plantsBought: number[];
    /** Each seat's average place in turn order, 1 being the leader, over every round played. */
    averageTurnOrder: number[];
}

/**
 * Statistics the final state does not keep, from one replay of the game. A plant is
 * counted when it first appears in a seat's hand; the turn order is read as each round's
 * Resources phase begins (after Round 1's reorder, and Baden-Württemberg's late one).
 * Returns null when the replay fails.
 */
export function replayStats(state: GameState): ReplayStats | null {
    const owned = state.players.map(() => new Set<number>());
    const plantsBought = state.players.map(() => 0);
    const totals = state.players.map(() => 0);
    const rounds = new Set<number>();
    try {
        reconstructState(state, undefined, false, (G) => {
            G.players.forEach((player, seat) => {
                for (const plant of player.powerPlants) {
                    if (owned[seat].has(plant.number)) continue;
                    owned[seat].add(plant.number);
                    plantsBought[seat]++;
                }
            });
            if (G.phase !== Phase.Resources || rounds.has(G.round)) return;
            rounds.add(G.round);
            G.playerOrder.forEach((seat, index) => (totals[seat] += index + 1));
        });
    } catch (error) {
        return null;
    }
    if (!rounds.size) return null;
    return { plantsBought, averageTurnOrder: totals.map((total) => total / rounds.size) };
}
