# Plan: Tablature view in the Player

Spec: `specs/gui-tablatures.md`. Base: `22185c3` on branch `spec/gui-tablatures`. Next feature, not planned here but kept
possible: `specs/gui-tablature-sync.md`.

Paths without a folder are in `src/calliope-gui/src/`; frontend paths start with `ui/`. 1 rem = 18 px. `npm` and `npx` run in
`src/calliope-gui/`.

## 1. Summary

The box reserved in the Player shows the track's tablature, drawn by alphaTab as whole rows, with a top row for the tab, the lane,
the zoom and two buttons that hide the Player's panels. A small file per track remembers the choices; the hide state is a setting
for all tracks. Every action the hidden panels offer during playing gets a key, and the Player's messages move to the header row.

## 2. Design

### 2.1 What was tried (2026-12-29)

alphaTab 1.10.0 in WebKitGTK 2.54.4, a page built with our Vite, served with exactly the CSP of `tauri.conf.json`, 18 real tab files
(up to 283 bars and 10 lanes).

| Question | Result |
|---|---|
| `AlphaTabApi` under our CSP | Fails: 2 `<style>` elements and 503 `style` attributes blocked, and it reports an error itself |
| Low-level `rendering.ScoreRenderer`, SVG put in with `innerHTML` | 337 `style` attributes blocked for 5 rows |
| The same, `style` renamed to `data-s` first, then set with `element.style.cssText` | **0 violations**, correct picture, 2 to 13 ms for 4 to 5 rows |
| Parse, webview's main thread | 4 to 64 ms |
| Layout of a whole lane | 2 to 64 ms (the first one of a session is the slowest); new width 0 to 4 ms |
| Bars at the right edge | Never past the width, also at 376 px and zoom 300 % (bars are squeezed then) |
| Position of a bar that is not drawn yet | Known after the layout (`boundsLookup`), beats too |
| Drum lanes in tablature | 0 rows: nothing can be drawn |
| Damaged files | An error within 1 ms (empty, cut in half, random bytes, bytes flipped) |
| 2 MB of plain text | 4 s, because every reader is tried, the last one for alphaTab's own text format |
| `import('@coderline/alphatab/core')` with Vite | A chunk of its own, 1.63 MB (420 kB gzip), no worker, no network address used |
| In jsdom (vitest) | Works; text widths come from built-in tables |

### 2.2 alphaTab: the low-level renderer, no CSP change

- **Dependency:** `@coderline/alphatab` `^1.10.0` (npm, no dependencies of its own). Only `@coderline/alphatab/core` is imported, with a
  dynamic `import()` when the first tab is shown, so the app starts as fast as before. The main entry would bring its workers.
- **`ScoreRenderer`, not `AlphaTabApi`.** The API brings its own `<style>` elements, workers, scrolling, cursor and player. We need none of
  them: the cursor of the sync feature follows *our* player, and `boundsLookup` gives the place of each bar and beat.
- **`tauri.conf.json` does not change.** `ui/lib/tab-svg.ts` turns the SVG text of a row into an element: inside tags only (texts are escaped, so
  `<` and `>` never occur in them) ` style=` becomes ` data-s=`; after parsing, each `data-s` is applied with `style.cssText` (CSSOM, allowed)
  and removed. Then a check, since the file is untrusted: only `svg g path rect text tspan` elements, no attribute starting with
  `on`, no `href`; anything else is removed. `script-src 'self'` stays the second barrier.
- **Font:** `@font-face` "Bravura" in `ui/app.css`, `url("@coderline/alphatab/font/Bravura.woff2")`: Vite copies the file (313 kB) into
  `dist/assets`. The few rules alphaTab would inject are in `app.css` under `.tab-row`: `svg text {dominant-baseline: alphabetic; white-space:
  pre}` and `.at {font-family: Bravura; font-size: 36px}`. `document.fonts.load('36px Bravura')` is awaited before the first row. `alphatab/soundfont`
  is never imported.
- **No worker.** Under 0.1 s for the largest file does not justify one. The audio is rendered in Rust on its own thread, so even a slow
  parse cannot disturb it (requirement 10); the keys would wait.
- **alphaTab's logo.** alphaTab draws a small logo at the end of the first row (songs over 10 bars). Its licence header asks that it stays visible;
  removing, hiding, covering or cropping it needs the maintainers' permission. The design keeps it: rows are always drawn whole, nothing lies over
  them, its colour is the staff lines' grey. It scrolls away with the first row like everything else.

Rejected: `'unsafe-inline'` for styles (opens the whole app for one component); the canvas engine (also free of violations by its
code, but blurred at a changed display scale, and tests cannot read it).

### 2.3 `ui/lib/tab-sheet.ts`: the only module that knows alphaTab

```ts
export interface TabLane { index: number; name: string }            // index = the track's index in the file
export interface TabFile { bars: number; lanes: TabLane[]; defaultLane: number; /* + the parsed score, opaque */ }
export interface TabRow { height: number; firstBar: number; lastBar: number }   // bars from 0, height in CSS px
export interface TabLayout {
  rows: TabRow[];
  draw(row: number): SVGSVGElement;                                  // cached
  rowOfBar(bar: number): number;
  barBox(bar: number): { row: number; x: number; width: number } | null;   // x from the row's left edge
}
export async function openTab(name: string, bytes: Uint8Array): Promise<TabFile>   // throws TabError with the text to show
export function layoutTab(file: TabFile, lane: number, width: number, zoom: number, dark: boolean): TabLayout
```

- **Settings:** engine `svg`, `useWorkers = false`, `enableLazyLoading = true` (the layout is done at once, a row is drawn on demand), layout `Page`,
  `StaveProfile.Tab`, `TabRhythmMode.ShowWithBars`, `scale = zoom / 100`, padding 8 px left and right (else the first bar number is cut), 0 above and
  below. Title, artist, copyright, track names, tuning and chord diagrams are switched off (`notation.elements`). `importer.maxDecodingBufferSize` = 32 MiB
  (default 128). Partials with `firstMasterBarIndex < 0` are not rows.
- **Lanes:** the tracks with a staff that can be drawn as tablature (`showTablature`, at least one string, not percussion). Drums are left out: they would
  give an empty box. No such track: "<name> has no tablature, only standard notation or drums."
- **First lane** (requirement 3): the first lane whose instrument is a guitar (MIDI program 24 to 31), else the first lane. In the real files the first
  track is often the voice, written on six strings, so the number of strings is not enough.
- **Colours:** two fixed palettes (dark, light) with hex values, since alphaTab cannot read `oklch`. Dark: numbers `#f5f5f5`, staff lines `#808080`, bar numbers
  amber `#f59e0b`; light: `#171717`, `#8a8a8a`, `#b45309`.
