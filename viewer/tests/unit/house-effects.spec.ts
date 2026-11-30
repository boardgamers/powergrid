import { expect } from 'chai';
import type { Preferences } from '../../src/types/ui-data';
import {
    bakedTilesNeeded,
    chromeSweep,
    foilDots,
    foilDrift,
    glitterDots,
    glitterDrift,
    houseEffectLook,
    houseLookChoices,
    HOUSE_EFFECTS,
    nextOthersHouseEffects,
    othersWearSkins,
    SUPPORTER_EFFECTS,
    texturePatternId,
    TILE,
} from '../../src/util/house-effects';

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

    it('glitter and foil are fixed tiles of rainbow dots, the same on every load', () => {
        for (const [dots, count] of [
            [glitterDots(), 5200],
            [foilDots(), 2500],
        ] as const) {
            expect(dots.length).to.equal(count);
            for (const d of dots) {
                expect(d.x).to.be.within(0, TILE);
                expect(d.y).to.be.within(0, TILE);
                expect(d.color).to.match(/^hsl\(/);
            }
        }
        expect(glitterDots()).to.deep.equal(glitterDots());
    });

    it('a calm or reduced-motion watcher gets the still copy of a texture', () => {
        expect(texturePatternId('foil', true, '#A52A2A')).to.equal('pg-skin-foil-a52a2a');
        expect(texturePatternId('foil', false, '#A52A2A')).to.equal('pg-skin-foil-a52a2a-still');
        expect(texturePatternId('glitter', false, 'brown')).to.equal('pg-skin-glitter-brown-still');
        expect(texturePatternId('chrome', true, 'brown')).to.equal('pg-skin-chrome');
        expect(texturePatternId('chrome', false, 'brown')).to.equal('pg-skin-chrome-still');
    });

    it('bakes a glitter or foil tile only for the colours that wear one, once each', () => {
        const p = prefs(['foil', 'glitter', 'chrome', undefined, 'foil']);
        expect(bakedTilesNeeded(p, ['red', 'brown', 'yellow', 'white', 'red'])).to.deep.equal([
            { effect: 'foil', color: 'red' },
            { effect: 'glitter', color: 'brown' },
        ]);
        expect(bakedTilesNeeded(undefined, ['red'])).to.deep.equal([]);
    });

    it("bakes glitter and foil in the viewer's colour while their picker is open, without doubling a worn one", () => {
        const p = prefs(['foil', undefined]);
        expect(bakedTilesNeeded(p, ['red', 'blue'], 'red')).to.deep.equal([
            { effect: 'foil', color: 'red' },
            { effect: 'glitter', color: 'red' },
        ]);
    });

    it('the picker offers every skin, marks the one worn, and locks supporter skins for everyone else', () => {
        const p = prefs(['glitter', 'neon-unicorn']);
        p.bgs!.players![0].pro = true;
        const supporter = houseLookChoices(p, 0);
        expect(supporter.map((c) => c.effect)).to.deep.equal(HOUSE_EFFECTS);
        expect(supporter.filter((c) => c.current).map((c) => c.effect)).to.deep.equal(['glitter']);
        expect(supporter.every((c) => c.allowed)).to.equal(true);

        // Not a supporter, and wearing something unknown: plain is the one worn; the supporter skins are locked.
        const other = houseLookChoices(p, 1);
        expect(other.filter((c) => c.current).map((c) => c.effect)).to.deep.equal(['plain']);
        expect(other.filter((c) => !c.allowed).map((c) => c.effect)).to.deep.equal(SUPPORTER_EFFECTS);
        expect(other.filter((c) => c.allowed).map((c) => c.effect)).to.deep.equal(['plain', 'sparkle', 'chrome']);
    });

    it('the textures drift on a loop that closes without a jump', () => {
        expect(glitterDrift(0)).to.deep.equal([0, 0]);
        expect(glitterDrift(8)).to.deep.equal([150, 100]);
        expect(glitterDrift(16)).to.deep.equal([0, 0]);
        expect(foilDrift(4.5)).to.deep.equal([0, 150]);
        expect(foilDrift(9)).to.deep.equal([0, 0]); // one whole tile = the start again
        expect(chromeSweep(0)).to.equal(-260);
        expect(chromeSweep(2.475)).to.be.closeTo(460, 1e-9);
        expect(chromeSweep(4)).to.equal(460);
    });
});
