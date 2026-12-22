#!/usr/bin/env node
/**
 * Fetches recent finished, human-only, non-cancelled, non-dropped Power Grid
 * games from the public BGS HTTP API, verifies each one replays cleanly on the
 * current local JS engine (`engine/dist/wrapper.js`), and saves a balanced
 * multi-map corpus under `rust-engine/corpus/`.
 *
 * Read-only against BGS public HTTP endpoints. No DB or auth required.
 */
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const ROOT = path.resolve(import.meta.dirname, '../..');
const wrapper = require(path.join(ROOT, 'engine/dist/wrapper.js'));
const { maps } = require(path.join(ROOT, 'engine/dist/src/maps.js'));

const OUT_DIR = path.join(ROOT, 'rust-engine/corpus');
const GAMES_DIR = path.join(OUT_DIR, 'games');
fs.mkdirSync(GAMES_DIR, { recursive: true });

const ALL_MAP_NAMES = [...new Set(maps.map((m) => m.name))];
const PER_MAP_TARGET = Number(process.argv[2] || 5);
const MAX_PAGES = Number(process.argv[3] || 30);
const BASE_URL = 'https://boardgamers.space';

async function fetchJson(url) {
    const res = await fetch(url, { signal: AbortSignal.timeout(30000) });
    if (!res.ok) throw new Error(`HTTP ${res.status} for ${url}`);
    return res.json();
}

function isCleanHumanGame(row) {
    if (row.status !== 'ended' || row.cancelled === true) return false;
    const players = row.players || [];
    if (players.length < 2 || players.length > 6) return false;
    for (const p of players) {
        if (p.isBot || p.dropped || p.quit || p.resigned) return false;
    }
    return true;
}

async function main() {
    const byMap = Object.fromEntries(ALL_MAP_NAMES.map((n) => [n, []]));
    const extraMaps = {};
    const stats = {
        pagesScanned: 0,
        rowsScanned: 0,
        cleanCandidates: 0,
        fetched: 0,
        saved: 0,
        replayErrors: 0,
        scoreMismatches: 0,
        skippedRandomized: 0,
    };

    let after = null;

    for (let page = 0; page < MAX_PAGES; page++) {
        const missingMaps = ALL_MAP_NAMES.filter((m) => byMap[m].length < PER_MAP_TARGET);
        if (missingMaps.length === 0) break;

        let url = `${BASE_URL}/api/game/status/ended?boardgame=powergrid&count=100`;
        if (after) url += `&after=${encodeURIComponent(JSON.stringify(after))}`;

        const rows = await fetchJson(url);
        stats.pagesScanned++;
        if (!Array.isArray(rows) || rows.length === 0) break;

        const last = rows[rows.length - 1];
        after = { status: 'ended', at: last.endedAt, id: last._id };

        for (const row of rows) {
            stats.rowsScanned++;
            if (!isCleanHumanGame(row)) continue;
            stats.cleanCandidates++;

            // Skip randomizeMap games when we already know wrapper.replay doesn't reconstruct them without randomizeMap saved in G.options
            const optMap = row.game?.options?.map;
            const isRandMap = Boolean(row.game?.options?.randomizeMap);
            if (isRandMap) {
                stats.skippedRandomized++;
                continue;
            }
            if (optMap && optMap !== 'Random' && byMap[optMap] && byMap[optMap].length >= PER_MAP_TARGET) {
                continue;
            }

            // Fetch full saved state
            stats.fetched++;
            let data;
            try {
                data = await fetchJson(`${BASE_URL}/api/gameplay/${row._id}/data`);
            } catch {
                continue;
            }
            if (!data || !data.map?.name || !Array.isArray(data.log)) continue;

            const mapName = data.map.name;
            const bucket = byMap[mapName] || (extraMaps[mapName] ??= []);
            if (bucket.length >= PER_MAP_TARGET) continue;

            // Verify replay parity on current 2.0.43 JS engine
            try {
                const replayed = wrapper.replay(JSON.parse(JSON.stringify(data)));
                const origScores = wrapper.scores(data);
                const repScores = wrapper.scores(replayed);
                if (!wrapper.ended(replayed) || JSON.stringify(origScores) !== JSON.stringify(repScores)) {
                    stats.scoreMismatches++;
                    continue;
                }
            } catch {
                stats.replayErrors++;
                continue;
            }

            const entry = {
                id: row._id,
                slug: row.slug,
                endedAt: row.endedAt,
                map: mapName,
                players: data.players.length,
                variant: data.options?.variant ?? data.variant,
                fastBid: Boolean(data.options?.fastBid),
                powerPlantDeck: data.options?.powerPlantDeck ?? (data.options?.alternatePowerPlants ? 'deck2' : 'standard'),
                chooseRegions: Boolean(data.options?.chooseRegions),
                chooseColors: Boolean(data.options?.chooseColors),
                round: data.round,
                logLength: data.log.length,
                moveCount: data.log.filter((e) => e.type === 'move').length,
                scores: wrapper.scores(data),
            };
            fs.writeFileSync(
                path.join(GAMES_DIR, `${row._id}.json`),
                JSON.stringify({ meta: entry, gameOptions: row.game?.options ?? null, data })
            );
            bucket.push(entry);
            stats.saved++;
        }

        const covered = ALL_MAP_NAMES.filter((m) => byMap[m].length > 0).length;
        const full = ALL_MAP_NAMES.filter((m) => byMap[m].length >= PER_MAP_TARGET).length;
        console.log(
            `page ${page + 1}/${MAX_PAGES}: saved=${stats.saved}, maps covered=${covered}/${ALL_MAP_NAMES.length} (full=${full}), errors=${stats.replayErrors}`
        );
    }

    const manifest = {
        schema: 'pg-bgs-parity-corpus-v1',
        engineVersion: require(path.join(ROOT, 'engine/package.json')).version,
        generatedAt: new Date().toISOString(),
        perMapTarget: PER_MAP_TARGET,
        stats,
        mapCounts: Object.fromEntries(ALL_MAP_NAMES.map((m) => [m, byMap[m].length])),
        extraMaps: Object.fromEntries(Object.entries(extraMaps).map(([k, v]) => [k, v.length])),
        games: [...Object.values(byMap).flat(), ...Object.values(extraMaps).flat()],
    };
    fs.writeFileSync(path.join(OUT_DIR, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
    console.log('\nCorpus summary:');
    for (const m of ALL_MAP_NAMES) {
        console.log(`  ${m.padEnd(22)} ${byMap[m].length}`);
    }
    console.log(`Total saved: ${stats.saved} games across ${ALL_MAP_NAMES.filter((m) => byMap[m].length > 0).length}/${ALL_MAP_NAMES.length} maps.`);
}

main().catch((err) => {
    console.error(err);
    process.exit(1);
});
