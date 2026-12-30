import { cloneDeep } from 'lodash';
import { Move, Phase, setup, stripSecret } from 'powergrid-engine';
import { isAnalysisMoneyCommand } from 'powergrid-engine/src/analysis-money';
import { ended as engineEnded, moveAI as engineMoveAI } from 'powergrid-engine/src/engine';
import type { GameState, MapName, PowerPlantDeck, Variant } from 'powergrid-engine/src/gamestate';
import { customMaps, maps } from 'powergrid-engine/src/maps';
import type { PremoveCommand } from 'powergrid-engine/src/premoves';
import { move as wrapperMove, moveAI as wrapperAI } from 'powergrid-engine/wrapper';
import { installLocalChat } from './game-chat';
import launch from './launch';
import { mountSoundTests } from './sounds';
import { setHolidayClock } from './util/holiday';

const delayBase = 0;

function launchSelfContained(selector = '#app') {
    const strip = true;

    // The sandbox game can be steered from the URL so a layout or rules change can
    // be checked against several maps without editing this file each time, e.g.
    //   ?map=Australia&players=3&variant=original&seed=7
    const params = new URLSearchParams(window.location.search);

    // ?today=2026-12-15 pretends it is that day (seasonal decorations);
    // ?holiday=on|calm|off sets the holiday-decorations preference.
    const today = params.get('today');
    if (today && !Number.isNaN(Date.parse(today))) {
        const [y, m, d] = today.split('-').map(Number);
        setHolidayClock(() => new Date(y, m - 1, d, 12));
    }

    const emitter = launch(selector);
    mountSoundTests(emitter);
    installLocalChat(emitter);

    // Sandbox: ?custom=47c27c,,fff9f9 gives seats 1 and 3 those custom colours (as BGS would send them), and
    // ?colors=1 starts with the colour draft, which skips those seats.
    const customColors = params.get('custom')
        ? params
              .get('custom')!
              .split(',')
              .map((color) => (/^[a-f0-9]{6}$/i.test(color) ? `#${color}` : null))
        : undefined;
    const colorPreferences = customColors ? { preferredPlayerColors: customColors } : {};
    // Sandbox: ?lang=ko shows the board in that language (as BGS would send the locale).
    const locale = params.get('lang') || 'en';

    // Sandbox: ?skins=foil,chrome,glitter gives seats 1, 2, 3... those house skins (as BGS would send them).
    const skins = params.get('skins');
    if (skins) {
        emitter.emit('preferences', {
            locale,
            ...colorPreferences,
            bgs: {
                players: skins.split(',').map((houseEffect) => ({ pro: true, sharedPreferences: { houseEffect } })),
                playerColors: [],
            },
        });
    }
    // Sandbox stand-in for the platform: a skin picked on the board is saved and sent back to "every viewer", as BGS
    // does for a shared preference (supporter skins need `pro`, which every sandbox seat has).
    const sandboxSkins = skins ? skins.split(',') : [];
    emitter.on('update:preference', ({ name, value }: { name: string; value: unknown }) => {
        if (name !== 'houseEffect' || typeof value !== 'string') return;
        sandboxSkins[playerIndex] = value;
        emitter.emit('preferences', {
            locale,
            ...colorPreferences,
            bgs: {
                players: gameState.players.map((_, seat) => ({
                    pro: true,
                    sharedPreferences: { houseEffect: sandboxSkins[seat] || 'plain' },
                })),
                playerColors: [],
            },
        });
    });
    const holiday = params.get('holiday');
    if (holiday === 'on' || holiday === 'calm' || holiday === 'off') {
        emitter.emit('preferences', { locale, ...colorPreferences, holidayDecorations: holiday });
    } else if ((customColors || params.get('lang')) && !skins) {
        emitter.emit('preferences', { locale, ...colorPreferences });
    }
    // Note: randomizeMap short-circuits region selection in setup(), so ticking
    // both gives a randomized board with no draft. They are alternatives.
    const gameOptions = {
        map: (params.get('map') || 'Bremen') as MapName,
        variant: (params.get('variant') || 'recharged') as Variant,
        showMoney: true,
        randomizeMap: params.get('randomize') === '1',
        chooseRegions: params.get('regions') === '1',
        chooseColors: params.get('colors') === '1',
        showDeckBottom: params.get('deckbottom') === '1',
        alternatePowerPlants: params.get('altdeck') === '1',
        // deck=deck1|deck2|random; altdeck=1 is the legacy Deck 2 switch (Europe/North America only).
        powerPlantDeck: (params.get('deck') || undefined) as PowerPlantDeck | 'random' | undefined,
        turnOrderAuctions: params.get('turnorder') === '1',
    };
    let gameState = setup(
        Number(params.get('players')) || 6,
        gameOptions,
        params.get('seed') || '0',
        undefined,
        undefined,
        customColors
    );

    // ?fullmap=1 shows every region of the map, whatever the player count (layout checks).
    if (params.get('fullmap') === '1') {
        const full = [...maps, ...customMaps].find((m) => m.name === gameState.map.name);
        if (full) {
            gameState.map.cities = cloneDeep(full.cities);
            gameState.map.connections = cloneDeep(full.connections);
        }
    }

    // Dev coord-picker example (commented; uncomment + drop a board photo into
    // viewer/public/ to author city coordinates for a new map). See the picker
    // notes in CLAUDE/memory or in the engine map-authoring docs.
    //
    // import { map as fullMap } from 'powergrid-engine/src/maps/southafrica';
    // gameState.map.cities = fullMap.cities.map((c) => ({ ...c }));
    // gameState.map.connections = fullMap.connections.map((c) => ({ ...c, nodes: [...c.nodes] }));
    // gameState.map.devBackdrop = { src: '/southafrica.jpg', width: 1200, height: 863, opacity: 0.5 };
    // gameState.map.adjustRatio = [1, 1];
    // gameState.map.mapRotation = 0;
    // gameState.map.mapPosition = [0, 0];
    // gameState.map.viewBox = [1200, 863];
    // gameState.map.playerBoardsPosition = [-9999, -9999];
    // gameState.map.powerPlantMarketPosition = [-9999, -9999];
    // gameState.map.buttonsPosition = [-9999, -9999];
    // gameState.map.supplyPosition = [-9999, -9999];
    // gameState.map.roundInfoPosition = [-9999, -9999];
    // gameState.map.cityCountPosition = [-9999, -9999];
    // gameState.map.playerOrderPosition = [-9999, -9999];

    for (let i = 0; i < gameState.players.length; i++) {
        gameState.players[i].name = `Player ${i + 1}`;
    }

    let playerIndex = 1;

    for (const player of gameState.players) {
        if (player.id != playerIndex) player.isAI = true;
    }

    // Dev: ?autoplay=step3 lets every seat play by bot until Step 3 begins, to see the draw pile then
    // (with ?deckbottom=1, the plants shuffled back into it).
    if (params.get('autoplay') === 'step3') {
        for (let n = 0; n < 20000 && !engineEnded(gameState) && gameState.step < 3; n++) {
            const idx = gameState.players.findIndex((p) => p.availableMoves);
            if (idx < 0) break;
            try {
                gameState = engineMoveAI(gameState, idx);
            } catch (e) {
                console.warn('autoplay stopped:', e);
                break;
            }
        }
    }

    // Dev: ?autoplay=permit lets every seat play by bot until this seat holds a plant waiting for its permit in
    // Bureaucracy (ParisCustom), to see how that looks.
    if (params.get('autoplay') === 'permit') {
        for (let n = 0; n < 20000 && !engineEnded(gameState); n++) {
            const me = gameState.players[playerIndex];
            if (gameState.phase === Phase.Bureaucracy && me.permitPlants?.length && me.availableMoves) break;
            const idx = gameState.players.findIndex((p) => p.availableMoves);
            if (idx < 0) break;
            gameState = engineMoveAI(gameState, idx);
        }
    }

    // Dev: ?autoplay=fuel lets every seat play by bot until this seat, in round 2 or later, still has fuel to
    // buy, to try the fuel premoves.
    if (params.get('autoplay') === 'fuel') {
        for (let n = 0; n < 20000 && !engineEnded(gameState); n++) {
            const me = gameState.players[playerIndex];
            if (gameState.round >= 2 && gameState.phase === Phase.Resources && !me.passed) break;
            const idx = gameState.players.findIndex((p) => p.availableMoves);
            if (idx < 0) break;
            try {
                gameState = engineMoveAI(gameState, idx);
            } catch (e) {
                console.warn('autoplay stopped:', e);
                break;
            }
        }
    }

    // Dev: ?autoplay=cities lets every seat play by bot until each holds a few cities, so houses (and their
    // skins) can be seen on the board itself and not only on the city track.
    if (params.get('autoplay') === 'cities') {
        for (let n = 0; n < 20000 && !engineEnded(gameState); n++) {
            if (gameState.players.every((p) => p.cities.length >= 4)) break;
            const idx = gameState.players.findIndex((p) => p.availableMoves);
            if (idx < 0) break;
            try {
                gameState = engineMoveAI(gameState, idx);
            } catch (e) {
                // A bot can trip an engine assertion; keep the board as far as it got.
                console.warn('autoplay stopped:', e);
                break;
            }
        }
    }

    // Dev: ?autoplay=end lets every seat play by bot to the end of the game, to see the final standings.
    if (params.get('autoplay') === 'end') {
        for (let n = 0; n < 40000 && !engineEnded(gameState); n++) {
            const idx = gameState.players.findIndex((p) => p.availableMoves);
            if (idx < 0) break;
            try {
                gameState = engineMoveAI(gameState, idx);
            } catch (e) {
                console.warn('autoplay stopped:', e);
                break;
            }
        }
    }

    // Mimic BGS's "Undo my move" in a game against bots: every committed move of the
    // human records the state before it, and undo goes back to the latest of these,
    // dropping the bots' replies.
    const undoPoints: GameState[] = [];
    const offerUndo = () => emitter.emit('undo:available', undoPoints.length > 0);
    emitter.on('undo', () => {
        const previous = undoPoints.pop();
        if (!previous) return;
        gameState = previous;
        emitter.emit('state', cloneDeep(strip ? stripSecret(gameState, playerIndex) : gameState));
        offerUndo();
    });

    emitter.on('move', async (moves) => {
        // This standalone demo is a live game, never an analysis host.
        if (Array.isArray(moves) && moves.some(isAnalysisMoneyCommand)) return;
        const liveMoves = moves as Move[] | PremoveCommand;
        setTimeout(async () => {
            console.log('moves received', moves);

            // Mimic the platform: replay the whole turn buffer from the last committed
            // state; only keep (persist) the result once the turn is committed.
            const newState = await wrapperMove(cloneDeep(gameState), liveMoves, playerIndex);
            console.log('new game state', newState);

            if (newState.newTurn === false) {
                // Tentative: just echo the state back to the acting player
                emitter.emit('state', cloneDeep(strip ? stripSecret(newState, playerIndex) : newState));
                return;
            }

            undoPoints.push(gameState);
            gameState = newState;
            emitter.emit('state', cloneDeep(strip ? stripSecret(gameState, playerIndex) : gameState));
            offerUndo();

            let delay = delayBase;
            const moveAIAux = () => {
                if (gameState.players.some((pl) => pl.isAI && pl.availableMoves)) {
                    gameState = wrapperAI(
                        gameState,
                        gameState.players.findIndex((pl) => pl.isAI && pl.availableMoves)
                    );
                    // Only broadcast committed states: the human viewer discards
                    // tentative states that don't match its own turn buffer.
                    if (gameState.newTurn !== false) {
                        let newAIState = cloneDeep(strip ? stripSecret(gameState, playerIndex) : gameState);
                        console.log('new game state', newAIState);
                        emitter.emit('state', newAIState);
                    }
                    setTimeout(moveAIAux, gameState.phase == Phase.Bureaucracy ? delay : 0);
                }
            };

            setTimeout(moveAIAux, gameState.phase == Phase.Bureaucracy ? delay : 0);

            console.log('available moves', gameState.players[playerIndex].availableMoves);
        }, 100);
    });

    emitter.on('fetchState', () => {
        emitter.emit('state', cloneDeep(strip ? stripSecret(gameState, playerIndex) : gameState));
    });

    emitter.emit('player', { index: playerIndex });
    emitter.emit('state', cloneDeep(strip ? stripSecret(gameState, playerIndex) : gameState));

    let delay = delayBase;
    while (gameState.players.some((pl) => pl.isAI && pl.availableMoves)) {
        gameState = wrapperAI(
            gameState,
            gameState.players.findIndex((pl) => pl.isAI && pl.availableMoves)
        );
        // Only broadcast committed states (see moveAIAux above).
        if (gameState.newTurn !== false) {
            let newState = cloneDeep(strip ? stripSecret(gameState, playerIndex) : gameState);
            setTimeout(() => emitter.emit('state', newState), delay);
            delay += delayBase;
        }
    }

    console.log('available moves', gameState.players[playerIndex].availableMoves);
}

export default launchSelfContained;