- **Zoom:** 50 to 200 % in steps of 10; 100 % is alphaTab's own size (about 13 px numbers).
- **Repeats** are drawn as written. alphaTab's core also exports what the sync feature needs to play them out (`midi`).

### 2.4 Rows and paging

- `TabRows.svelte` measures its box (`ResizeObserver`). A new width makes a new layout (100 ms after the last change); a new height only changes how many
  rows are shown. The first bar of the top row stays in the top row through resize, zoom and hiding.
- **Whole rows only**, stacked from the top. Rows have different heights (93 to 205 px at 100 %, median 141), so the paging works on the list of heights:
  `ui/lib/tab-paging.ts` (task 4). When not even one row fits, none is drawn and the text says: "No room for a row of the tab. Hide the panels
  (H) or zoom out."
- **Wheel:** one row per notch (`deltaY` is added up; 100 px or one line-mode step is a row). **Page Down:** the first row not shown yet becomes
  the top one. **Page Up:** as many rows as fit above. Both ends stop.
- **For the sync feature:** `TabRows` has `showBar(bar)` (its row to the top), and the rows sit in one relative container where a cursor and
  click areas can be laid with `barBox`. Not built now.

### 2.5 The bytes: `read_tablature(id, name)`

- In the new `tablature_ipc.rs`; the answer is `tauri::ipc::Response` (raw bytes, an `ArrayBuffer` in the webview), not JSON.
- Checks in Rust, under the repository lock: `load_record(id)` (validates the id), `name` is in the track's `tablatures`,
  `symlink_metadata` says a regular file (a link is refused), at most **8 MiB** (`MAX_TAB_BYTES`; read with `take(MAX + 1)`, so a growing file is refused too).
  Real files have 23 to 150 kB. A path never comes from the webview.
- **In the webview** `tabFormat(name, bytes)` (task 3) looks at the first bytes, so alphaTab only gets Guitar Pro, zip or XML data and
  never tries its slow text reader. Then alphaTab parses inside `try`; its message goes to the log, not to the user.

| Case | Text in the box (requirement 9) |
|---|---|
| `.tg` | Calliope cannot show TuxGuitar files (.tg). Open it in TuxGuitar and save it as .gp5, then add that file. |
| `.ptb` | Calliope cannot show Power Tab files (.ptb). Open it in TuxGuitar and save it as .gp5, then add that file. |
| Unknown content, parse error | <name> is damaged or not a tablature Calliope can read. Open it in TuxGuitar and save it as .gp5, then add that file. |
| No lane to draw | <name> has no tablature, only standard notation or drums. |
| Missing on disk | <name> is missing from the track's folder. Update or remove it in the Library. |
| Over the limit | <name> is larger than 8 MB. |

### 2.6 What is remembered, and where

**Per track: a new file `tablature.json`** next to `track.json` and `player.json`:

```json
{"schema_version": 1, "active": "song.gp5", "zoom": 90, "tabs": {"song.gp5": {"lane": 2}}}
```

- **Why not `player.json`:** the Player's session owns that file in memory and writes it every 10 s while playing. A tab must also work for a track without audio
  (no session), and the sync feature will add some hundred time points per tab. No migration is needed: no file means defaults, `player.json` and
  `track.json` keep their schemas, older versions of Calliope ignore the file.
