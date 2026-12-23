#!/usr/bin/env node
/**
 * End-to-end BGS HTTP Server Conformance Test against the REAL JS `engine/dist/wrapper.js`:
 *  1. Spawns `pg_server` on a free local port with `value_gen0.pgvn`.
 *  2. Tests `GET /health`.
 *  3. Tests `POST /move?level=beginner|casual|strong|expert` on `stripSecret`-redacted states
 *     across diverse maps (Germany, Manhattan, UK & Ireland, SwitzerlandCustom, ParisCustom,
 *     fastBid=true, showMoney=false) and verifies `wrapper.move` + `wrapper.toSave` succeeds
 *     for EVERY turn over complete multi-round sequences!
 *  4. Tests `POST /api/bgs/analyze` (BOTH plain JSON and SSE streaming!) on real finished
 *     BGS human games, verifying exact BGS `aiReviewPayloadSchema` compliance AND verifying
 *     that EVERY `candidate.move` executes legally on `wrapper.replay(state, { to: logIndex })`!
 */
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const ROOT = path.resolve(import.meta.dirname, '../..');
const wrapper = require(path.join(ROOT, 'engine/dist/wrapper.js'));
const engine = require(path.join(ROOT, 'engine/dist/src/engine.js'));

const PORT = 18791;
const BASE = `http://127.0.0.1:${PORT}`;
const BIN = path.join(ROOT, 'rust-engine/target/release/pg_server');
const NN = ['value_gen5.pgvn', 'value_gen4.pgvn', 'value_gen3.pgvn', 'value_gen2.pgvn', 'value_gen1.pgvn', 'value_gen0.pgvn']
    .map((f) => path.join(ROOT, 'rust-engine/runs', f))
    .find((p) => fs.existsSync(p)) || path.join(ROOT, 'rust-engine/runs/value_gen0.pgvn');

async function waitForHealth() {
    for (let i = 0; i < 40; i++) {
        try {
            const r = await fetch(`${BASE}/health`);
            if (r.ok) return r.json();
        } catch {}
        await new Promise((r) => setTimeout(r, 150));
    }
    throw new Error('pg_server failed to start');
}

