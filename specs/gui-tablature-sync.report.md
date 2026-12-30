# Report: gui-tablature-sync

Status: **DONE** (the checks by hand below are left to the owner)

Branch `spec/gui-tablature-sync`, base `6a8bc6b` (it contains `spec/gui-tablatures`). Not pushed or merged.

## Acceptance criteria

RS = `tests/acceptance_tab_sync.rs`, GUI = `player_tab_sync` in `tests/gui_player_e2e.rs`, TB = `TablatureBox.test.ts`, TS = `tab-sync.svelte.test.ts`,
TF = `tab-follow.test.ts` (vitest files under `src/calliope-gui/src/ui/`), CR = tests of the crate `calliope-tabsync`.

| Requirement | Test | Result |
|---|---|---|
| 1 Button, progress, cancel, playback goes on | TB, RS, GUI (420 windows of 10 ms, no drop) | PASS |
| 2 No cursor before syncing | TB, GUI | PASS |
| 3 Cursor at every speed, in loops, after a jump | TF, TS, TB (25 to 200 %), GUI (100 and 50 %) | PASS |
| 4 Rows move ahead | TB, GUI | PASS |
| 5 Click a bar | TF, TB, GUI | PASS |
| 6 Correct by hand | RS, TS, TF, TB, GUI | PASS |
| 7 Red notes, count, a tab that does not fit | CR, `tab-sheet.test.ts`, TB, RS | PASS |
| 8 Repeats | `tab-events.test.ts`, TF, TB | PASS |
| 9 Saved per tab, asks about points | RS, TB, GUI (restart) | PASS |
| 10 90 % of the bars within 50 ms | none possible without bars measured by hand | **BY HAND** (check 5) |

## On the owner's eight songs (server, read only, nothing kept in the repository)

| | Result |
|---|---|
| Bars within 20 ms of the trial the owner listened to | 99.3 to 100 % per song |
| Right tabs accepted / wrong ones refused | 8 of 8 / 56 of 56 |
| Right chords shown red | 0.68 % of 36,200; worst lane 3.8 % |
| Right bars marked out of time | 0.17 % of 1,780 |
| Time per song | 2 to 4 s |
| Without stems | accepted, 92 to 99 % within 50 ms, "Only The Good Die Young" 66 % |

On the screen, with a generated song: cursor at most 27 ms from the sound at 100 and 50 %, after a jump and in a loop. The sound card's own
delay is not in these numbers: the server has none.

## Test runs

- Headless suite on the final code: 1259 frontend and 1794 Rust tests pass; fmt, svelte-check, build and clippy clean.
- Whole GUI suite, three binaries at a time: 91 of 91 on `569b8db`. After it one function changed (which pass Shift + click takes); then only
  `player_tab_sync` was run again.

## Tasks

Fifteen tasks and a follow-up (`specs/gui-tablature-sync.log.md`): Sonnet 5.6, and one (10, which bar is played) by the local qwen4, right the first
time in 80 s, equal to the reference on 400,000 random cases.

## Verification

- Tester, round 1: requirements 1 to 9 pass, 2 small defects. Round 2: one regression of the first fix round. All fixed.
- Reviewer, round 1: changes required (points set by hand could be lost after the stem files changed, 3 minor). Round 2: **APPROVED**. The last fix
  (`4f59051`, 13 lines) came after that review; its tests are the tester's own cases and fail without it.

## Deviations from the plan

- A point's neighbourhood is matched with jumps (plan 2.8 changed): without them one correct point spoiled tabs with an extra verse.
- "Add tablature" is a "+" below 56 rem of box width, so also at 1280x800; else the top row would wrap.
- Shift + wheel over the time moves 0.01 s, also in the Editor.

## Known limits

- **No red does not mean right.** About a third of wrong pitches are caught, and a riff matched one repeat off looks fine.
- Tabs with one guitar: about 72 % of the bars within 50 ms in the trial. The result says "check it by ear".
- "Only The Good Die Young", bars 158 to 168: two matches 0.7 s apart are nearly equal. The owner's file gets the right one.
- A tab with a missing verse: usually 2 to 10 bars beside the gap can be off without a mark.
- A short tab in another key can be refused. No real recording in another key was tried.
- Extracting stems makes a new track, without tabs and sync.
- The time box shows tenths, so steps of 0.01 s are not seen.
- "Points not kept" can go unseen when another tab is shown when the sync ends and a point is set there.
- The moving cursor took 26 points of one core with software rendering.
- `stretch::tests::tone_keeps_pitch` (older, not of this feature) fails now and then: 443.5 Hz with a limit of 443.

## Run it

`npm run build:app` in `src/calliope-gui` on the laptop, then start the app. No server and no deployment. The tests need Node 22.18.

## Checks by hand

- [ ] Open "2 Minutes to Midnight" with its tab and press **Sync tab** while it plays. No stutter? How long does it take?
- [ ] Watch the cursor against the drums at 100 %, 70 % and in a loop with count-in, with the output you practise on (Bluetooth too). Always early or
      late by the same amount: that is the sound card; note how much.
- [ ] Scroll away, press `F`; click a bar; click a bar inside a repeat.
- [ ] "Only The Good Die Young", bars 158 to 181: is any red wrong? Is there red elsewhere that sounds right?
- [ ] The 50 ms: pause at 10 bar lines of one song, set each exactly (wheel over the time, Shift for 0.01 s) and press `D`. The log (stderr) has
      `moved_ms` for each. `U` takes them back.
- [ ] A tab on the wrong song is refused and nothing changes.
- [ ] The tab of the solo alone, and one with one guitar: good enough to use?
- [ ] Red, blue and amber from where you play, in both themes. Is the cursor smooth, and is the fan quiet?

## For the owner's documents

- `specs/overview.md`: add a row for `gui-tablature-sync.md`, and tick it and `gui-tablatures.md` once checked.
- `docs/ui.md`, the owner's "Keyboard" part: `B` and `E` mark the loop (not a section), Left and Right go to the previous and next loop, `L` switches
  Loop On, `[` and `]` change the speed.