- **Rust module `tablature_state.rs`**, written like `player_state.rs`: lenient read (bad parts dropped, unknown keys kept, also inside a tab's entry), `write_atomic`, a
  newer schema is never overwritten (choices then hold until the track is left, and a header message says so).
- `active` that is not in the track's list means the first file of the list. A lane that the file does not have means the default lane. Entries of files no longer
  listed are dropped at the next write.
- `"tablature.json"` becomes a reserved name (`fsutil::validate_file_name`); the Library's folder export copies it like `player.json`; Delete moves it with the folder.

**For all tracks:** `player_hidden: "none" | "panels" | "all"` in `settings.json` (task 2). One value, not two flags: "Hide all" includes "Hide panels".

**Commands** (all in `tablature_ipc.rs` except the last; each also in `gui.rs`, `build.rs`, `capabilities/main.json`):

```rust
read_tablature(id, name) -> Response
get_tablature_view(id) -> TabView { active: Option<String>, zoom: u32, lanes: BTreeMap<String, u32>, note: Option<String> }
set_tablature_view(id, change: TabChange { active?: String, zoom?: u32, lane?: { name, lane } }) -> TabView
add_tablature(id) -> Option<AddedTab { root, track: TrackRecord, name }>      // None = dialog cancelled
set_player_hidden(hidden) -> Settings                                          // ipc.rs
```

- **`add_tablature`** opens the Library's dialog (`do_pick_tablature`, kind `add-tablature`), then `Repository::add_tablature(id, src)` copies the file and appends its name in
  one step under the lock. It does not go through `save_track`: that needs a revision from the webview and checks every other field of the track again.
  Same rules as there: valid name, no clash ignoring case, `copy_no_clobber`, `track.json` written atomically, the copy removed when that fails.
  A name that exists: `"song.gp5" is already in this track. Update it in the Library.`
- The webview merges the record (`mergeTracks`) and makes the new file the active one.
- **While the Library edits this track** (`lib.mode === 'edit'`), Browse and Add are disabled, title "Finish editing the track in the Library first": the edit would
  end in a conflict.
- Zoom, lane and active file are written 50 ms after the last change (500 ms until the review: closing the window right after a change lost it), and at once when the track changes or the view is left.

### 2.7 Layout: three states

`PlayerPane` keeps its order: header, tab box, waveform, Sections, Loops, Playback. Hidden parts get `display: none` and stay mounted: Loops owns the overwrite question
and the export's status, and nothing is lost when they come back. Before hiding, a focused element inside loses the focus, so a typed value is
committed as on any blur.

```
A. Panels shown, 1280x800, tree folded (pane 929 px wide inside)                         px
+--------------------------------------------------------------------------------------+
| Play: [Guitar       v]  Title, or a message (two lines at most)                      |  59
|+------------------------------------------------------------------------------------+|
||[song.gp5   v][+ Add tablature][Rhythm guitar v][-] 100 % [+]  [Hide panels][Hide all]|  57  no row fits;
|+------------------------------------------------------------------------------------+|      "Hide panels" is amber
| waveform                                                                             |  90
| Sections                                                                             | 161
| Loops                                                                                | 153
| Playback                                                                             | 157
+--------------------------------------------------------------------------------------+ + 5 gaps of 9 = 722

B. Hide panels
+--------------------------------------------------------------------------------------+
| Play: [Guitar       v]  Loop 2/5  0:31.2 - 0:45.0  [Loop On][Count-In][Train][Click] |  59  line 1: loop status
|                         Title, or a message (one line)                               |      line 2: title / message
|+------------------------------------------------------------------------------------+|
||[song.gp5   v][+ Add tablature][Rhythm guitar v][-] 100 % [+] [Show panels][Hide all]|  50
|| T ---------|-----------|-----------|-----------|                      alphaTab logo ||
|| A ---------|-----------|-----------|-----------|                                    ||  about 334 for rows:
|| B ---------|-----------|-----------|-----------|                                    ||  2 rows at 100 %
|| (row 2)                                                                             ||
|+------------------------------------------------------------------------------------+|  box 390
| waveform                                                                             |  90
| Playback                                                                             | 157
+--------------------------------------------------------------------------------------+

C. Hide all
+--------------------------------------------------------------------------------------+
| > Playing  1:23.4 / 4:56.0  85 %  Loop 2/5  0:31.2 - 0:45.0  [Loop On][Count-In][Train][Click]
| Title, or a message (one line)                                                       |  45
|+------------------------------------------------------------------------------------+|
||[song.gp5   v][+ Add tablature][Rhythm guitar v][-] 100 % [+]              [Show all]|  50
|| rows 1 to 4 at 100 %                                                                ||  about 613 for rows:
||                                                                                     ||  4 rows at 100 %
|+------------------------------------------------------------------------------------+|  box 669
+--------------------------------------------------------------------------------------+

D. No tablature (panels shown; in B and C the same row at the top of an empty box)
|+------------------------------------------------------------------------------------+|
|| No tablature for this track.  [Browse...]                    [Hide panels][Hide all]||  57
|+------------------------------------------------------------------------------------+|
```

Estimates from today's measured heights; task 10 measures them.

| Room for rows, px | 1280x800, tree folded | 1280x800, tree shown (632 px) | 1024x640, tree folded (673 px) | 1024x640, tree shown (376 px) |
|---|---|---|---|---|
| A | 0; pane does not scroll, as today | 0; scrolls by about 16 px more than today's 234 | 0; scrolls (363 today) | 0; scrolls |
| B | 334: 2 rows | about 275 (Playback takes one more line): 1 to 2 rows | 198 kept: 1 row; scrolls by about 75 | 198 kept: 1 row; scrolls |
| C | 613: 4 rows | 613: 4 rows, 2 to 3 bars each | about 453: 3 rows | about 400: 2 rows |

- **Tab box:** `flex-1`, solid border, `min-h` = its top row; in B and C at least top row + 11 rem (198 px; nine of ten rows of the real files are up to 163 px at 100 %). No padding above or below the top row (57 px are enough
  for 49.5 + 2). The dashed placeholder and its test id `placeholder` go; the box is `data-testid="tab-box"`.
- **Top row,** controls 2.75 rem high, a container query on the box:
  - from 50 rem: as drawn; the two dropdowns share the rest of the width (`flex-1 min-w-28 max-w-64`), long names are cut, full name as title;
  - below: "Add tablature", "Hide panels" and "Hide all" become icon buttons with the same label and title. One row at 632 px, with room left for "Sync tab";
  - below 26 rem: it wraps into two rows (dropdowns and Add; zoom and hide buttons).
  - The second dropdown is there only with more than one lane. The place after the zoom is left for "Sync tab".
- **After Browse or Add,** when no row fits, the panels are hidden (state B, remembered like a press on the button): the file must be *shown* (requirement 1).
  Merely opening a track never changes the state.
- **The hide state applies to every track,** also one without a tab, where the row with "Show all" stays.
- **"One thin line"** (requirement 8) has a second text line: the title, or a message in its place. It keeps messages readable without moving the tab, for 18 px.
- **Chips** (Loop On, Count-In, Train, Click) are always there: amber when on, muted when off, so nothing moves. "Click" is the metronome of the section, since `M` works while hidden.
  Train shows the running speed ("Train 75 %"). Below 50 rem the loop's times and the duration are left out and the text is `text-sm`.

### 2.8 Messages (requirement 12)

All messages of the Player go to **one place, the header row**, in every state and with or without a tab. The header has a fixed height per state, so the tab
never moves. `ui/lib/player-messages.svelte.ts` builds the list; first the ones the box shows today, in today's order (loading, load error or inactive reason, audio error,
state error, note of the snapshot, export line), then, **only while their panel is hidden**, what that panel would say: loop refusals (`loop_message`, `actionError`), section error or note, speed error.
So a key that is refused says why. New: the note of `tablature.json`, errors of Browse and Add.

- One message in state A: up to two lines in place of the title. Otherwise one line, several joined with " · ". Always the whole text as title. Errors in the
  destructive colour with `role="alert"`, others `role="status"`.
- Messages *about the tab file* (2.5) are in the box, where the tab would be; with no room for text there (state A) they go to the header too.

### 2.9 Keys (requirement 11)

`ui/lib/player-keys.ts`: a table `PLAYER_KEYS` (key, text, action, repeat) that both the handler and the `?` list use, and a pure
`playerKey(e: KeyLike, owner: Owner): PlayerAction | null`. `PlayerView` only runs the action.

- **Matched by character** (`e.key`), not by position, so a key works wherever the layout has it. For punctuation, Shift is ignored (`?` and `+` need it on many
  layouts) and AltGr is allowed: `[` and `]` are AltGr+8 and AltGr+9 on a German keyboard, AltGr+5 and AltGr+) on a French one. AltGr is recognised by `getModifierState('AltGraph')`; Windows also reports
  Ctrl+Alt with it. `=` counts as `+` (the same key without Shift on a US keyboard). Letters: both cases (Caps Lock), without Shift, Ctrl, Alt, AltGr or Meta; Shift+L stays Loop On.
- **Auto-repeat** only for Page Up / Down, `+` and `-`.
- **Who keeps which key** (replaces `OWN_KEYS`):

| Focus on | Keeps | Changed from today |
|---|---|---|
| text field, `textarea`, `select`, inside a dialog, popover or open list | everything | - |
| button, link, checkbox, switch, radio (reached with Tab) | Space, Enter; radio also the arrows | letters and Home / End now reach the Player |
| closed dropdown | Space, Enter, arrows, Home, End | letters now reach the Player and no longer pick an entry |
| slider | arrows, Home, End, Page Up / Down | Space and letters reach the Player |
| waveform | arrows, Enter, Delete, `a` | **Backspace** no longer removes a tempo section; Delete still does |
| track tree | arrows, Home, End, Enter, Page Up / Down | **Space** plays; Enter still opens the row |

