/* global host, readyCount:writable */
// A game update must never move the page (hersco, game Sane-hub-8342, 2026-12-07): after chatting, the chat box keeps
// focus while he scrolls up to the map; every move by another player then pulled the page down to the chat, "every few
// minutes, hands off the keyboard and the mouse". The chat library's refresh() also runs its keep-the-composer-visible
// helper, and the viewer refreshed the chat on every state / gamelog / player event.
// Still wanted: when the window resizes while typing (a phone's keyboard opening), the composer stays in view.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const game = 'powergrid';
const require = createRequire(import.meta.url);
const repo = new URL('../../', import.meta.url);
const engine = require(fileURLToPath(new URL('engine/dist/index.js', repo)));
const html =
    '<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="stylesheet" href="/bundle.css"><div id="app"></div><script src="/vue.js"></script>' +
    '<script src="/bundle.js"></script>';
const files = {
    '/bundle.js': fileURLToPath(new URL(`viewer/dist/${game}-viewer.umd.min.js`, repo)),
    '/bundle.css': fileURLToPath(new URL(`viewer/dist/${game}-viewer.css`, repo)),
    '/vue.js': require.resolve('vue/dist/vue.min.js'),
};
const server = createServer(async (req, res) => {
    try {
        if (req.url === '/') {
            res.setHeader('Content-Type', 'text/html');
            res.end(html);
        } else if (/^\/powergrid-viewer\.umd\.min\.(?:locale-[a-zA-Z-]+|geography-[a-z-]+)\.js$/.test(req.url)) {
            res.setHeader('Content-Type', 'text/javascript; charset=utf-8');
            res.end(await readFile(fileURLToPath(new URL('viewer/dist' + req.url, repo))));
        } else if (files[req.url]) {
            res.setHeader('Content-Type', req.url.endsWith('.css') ? 'text/css' : 'text/javascript; charset=utf-8');
            res.end(await readFile(files[req.url]));
        } else {
            res.statusCode = 404;
            res.end();
        }
    } catch (error) {
        res.statusCode = 500;
        res.end(String(error));
    }
});
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE });
try {
    for (const width of [1400, 390]) {
        const page = await browser.newPage({ viewport: { width, height: 800 } });
        const errors = [];
        page.on('pageerror', (error) => errors.push(error.message));
        await page.goto(`http://127.0.0.1:${server.address().port}/`);
        let state = JSON.parse(
            JSON.stringify(engine.setup(3, { map: 'Germany', variant: 'recharged', showMoney: true }, '17'))
        );
        state.players.forEach((player, index) => (player.name = ['You', 'Ada', 'Bob'][index]));
        await page.evaluate(
            ({ game, state }) => {
                window.readyCount = 0;
                window.host = window[game].launch('#app');
                host.on('ready', () => readyCount++);
                host.emit('preferences', { sound: false });
                host.emit('player', { index: 0 });
                host.emit('state', state);
                host.emit('chat:state', { canSend: true });
                host.emit('chat:messages', [
                    {
                        _id: '000000000000000000000001',
                        type: 'text',
                        author: 'Ada',
                        playerIndex: 1,
                        text: 'hi',
                        createdAt: '2026-12-07T20:30:00Z',
                    },
                ]);
            },
            { game, state }
        );
        await page.waitForFunction(() => readyCount === 1);
        if (width === 390) {
            await page.locator('.game-feed-tabs button').filter({ hasText: 'Chat' }).click();
        }
        const input = page.locator('.bgs-game-chat input');
        await input.click();
        await input.fill('gg');
        assert.ok((await page.evaluate(() => scrollY)) > 0, `${width}: the chat is below the board`);

        // Back up to the map with the wheel: focus stays in the chat box, as it does in Chrome.
        await page.evaluate(() => window.scrollTo(0, 0));
        await page.waitForTimeout(100);
        assert.equal(await input.evaluate((el) => document.activeElement === el), true, 'the chat box keeps focus');

        // Another player moves, the log arrives, the seat is re-sent, a colour is picked in the draft (the authors
        // really do need redrawing), a colour preference changes: the page must stay on the map every time, with
        // instant scrolling and with smooth scrolling (where a late restore would lose the race).
        const recoloured = JSON.parse(JSON.stringify(state));
        recoloured.players[1].color = '#123456';
        const moves = [
            ['state', (s) => host.emit('state', s)],
            ['gamelog', (s) => host.emit('gamelog', { start: 0, data: { state: { ...s, newTurn: false } } })],
            ['player', () => host.emit('player', { index: 0 })],
            ['colour pick', (s, r) => host.emit('state', r)],
            ['colour preference', () => host.emit('preferences', { sound: false, colorBlind: true })],
            ['colour preference back', () => host.emit('preferences', { sound: false })],
        ];
        for (const behavior of ['auto', 'smooth']) {
            await page.evaluate((b) => (document.documentElement.style.scrollBehavior = b), behavior);
            for (const [name, emit] of moves) {
                await page.evaluate(`(${emit})(${JSON.stringify(state)}, ${JSON.stringify(recoloured)})`);
                await page.waitForTimeout(600);
                assert.equal(
                    await page.evaluate(() => scrollY),
                    0,
                    `${width}, ${behavior} scrolling: a ${name} event leaves the page where it was`
                );
                if (name === 'colour pick') {
                    assert.equal(
                        await page.evaluate(
                            () => document.querySelector('.bgs-game-chat strong').style.backgroundColor
                        ),
                        'rgb(18, 52, 86)',
                        `${width}: the redraw still recolours the author`
                    );
                }
            }
        }
        await page.evaluate(() => (document.documentElement.style.scrollBehavior = 'auto'));

        // A resize while typing (the phone keyboard opening) still brings the composer back into view.
        await page.setViewportSize({ width, height: 640 });
        await page.waitForTimeout(250);
        const box = await input.boundingBox();
        assert.ok(
            box.y + box.height <= 640 && box.y >= 0,
            `${width}: a resize while typing keeps the composer visible`
        );
        assert.deepEqual(errors, [], 'no browser errors');
        await page.close();
    }
    console.log('chat focus smoke: ok');
} finally {
    await browser.close();
    server.close();
}
