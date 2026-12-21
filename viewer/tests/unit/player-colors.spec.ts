import { resolvePlayerColors, sameColourFamily } from '@/player-colors';
import { expect } from 'chai';

describe('custom and drafted player colours', () => {
    const defaults = ['limegreen', 'mediumorchid', 'red'];
    const players = [
        { id: 2, color: 'yellow' },
        { id: 0, color: 'dodgerblue' },
        { id: 1, color: 'brown' },
    ];

    it('keeps manual picks instead of replacing them with BGS generated defaults', () => {
        expect(
            resolvePlayerColors(defaults, players, {
                preferredPlayerColors: ['#13b7c8', null, null],
                bgs: { playerColors: ['#13b7c8', '#ba55d3', '#ff0000'] },
            })
        ).to.deep.equal(['#13b7c8', 'brown', 'yellow']);
        expect(resolvePlayerColors(defaults, players, { preferredPlayerColors: [null, null, null] })).to.deep.equal([
            'dodgerblue',
            'brown',
            'yellow',
        ]);
    });

    it('keeps the viewing player’s preference and resolves conflicting custom colours', () => {
        const preferences = { preferredPlayerColors: ['#13b7c8', '#14b8c9', null] };
        const own = resolvePlayerColors(defaults, players, preferences, 1);
        expect(own[1]).to.equal('#14b8c9');
        expect(own[0]).to.equal('dodgerblue');
        expect(own[2]).to.equal('yellow');
        expect(resolvePlayerColors(defaults, players, preferences)[0]).to.equal('#13b7c8');
    });

    it('moves only a conflicting game colour, to one nobody holds, and preserves the other manual picks', () => {
        // Seat 0 gave up dodgerblue for its custom yellow, but the Journal still paints seat 0's
        // name dodgerblue, so the player moved off yellow takes a spare colour, not that one.
        const colours = resolvePlayerColors(defaults, players, { preferredPlayerColors: ['#ffff00', null, null] });
        expect(colours).to.deep.equal(['#ffff00', 'brown', 'limegreen']);
        expect(new Set(colours).size).to.equal(3);
    });

    it('keeps readable game colours in colour-blind mode and ignores malformed preferences', () => {
        expect(
            resolvePlayerColors(defaults, players, { colorBlind: true, preferredPlayerColors: ['#123456'] })
        ).to.deep.equal(['dodgerblue', 'brown', 'yellow']);
        expect(
            resolvePlayerColors(defaults, players, { preferredPlayerColors: ['red', 'url(x)', null] })
        ).to.deep.equal(['dodgerblue', 'brown', 'yellow']);
    });

    it('does not let an older host’s complete palette overwrite manually drafted colours', () => {
        const preferences = { bgs: { playerColors: ['#123456', '#abcdef', '#654321'] } };
        expect(resolvePlayerColors(defaults, players, preferences)).to.deep.equal(['dodgerblue', 'brown', 'yellow']);
        expect(resolvePlayerColors(defaults, [], preferences)).to.deep.equal(preferences.bgs.playerColors);
    });
});