- "Whenever no text field has the focus" would fail after every mouse click, because the clicked button keeps the focus and with it Space. So in the Player a **mouse click**
  (`event.detail > 0`) on a button gives the focus away (`blur`), except on one that opens a popover or list; closing a dropdown does the same.
  Reached with Tab, a button keeps Space.
- Dropdowns and the tree handle their keys before the window does. The view therefore listens in the capture phase and stops the event when it takes the key; the
  waveform's own keys are excluded by the table above.
- **Stop (`S`)** = pause, then the existing "To start": to 0:00.0 or the set first beat (`player_pause`, then `player_jump(0)`). "To start" alone keeps playing. It ends a loop run and a count-in. When paused it only goes to the start.
- `,` `.`: `skip(-5000 / 5000)`. Backspace: `speedReset`. `P`: loop play / stop. `C`: the loop's Count-In. `T`: Training on / off with the loop's plan, or the popover's defaults when it has none (70 to 100 %, step 5, 2 repeats).
  `N`: add a loop. `M`: `setSectionFlags(!click, count-in)`. All do nothing where their button is disabled.
- `H`: "all" goes to "none", anything else to "all".
- `+`, `-`, Page Up / Down act, and are taken from the page, only while a tab is shown.
- **`?`** opens a dialog "Keyboard shortcuts" made from the table; `?` or Escape closes it. It opens only on request and playback goes on.

### 2.10 Log lines (the GUI tests wait on them)

- Rust: `calliope: tablature added id=<id> name=<n>`, `tablature read id=<id> name=<n> bytes=<n>`.
- Frontend: `tab open name=<n> bars=<n> lanes=<n> lane=<i> parse_ms=<n>`; `tab view rows=<all> top=<i> shown=<n> bars=<a>-<b> zoom=<z> width=<w> layout_ms=<n>` when one of them
  changes; `tab failed name=<n> reason=<unsupported|damaged|no-lane|missing|too-large> detail=<text>`; `tab none`; `player hidden=<none|panels|all> via=<button|key|add>`; `player key=<k>`.
- `player layout` gets ` box_h=<px> tab_select=<x>,<y> tab_add=.. tab_lane=.. zoom_out=.. zoom_in=.. hide_panels=.. hide_all=.. browse=..` (`none` when absent), and is also logged when the hide state changes.

### 2.11 What is left of `gui-player-hide-panels.md`

Nothing to build. Its questions are answered here: Sections and Loops, or everything (1); two buttons and `H` (2); they disappear, a status line stays (3); remembered for all tracks (4);
every playing key keeps working (5). Hiding single panels is not planned. The owner can close that draft.

## 3. Tasks

Implementers run only the tests named in the task; the orchestrator runs the full `npm test` once per task. Rust is formatted with `cargo fmt --all`;
`cargo clippy -p calliope-gui --all-targets -- -D warnings` is clean after each Rust task. **The owner's tab files never enter the repository, a fixture, a test or a screenshot.**

**Order.** Task 1 first; 2, 3, 4 in any order (they do not depend on 1). Then 5 (needs 2), 6 (needs 1, 3), 7 (needs 5), 8 (needs 4 to 7), 9 (needs 8), 10, 11.

### Task 1: alphaTab, its font and licences, the fixtures
- files: `package.json`, `package-lock.json`, `vite.config.ts`, `ui/app.css`, `tests/frontend.rs`, `docs/licences.md`, new `tests/fixtures/tablature/make-fixtures.mjs` with its output
- does:
  - `npm install @coderline/alphatab@^1.10.0`. In `app.css` the `@font-face` and the `.tab-row` rules of 2.2.
  - `vite.config.ts`: `calliope-font-licence` also emits `licenses/Bravura-OFL-1.1.txt` from the package's `dist/font/Bravura-OFL.txt`; `build.chunkSizeWarningLimit: 1800`.
  - `docs/licences.md`: a row for `@coderline/alphatab` (MPL-2.0, the locked version, "draws tablature"); a row for Bravura under bundled assets (OFL-1.1, Copyright 2015 Steinberg Media Technologies
    GmbH). Correct the "Flagged" paragraph: MPL-2.0 is now also a direct dependency, used unmodified, source at its npm address. Say that alphaTab's licence header asks to keep its logo visible
    in drawn scores, with the link <https://alphatab.net/docs/attribution>, and that its sound fonts are not bundled.
  - `tests/frontend.rs`: `dist` holds the Bravura font and its licence, no `.sf2` / `.sf3` file; the CSP test stays as it is.
  - Fixtures: `make-fixtures.mjs` as below, run once, its five files committed (about 42 kB).

    ```js
    // Writes the tablature fixtures. All music here is our own. Run from src/calliope-gui: node tests/fixtures/tablature/make-fixtures.mjs
    import { writeFileSync } from 'node:fs';
    import { dirname, join } from 'node:path';
    import { fileURLToPath } from 'node:url';
    import * as alphaTab from '@coderline/alphatab/core';

    const here = dirname(fileURLToPath(import.meta.url));
    const riff = ['3.6.8 5.6 3.5 5.5 3.4 5.4 3.5 5.5', '7.4.4 5.4 7.5 5.5', '0.6.2 3.6.4 5.6', '5.3.8 7.3 5.2 8.2 5.1 8.1 5.2 7.3'];
    const bars = (n) => Array.from({ length: n }, (_, i) => riff[i % riff.length]).join(' | ');
    const guitar = (name, n) => `\\track "${name}" \\instrument 29 \\tuning E4 B3 G3 D3 A2 E2 ${bars(n)}`;
    const vocals = (n) => `\\track "Voice" \\instrument 52 \\tuning E4 B3 G3 D3 A2 E2 ${Array(n).fill('1.1.2 3.1.2').join(' | ')}`;
    const bass = (n) => `\\track "Bass" \\instrument 33 \\tuning G2 D2 A1 E1 ${Array(n).fill('3.4.4 3.4 5.3 5.3').join(' | ')}`;
    const drums = (n) => `\\track "Drums" \\instrument percussion ${Array(n).fill('r.1').join(' | ')}`;

    const write = (name, ...tracks) => {
      const score = alphaTab.importer.ScoreLoader.loadAlphaTex(`\\title "${name}" \\artist "Calliope tests" \\tempo 120 . ${tracks.join(' ')}`);
      const data = new alphaTab.exporter.Gp7Exporter().export(score, new alphaTab.Settings());
      writeFileSync(join(here, `${name}.gp`), data);
      return data;
    };
    const band = write('band', vocals(40), guitar('Guitar one', 40), guitar('Guitar two', 40), bass(40), drums(40));
    write('solo', guitar('Solo', 24));
    write('drums', drums(8));
    writeFileSync(join(here, 'damaged.gp'), band.slice(0, band.length >> 1));
    writeFileSync(join(here, 'song.tg'), 'not a real TuxGuitar file');
    ```
