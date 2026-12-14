import { expect } from 'chai';
import { cloneDeep } from 'lodash';
import 'mocha';
import * as wrapper from '../wrapper';
import { availableMoves } from './available-moves';
import { setup, updatePlayerCapacity } from './engine';
import { GameOptions, GameState, Phase } from './gamestate';
import { Move, MoveName } from './move';

const pass: Move = { name: MoveName.Pass, data: true };
const cards = (G: GameState) => ({
    deck: G.powerPlantsDeck.map((p) => p.number),
    actual: G.actualMarket.map((p) => p.number),
    future: G.futureMarket.map((p) => p.number),
});
const refresh = (G: GameState) => {
    G.players.forEach((p) => (p.availableMoves = G.currentPlayers.includes(p.id) ? availableMoves(G, p) : null));
    return G;
};
const fixture = (options: GameOptions = {}, players = 2) => setup(players, options, 'handoff-undo-blocked');
async function play(before: GameState, player: number, input: Move | Move[]) {
    const after = await wrapper.move(cloneDeep(before), input, player);
    expect(wrapper.toSave(after), 'the transition must actually commit').to.equal(after);
    return after;
}
function refused(before: GameState, after: GameState, player: number) {
    expect(wrapper.canUndoMove(before, after, player)).to.equal(false);
    expect(wrapper.canUndoMove(cloneDeep(before), cloneDeep(after), player), 'serialized host snapshots').to.equal(
        false
    );
}
function changed(before: GameState, after: GameState) {
    expect(cards(after), 'a real deck/market transition, not just a synthetic blocked state').to.not.deep.equal(
        cards(before)
    );
}
const choose = (G: GameState, player: number): Move => ({
    name: MoveName.ChoosePowerPlant,
    data: G.players[player].availableMoves![MoveName.ChoosePowerPlant]![0],
});

