# Publishing the viewer

## Multiplayer handoff undo (engine 2.0.40 / viewer 2.3.42)

The engine exports `canUndoMove` for conservative, exactly replayable async handoffs.
The viewer accepts both parent-window `undo:available` and `undo:state` messages,
preserves their expiry through boolean protocol callbacks, and displays a live countdown.
Untimed solo undo remains supported.

Publish the engine tarball and the complete split viewer bundle to `powergrid/13`.
Wait for the engine installer to derive `meta.multiplayerUndo: true` in public gameinfo;
do not manually set this capability. Gameinfo exposes the engine package version but
has no viewer semver field: verify the viewer using its immutable bundle URL and
asset hashes, and record its package version in the release receipt.

Run the engine build and Mocha suite, viewer unit tests and package build, and
`pnpm --filter powergrid-viewer test:browser` before activation. The browser suite
includes `viewer/scripts/undo-smoke.mjs`; set `POWERGRID_UNDO_SCREENSHOT` to capture
its desktop countdown. On Linux use `NODE_OPTIONS=--openssl-legacy-provider` for
Vue CLI checks, not the legacy Windows `set` syntax.

## Viewer bundle upload

Upload `powergrid-viewer.umd.min.js`, `powergrid-viewer.css`, all `powergrid-viewer.umd.min.geography-*.js`, and all `powergrid-viewer.umd.min.locale-*.js` files from `viewer/dist`. The other UMD/CommonJS variants are not needed.

All files in a release must share one BGS `bundle` directory, with their relative paths preserved. Upload everything before saving the new entry URL. A main-JS-only upload will break language or asset loading. Keep engines and test data out of the viewer upload.

BGS compresses JS, CSS, JSON and WASM automatically during upload. Send the original bytes; do not create `.gz` files. Keep sourcemaps local unless you deliberately want to publish them. Set `viewer.scriptBytes` to the original entry size so BGS can show download progress.

The BGS admin's **Upload folder** control handles multi-file builds. For scripted releases, use BGS's `scripts/publish-viewer.mjs` with `--dir`, `--entry` and `--style`; it verifies every uploaded file, records the previous viewer, and activates only with `--apply --activate`. The full command and API contract are in the [BGS viewer documentation](https://docs.boardgamers.space/guide/viewer-api#publishing-a-viewer-with-multiple-files).

English needs no language download; other languages load when selected. Geographic SVG data loads as an optional chunk for the current map. Test a cold load, geographic backdrop, and a language change after publishing. Also check the browser Network panel for missing relative assets.

The adaptive board viewer replaces the help toggle with `showUnselectedRegions`.
When deploying it, replace the obsolete `disableHelp` entry in the BGS game-version
preferences with `{ "name": "showUnselectedRegions", "label": "Show unselected regions", "type": "checkbox", "default": true }`.
Preserve the other preferences. BGS only persists declared preference names, so
this metadata change must accompany the viewer release. Old saved `disableHelp`
values are ignored by the viewer; move indicators are always enabled.

Viewer 2.3.19 also removes the `undoWholeTurn` and `fitToScreen` preferences.
Remove those two entries from the BGS game-version preferences, preserving all
other entries. Local undo now always removes one unconfirmed action, and board
sizing is always automatic; old saved values for these preferences are ignored.
The phase control pairs a phase pictogram with a skip, finish or edit pictogram.
From viewer 2.3.20, the paired pictograms use one shared grey surface with the
same silver/white-border hover as the color-blind and simulation controls. The
separator darkens on hover to preserve contrast. Passing has a normal black
border unless it is the only legal option, when it gets a blue cue. Unaffordable
plants are muted while choosing; the market outline is hidden when there are no
legal plant choices. The resource action shows skip until a purchase is made,
then finish; undoing all purchases restores skip. Phase actions and Undo share
2-unit borders while enabled and 1-unit borders while disabled. Local tentative
previews preserve public deck counters so buying resources does not flash an empty
draw pile. Existing pass-confirmation dialogs are unchanged.

Viewer 2.3.21 extends skip/finish behaviour to building and powering: skip before
any city is built or plant activated, finish afterwards, and skip again if all
those actions are undone. Skip only receives a blue cue when no legal action is
available. Button pictograms stay black on light hover backgrounds. Clickable
plants use their own border for the white hover cue, retaining the original
4-unit highlighted and 3-unit activated border widths and original blue.

Viewer 2.3.22 adds the remaining-card count centered on the draw pile's top card.
It uses the public deck count and remains stable during resource purchases and undo.

After packaging, run `node viewer/scripts/action-controls-smoke.mjs` to check
normal/only-pass states, hover/focus styling against the board-option buttons,
resource/building/powering transitions, and plant borders.

## Viewer 2.3.23: action labels

The Aa toggle switches the phase and Undo buttons between pictograms and full,
translated text. Both modes reserve identical bounds, and disabled pictograms
fade like disabled text. The utility buttons share a light surface and an active
marker; the duplicate board sound button is removed (sound remains in the sidebar).

This release adds
`{ "name": "textActions", "label": "Show action labels", "type": "checkbox", "default": false }`
to the BGS version 13 preferences, preserving every other preference. BGS only
persists declared preference names, so this addition must accompany the release.

After packaging, `node viewer/scripts/action-labels-smoke.mjs` checks the two
presentations, keyboard toggling, translated text fitting in all 17 languages,
mobile/desktop geometry, saved-move undo and text-mode local undo.

## Christmas houses

From December 1 to January 6, by the viewer's local date and every year, houses
wear snow on the roof and a string of lights along the roofline. The player's
colour shows as a rim around the snow, and the colour-blind symbol stays on top.
A snowflake button appears below the board buttons during the season only and
cycles On, Calm (lights do not blink) and Off. "Reduce motion" on the device
always means Calm. Viewer-only: the engine, replays and saved games are untouched.

This release adds
`{ "name": "holidayDecorations", "label": "Holiday decorations", "type": "select", "default": "on", "items": [{ "name": "on", "label": "On" }, { "name": "calm", "label": "Calm (lights still)" }, { "name": "off", "label": "Off" }] }`
to the BGS version 13 preferences, preserving every other preference. BGS only
persists declared preference names, so this addition must accompany the release.

In the sandbox, `?today=2026-12-15` pretends it is that day and
`?holiday=on|calm|off` sets the preference.