- done when: `npm run build` works; `cargo test -p calliope-gui --test frontend` passes; `git diff tauri.conf.json` is empty; `dist/licenses/THIRD-PARTY-NOTICES.txt` names `@coderline/alphatab`
  once task 6 uses it (check there); `ls tests/fixtures/tablature` shows `band.gp solo.gp drums.gp damaged.gp song.tg` and the script.
- routine: no

### Task 2: The setting `player_hidden`
- files: `src/calliope-gui/src/settings.rs` (this file only)
- does: six edits, nothing else.
  1. Directly before `#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]` + `#[serde(default)]` + `pub struct Settings {` insert:

     ```rust
     /// What the Player hides to give the tablature its room, for all tracks.
     #[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
     #[serde(rename_all = "lowercase")]
     pub enum PlayerHidden {
         #[default]
         None,
         /// Sections and Loops.
         Panels,
         /// Also Playback and the waveform.
         All,
     }

     ```
  2. In `struct Settings`, after the line `    pub tascam_dir: Option<PathBuf>,` add:

     ```rust
         /// What the Player hides.
         pub player_hidden: PlayerHidden,
     ```
  3. In `fn load`, directly before the line `    match obj.get("repository_root") {` insert:

     ```rust
         if let Some(v) = obj.get("player_hidden") {
             match serde_json::from_value::<PlayerHidden>(v.clone()) {
                 Ok(h) => s.player_hidden = h,
                 Err(e) => eprintln!(
                     "calliope: invalid player_hidden in {}: {e}; using default",
                     path.display()
                 ),
             }
         }
     ```
  4. Directly before the line `    pub fn set_repository_root(&self, root: Option<PathBuf>) -> std::io::Result<Settings> {` insert:

     ```rust
         pub fn set_player_hidden(&self, hidden: PlayerHidden) -> std::io::Result<Settings> {
             let mut cur = self.current.lock().unwrap_or_else(|e| e.into_inner());
             let mut next = cur.clone();
             next.player_hidden = hidden;
             save(&self.path, &next)?;
             *cur = next.clone();
             Ok(next)
         }

     ```
  5. In the test `json_shape`, in the expected text, replace `"tascam_dir":null}"#` by `"tascam_dir":null,"player_hidden":"none"}"#`.
  6. Directly before the two lines `    #[test]` and `    fn new_fields_default_and_roundtrip() {` insert:

     ```rust
         #[test]
         fn player_hidden_roundtrip_and_lenient() {
             let d = tempfile::tempdir().unwrap();
             let p = d.path().join("s.json");
             for (text, want) in [
                 (r#""none""#, PlayerHidden::None),
                 (r#""panels""#, PlayerHidden::Panels),
                 (r#""all""#, PlayerHidden::All),
                 (r#""All""#, PlayerHidden::None),
                 (r#""""#, PlayerHidden::None),
                 ("null", PlayerHidden::None),
                 ("true", PlayerHidden::None),
             ] {
                 std::fs::write(&p, format!(r#"{{"theme":"light","player_hidden":{text}}}"#)).unwrap();
                 let s = load(&p);
                 assert_eq!((s.theme, s.player_hidden), (Theme::Light, want), "{text}");
             }
             let q = d.path().join("cfg/s.json");
             let store = SettingsStore::open(q.clone());
             assert_eq!(store.get().player_hidden, PlayerHidden::None);
             store.set_player_hidden(PlayerHidden::All).unwrap();
             assert_eq!(
                 SettingsStore::open(q).get().player_hidden,
                 PlayerHidden::All
             );
         }

     ```
  The code above is shown indented by 5 spaces; in the file, edit 1 starts in column 1, edits 2, 3, 4 and 6 are indented by 4 spaces. Run the check once, then stop. Do not commit.
- done when: `cargo fmt --all --check` is clean; `cargo test -p calliope-gui --lib settings::` passes and includes `player_hidden_roundtrip_and_lenient`; `git diff --stat` shows this one file.
- routine: yes (compiled and run while planning)

### Task 3: `tabFormat`
- files: new `src/calliope-gui/src/ui/lib/tab-format.ts`, new `src/calliope-gui/src/ui/lib/tab-format.test.ts`
- does: write the test file exactly as given; write the function by the rules; it must make the test pass.
  - **Rules** for `tabFormat(name, bytes)`, first match wins (the extension is the text after the last dot, any case): `.tg` is `tuxguitar`; `.ptb` is `power-tab`; the bytes start with `PK\x03\x04`: `musicxml` for `.mxl`,
    else `guitar-pro`; they start with `BCFZ` or `BCFS`: `guitar-pro`; `FICHIER GUITAR PRO` from the second byte on: `guitar-pro`; `<` as the first character, also after a UTF-8 or UTF-16 byte order mark: `musicxml`; else `unknown`.
  - **Test:**

    ```ts
    import { describe, expect, it } from 'vitest';
    import { tabFormat } from './tab-format';

    const bytes = (text: string): Uint8Array => Uint8Array.from(text, (c) => c.charCodeAt(0));

    describe('tabFormat', () => {
      it.each([
        ['a.gp', 'PK\x03\x04rest', 'guitar-pro'],
        ['a.gp', 'PK\x03\x04', 'guitar-pro'],
        ['a.gp', 'PK\x03', 'unknown'],
        ['a.MXL', 'PK\x03\x04rest', 'musicxml'],
        ['a.gpx', 'BCFZ....', 'guitar-pro'],
        ['a.gpx', 'BCFS....', 'guitar-pro'],
        ['a.gpx', 'BCF', 'unknown'],
        ['a.gp5', '\x18FICHIER GUITAR PRO v5.10', 'guitar-pro'],
        ['a.gp5', '\x18FICHIER GUITAR PRO', 'guitar-pro'],
        ['a.gp5', '\x18FICHIER GUITAR PR', 'unknown'],
        ['a.gp5', 'FICHIER GUITAR PRO v5.10', 'unknown'],
        ['a.musicxml', '<?xml version="1.0"?>', 'musicxml'],
        ['a.xml', '\xef\xbb\xbf<?xml', 'musicxml'],
        ['a.xml', '\xef\xbb\xbf', 'unknown'],
        ['a.xml', '\xff\xfe<\x00', 'musicxml'],
        ['a.xml', '\xfe\xff\x00<', 'musicxml'],
        ['a.gp', 'hello world', 'unknown'],
        ['a.gp', '', 'unknown'],
        ['a.tg', 'PK\x03\x04rest', 'tuxguitar'],
        ['A.TG', '', 'tuxguitar'],
        ['a.ptb', 'ptab', 'power-tab'],
        ['noextension', 'PK\x03\x04', 'guitar-pro'],
      ])('%s %j is %s', (name, text, want) => {
        expect(tabFormat(name, bytes(text))).toBe(want);
      });
    });
    ```
  - **Reference solution** (use it if your own does not pass at the first run):

    ```ts
    export type TabFormat = 'guitar-pro' | 'musicxml' | 'tuxguitar' | 'power-tab' | 'unknown';

    /** The format of a tablature file: by its extension for the two formats that cannot be drawn, else by its first bytes. */
    export function tabFormat(name: string, bytes: Uint8Array): TabFormat {
      const ext = name.slice(name.lastIndexOf('.') + 1).toLowerCase();
      if (ext === 'tg') return 'tuxguitar';
      if (ext === 'ptb') return 'power-tab';
      const at = (offset: number, text: string): boolean =>
        bytes.length >= offset + text.length && [...text].every((c, i) => bytes[offset + i] === c.charCodeAt(0));
      if (at(0, 'PK\x03\x04')) return ext === 'mxl' ? 'musicxml' : 'guitar-pro';
      if (at(0, 'BCFZ') || at(0, 'BCFS') || at(1, 'FICHIER GUITAR PRO')) return 'guitar-pro';
      const bom = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf ? 3 : 0;
      if (at(bom, '<') || at(0, '\xff\xfe<') || at(0, '\xfe\xff\x00<')) return 'musicxml';
      return 'unknown';
    }
    ```
  Run the check once, then stop. Do not commit.
