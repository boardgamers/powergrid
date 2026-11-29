import { expect } from 'chai';
import type { Preferences } from '../../src/types/ui-data';
import { GLITTER, houseEffectLook, nextOthersHouseEffects, othersWearSkins } from '../../src/util/house-effects';

const prefs = (skins: (string | undefined)[], others?: 'on' | 'calm' | 'off'): Preferences => ({
    sound: false,
    colorBlind: false,
    adjustPlayerOrder: false,
    othersHouseEffects: others,
    bgs: {
        players: skins.map((houseEffect) => ({
            pro: false,
            sharedPreferences: (houseEffect ? { houseEffect } : {}) as Record<string, string>,
        })),
    },
});

describe('House skins', () => {
    it("draws each seat's shared choice; plain, missing or unknown means nothing", () => {
        const p = prefs(['foil', 'plain', undefined, 'neon-unicorn']);
        expect(houseEffectLook(p, 0, 9, false)).to.deep.equal({ effect: 'foil', moving: true });
        expect(houseEffectLook(p, 1, 9, false)).to.equal(undefined);
        expect(houseEffectLook(p, 2, 9, false)).to.equal(undefined);
        expect(houseEffectLook(p, 3, 9, false)).to.equal(undefined);
        expect(houseEffectLook(p, undefined, 9, false)).to.equal(undefined);
        expect(houseEffectLook({ sound: false, colorBlind: false, adjustPlayerOrder: false }, 0, 9, false)).to.equal(
            undefined
        );
    });

    it("the watcher's setting calms or hides OTHERS' skins, never their own", () => {
        const calm = prefs(['glitter', 'chrome'], 'calm');
        expect(houseEffectLook(calm, 0, 1, false)).to.deep.equal({ effect: 'glitter', moving: false });
        expect(houseEffectLook(calm, 1, 1, false)).to.deep.equal({ effect: 'chrome', moving: true });
        const off = prefs(['glitter', 'chrome'], 'off');
        expect(houseEffectLook(off, 0, 1, false)).to.equal(undefined);
        expect(houseEffectLook(off, 1, 1, false)).to.deep.equal({ effect: 'chrome', moving: true });
    });

    it('"reduce motion" on the device always means still', () => {
        expect(houseEffectLook(prefs(['sparkleFull']), 0, 0, true)).to.deep.equal({
            effect: 'sparkleFull',
            moving: false,
        });
    });

    it('the board button shows only when someone else wears a skin, and cycles On -> Calm -> Off', () => {
        expect(othersWearSkins(prefs(['foil', undefined]), 2, 0)).to.equal(false);
        expect(othersWearSkins(prefs(['foil', undefined]), 2, 1)).to.equal(true);
        expect([
            nextOthersHouseEffects(undefined),
            nextOthersHouseEffects('calm'),
            nextOthersHouseEffects('off'),
        ]).to.deep.equal(['calm', 'off', 'on']);
    });

    it('glitter is a fixed scatter inside the house', () => {
        expect(GLITTER.length).to.equal(42);
        for (const f of GLITTER) {
            expect(f.x).to.be.within(0, 400);
            expect(f.y).to.be.within(0, 460);
        }
    });
});