// Pin server stamps: wrapper records Date.now on every log entry and rollback replays them.
describe('handoff undo: information-bearing committed game transitions', () => {
    const realNow = Date.now;
    before(() => (Date.now = () => 1_000_000));
    after(() => (Date.now = realNow));

    it('admits a simple unchanged-market handoff, but fails closed for stripped or malformed snapshots', async () => {
        const before = fixture({ chooseColors: true });
        const actor = before.currentPlayers[0];
        const color = before.players[actor].availableMoves![MoveName.ChooseColor]![0];
        const after = await play(before, actor, { name: MoveName.ChooseColor, data: color });
        expect(cards(after)).to.deep.equal(cards(before));
        expect(after.currentPlayers).to.not.include(actor);
        expect(wrapper.canUndoMove(before, after, actor), 'control: reversible real handoff').to.equal(true);
        expect(
            wrapper.canUndoMove(
                wrapper.stripSecret(cloneDeep(before), actor),
                wrapper.stripSecret(cloneDeep(after), actor),
                actor
            )
        ).to.equal(false);
        const malformed = cloneDeep(before);
        malformed.players[actor].money = -1;
        expect(wrapper.canUndoMove(malformed, after, actor)).to.equal(false);
    });

    it('refuses the sole buyer ChoosePowerPlant that actually refills the market', async () => {
        let before = fixture();
        const buyer = before.currentPlayers[0];
        const opponent = 1 - buyer;
        // First round: the opponent passes an ordinary contested auction, then
        // the remaining buyer takes the next plant uncontested.
        const nomination = choose(before, buyer);
        before = await play(before, buyer, [nomination, { name: MoveName.Bid, data: nomination.data as number }]);
        before = await play(before, opponent, pass);
        expect(before.currentPlayers).to.deep.equal([opponent]);
        const after = await play(before, opponent, choose(before, opponent));
        changed(before, after);
        expect(after.phase).to.equal(Phase.Resources);
        refused(before, after, opponent);
    });

    it('refuses the Pass that resolves an auction and draws a replacement plant', async () => {
        let before = fixture();
        const buyer = before.currentPlayers[0];
        const other = 1 - buyer;
        const nomination = choose(before, buyer);
        before = await play(before, buyer, [nomination, { name: MoveName.Bid, data: nomination.data as number }]);
        const after = await play(before, other, pass);
        changed(before, after);
        expect(after.players[buyer].powerPlants).to.have.length(1);
        refused(before, after, other);
    });

    it('defers refill until the mandatory DiscardPowerPlant, then blocks that handoff', async () => {
        let before = fixture({ variant: 'original' }, 3);
        const buyer = before.currentPlayers[0];
        // Give the sole eligible bidder three distinct owned plants. Unlike a
        // fabricated discard prompt, choosing the fourth plant here runs the real
        // auction-resolution code and creates the pending discard.
        before.round = 2;
        before.playerOrder = [buyer, ...before.playerOrder.filter((seat) => seat !== buyer)];
        const owned = before.powerPlantsDeck.splice(0, 3);
        before.players[buyer].powerPlants = owned;
        before.players[buyer].powerPlantsNotUsed = owned.map((p) => p.number);
        updatePlayerCapacity(before.players[buyer]);
        // The next human must have a meaningful Resources turn; otherwise the
        // wrapper correctly auto-passes their empty plantless seat back to buyer.
        for (const other of before.players.filter((p) => p.id !== buyer)) {
            other.powerPlants = [before.powerPlantsDeck.shift()!];
            other.powerPlantsNotUsed = other.powerPlants.map((p) => p.number);
            updatePlayerCapacity(other);
        }
        before.players[buyer].money = 300;
        before.players.forEach((p) => {
            if (p.id !== buyer) p.skipAuction = true;
        });
        before.auctionSkips = 2;
        refresh(before);
        const pending = await play(before, buyer, choose(before, buyer));
        expect(pending.players[buyer].availableMoves![MoveName.DiscardPowerPlant]).to.not.be.undefined;
        expect(cards(pending), 'no refill while a discard is pending').to.deep.equal({
            ...cards(before),
            actual: cards(before).actual.filter((n) => n !== pending.players[buyer].powerPlants.slice(-1)[0].number),
        });
        before = pending;
        const discard = before.players[buyer].availableMoves![MoveName.DiscardPowerPlant]![0];
        const after = await play(before, buyer, { name: MoveName.DiscardPowerPlant, data: discard });
        changed(before, after);
        expect(after.currentPlayers).to.not.include(buyer);
        refused(before, after, buyer);
    });

    it('refuses a committed Build that retires an obsolete original-edition plant', async () => {
        const before = fixture({ variant: 'original' });
        const actor = before.currentPlayers[0];
        before.phase = Phase.Building;
        before.playerOrder = [1 - actor, actor]; // actor builds first; other human receives the handoff
        before.currentPlayers = [actor];
        before.players[actor].money = 300;
        before.players[actor].cities = before.map.cities.slice(0, 2).map((city) => ({ name: city.name, position: 0 }));
        before.players[actor].passed = false;
        refresh(before);
        const build = { name: MoveName.Build, data: before.players[actor].availableMoves!.Build![0] } as Move;
        expect(before.actualMarket[0].number).to.equal(3);
        const after = await play(before, actor, build);
        changed(before, after);
        expect(after.players[actor].cities).to.have.length(3);
        refused(before, after, actor);
    });

    it('refuses the last Building Pass that starts Step 2 and changes the plant market', async () => {
        const before = fixture({ variant: 'original' });
        const actor = before.currentPlayers[0];
        before.phase = Phase.Building;
        before.currentPlayers = [actor];
        before.players[actor].cities = before.map.cities
            .slice(0, before.citiesToStep2)
            .map((city) => ({ name: city.name, position: 0 }));
        before.players[1 - actor].passed = true;
        refresh(before);
        const after = await play(before, actor, pass);
        expect(before.step).to.equal(1);
        expect(after.step).to.equal(2);
        changed(before, after);
        refused(before, after, actor);
    });

    it('refuses the final Bureaucracy Pass that draws/recycles a market card during upkeep', async () => {
        const before = fixture();
        const actor = before.currentPlayers[0];
        before.phase = Phase.Bureaucracy;
        before.currentPlayers = [actor];
        before.players[1 - actor].passed = true;
        refresh(before);
        const after = await play(before, actor, pass);
        expect(after.round).to.equal(before.round + 1);
        changed(before, after);
        refused(before, after, actor);
    });

    it('refuses the final Bureaucracy Pass revealing Step 3 from the real deck', async () => {
        const before = fixture({ variant: 'original' });
        const actor = before.currentPlayers[0];
        before.phase = Phase.Bureaucracy;
        before.currentPlayers = [actor];
        before.players[1 - actor].passed = true;
        // The next upkeep draw, not a direct call to addPowerPlant, reveals Step 3.
        const marker = before.powerPlantsDeck.find((p) => p.number === 99)!;
        before.powerPlantsDeck = [marker, ...before.powerPlantsDeck.filter((p) => p.number !== 99)];
        refresh(before);
        const after = await play(before, actor, pass);
        changed(before, after);
        expect(after.log.some((entry) => entry.type === 'event' && /Step 3/.test(entry.event))).to.equal(true);
        refused(before, after, actor);
    });

    it('refuses Russia’s first auction skip, which discards and replaces the lowest plant', async () => {
        const before = fixture({ map: 'Russia', variant: 'original' });
        const actor = before.currentPlayers[0];
        before.round = 2; // round one requires a purchase
        refresh(before);
        const after = await play(before, actor, pass);
        expect(after.auctionSkips).to.equal(1);
        changed(before, after);
        refused(before, after, actor);
    });

    it('refuses the original-edition all-pass replacement on the final auction Pass', async () => {
        const before = fixture({ variant: 'original' });
        const actor = before.currentPlayers[0];
        before.round = 2;
        before.currentPlayers = [actor];
        before.players[1 - actor].skipAuction = true;
        before.auctionSkips = 1;
        refresh(before);
        const after = await play(before, actor, pass);
        expect(after.phase).to.not.equal(Phase.Auction);
        changed(before, after);
        refused(before, after, actor);
    });

    it('refuses the last China Building Pass that rebuilds its market', async () => {
        const before = fixture({ map: 'China', variant: 'original' });
        const actor = before.currentPlayers[0];
        before.phase = Phase.Building;
        before.currentPlayers = [actor];
        before.players[1 - actor].passed = true;
        before.actualMarket = []; // all the available Chinese plants were bought this round
        refresh(before);
        const after = await play(before, actor, pass);
        expect(after.phase).to.equal(Phase.Bureaucracy);
        changed(before, after);
        expect(after.actualMarket.length).to.be.greaterThan(before.actualMarket.length);
        refused(before, after, actor);
    });

    it('rejects both sides of a fast-bid hidden log (including a resolved, flushed auction)', async () => {
        let before = fixture({ fastBid: true }, 3);
        const chooser = before.currentPlayers[0];
        const nomination = choose(before, chooser);
        let after = await play(before, chooser, [nomination, { name: MoveName.Bid, data: nomination.data as number }]);
        expect(before.hiddenLog).to.be.empty;
        expect(after.hiddenLog).to.have.length(1);
        refused(before, after, chooser);
        before = after;
        const bidder = before.currentPlayers[0];
        after = await play(before, bidder, {
            name: MoveName.Bid,
            data: before.players[bidder].availableMoves!.Bid![0],
        });
        expect(before.hiddenLog).to.have.length(1);
        expect(after.hiddenLog).to.have.length(2);
        refused(before, after, bidder);
        before = after;
        const last = before.currentPlayers[0];
        after = await play(before, last, pass);
        expect(after.hiddenLog).to.be.empty;
        changed(before, after);
        refused(before, after, last);
    });

    it('rejects an executed opponent building premove after a manual Pass', async () => {
        let before = fixture();
        const actor = before.currentPlayers[0];
        const opponent = 1 - actor;
        before.phase = Phase.Building;
        before.currentPlayers = [actor];
        before.playerOrder = [opponent, actor];
        refresh(before);
        before = await wrapper.move(
            before,
            {
                type: 'premoves',
                round: before.round,
                revision: 0,
                requestId: 'other-seat-build',
                phases: [{ phase: Phase.Building, moves: [pass] }],
            },
            opponent
        );
        expect(before.automation!.plans[opponent].phases).to.have.length(1);
        const after = await play(before, actor, pass);
        expect(
            after.log
                .slice(before.log.length)
                .some(
                    (entry) => entry.type === 'move' && entry.player === opponent && entry.move.name === MoveName.Pass
                )
        ).to.equal(true);
        expect(after.phase).to.equal(Phase.Bureaucracy);
        refused(before, after, actor);
    });

    it('refuses a real final-building Pass ending the game (no receiving player)', async () => {
        const before = fixture();
        const actor = before.currentPlayers[0];
        before.phase = Phase.Building;
        before.currentPlayers = [actor];
        before.citiesToEndGame = 2;
        before.players[actor].cities = before.map.cities.slice(0, 2).map((city) => ({ name: city.name, position: 0 }));
        before.players[1 - actor].passed = true;
        refresh(before);
        const after = await play(before, actor, pass);
        expect(after.phase).to.equal(Phase.GameEnd);
        expect(after.currentPlayers).to.be.empty;
        refused(before, after, actor);
    });

    it('rejects an automatic opponent bid pass appended to the mover’s log', async () => {
        const before = fixture({ variant: 'original' });
        const actor = before.currentPlayers[0];
        const opponent = 1 - actor;
        before.players[opponent].money = 0;
        wrapper.setPlayerSettings(before, opponent, { autoPassBids: true });
        refresh(before);
        const nomination = choose(before, actor);
        const after = await play(before, actor, [nomination, { name: MoveName.Bid, data: nomination.data as number }]);
        expect(
            after.log.slice(before.log.length).some((entry) => entry.type === 'move' && entry.player === opponent)
        ).to.equal(true);
        changed(before, after);
        refused(before, after, actor);
    });
});