- done when: in `src/calliope-gui`, `npx vitest run src/ui/lib/tab-format.test.ts` reports 22 passed and `npm run check` is clean; `git status --short` shows only the two new files.
- routine: yes (test and reference were run while planning)

### Task 4: `tab-paging`
- files: new `src/calliope-gui/src/ui/lib/tab-paging.ts`, new `src/calliope-gui/src/ui/lib/tab-paging.test.ts`
- does: write the test file exactly as given; write the six functions as their comments in the reference solution describe them.
  - **Signatures:** `stepZoom(zoom, dir)`, `rowsThatFit(heights, top, space)`, `lastTop(heights, space)`, `moveTop(heights, top, rows, space)`, `pageDown(heights, top, space)`, `pageUp(heights, top, space)`, and the constants `MIN_ZOOM = 50`,
    `MAX_ZOOM = 200`, `ZOOM_STEP = 10`. A row that fills the space exactly fits; one pixel more does not.
  - **Test:**

    ```ts
    import { describe, expect, it } from 'vitest';
    import { lastTop, moveTop, pageDown, pageUp, rowsThatFit, stepZoom } from './tab-paging';

    const rows = [100, 120, 100, 150, 100];

    describe('stepZoom', () => {
      it.each([
        [100, 1, 110],
        [100, -1, 90],
        [190, 1, 200],
        [200, 1, 200],
        [60, -1, 50],
        [50, -1, 50],
      ] as const)('%i by %i is %i', (zoom, dir, want) => expect(stepZoom(zoom, dir)).toBe(want));
    });

    describe('rowsThatFit', () => {
      it.each([
        [0, 320, 3],
        [0, 319, 2],
        [0, 321, 3],
        [0, 100, 1],
        [0, 99, 0],
        [0, 0, 0],
        [3, 1000, 2],
        [4, 100, 1],
        [5, 1000, 0],
      ])('from row %i in %i px: %i', (top, space, want) => expect(rowsThatFit(rows, top, space)).toBe(want));
      it('has no rows in an empty tab', () => expect(rowsThatFit([], 0, 500)).toBe(0));
    });

    describe('lastTop', () => {
      it.each([
        [570, 0],
        [569, 1],
        [350, 2],
        [349, 3],
        [250, 3],
        [249, 4],
        [100, 4],
        [99, 4],
        [0, 4],
      ])('in %i px: %i', (space, want) => expect(lastTop(rows, space)).toBe(want));
      it('is 0 for an empty tab', () => expect(lastTop([], 500)).toBe(0));
    });

    describe('moving', () => {
      it('moves by rows and stops at both ends', () => {
        expect(moveTop(rows, 0, 1, 250)).toBe(1);
        expect(moveTop(rows, 2, 1, 250)).toBe(3);
        expect(moveTop(rows, 3, 1, 250)).toBe(3);
        expect(moveTop(rows, 1, -1, 250)).toBe(0);
        expect(moveTop(rows, 0, -1, 250)).toBe(0);
        expect(moveTop([], 0, 1, 250)).toBe(0);
      });
      it('pages without skipping or repeating a row', () => {
        expect(pageDown(rows, 0, 250)).toBe(2);
        expect(pageDown(rows, 2, 250)).toBe(3);
        expect(pageDown(rows, 3, 250)).toBe(3);
        expect(pageUp(rows, 3, 250)).toBe(1);
        expect(pageUp(rows, 1, 250)).toBe(0);
        expect(pageUp(rows, 0, 250)).toBe(0);
      });
      it('still moves when a row is higher than the space', () => {
        expect(pageDown(rows, 0, 50)).toBe(1);
        expect(pageUp(rows, 4, 50)).toBe(3);
        expect(pageDown([], 0, 50)).toBe(0);
        expect(pageUp([], 0, 50)).toBe(0);
      });
    });
    ```
  - **Reference solution** (use it if your own does not pass at the first run):

    ```ts
    /** Paging of a tab made of whole rows with different heights. `top` is the index of the first row shown. */

    export const MIN_ZOOM = 50;
    export const MAX_ZOOM = 200;
    export const ZOOM_STEP = 10;

    /** The next zoom in percent, one step down (-1) or up (+1), within the limits. */
    export function stepZoom(zoom: number, dir: -1 | 1): number {
      return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom + dir * ZOOM_STEP));
    }

    /** How many whole rows fit in `space`, counted from row `top`. 0 when not even that one fits. */
    export function rowsThatFit(heights: number[], top: number, space: number): number {
      let used = 0;
      let count = 0;
      for (let i = top; i < heights.length; i++) {
        used += heights[i];
        if (used > space) break;
        count++;
      }
      return count;
    }

    /** The largest `top` worth showing: from there on all rows to the end fit. The last row when even that does not fit. */
    export function lastTop(heights: number[], space: number): number {
      let used = 0;
      let top = heights.length;
      while (top > 0 && used + heights[top - 1] <= space) {
        top--;
        used += heights[top];
      }
      return Math.max(0, Math.min(top, heights.length - 1));
    }

    /** `top` moved by `rows`, kept between the first row and `lastTop`. */
    export function moveTop(heights: number[], top: number, rows: number, space: number): number {
      return Math.max(0, Math.min(top + rows, lastTop(heights, space)));
    }

    /** One page down: the first row that is not shown becomes the top one. Always moves at least one row. */
    export function pageDown(heights: number[], top: number, space: number): number {
      return moveTop(heights, top, Math.max(1, rowsThatFit(heights, top, space)), space);
    }

    /** One page up: as many rows as fit above the present top row. Always moves at least one row. */
    export function pageUp(heights: number[], top: number, space: number): number {
      let used = 0;
      let next = top;
      while (next > 0 && used + heights[next - 1] <= space) {
        next--;
        used += heights[next];
      }
      return Math.max(0, Math.min(next, top - 1));
    }
    ```
  Run the check once, then stop. Do not commit.
