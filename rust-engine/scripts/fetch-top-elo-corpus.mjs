#!/usr/bin/env node
/**
 * Fetches the BGS Power Grid Elo leaderboard and downloads a large corpus of
 * recent finished, human-only, JS-replay-verified games weighted by player Elo
 * into `rust-engine/corpus/human_v3/` (gitignored).
 *
 * Read-only against BGS public HTTP APIs; zero DB/auth required.
 */
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const ROOT = path.resolve(import.meta.dirname, '../..');
const wrapper = require(path.join(ROOT, 'engine/dist/wrapper.js'));

const OUT_DIR = path.join(ROOT, 'rust-engine/corpus/human_v3');
const GAMES_DIR = path.join(OUT_DIR, 'games');
fs.mkdirSync(GAMES_DIR, { recursive: true });

const BASE = 'https://boardgamers.space';
const TARGET_GAMES = Number(process.argv[2] || 1000);
const MAX_PAGES = Number(process.argv[3] || 35);
const CONCURRENCY = 8;

async function fetchJson(url) {
    const res = await fetch(url, { signal: AbortSignal.timeout(25000) });
    if (!res.ok) throw new Error(`HTTP ${res.status} for ${url}`);
    return res.json();
}

function isCleanHuman(row) {
    if (row.status !== 'ended' || row.cancelled === true) return false;
    if (row.game?.options?.randomizeMap) return false;
    const players = row.players || [];
    if (players.length < 2 || players.length > 6) return false;
    return !players.some((p) => p.isBot || p.dropped || p.quit || p.resigned);
}

async function main() {
    // 1. Fetch Power Grid Elo leaderboard (top 300 players)
    const eloByUser = new Map();
    const eloByName = new Map();
    for (let skip = 0; skip < 300; skip += 100) {
        const rows = await fetchJson(`${BASE}/api/boardgame/powergrid/elo?count=100&skip=${skip}`);
        if (!Array.isArray(rows) || rows.length === 0) break;
        for (const r of rows) {
            const score = r.elo?.ranking?.score ?? r.elo?.value ?? 0;
            if (r.user?._id) eloByUser.set(String(r.user._id), score);
            if (r.user?.name) eloByName.set(r.user.name, score);
        }
    }
    console.log(`Loaded Elo ratings for ${eloByUser.size} ranked Power Grid players.`);

    // 2. Scan recent ended games & collect clean human candidates
    const candidates = [];
    let after = null;
    for (let page = 0; page < MAX_PAGES; page++) {
        let url = `${BASE}/api/game/status/ended?boardgame=powergrid&count=100`;
        if (after) url += `&after=${encodeURIComponent(JSON.stringify(after))}`;
        const rows = await fetchJson(url);
        if (!Array.isArray(rows) || rows.length === 0) break;
        const last = rows[rows.length - 1];
        after = { status: 'ended', at: last.endedAt, id: last._id };

        for (const row of rows) {
            if (!isCleanHuman(row)) continue;
            const seatElos = (row.players || []).map(
                (p) => eloByUser.get(String(p.user?._id || p.user || '')) ?? eloByName.get(p.name) ?? 0
            );
            const maxElo = Math.max(0, ...seatElos);
            const rated = seatElos.filter((e) => e > 0);
            const meanElo = rated.length ? rated.reduce((a, b) => a + b, 0) / rated.length : 0;
            candidates.push({ row, seatElos, maxElo, meanElo });
        }
        if (candidates.length >= TARGET_GAMES * 2) break;
    }

    // Prioritize highest-Elo tables first while keeping recency!
    candidates.sort((a, b) => b.maxElo - a.maxElo || b.meanElo - a.meanElo);
    console.log(
        `Collected ${candidates.length} clean human candidates (maxElo>=300: ${
            candidates.filter((c) => c.maxElo >= 300).length
        }). Downloading & JS-verifying up to ${TARGET_GAMES}...`
    );

    let saved = [];
    let idx = 0;
    let replayFailed = 0;
    let fetchFailed = 0;

    async function worker() {
        while (saved.length < TARGET_GAMES) {
            const myIdx = idx++;
            if (myIdx >= candidates.length) break;
            const { row, seatElos, maxElo, meanElo } = candidates[myIdx];
            const outFile = path.join(GAMES_DIR, `${row._id}.json`);

            let data;
            if (fs.existsSync(outFile)) {
                try {
                    const cached = JSON.parse(fs.readFileSync(outFile, 'utf8'));
                    saved.push(cached.meta);
                    continue;
                } catch {}
            }

            try {
                data = await fetchJson(`${BASE}/api/gameplay/${row._id}/data`);
            } catch {
                fetchFailed++;
                continue;
            }
            if (!data || !data.map?.name || !Array.isArray(data.log) || data.options?.randomizeMap) continue;

            // Verify clean replay on current 2.0.43 JS wrapper!
            try {
                const replayed = wrapper.replay(JSON.parse(JSON.stringify(data)));
                if (
                    !wrapper.ended(replayed) ||
                    JSON.stringify(wrapper.scores(replayed)) !== JSON.stringify(wrapper.scores(data))
                ) {
                    replayFailed++;
                    continue;
                }
            } catch {
                replayFailed++;
                continue;
            }

            const meta = {
                id: row._id,
                slug: row.slug,
                endedAt: row.endedAt,
                map: data.map.name,
                players: data.players.length,
                variant: data.options?.variant ?? data.variant ?? 'original',
                fastBid: Boolean(data.options?.fastBid),
                seatElos,
                maxElo,
                meanElo: Math.round(meanElo),
                round: data.round,
                moveCount: data.log.filter((e) => e.type === 'move').length,
                scores: wrapper.scores(data),
            };
            fs.writeFileSync(outFile, JSON.stringify({ meta, data }));
            saved.push(meta);
            if (saved.length % 100 === 0) {
                console.log(
                    `  saved=${saved.length}/${TARGET_GAMES} (replayFailed=${replayFailed}, fetchFailed=${fetchFailed}, curMaxElo=${maxElo})`
                );
            }
        }
    }

    await Promise.all(Array.from({ length: CONCURRENCY }, () => worker()));

    const byMap = {};
    for (const g of saved) byMap[g.map] = (byMap[g.map] || 0) + 1;
    const manifest = {
        schema: 'pg-bgs-top-elo-corpus-v3',
        generatedAt: new Date().toISOString(),
        totalGames: saved.length,
        replayFailed,
        fetchFailed,
        mapsCovered: Object.keys(byMap).length,
        byMap,
        games: saved,
    };
    fs.writeFileSync(path.join(OUT_DIR, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
    console.log(
        `\nDone! Saved ${saved.length} JS-verified human games across ${Object.keys(byMap).length} maps ` +
            `(maxElo>=350: ${saved.filter((g) => g.maxElo >= 350).length}, maxElo>=250: ${saved.filter((g) => g.maxElo >= 250).length}).`
    );
}

main().catch((err) => {
    console.error(err);
    process.exit(1);
});
