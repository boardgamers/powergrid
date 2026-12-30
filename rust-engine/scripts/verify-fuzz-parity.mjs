#!/usr/bin/env node
/**
 * Differential move-by-move parity verifier across ALL 28 maps:
 * Runs Rust's `fuzz_parity` traces through the real JS `engine/dist/src/engine.js`
 * and asserts 100.000% exact equality of:
 *   - EVERY legal move offered in `availableMoves` at EVERY atomic step
 *   - Full state (`phase`, `step`, `round`, `currentPlayers`, `playerOrder`,
 *     `actualMarket`, `futureMarket`, `deckLen`, resource markets & supplies,
 *     North markets, SA coalStorage, Australia uraniumMineMarket, every player's
 *     money, cities, plants, fuel, agedCheese, citiesPowered, and final scores).
 */
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { isDeepStrictEqual } from 'node:util';

const require = createRequire(import.meta.url);
const ROOT = path.resolve(import.meta.dirname, '../..');
const engine = require(path.join(ROOT, 'engine/dist/src/engine.js'));

const gamesPerMap = process.argv[2] || '2';
const tmpFile = '/tmp/moon-4eafd278-fuzz-traces.json';
execFileSync(
    'cargo',
    ['run', '--release', '--manifest-path', path.join(ROOT, 'rust-engine/Cargo.toml'), '--bin', 'fuzz_parity', '--quiet', '--', gamesPerMap],
    { stdio: ['ignore', fs.openSync(tmpFile, 'w'), 'inherit'] }
);

const traces = JSON.parse(fs.readFileSync(tmpFile, 'utf8'));

function canonicalJsLegal(G, playerId) {
    const am = G.players[playerId].availableMoves || {};
    const out = [];
    for (const [name, list] of Object.entries(am)) {
        if (!Array.isArray(list)) continue;
        for (const data of list) {
            if (name === 'UsePowerPlant') {
                const obj = {
                    powerPlant: data.powerPlant,
                    resourcesSpent: data.resourcesSpent,
                    citiesPowered: data.citiesPowered,
                };
                if (data.agedSpent) obj.agedSpent = data.agedSpent;
                out.push(JSON.stringify({ name, data: obj }));
            } else if (name === 'BuyResource') {
                const obj = { resource: data.resource };
                if (data.side) obj.side = data.side;
                if (data.fromStorage) obj.fromStorage = true;
                out.push(JSON.stringify({ name, data: obj }));
            } else if (name === 'Build') {
                const obj = { name: data.name, price: data.price };
                if (data.freeJump) obj.freeJump = true;
                out.push(JSON.stringify({ name, data: obj }));
            } else {
                out.push(JSON.stringify({ name, data }));
            }
        }
    }
    out.sort();
    return out;
}

const x10 = (arr) => (arr || []).map((p) => Math.round(p.number * 10));

function jsSnapshot(G) {
    return {
        phase: G.phase,
        step: G.step,
        round: G.round,
        currentPlayers: G.currentPlayers,
        playerOrder: G.playerOrder,
        actual: x10(G.actualMarket),
        future: x10(G.futureMarket),
        deckLen: G.powerPlantsDeck.length,
        markets: [G.coalMarket, G.oilMarket, G.garbageMarket, G.uraniumMarket],
        supplies: [G.coalSupply, G.oilSupply, G.garbageSupply, G.uraniumSupply],
        northMarkets:
            G.coalMarketNorth !== undefined ? [G.coalMarketNorth, G.oilMarketNorth, G.garbageMarketNorth] : null,
        coalStorage: G.coalStorage ?? null,
        uraniumMineMarket: G.uraniumMineMarket ?? null,
        players: G.players.map((p) => ({
            money: p.money,
            cities: p.cities.map((c) => c.name).sort(),
            plants: x10(p.powerPlants),
            fuel: [p.coalLeft, p.oilLeft, p.garbageLeft, p.uraniumLeft],
            aged: Math.min(p.agedCheese ?? 0, p.garbageLeft),
            powered: p.citiesPowered,
        })),
        scores: engine.scores(G),
    };
}

let passedGames = 0;
let failedGames = 0;
let totalSteps = 0;
let endedGames = 0;

for (const t of traces) {
    let G = engine.setup(
        t.numPlayers,
        {
            map: t.map,
            variant: t.variant,
            fastBid: t.fastBid,
            turnOrderAuctions: t.turnOrderAuctions,
            powerPlantDeck: t.deck,
            showMoney: true,
        },
        t.seed
    );
    let err = null;
    for (let si = 0; si < t.steps.length; si++) {
        const s = t.steps[si];
        const jsLegal = canonicalJsLegal(G, s.player);
        // Normalize Rust move JSON keys for stable comparison
        const rsLegal = s.legal.map((str) => {
            const o = JSON.parse(str);
            if (o.name === 'UsePowerPlant') {
                const d = { powerPlant: o.data.powerPlant, resourcesSpent: o.data.resourcesSpent, citiesPowered: o.data.citiesPowered };
                if (o.data.agedSpent) d.agedSpent = o.data.agedSpent;
                return JSON.stringify({ name: o.name, data: d });
            }
            if (o.name === 'BuyResource') {
                const d = { resource: o.data.resource };
                if (o.data.side) d.side = o.data.side;
                if (o.data.fromStorage) d.fromStorage = true;
                return JSON.stringify({ name: o.name, data: d });
            }
            if (o.name === 'Build') {
                const d = { name: o.data.name, price: o.data.price };
                if (o.data.freeJump) d.freeJump = true;
                return JSON.stringify({ name: o.name, data: d });
            }
            return JSON.stringify({ name: o.name, data: o.data });
        }).sort();

        if (JSON.stringify(jsLegal) !== JSON.stringify(rsLegal)) {
            const onlyJs = jsLegal.filter((x) => !rsLegal.includes(x)).slice(0, 5);
            const onlyRs = rsLegal.filter((x) => !jsLegal.includes(x)).slice(0, 5);
            err = `step ${si} LEGAL MISMATCH (p${s.player}, phase=${G.phase}, round=${G.round}, step=${G.step}): onlyJs=${JSON.stringify(onlyJs)} onlyRs=${JSON.stringify(onlyRs)}`;
            break;
        }

        G = engine.move(G, s.move, s.player);
        const snap = jsSnapshot(G);
        if (!isDeepStrictEqual(snap, s.after)) {
            const diffKeys = Object.keys(snap).filter((k) => !isDeepStrictEqual(snap[k], s.after[k]));
            err = `step ${si} STATE MISMATCH after ${JSON.stringify(s.move)} by p${s.player}: keys=${diffKeys.join(',')} js=${JSON.stringify(Object.fromEntries(diffKeys.map(k=>[k,snap[k]])))} rs=${JSON.stringify(Object.fromEntries(diffKeys.map(k=>[k,s.after[k]])))}`;
            break;
        }
        totalSteps++;
    }
    if (err) {
        failedGames++;
        console.log(`FAIL [${t.map} ${t.variant} fastBid=${t.fastBid} ${t.deck} ${t.numPlayers}p]: ${err}`);
    } else {
        passedGames++;
        if (t.ended) endedGames++;
    }
}

console.log(`\nDifferential Fuzzer Summary: passed=${passedGames}/${traces.length} (ended=${endedGames}), failed=${failedGames}, total_steps_verified=${totalSteps}`);
if (failedGames > 0) process.exit(1);