- done when: in `src/calliope-gui`, `npx vitest run src/ui/lib/tab-paging.test.ts` reports 29 passed and `npm run check` is clean; `git status --short` shows only the two new files.
- routine: yes (test and reference were run while planning)

### Task 5: `tablature.json` and the commands
- files: new `tablature_state.rs`, `tablature_ipc.rs`; `lib.rs`, `gui.rs`, `ipc.rs`, `build.rs`, `capabilities/main.json`, `fsutil.rs`, `repository.rs`, `repository_tests.rs`, `ui/lib/ipc.ts`; new `tests/acceptance_tablatures.rs`
- does: 2.5 (Rust part) and 2.6, with bodies `do_*` that take `&RepoState` like the other commands. `ipc.ts`: the types and `readTablature(id, name): Promise<ArrayBuffer>`, `getTablatureView`, `setTablatureView`, `addTablature`, `setPlayerHidden`, and
  `player_hidden?` in `Settings`.
- done when: `cargo test -p calliope-gui --lib tablature`, `--lib repository`, `--lib fsutil`, `--test acceptance_tablatures` and `--test frontend` pass, covering:
  - **read:** the exact bytes; a name not in the list, `../track.json`, `player.json`, a link, a folder and a missing file are refused; a file of exactly 8 MiB is read, one byte more is refused;
  - **state:** round trip; no file, broken JSON, wrong types, zoom 49 / 50 / 200 / 201; unknown keys kept at both levels; schema 2 not overwritten; stale `active`; entries of removed files dropped; `player.json` and `track.json` unchanged byte for byte;
  - **add:** first and second file, cancel, an existing name in another case, `track.json` not writable (no copy left; skipped as root), unknown keys and `exports` kept; folder export copies `tablature.json`.
- routine: no

### Task 6: `tab-sheet` and `tab-svg`
- files: new `ui/lib/tab-sheet.ts`, `ui/lib/tab-svg.ts` and their tests
- does: 2.2 and 2.3. No Svelte, no IPC. Import only types statically from alphaTab, the code with `import()`.
- done when: `npx vitest run src/ui/lib/tab-sheet.test.ts src/ui/lib/tab-svg.test.ts` passes and `npm run check` is clean. The tests read the fixtures from disk and check:
  - `band.gp`: 40 bars, lanes Voice, Guitar one, Guitar two, Bass (no Drums), default lane "Guitar one"; `solo.gp`: one lane; `drums.gp`, `damaged.gp`, `song.tg`, empty and random bytes: the texts of 2.5;
  - layout at 911 and 376 px, zoom 50, 100 and 200: the rows cover bars 0 to 39 without a gap, every `barBox` ends within the width, also for rows never drawn;
  - a drawn row has no `style` attribute in the text given to the parser, `cssText` applied, the logo's row complete; hostile SVG text (`<script>`, `onload`, `<image href>`, ` style=` inside a text) comes out clean and with the text unchanged.
  After `npm run build`: `alphaTab` is a chunk of its own, and the notices file names `@coderline/alphatab` and contains its licence.
- routine: no

### Task 7: Header, messages and the hide states
- files: new `ui/lib/player-messages.svelte.ts`, `ui/components/player/PlayerHeader.svelte`, `ui/components/player/HideButtons.svelte`; `ui/lib/app-state.svelte.ts` (`playerHidden`), `ui/main.ts` (loads it), `PlayerPane.svelte`; tests: new
  `PlayerHeader.test.ts`, `ControlBar.test.ts`, `acceptance_player.test.ts`, `PlayerView.test.ts`, `App.test.ts`
- does: 2.7 without the tab itself (the box shows only the hide buttons for now) and 2.8. A failed `set_player_hidden` keeps the state for this run and logs an error.
- done when: `npx vitest run src/ui/components/player src/ui/acceptance_player.test.ts src/ui/views/PlayerView.test.ts src/ui/App.test.ts` passes. New cases: the three states and what is visible in each; the state is loaded and saved; all chips for a
  loop with every flag on and off; every message in every state, two at once, a loop refusal in the header only while Loops is hidden; an overwrite question still opens while Loops is hidden; hiding with an edited section name commits it.
  One look with `gui-shot` at 1280x800 in A, B and C: header heights 59, 59, 45 px, state A without a scrollbar.
- routine: no

### Task 8: The tablature box
- files: new `ui/lib/tab-state.svelte.ts`, `ui/components/player/TablatureBox.svelte`, `TabTopRow.svelte`, `TabRows.svelte`, tests `TablatureBox.test.ts`; `PlayerPane.svelte`
- does: 2.4, 2.5 (texts), 2.6 (frontend part), the top row of 2.7, the log lines. `tab-state` follows the selected track, not the Player's session, so a track without audio shows its tab too. Each load has a
  number; answers of an older one are dropped (fast switching between tracks and tabs). The parsed file is kept while its track and name stay the same, so lane, zoom and leaving the view do not parse again. No render while the view is not mounted.
- done when: `npx vitest run src/ui/components/player src/ui/views/PlayerView.test.ts` passes, with: Browse and Add (picked, cancelled, refused, disabled during a Library edit); add with no room hides the panels, with room does not; one file and several;
  the second dropdown with 1 and 4 lanes; lane, zoom and tab restored for each of two tracks; zoom limits; wheel and paging; the top bar kept through zoom and resize; each text of 2.5; a late answer dropped; writes joined within 500 ms and flushed on track change.
- routine: no