describe('custom colours that read as the same colour', () => {
    const game = {
        limegreen: '#32cd32',
        mediumorchid: '#ba55d3',
        red: '#ff0000',
        dodgerblue: '#1e90ff',
        yellow: '#ffff00',
        brown: '#a52a2a',
    };
    const bgs = {
        red: '#da4a47',
        orange: '#e68b32',
        yellow: '#e8c844',
        green: '#42a06a',
        blue: '#4595d1',
        purple: '#9868c5',
        pink: '#da73aa',
        white: '#e8e7de',
        black: '#414955',
    };
    const palette = ['limegreen', 'mediumorchid', 'red', 'dodgerblue', 'yellow', 'brown'];
    const seats = (count: number, drafted: (string | undefined)[] = []) =>
        Array.from({ length: count }, (_, id) => ({ id, color: drafted[id] }));

    it('calls same-named colours one family and keeps side-by-side colours apart', () => {
        const sameName: [string, string][] = [
            [game.limegreen, bgs.green],
            [game.dodgerblue, bgs.blue],
            [game.mediumorchid, bgs.purple],
            [game.red, bgs.red],
            [game.yellow, bgs.yellow],
            [game.brown, bgs.red],
            [game.limegreen, '#47c27c'], // the two greens of the live game that prompted this
        ];
        for (const [a, b] of sameName) expect(sameColourFamily(a, b), `${a} ~ ${b}`).to.equal(true);

        // Every pair BGS offers side by side stays distinct, so two supporters keep both presets.
        const presets = Object.values(bgs);
        for (const a of presets)
            for (const b of presets) if (a !== b) expect(sameColourFamily(a, b), `${a} vs ${b}`).to.equal(false);
        // Differently named game and BGS colours stay distinct too.
        const apart: [string, string][] = [
            [game.mediumorchid, bgs.pink],
            [game.red, bgs.orange],
            [game.brown, bgs.orange],
            [game.yellow, bgs.orange],
            [game.limegreen, bgs.yellow],
            [game.dodgerblue, bgs.purple],
            [game.yellow, bgs.white],
        ];
        for (const [a, b] of apart) expect(sameColourFamily(a, b), `${a} vs ${b}`).to.equal(false);
    });

    it('treats greys by lightness: two whites clash, white and black do not', () => {
        expect(sameColourFamily('#fff9f9', bgs.white)).to.equal(true);
        expect(sameColourFamily(bgs.white, bgs.black)).to.equal(false);
        expect(sameColourFamily('#fff9f9', game.yellow)).to.equal(false);
    });

    it('moves a drafted green off a custom green, to the spare game colour (live game KoreaDec19)', () => {
        // Five players drafted colours; seats 2 and 4 play in custom colours.
        const players = seats(5, ['limegreen', 'mediumorchid', 'red', 'yellow', 'dodgerblue']);
        const preferences = { preferredPlayerColors: [null, null, '#fff9f9', null, '#47c27c'] };
        const expected = ['brown', 'mediumorchid', '#fff9f9', 'yellow', '#47c27c', 'brown'];
        // Every seat and a spectator see the same board.
        for (const viewer of [undefined, 0, 1, 2, 3, 4])
            expect(resolvePlayerColors(palette, players, preferences, viewer), `viewer ${viewer}`).to.deep.equal(
                expected
            );
    });

    it('never hands a moved player a colour the Journal paints another name in', () => {
        // Six players hold all six game colours; seat 5 (brown) plays in a custom green.
        const colours = resolvePlayerColors(palette, seats(6), {
            preferredPlayerColors: [null, null, null, null, null, '#47c27c'],
        });
        // Seat 0 leaves limegreen. Brown is free on the board, but seat 5's name is still brown
        // in the Journal, and BGS's red would read as seat 2's red: orange is the first free one.
        expect(colours).to.deep.equal(['#e68b32', 'mediumorchid', 'red', 'dodgerblue', 'yellow', '#47c27c']);
    });

    it("keeps the game's own red and brown together, and a custom colour that clashes with neither", () => {
        const colours = resolvePlayerColors(palette, seats(6), {
            preferredPlayerColors: [null, null, null, null, null, null],
        });
        expect(colours).to.deep.equal(palette);
        expect(
            resolvePlayerColors(palette, seats(6), { preferredPlayerColors: ['#da73aa', null, null, null, null, null] })
        ).to.deep.equal(['#da73aa', 'mediumorchid', 'red', 'dodgerblue', 'yellow', 'brown']);
    });

    it('lets the viewer keep their own custom colour when two custom colours share a family', () => {
        const players = seats(3);
        const preferences = { preferredPlayerColors: ['#47c27c', '#42a06a', null] };
        const first = resolvePlayerColors(palette, players, preferences, 0);
        expect(first[0]).to.equal('#47c27c');
        expect(sameColourFamily('#47c27c', first[1] === 'mediumorchid' ? '#ba55d3' : first[1])).to.equal(false);
        const second = resolvePlayerColors(palette, players, preferences, 1);
        expect(second[1]).to.equal('#42a06a');
        // Seat 0 loses its custom green here, and its own limegreen is a green as well.
        expect(second[0]).to.not.equal('#47c27c');
        expect(second[0]).to.not.equal('limegreen');
    });

    it('shows every seated player in a colour of a different family, whatever the custom colours', () => {
        const hex = (colour: string) => (game as Record<string, string>)[colour] ?? colour;
        const customs = [...Object.values(bgs), '#47c27c', '#fff9f9', '#13b7c8', '#0b1f4d', '#ffb6c1', '#808080'];
        let state = 12345;
        const random = () => (state = (state * 1103515245 + 12345) % 2147483648) / 2147483648;
        for (let round = 0; round < 400; round++) {
            const count = 2 + Math.floor(random() * 5);
            const preferred = Array.from({ length: count }, () =>
                random() < 0.5 ? customs[Math.floor(random() * customs.length)] : null
            );
            const viewer = random() < 0.5 ? Math.floor(random() * count) : undefined;
            const colours = resolvePlayerColors(palette, seats(count), { preferredPlayerColors: preferred }, viewer);
            for (let a = 0; a < count; a++)
                for (let b = a + 1; b < count; b++) {
                    const [x, y] = [hex(colours[a]), hex(colours[b])];
                    const bothGame = Object.values(game).includes(x) && Object.values(game).includes(y);
                    expect(x, `round ${round}: ${preferred} viewer ${viewer} -> ${colours}`).to.not.equal(y);
                    if (!bothGame)
                        expect(
                            sameColourFamily(x, y),
                            `round ${round}: ${preferred} viewer ${viewer} -> ${colours}`
                        ).to.equal(false);
                }
        }
    });
});