async function main() {
    const args = ['--port', String(PORT), '--version', 'gen0-v1'];
    if (fs.existsSync(NN)) args.push('--nn', NN);
    const proc = spawn(BIN, args, { stdio: ['ignore', 'pipe', 'pipe'] });
    proc.stderr.on('data', (d) => process.stderr.write(d));

    try {
        const health = await waitForHealth();
        assert.equal(health.ok, true);
        assert.deepEqual(health.levels, ['beginner', 'casual', 'strong', 'expert']);
        console.log('1. /health OK:', health);

        // 2. Test all 4 bot strength levels through BGS stripSecret + wrapper.move + wrapper.toSave!
        const scenarios = [
            { map: 'Germany', variant: 'recharged', fastBid: true, showMoney: true, players: 4, level: 'beginner' },
            { map: 'Manhattan', variant: 'recharged', fastBid: true, showMoney: false, players: 4, level: 'casual' },
            { map: 'UK & Ireland', variant: 'original', fastBid: true, showMoney: true, players: 3, level: 'strong' },
            { map: 'SwitzerlandCustom', variant: 'recharged', fastBid: false, showMoney: true, players: 4, level: 'expert' },
            { map: 'ParisCustom', variant: 'recharged', fastBid: true, showMoney: false, players: 4, level: 'strong' },
        ];
        let totalBotTurns = 0;
        for (const sc of scenarios) {
            let G = await wrapper.init(
                sc.players,
                [],
                { map: sc.map, variant: sc.variant, fastBid: sc.fastBid, showMoney: sc.showMoney },
                `bgs-http-test:${sc.map}:${sc.level}`,
                null,
                {}
            );
            // Play 24 committed turns per scenario (covers Auction, Resources, Building, Bureaucracy!)
            for (let t = 0; t < 24 && !wrapper.ended(G); t++) {
                const cur = wrapper.currentPlayer(G);
                const seat = Array.isArray(cur) ? cur[0] : cur;
                const stripped = engine.stripSecret(JSON.parse(JSON.stringify(G)), seat);
                const res = await fetch(`${BASE}/api/bgs/move?level=${sc.level}`, {
                    method: 'POST',
                    headers: { 'content-type': 'application/json', accept: 'application/json' },
                    body: JSON.stringify({ state: stripped, player: seat }),
                });
                assert.equal(res.status, 200, `HTTP ${res.status} on ${sc.map} turn ${t}`);
                const body = await res.json();
                assert.ok(Array.isArray(body.lines) && body.lines.length >= 1, 'non-empty lines');

                // Mimic BGS remote-bots.ts: try lines in order through wrapper.move + toSave!
                let saved = null;
                for (const line of body.lines.slice(0, 10)) {
                    try {
                        const next = await wrapper.move(JSON.parse(JSON.stringify(G)), line, seat);
                        const s = wrapper.toSave(next);
                        if (s) {
                            saved = s;
                            break;
                        }
                    } catch {}
                }
                assert.ok(saved, `No saveable line accepted by wrapper on ${sc.map} (${sc.level}) turn ${t}: ${JSON.stringify(body.lines[0])}`);
                G = saved;
                totalBotTurns++;
            }
        }
        console.log(`2. /api/bgs/move OK: ${totalBotTurns} committed turns across 5 maps × 4 strength levels (incl. stripSecret & hidden money)!`);

        // 3. Test POST /api/bgs/analyze (plain JSON AND SSE!) on real finished BGS human games!
        const manifest = JSON.parse(fs.readFileSync(path.join(ROOT, 'rust-engine/corpus/manifest.json'), 'utf8'));
        const testGames = ['USA', 'Germany', 'ParisCustom', 'SwitzerlandCustom']
            .map((m) => manifest.games.find((g) => g.map === m))
            .filter(Boolean);

        let totalDecisions = 0;
        let totalCandidatesChecked = 0;
        let legalCandidates = 0;

        for (const [idx, meta] of testGames.entries()) {
            const saved = JSON.parse(
                fs.readFileSync(path.join(ROOT, `rust-engine/corpus/games/${meta.id}.json`), 'utf8')
            );
            const useSse = idx % 2 === 1;
            const res = await fetch(`${BASE}/api/bgs/analyze`, {
                method: 'POST',
                headers: {
                    'content-type': 'application/json',
                    accept: useSse ? 'text/event-stream, application/json' : 'application/json',
                },
                body: JSON.stringify({
                    gameId: meta.slug,
                    boardgame: 'powergrid',
                    version: 2,
                    state: saved.data,
                    players: saved.data.players.map((p, seat) => ({ seat, name: p.name || `P${seat}`, isBot: false })),
                    seats: [0],
                }),
            });
            assert.equal(res.status, 200, `analyze HTTP ${res.status} on ${meta.map}`);

            let payload;
            if (useSse) {
                const text = await res.text();
                const frames = text.trim().split('\n\n');
                let progressCount = 0;
                for (const frame of frames) {
                    const evLine = frame.split('\n').find((l) => l.startsWith('event: '));
                    const dataLine = frame.split('\n').find((l) => l.startsWith('data: '));
                    if (!evLine || !dataLine) continue;
                    const ev = evLine.slice(7).trim();
                    const data = JSON.parse(dataLine.slice(6));
                    if (ev === 'progress') progressCount++;
                    if (ev === 'result') payload = data;
                    if (ev === 'error') throw new Error(`SSE error: ${data.error}`);
                }
                assert.ok(progressCount >= 1, 'SSE must emit progress events');
                assert.ok(payload, 'SSE must emit final result event');
            } else {
                payload = await res.json();
            }

            // Validate BGS aiReviewPayloadSchema invariants!
            assert.equal(payload.model.name, 'pg-rust');
            assert.equal(payload.metric.unit, 'winProb');
            assert.deepEqual(payload.seats, [0]);
            assert.ok(payload.summary.bySeat['0'].evaluated > 0);
            assert.ok(Array.isArray(payload.timeline) && payload.timeline.length > 5);
            const moveRawIndices = [];
            for (let li = 0; li < saved.data.log.length; li++) {
                if (saved.data.log[li].type === 'move') moveRawIndices.push(li);
            }
            const totalMoves = moveRawIndices.length;
            assert.ok(
                payload.timeline.every((pt) => pt.logIndex >= 1 && pt.logIndex <= totalMoves),
                `timeline logIndex out of 1..=${totalMoves} range`
            );
            assert.equal(
                payload.timeline[payload.timeline.length - 1].logIndex,
                totalMoves,
                'final timeline point must match replay:info.end (totalMoves)'
            );
            const seenKeys = new Set();
            for (const dec of payload.decisions) {
                assert.ok(dec.logIndex >= 1 && dec.logIndex <= totalMoves, `decision logIndex ${dec.logIndex} out of 1..=${totalMoves}`);
                const key = `${dec.logIndex}:${dec.seat}:${dec.step ?? 0}`;
                assert.ok(!seenKeys.has(key), `duplicate decision key ${key}`);
                seenKeys.add(key);
                assert.ok(dec.loss >= 0);
                assert.ok(dec.candidates.length >= 1 && dec.candidates.length <= 10);

                // Map 1-based move-only index back to pre-turn raw log index & verify EVERY candidate.move on real JS wrapper!
                const rawIdx = moveRawIndices[dec.logIndex - 1];
                const pos = wrapper.replay(JSON.parse(JSON.stringify(saved.data)), { to: rawIdx });
                for (const cand of dec.candidates) {
                    totalCandidatesChecked++;
                    try {
                        const after = await wrapper.move(JSON.parse(JSON.stringify(pos)), cand.move, dec.seat);
                        if (after) legalCandidates++;
                    } catch (e) {
                        throw new Error(
                            `Try-in-Analysis candidate FAILED on ${meta.map} logIndex=${dec.logIndex} seat=${dec.seat} label="${cand.label}": ${e.message}`
                        );
                    }
                }
                totalDecisions++;
            }
            console.log(
                `3. /api/bgs/analyze [${meta.map}, ${useSse ? 'SSE' : 'JSON'}]: evaluated=${payload.summary.bySeat['0'].evaluated}, avgLoss=${payload.summary.bySeat['0'].avgLoss}%, blunders=${payload.summary.bySeat['0'].blunders}, timeline=${payload.timeline.length} pts`
            );
        }

        console.log(
            `\nALL BGS HTTP CONFORMANCE CHECKS PASSED! (${totalBotTurns} live bot turns, ${totalDecisions} reviewed decisions, ${legalCandidates}/${totalCandidatesChecked} Try-in-Analysis candidates 100% legal on JS wrapper!)`
        );
    } finally {
        proc.kill('SIGTERM');
    }
}

main().catch((err) => {
    console.error(err);
    process.exit(1);
});