### Task 9: Keys
- files: new `ui/lib/player-keys.ts` + test, `ui/components/player/ShortcutsDialog.svelte`; `PlayerView.svelte`, `WaveformView.svelte` (Backspace), `PlayerPane.svelte` (focus after a click), `ui/lib/player-state.svelte.ts` (`stop`); `PlayerView.test.ts`, `acceptance_player.test.ts`, `WaveformView.test.ts`
- does: 2.9.
- done when: `npx vitest run src/ui/lib/player-keys.test.ts src/ui/views/PlayerView.test.ts src/ui/acceptance_player.test.ts src/ui/components/player` passes, with: every row of the spec's table from the page body, once with panels shown and once with Hide all; each owner of the
  table in 2.9 with one kept and one passed key; `[` with AltGr as Linux and as Windows report it; `?`, `+`, `=`, Caps Lock; Ctrl, Alt and Meta combinations do nothing; auto-repeat; Stop while playing, looping, counting in and paused sends pause before jump; no key acts under an open
  dialog; Space after a mouse click on a button plays, after Tab presses the button. The existing tests that say otherwise (Space in the tree and on the slider, Home / End on a button, Backspace on the waveform) are changed to 2.9 and named in the log.
- routine: no

### Task 10: On the real screen
- files: `tests/gui_player_e2e.rs`, `tests/common/mod.rs`
- does: one new test `player_tablature` on a temp copy of `library-player` (the tab fixtures are copied into a media folder of the test), and the existing tests adapted to the header messages. In one app run where possible:
  1. No tab: Browse with the scripted picker adds `band.gp`; `tab open` with lane 1, `player hidden=panels via=add`, `shown` at least 1.
  2. Add `solo.gp`, then `song.tg` and `damaged.gp`: texts in the box, the track plays.
  3. Zoom, lane, Page Down and wheel by their log lines; Hide all, then with the keys: Space, S, `.`, P, L, C, T, N, M, `[`, Backspace, H, `?`. `[` and `?` also with `setxkbmap de` on the test's private display only, restored afterwards.
  4. **Audio:** with the capture backend, a tone plays while the test opens a tab, zooms five times and changes the lane: no 10 ms window below half of the tone's level (the existing check of the speed tests).
  5. Restart: tab, lane, zoom and hide state are back.
  6. `player layout`: state A at 1280x800 with `overflow=0`, `hscroll=0` everywhere.
  Screenshots (`target/gui-shots/tab-*.png`), looked at by the agent: A, B, C, D at 1280x800 dark; B and C at 1024x640 and light; tree shown once. To check: numbers and rhythm marks readable, first bar number whole, no bar cut, the logo at the end of row 1.
- done when: `npm run test:gui -- player_` passes with no `csp-violation` line; the pictures were looked at and the measured heights replace the estimates in `docs/ui.md`.
- routine: no

### Task 11: Documentation
- files: `docs/ui.md`, `docs/architecture.md`, `src/calliope-gui/README.md`
- does: `ui.md`: the tab box, the three states with measured numbers, the header messages, the key table and who keeps which key; remove the placeholder and the "hiding is planned" remark, and "Backspace removes the change". README: showing a tab, supported formats, the keys.
  `architecture.md`: compare with what was built.
- done when: `grep -rn "will be shown here\|data-testid=\"placeholder\"" src/calliope-gui/src/ui/components/player docs` finds nothing; `cargo test -p calliope-gui --test frontend` passes.
- routine: no

## 4. Test strategy

- **Whole suite:** `npm test` in `src/calliope-gui/` (headless), once per task. GUI: `npm run test:gui` before the report.
- **Unit:** formats, paging, keys, messages (vitest); state file, commands and repository (cargo, temp folders).
- **Real alphaTab in vitest**, on our own small files: a new alphaTab version that changes a result is noticed. jsdom has no layout, so component tests give the box a size through a stubbed `ResizeObserver`.
- **CSP:** only the real webview proves it; every GUI test fails on a `csp-violation` line.
- **No hardware:** the capture backend stands in for the sound card, the scripted picker for the dialogs.

## 5. Deployment

Only calliope-gui on the laptop, built with `npm run build:app` after `npm ci` (new package). The server does not change.

## 6. Manual checks (owner)

1. Open "2 Minutes To Midnight" in the Player, press **Browse...** and pick its tab. The panels hide and the first guitar's tab appears, not the voice.
2. Press Play. While it plays, zoom, change the lane, press Page Down and `H`. The sound must not stutter.
3. Stand where you play. Is 100 % large enough to read? If not, tell us the zoom you use; it can become the default.
4. Hide all, then use only the keyboard: Space, `S`, `P`, `L`, `C`, `T`, `[`, `]`, Backspace. The line at the top shows each change. `?` lists the keys. Check `[`, `]` and `?` on your keyboard layout.
5. **Add tablature** with a second version of the same song. Switch between both, restart Calliope: the tab, lane and zoom are as you left them.
6. Add a `.tg` file: the box says what to do, and the track still plays.

## 7. Acceptance mapping

| Requirement | Tasks | Checked by |
|---|---|---|
| 1 Browse | 5, 8 | `acceptance_tablatures`, `TablatureBox.test`, `player_tablature` 1 |
| 2 Several tabs | 5, 8 | `TablatureBox.test`, `player_tablature` 2 |
| 3 Lanes | 6, 8 | `tab-sheet.test`, `TablatureBox.test` |
| 4 Tablature only, full space | 4, 6, 8 | `tab-paging.test`, `tab-sheet.test`, screenshots |
| 5 Zoom | 4, 8 | `tab-paging.test`, `TablatureBox.test` |
| 6 Moving by hand | 4, 8, 9 | `TablatureBox.test`, `player-keys.test`, `player_tablature` 3 |
| 7 Remembered per track | 5, 8 | `acceptance_tablatures`, `player_tablature` 5 |
| 8 Room | 2, 7 | `settings::`, `PlayerHeader.test`, `player_tablature` 3, 6 |
| 9 Files that cannot be shown | 3, 6, 8 | `tab-format.test`, `tab-sheet.test`, `player_tablature` 2 |
| 10 Playback not disturbed | 6, 8 | `player_tablature` 4, manual check 2 |
| 11 Shortcuts | 9 | `player-keys.test`, `PlayerView.test`, `player_tablature` 3 |
| 12 Messages | 7 | `PlayerHeader.test`, screenshots |

## 8. Risks

- **A file that makes alphaTab loop for ever** would freeze the window (the sound goes on). None of the damaged files did; size, format check and alphaTab's own limits make it unlikely. If it happens: parse in a worker with a time limit.
- **Focus rules** are the largest change to existing behaviour (2.9). They have a table and a test per row.
- **alphaTab updates** may change the SVG text that `tab-svg.ts` rewrites. The unit tests and the `csp-violation` check would show it.
- **One row only** at 1024x640 with Hide panels. Hide all gives three.

## 9. Open questions

None that block the work. Decisions the owner may overrule: drums are not offered as a lane (they cannot be drawn as tablature); adding a tab hides the panels when there is no room for it; Backspace no longer removes a tempo section (Delete does); Space plays
while the track list has the focus (Enter opens a row); the line that stays with Hide all has a second text line for the title and messages.
