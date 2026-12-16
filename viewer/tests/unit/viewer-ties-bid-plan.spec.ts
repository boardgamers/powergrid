import Game from '@/components/Game.vue';
import { expect } from 'chai';
import de from '../../src/localization/de.json';
import fr from '../../src/localization/fr.json';
import { createTranslator } from '../../src/localization/runtime.js';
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
