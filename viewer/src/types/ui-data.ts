import { PowerPlant } from 'powergrid-engine/src/gamestate';

export interface UIData {
    waitingAnimations: number;
}

export type Preferences = {
    locale?: string;
    preferredPlayerColors?: (string | null)[];
    geographicBackground?: 'terrain' | 'wash' | 'line' | 'none';
    bgs?: {
        playerSymbols?: string[];
        playerColors?: string[];
        // sharedPreferences: each seat's BGS *shared* preferences (e.g. houseEffect), resolved by the platform.
        players?: { pro: boolean; sharedPreferences?: Record<string, string | boolean> }[];
        supporterBadge?: { url: string; label: string };
    };
    analysis?: boolean;
    sound: boolean;
    colorBlind: boolean;
    textActions?: boolean;
    /** Christmas snow and lights on houses, Dec 1 - Jan 6. Absent = on. */
    holidayDecorations?: 'on' | 'calm' | 'off';
    /** How OTHER players' house skins look to this watcher. Absent = on. */
    othersHouseEffects?: 'on' | 'calm' | 'off';
    /** Legacy host preference; help indicators are now always visible. */
    disableHelp?: boolean;
    showUnselectedRegions?: boolean;
    adjustPlayerOrder: boolean;
};

export interface Piece {
    id: string;
    x: number;
    y: number;
    owner?: number;
    ownerName?: string;
    color?: string;
    powerPlant?: PowerPlant;
    transparent?: boolean;
    // Per-piece render scale override (House defaults to 0.035; Manhattan enlarges).
    scale?: number;
    side?: 'north' | 'south';
    // South Africa: this coal cube sits in the storage pool below the market.
    // Clicking emits buyResource with fromStorage:true (flat $8 buy).
    fromStorage?: boolean;
    // Empty spaces only: distance from the market's fill line, 1 for the space the
    // next cube would come back to. A purchase made this turn can be taken back by
    // clicking the ghost that holds it (#127), so the first `n` ranks are clickable
    // when the turn buffer holds `n` buys from that source.
    ghostRank?: number;
}

export enum PieceType {
    House,
    Card,
    Coal,
    Oil,
    Garbage,
    Uranium,
    Hybrid,
}
