import { expect } from 'chai';
import 'mocha';
import seedrandom from 'seedrandom';
import * as wrapper from '../wrapper';
import { availableMoves } from './available-moves';
import { ended, move, moveAI, setup } from './engine';
import { GameState } from './gamestate';
import { MoveName } from './move';

describe('turn order auctions', () => {
    /** Seat 0 has chosen a plant, and turn order runs against the seats: 0, 2, 1, 3. */
    function nominate(fastBid: boolean, turnOrderAuctions: boolean) {
        const G = setup(4, { map: 'Germany', fastBid, turnOrderAuctions }, 'turn-order');
        G.playerOrder = [0, 2, 1, 3];
        G.currentPlayers = [0];
        G.players.forEach((p) => (p.availableMoves = p.id === 0 ? availableMoves(G, p) : null));
        const plant = G.actualMarket[0].number;
        return { G: move(G, { name: MoveName.ChoosePowerPlant, data: plant }, 0), plant };
    }

    const bid = (G: GameState, seat: number, data: number) => move(G, { name: MoveName.Bid, data }, seat);
    const pass = (G: GameState, seat: number) => move(G, { name: MoveName.Pass, data: true }, seat);

    for (const on of [false, true]) {
        const label = on ? 'turn order' : 'seat order';

        it(`open bidding goes round in ${label}, past players who are out`, () => {
            const { G, plant } = nominate(false, on);
            const order = on ? [0, 2, 1, 3] : [0, 1, 2, 3];
            let state = bid(G, 0, plant);
            expect(state.currentPlayers).to.deep.equal([order[1]]);
            state = pass(state, order[1]);
            expect(state.currentPlayers).to.deep.equal([order[2]]);
            state = bid(state, order[2], plant + 1);
            state = bid(state, order[3], plant + 2);
            state = bid(state, 0, plant + 3);
            expect(state.currentPlayers).to.deep.equal([order[2]]);
        });

        it(`a tied fast bid goes to the first in ${label}`, () => {
            const { G, plant } = nominate(true, on);
            let state = bid(G, 0, plant);
            state = bid(state, 1, 20);
            state = bid(state, 2, 20);
            state = pass(state, 3);
            expect(state.players.map((p) => p.money)).to.deep.equal(on ? [50, 50, 30, 50] : [50, 30, 50, 50]);
        });

        it(`a fast bid winner pays $1 more only behind the runner-up in ${label}`, () => {
            const { G, plant } = nominate(true, on);
            let state = bid(G, 0, plant);
            state = bid(state, 1, 15);
            state = bid(state, 2, 20);
            state = pass(state, 3);
            expect(state.players[2].money).to.equal(on ? 35 : 34);
        });

        it(`the player who chose the plant wins any tie in ${label}`, () => {
            const { G } = nominate(true, on);
            let state = bid(G, 0, 20);
            state = bid(state, 2, 20);
            state = bid(state, 1, 20);
            state = pass(state, 3);
            expect(state.players[0].money).to.equal(30);
        });
    }

    it('plays and replays whole games', () => {
        const random = Math.random;
        try {
            for (const fastBid of [false, true]) {
                const tag = `turn-order-game-${fastBid}`;
                Math.random = seedrandom(tag);
                let G = setup(4, { map: 'Germany', variant: 'recharged', fastBid, turnOrderAuctions: true }, tag);
                for (let i = 0; i < 2000 && !ended(G); i++) G = moveAI(G, G.currentPlayers[0]);
                expect(ended(G)).to.equal(true);
                const replayed = wrapper.replay(G);
                expect(replayed.options.turnOrderAuctions).to.equal(true);
                expect(replayed.log).to.deep.equal(G.log);
            }
        } finally {
            Math.random = random;
        }
    });

    it('stores the option only when it is on', () => {
        expect(setup(3, { map: 'Germany' }, 'a').options).not.to.have.property('turnOrderAuctions');
        expect(setup(3, { map: 'Germany', turnOrderAuctions: false }, 'a')).to.deep.equal(
            setup(3, { map: 'Germany' }, 'a')
        );
        expect(setup(3, { map: 'Germany', turnOrderAuctions: true }, 'a').options.turnOrderAuctions).to.equal(true);
    });
});
