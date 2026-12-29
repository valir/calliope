# Report: gui-tablatures

Status: **DONE** (the checks by hand below are left to the owner)

Branch `spec/gui-tablatures`, base `e2781f0`. Not pushed or merged.

## Acceptance criteria

Vitest files are under `src/calliope-gui/src/ui/`: AT = `acceptance_tablature.test.ts`, TB = `components/player/TablatureBox.test.ts`,
PH = `components/player/PlayerHeader.test.ts`, PV = `views/PlayerView.test.ts`. RS = `tests/acceptance_tablatures.rs`,
GUI = `player_tablature` and `player_tablature_formats` in `tests/gui_player_e2e.rs`.

| Requirement | Test | Result |
|---|---|---|
| 1 Browse | TB, RS, GUI | PASS |
| 2 Several tabs, Add tablature | TB, AT, RS | PASS |
| 3 Lanes | `lib/tab-sheet.test.ts`, TB, AT | PASS |
| 4 Tablature only, the full space | `lib/tab-sheet.test.ts`, AT | PASS |
| 5 Zoom | TB, `lib/tab-paging.test.ts` | PASS |
| 6 Wheel, Page Up / Down | TB, GUI | PASS |
| 7 Remembered per track | TB, RS, GUI (restart) | PASS |
| 8 Room for the tab, hiding | PH, GUI | PASS |
| 9 Files that cannot be shown | TB, AT | PASS |
| 10 Playback not disturbed | GUI: 415 windows of 10 ms while opening, zooming and changing lane; no drop | PASS |
| 11 Shortcuts | `lib/player-keys.test.ts`, PV | PASS |
| 12 Messages | PH, GUI | PASS |

**Formats:** `.gp`, `.gp3`, `.gp4`, `.gp5`, `.gpx`, `.musicxml`, `.xml` and `.mxl` open. Only `.gp` was tried with real files (the owner's
18). The others were made for the tests, the Guitar Pro ones after alphaTab's own readers, so files written by the real programs are
still to be tried. `.tg` and `.ptb` cannot be shown.

## Rows at 100 % (test tab)

| State | 1280x800, tree folded / shown | 1024x640, tree folded / shown |
|---|---|---|
| Panels shown | 0 / 0 | 0 / 0 |
| Hide panels | 2 / 2 | 1 / 1 |
| Hide all | 4 / 4 | 3 / 2 |

## Test runs

- Headless suite on the final code: 1131 frontend and 1691 Rust tests pass; fmt, svelte-check, build and clippy clean.
- Whole GUI suite on the final code, three binaries at a time: 90 of 90 on `db26435`.

## Tasks

Eleven tasks, one commit each (`specs/gui-tablatures.log.md`): 8 by Sonnet 5.6, 3 by the local qwen4 (2 hidden panels, 3 file types,
4 paging), all three right the first time, each in under a minute. Its paging equals the reference on 600,000 random cases.

## Review

APPROVED, five minor findings, all fixed: zip files with more than 64 entries are refused; a lane that cannot be drawn no longer
hides the dropdowns; the wheel scrolls the pane when the whole tab is visible; choices are saved after 50 ms instead of 500 ms; an
old "Add" error goes away at the next choice.

## Known limits

- After a click in the track tree, on the position slider or on the waveform, these keep the arrows, Home and End (tree and slider also
  Page Up / Down), as in the approved plan 2.9. A click elsewhere, or on a button, gives them back to the Player.
- A crafted zip can still unpack to about 2 GiB (64 entries of 32 MiB).
- A choice made less than 50 ms before the window closes can be lost.
- A file name of about 250 bytes or more is refused with a raw system message; the Library did this before.
- While Loops is hidden, the progress and Cancel of a running Tascam export are not visible.
- The tab does not follow the music: `gui-tablature-sync.md`.

## Follow-ups outside this feature

- The Editor still has a "Tablature" tab that announces `gui-tablatures` (`ui/lib/views.ts`): remove it or give it a purpose.
- `docs/ui.md`, the owner's sections: "Keyboard" describes Left / Right, `L`, `b`, `e` for sections (the app uses them for loops);
  "Layout and navigation" says the transport is always visible (Hide all hides it).
- `scripts/test-gui.sh` starts nine apps at once, which gives false timeouts here; three at a time pass. A cargo build beside it
  replaces the app under test: a target folder of its own would prevent that.
- `stretch::tests::tone_keeps_pitch` fails about 1 time in 85 (older than this feature).
- `npm audit` reports `vite`, `undici` and `parse5` (development tools).

## To try it

`npm run build:app` in `src/calliope-gui`, then start the app as usual.

- [ ] Open "2 Minutes To Midnight" in the Player, press **Browse...** and pick its tab: the panels hide and the first guitar appears.
- [ ] While it plays: zoom, change the lane, press Page Down and `H`. The sound must not stutter.
- [ ] From where you play: is 100 % large enough to read? If not, note the zoom you use; it can become the default.
- [ ] Hide all, then only the keyboard: Space, `S`, `P`, `L`, `C`, `T`, `[`, `]`, Backspace, `?`.
- [ ] **Add tablature** with a second version of a song, switch, restart: tab, lane and zoom are as you left them.
- [ ] A `.gp5` or `.gpx` from the internet, if you have one, best with accented text in it.
- [ ] A `.tg` file: the box says what to do, and the track still plays.

When it is right: tick `gui-tablatures.md` in `specs/overview.md` and add a row for `gui-tablature-sync.md`.
