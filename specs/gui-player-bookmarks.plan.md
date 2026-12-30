# Plan: Bookmarks in the Player

Spec: `specs/gui-player-bookmarks.md`. Architecture: `docs/architecture.md`. Paths are relative to
`src/calliope-gui/` unless they start with `docs/` or `specs/`.

**Open questions: none.** What the team chose where the spec is silent is in §2.9; the owner can overrule any of it.

## 1. Summary

Ten bookmarks per track, saved in `player.json`. `Ctrl`+digit sets or moves one to what is heard, the digit jumps
there, `Ctrl`+`Shift`+digit deletes it. They show as numbered violet triangles at the top of the Player's waveform
(click, drag, right button) and as violet number boxes over their bars on the synced tab.

## 2. Design

### 2.1 Storage: a new key in `player.json`, the schema stays 7

```json
"bookmarks": [{"n": 3, "ms": 61500.0}, {"n": 0, "ms": 92000.0}]
```

- `n` is the key's digit, 0 to 9. `ms` is a time in the recording. The key is left out when there are none, so files
  without bookmarks stay byte for byte as they were.
- **No schema bump.** Builds from before this feature keep unknown top-level keys (`PlayerState.extra`) and write them back:
  they show no bookmarks and lose none, also when they change the tempo, because a time needs no conversion. A bump
  would make every touched file read-only for them.
- **Reading is lenient**, as for loops: an entry counts when it is an object, `n` is an integer 0 to 9 and `ms` is a finite number
  from 0 to `MAX_SEGMENT_MS`; others are dropped without a message; of two with the same `n` the first counts. Unknown keys of an
  entry are kept (`extra`, as in `LoopRec`). `bookmarks` that is not a list counts as none.
- **Writes** go through the session: `mark_dirty`, 500 ms debounce, at once on close, track change and exit.
- **The Editor's writes lose nothing.** `FileTempoStore::replace` loads the whole state, changes the tempo and saves the whole
  state; `PlayerTempoStore` flushes and closes an open session first. `finish_open` reads the file again when it changed
  while opening. Tests prove it; no code is needed there.
- A file of a newer schema stays read-only: bookmarks can be used until the track is closed and are not saved. The
  existing note in the header says so already.

### 2.2 A time is stored, the beat is worked out

**What is stored** is the time of the beat the bookmark was put on (without a tempo: the exact time).
**What is shown and jumped to** (its *place*) is worked out from it each time:

```
place(ms) = none                                            when ms >= end of the loaded recording
          = nearest_beat_ms(max(ms, play_start_ms), end)    with a tempo
          = ms                                              without a tempo
```

- **Why a time and not a tick:** the bookmark means a moment of the music. A corrected BPM at the start shifts every later tick by
  seconds, but the riff stays where it is in the recording.
- **Why the beat is not written back when the map changes** (loops are re-snapped): moving a section is many small edits, and
  snapping again after each lets the bookmark creep. Worked out from the stored time, a wrong BPM that is corrected again
  brings each bookmark back exactly. `apply_tempo_change` and the Editor need no change.
- **Why the snapped and not the raw time is stored:** after doubling the BPM, a raw time 0.4 s behind its beat would snap to the new
  beat in between, and the bookmark would move although nothing was wrong with it.

| Case | Result |
|---|---|
| several tempo sections | the metronome's beats (`TempoMap::nearest_beat_ms`), also in the stretched beat before a change |
| set first beat (`found_ms`) | nothing lies before it: an earlier time counts as the first beat, where a jump would land too |
| first beat not set, music before it | the grid reaches back to 0, as for a waveform click |
| tie | the earlier beat, as everywhere |
| tempo typed later | bookmarks go to its beats; with the tempo removed they are at the stored time again |
| set or dropped at the end | with a tempo the last beat; without one 1 ms before the end, so that a jump does not end the playback |
| shorter recording (another source or a new backing) | a bookmark after the end is kept in the file but not drawn; its key says why; with a longer source it is back |

### 2.3 Rust

`src/player_state.rs`:

```rust
pub(crate) struct Bookmark { pub n: u8, pub ms: f64, #[serde(flatten)] pub extra: Map<String, Value> }
// PlayerState: #[serde(default, skip_serializing_if = "Vec::is_empty")] pub bookmarks: Vec<Bookmark>   (sorted by n)
pub fn bookmark_place(&self, ms: f64, end_ms: f64) -> Option<f64>          // the rule above
pub fn set_bookmark(&mut self, n: u8, ms: f64, end_ms: f64) -> Result<bool, String>   // false = nothing changed
pub fn delete_bookmark(&mut self, n: u8) -> bool                           // false = there was none
```

`set_bookmark` refuses `n > 9` ("There are ten bookmarks, 0 to 9") and a non-finite `ms` ("bad position"), clamps `ms` to
`0 ..= max(0, end_ms - 1)` and stores `bookmark_place` of that. When the bookmark's present place is less than 1 ms from
the new one, nothing changes (a jump lands on a whole frame, so equality would be too strict). `extra` stays when it moves.
`"bookmarks"` joins the keys that `from_value` takes out of `extra`.

`src/player.rs`:

```rust
pub enum BookmarkEdit { Set { n: u8, ms: Option<f64> }, Delete { n: u8 } }
pub struct PlayerBookmark { pub n: u8, pub ms: Option<f64> }     // PlayerSnapshot.bookmarks: the place, None = after the end
pub fn bookmark(&mut self, id: &str, edit: BookmarkEdit, now: Instant) -> Result<PlayerSnapshot, String>
```

- `Set { ms: None }` (the key) takes `s.ms_f_of(s.heard_frame(s.pos()))`, the same value as `heard_ms`, read when the command
  arrives. So the 100 ms between two transports do not count, and paused, counting in or just after a jump it is the position.
- `Set { ms: Some }` is a drop with the mouse.
- **It sends no `Cmd`, calls neither `sync_loop` nor `sync_grid` and does not `publish`:** the engine never learns of it
  (requirement 8). `mark_dirty` only when something changed.
- Log: `calliope: player bookmark set id=.. n=3 ms=61500.000 from=61432.120 changed=true`, `... delete id=.. n=3 changed=true`.

`src/player_ipc.rs`: command `player_bookmark(id, action) -> PlayerSnapshot`, `action` tagged like the others:
`{kind: "set", n, ms: number|null}` or `{kind: "delete", n}`. Registered in `build.rs`, `src/gui.rs` and `capabilities/main.json`
(`allow-player-bookmark`).

**There is no jump command.** A jump is the existing `player_jump(id, place, false)`, the call a click on a synced bar makes. So the
rules are the same by construction: playing stays playing and paused stays paused, a loop that is on, a running count-in and
a training run behave as for that click, and `Cmd::Jump` has no silence.

### 2.4 Keys

`src/ui/lib/player-keys.ts`: `KeyLike` gets `code?: string`; new function

```ts
export type BookmarkKey = { n: number; act: 'jump' | 'set' | 'delete' };
export function bookmarkKey(e: KeyLike, owner: Owner): BookmarkKey | null;
```

Matched by position (`e.code`, `Digit0` to `Digit9`), the only thing that stays the same with Shift and in every layout. Rules in order:

1. `owner` is `text`, or Alt, AltGr or Meta is held: `null`. So `Alt`+digit keeps opening views, and text fields, dialogs, popovers
   and open lists keep their digits. Every other owner (button, radio, closed dropdown, slider, waveform, tree) passes digits on.
2. `e.code` is not `Digit0` to `Digit9`: `null`. **The numeric keypad is left out:** with Shift it sends Home, End, arrows, so
   delete could not work there, and without Num Lock its keys already mean Home, End and Page Up / Down here.
3. Ctrl+Shift: `delete`. Ctrl: `set`.
4. No Ctrl: `null` when `playerKey(e, owner)` knows the character, so that no present key is lost (`-` is on the 6 key of a French
   keyboard, `=` on Shift+0 of a German one).
5. No Ctrl, Shift held: `jump` only when `e.key` is itself a digit (French layouts write digits with Shift). On a US keyboard
   `Shift`+3 stays without meaning.
6. Otherwise `jump`.

On a French keyboard digits therefore work with and without Shift, except 6, which needs Shift.

`PlayerView.onplayerkey` (capture phase) asks `bookmarkKey` first. When it matches: `preventDefault`, `stopPropagation`,
nothing more on auto-repeat, the log line `player key=3` / `Ctrl+3` / `Ctrl+Shift+3`, then the action. WebKitGTK itself binds no
Ctrl+digit (zoom on Ctrl+0 belongs to browsers, and Tauri's zoom hotkeys are off); `preventDefault` covers the
rest and the GUI test checks Ctrl+0.

The `?` list gets a block of its own below the table, from `BOOKMARK_KEYS` in the same module.

### 2.5 Frontend state: `src/ui/lib/bookmarks.svelte.ts` (new)

`player-state.svelte.ts` gets `bookmarkCall(action)`, a `snapshotCall` around the new command; `pl.snap.bookmarks` comes from the
snapshot. The new module (it needs `tab-sync`, which imports `player-state`) has:

```ts
setBookmark(n, ms: number | null, via)   deleteBookmark(n, via)   jumpBookmark(n, via)   // via: 'key' | 'mouse'
bm.note: { trackId, text, error, always } | null
```

- **One queue** (a promise chain) for the three, so that `Ctrl`+3 directly followed by 3 finds the new bookmark. Each remembers
  `pl.trackId` at the key press and does nothing when another track is open when its turn comes.
- `jumpBookmark` looks the place up in `pl.snap.bookmarks` when its turn comes: none = nothing at all; `ms: null` = the note "after the
  end"; else `jumpToBar(ms, line)` and, when it was made and a synced tab is shown, `follow('bookmark')`, as `clickBar` does.
- **Feedback** in the header row, whose height is fixed (`player-messages.svelte.ts`), for 3 s:

  | When | Text | Shown |
  |---|---|---|
  | new | `Bookmark 3 set at 1:01.5.` | only while the waveform is hidden ("Hide all") |
  | moved | `Bookmark 3 moved to 1:01.5.` | same |
  | same place | `Bookmark 3 is already at 1:01.5.` | same |
  | deleted | `Bookmark 3 deleted.` | same |
  | jump past the end | `Bookmark 3 is after the end of this recording.` | always |
  | refusal by Rust | its text, as an error | always |

  Deleting a bookmark that is not there says and does nothing. With the waveform on the screen the triangle is the feedback. A
  note belongs to its track and goes with it.

### 2.6 On the waveform

`WaveformView.svelte` is shared with the Editor. It gets one optional prop, `overlay?: Snippet<[number]>` (argument: the canvas's
width in px), rendered between the canvas and the BPM box / readout. Only `PlayerPane` passes it, with the new
`BookmarkMarks.svelte`. Nothing of the canvas's drawing or hit-testing changes, and the Editor cannot show bookmarks.

- **DOM elements, not canvas drawing:** each triangle has its own pointer events and lies above section bars, loop edges and playhead.
  At the top 24 px the triangle wins, below it everything works as now. That matters because a bookmark on a section's first beat is common.
  The section labels are at the bottom, out of reach.
- **Shape:** a 24 x 24 px button (`tabindex="-1"`: the keyboard has its own keys) with an SVG triangle, `overflow: visible`, bold 13 px
  digit in its upper half. Its **tip is at the exact place** (`1 + xOf(...)`; the canvas has a 1 px border).
- **Close together:** neighbouring beats are often 2 to 3 px apart. The 24 px tops are spread so that they never overlap
  (`markSlots`), the tips stay: a pushed triangle leans. Tops in the order of the tips never cross. The hit area is the top, so each can be
  read and clicked, also ten on one spot.
- **Colour:** `--bookmark` violet, `#a78bfa` with a dark digit in the dark theme, `#7c3aed` with a white digit in the light one, and a 1 px
  outline in the background colour. Amber is sections and loops, foreground the playhead, blue the tab's cursor, red "does not fit".
- **Click** jumps. **Drag** starts after 4 px, with pointer capture: the tip follows by the pointer's *distance* (a leaning triangle
  does not leap), the dragged one is drawn upright on top and the others are laid out without it. A readout "Bookmark 3: 1:01.5" stands
  where the section drag has its own. The drop sends `set` with the time, Rust snaps it. Escape, a cancelled pointer or
  the bookmark's disappearance end the drag without a change. The `click` after a drag is swallowed.
- **Right button:** a small popover (existing component, `customAnchor` = the triangle) with one 2.75 rem high button "Delete bookmark 3".
  Escape or a click elsewhere closes it; while it is open it keeps the keys.

```
  1        3 4                            2             triangles, tips at the exact time
  V        V/                             V
 |  .:||:.  ||..::|||::..  .:||||:.  ..:||||:..  |
 |  ':||:'  ||''::|||::''  ':||||:'  '':||||:''  |
  120 BPM                  93 BPM                       labels stay at the bottom
```

### 2.7 On the synced tab

`TabMarks` gets `bookmarks(rows, layout, top, items, zoom, width)`: violet boxes with the number, in the layer **under** the row's picture
(as cursor and points), just above the top line of the staff, to the right of the bar's own number. Without a sync there are none.

```
 12 [3]            13                 14 [1][4]         [n] = bookmark, amber = bar number
 |--------------|------------------|----------------|
```

- **Measured** with the 18 trial tabs and our fixtures (50, 100, 200 %): above the staff there are at least 17 px at 100 % and 8.7 px at 50 %, and
  the bar number takes about 14 px x zoom to the right of the bar line. Box: a square of `clamp(round(16 x zoom), 12, 28)` px,
  `y = max(0, staff.y - size - 1)`. At 50 % it may lie a few px behind the top string, still under the picture.
- **Rows keep their height:** the layer is absolutely positioned and alphaTab's layout is not touched.
- **alphaTab's logo** is at the right end of the first row, at the height of these boxes (57 px wide from the edge at 100 %). Being under the
  picture already means that nothing covers it; boxes in row 0 also stay left of `width - 64 x zoom`, so none lies behind it.
- **Several in one bar** stand side by side in order of time; `markSlots` also keeps them apart from those of the next bar.
- **Which bar:** new pure function `bookmarkBar` in `tab-follow.ts`. The tempo grid and the synced bars differ by some
  ms, so a bookmark on beat 1 can lie just before its bar. Within the last eighth of a bar (half a beat in 4/4) it
  belongs to the next one. In a gap of the tab, before the first and after the last bar there is no number.
- **Repeats:** the number is over the drawn bar whichever pass it belongs to, and the jump goes to its own pass. The bar's tooltip says which:
  "Bookmark 3 (2nd time)."
- Clicks on the tab stay as they are: a click on the bar plays from the start of the bar, also on the number.

### 2.8 Playback, timing

Setting is one IPC call that reads the audio clock under the manager's lock, which the audio callback never takes. Expected
error of `Ctrl`+digit without a tempo: the call's own few ms; the GUI test measures it against the 50 ms of the spec.

### 2.9 Choices the owner may overrule

1. The digit row only, no numeric keypad (§2.4).
2. When the BPM or a section changes, bookmarks keep their moment in the recording and take the nearest new beat (§2.2).
3. Violet.
4. With the waveform visible no message on set and delete; hidden, a text for 3 s.
5. A click on the number on the tab still plays from the start of its bar, not from the bookmark.
6. In a repeat the number shows on the drawn bar for every pass; the tooltip tells which one.

## 3. Tasks

Every task: `cargo fmt --all`; only the tests touched while working, `npm test` once at the end. Do not commit.

### Task 1: bookmarks in the player state
- `files`: `src/player_state.rs`, `src/tempo_store.rs` (test only)
- `does`: §2.1 to §2.3, first block.
- `tests` (in the existing test modules): round trip incl. an unknown key in an entry; no `bookmarks` key when empty (the present round-trip
  test stays unchanged); bad entries (`n` 10, -1, 3.5, "3"; `ms` -1, 1e12, "x", missing; not an object; not a list) dropped without a note, double `n`: the first
  counts; `set_bookmark`: snaps with two sections, tie to the earlier beat, before a set first beat, before an unset one, exact without a tempo, at and past the end,
  same place gives `false`, `n` 10 and NaN refused; `bookmark_place`: 120 BPM to 60 and back gives the same places, after the end `None`, tempo removed gives the stored time;
  `tempo_store`: `replace` keeps `bookmarks` unchanged, `n` and `ms`.
- `done when`: `cargo test -p calliope-gui player_state` and `cargo test -p calliope-gui tempo_store` pass; clippy is clean.
- `routine: no` (data safety, long file)

### Task 2: session and command
- `files`: `src/player.rs`, `src/player_tests.rs`, `src/player_ipc.rs`, `src/player_ipc_tests.rs`, `build.rs`, `src/gui.rs`, `capabilities/main.json`
- `does`: §2.3, second and third block.
- `tests` (`player_tests.rs`): with the fake clock (`with_clock`, 80 ms) a set at 50 % and 100 % takes the heard time, not the position; just after a jump
  the target; paused the position; **the output of a manager with set, move and delete between the pulls equals sample for sample that of one
  without** (100 % and 50 %, loop on); `transport` unchanged; saved after 500 ms, and at once on `close`; an unchanged set writes nothing; `release` flushes them and the
  Editor's `replace` keeps them; reopen gives the same places; a read-only session writes nothing; a shorter source gives `ms: None` and the longer one brings it back.
  `player_ipc_tests.rs`: the two actions deserialize, `n` 10 and an unknown kind are refused.
- `done when`: `cargo test -p calliope-gui player` passes, and so does the existing test that compares commands, `build.rs` and capabilities.
- `routine: no`

### Task 3: `markSlots`
- `files`: `src/ui/lib/waveform-geometry.ts`, `src/ui/lib/waveform-geometry.test.ts`
- `does`: append
  `export function markSlots(xs: number[], size: number, width: number): number[]`, the left edges, in the order of `xs`, of boxes `size` wide centred on
  `xs` that do not overlap. Steps: (1) indexes sorted by `xs`, equal ones by index; (2) in that order `left = min(max(x - size / 2, 0), width - size)`, then
  `left = max(left, left of the one before + size)`; (3) from the last to the first `left = min(left, left of the one after - size)`, for the last one
  `min(left, width - size)`. No rounding. Do not change other functions.
- `tests`: a `describe('markSlots')` with size 24, width 1000 and exactly these: `[]` → `[]`; `[100]` → `[88]`; `[100, 200]` → `[88, 188]`; `[100, 103]` → `[88, 112]`;
  `[103, 100]` → `[112, 88]`; `[100, 100]` → `[88, 112]`; `[2]` → `[0]`; `[0, 0, 0]` → `[0, 24, 48]`; `[999]` → `[976]`; `[995, 999]` → `[952, 976]`; the input array is not changed.
- `done when`: `npx vitest run src/ui/lib/waveform-geometry.test.ts` and `npm run check` pass.
- `routine: yes`

### Task 4: `bookmarkBar`
- `files`: `src/ui/lib/tab-follow.ts`, `src/ui/lib/tab-follow.test.ts`
- `does`: append `export function bookmarkBar(bars: (number | null)[], end: number, holes: Record<number, number>, ms: number): number`, the index of the
  played bar a bookmark at `ms` belongs to, -1 for none. Steps: (1) `next` = the first index whose start is not null and greater than `ms`, else -1;
  (2) `place = placeAt(bars, end, holes, ms)`; (3) `length` = with a place: `stop - start` of that bar, where `stop` is `holes[place.bar]`, else the start of `next`, else `end`;
  without a place: `usualLength(bars)`; (4) if `next >= 0` and `bars[next] - ms <= length / 8`, return `next`; (5) no place: -1;
  (6) `holes[place.bar] !== undefined && ms >= holes[place.bar]`: -1; (7) `place.bar`.
- `tests`: a `describe('bookmarkBar')`. With `[1000, 3000, 5000, 7000]`, end 9000, holes `{}`: 1000 → 0, 2500 → 0, 2749 → 0, 2750 → 1, 2999 → 1, 3000 → 1, 8999 → 3, 9000 → -1,
  750 → 0, 749 → -1. With `[1000, 3000, null, 7000]`, end 9000, holes `{1: 5000}`: 4999 → 1, 5000 → -1, 6700 → -1, 6750 → 3, 7000 → 3. With `[1000, null, 5000]`, end 7000, `{}`:
  4499 → 0, 4500 → 2. `[]` and `[null, null]` with end 10, ms 5 → -1.
- `done when`: `npx vitest run src/ui/lib/tab-follow.test.ts` and `npm run check` pass.
- `routine: yes`

### Task 5: `bookmarkKey` and the `?` list
- `files`: `src/ui/lib/player-keys.ts`, `src/ui/lib/player-keys.test.ts`, `src/ui/components/player/ShortcutsDialog.svelte`
- `does`: the function of §2.4 with its six rules in that order; `code?: string` in `KeyLike`; AltGr is read as in `playerKey` (`getModifierState`).
  `PLAYER_KEYS` and `playerKey` do not change. Also
  `export const BOOKMARK_KEYS = [{ keys: '1 to 9, 0', text: 'Go to the bookmark' }, { keys: 'Ctrl + digit', text: 'Set or move the bookmark here' }, { keys: 'Ctrl + Shift + digit', text: 'Delete the bookmark' }] as const;`.
  In the dialog, below the `<dl>`, a second `<dl class="grid gap-y-1 text-sm" data-testid="bookmark-keys">` with one row per entry, built like the rows above but with `w-44` instead of `w-24`.
- `tests` (owner `page` unless named; `key`, `code`, modifiers → result): `3 Digit3` → jump 3; `0 Digit0` → jump 0; `3 Digit3 ctrl` → set 3; `# Digit3 ctrl shift` → delete 3;
  `" Digit3` → jump 3; `" Digit3 ctrl` → set 3; `3 Digit3 shift` → jump 3; `# Digit3 shift` → null; `- Digit6` → null; `6 Digit6 shift` → jump 6; `= Digit0 shift` → null;
  `3 Digit3 alt`, `meta`, `ctrl alt`, `altGraph` → null each; `3 Numpad3`, `End Numpad1`, `F3 F3`, `3` without a code → null; owner `text` with none, ctrl, ctrl shift → null;
  owners `button radio dropdown slider waveform tree` with `3 Digit3` → jump 3.
- `done when`: `npx vitest run src/ui/lib/player-keys.test.ts` and `npm run check` pass; the present tests are unchanged.
- `routine: yes`

### Task 6: state, keys and messages in the frontend (after 2 and 5)
- `files`: `src/ui/lib/ipc.ts`, `src/ui/lib/player-state.svelte.ts`, `src/ui/lib/bookmarks.svelte.ts` (new), `src/ui/lib/player-messages.svelte.ts`, `src/ui/views/PlayerView.svelte`;
  tests `ipc-player.test.ts`, `bookmarks.svelte.test.ts` (new), `PlayerView.test.ts`, `PlayerHeader.test.ts`; `bookmarks: []` in the snapshot fixtures of the other test files (`npm run check` names them)
- `does`: `PlayerSnapshot.bookmarks: { n: number; ms: number | null }[]`, `playerBookmark(id, action)`, `bookmarkCall`; §2.4 last part; §2.5. `resetPlayer` clears the note and the queue.
- `tests`: the command's arguments; `Ctrl`+3 and 3 at once: the jump waits and goes to the new place; a track change while waiting sends nothing; a digit without a bookmark sends nothing; `ms: null` only tells; a jump calls
  `player_jump` with `beat: false`, neither play nor pause, and follows a synced tab again; every text of §2.5, its 3 s, hidden and not hidden; in the view: with the focus on tree, waveform, button, closed dropdown and slider the keys act, in the search box,
  a dialog and an open list they do not and are not prevented; `Alt`+3 is left alone; auto-repeat acts once.
- `done when`: those test files and `npm run check` pass.
- `routine: no`

### Task 7: triangles on the waveform (after 3 and 6)
- `files`: `src/ui/components/player/BookmarkMarks.svelte` (new), `src/ui/components/player/WaveformView.svelte`, `src/ui/components/player/PlayerPane.svelte`, `src/ui/app.css` (`--bookmark`, `--bookmark-foreground` for both themes),
  `src/ui/components/player/BookmarkMarks.test.ts` (new), `WaveformView.test.ts`
- `does`: §2.6. Style only through classes and Svelte's `style:` (the CSP allows no `style` attributes in markup). For the GUI tests log `player bookmarks marks=<n>:<x of the middle of the top in window px>,... y=<..>` when the marks or the width change (as `player layout` does for buttons).
- `tests`: tips at `1 + xOf`, tops from `markSlots`, equal places in the order 1 to 9, 0; none for `ms: null`, width 0 or duration 0; a click jumps once; 3 px is a click, 5 px a drag; the drop sends the time by distance, clamped to the track, and no jump;
  Escape, `pointercancel` and a deleted bookmark end the drag without a call; the right button opens the popover, its button deletes, Escape closes; a pointer down on a triangle over a section bar starts no section drag, below it does; without `overlay` (Editor) the component's markup is as before.
- `done when`: the two test files, the Editor's component tests and `npm run check` pass.
- `routine: no`

### Task 8: numbers on the synced tab (after 3, 4 and 6)
- `files`: `src/ui/lib/tab-marks.ts`, `src/ui/components/player/TabRows.svelte`, `src/ui/app.css`, `src/ui/components/player/TablatureBox.test.ts`
- `does`: §2.7. `update(true)` places them; an effect on a text key of the bookmarks (`n:ms,...`) asks for it, so that snapshots with the same bookmarks redraw nothing. `barName`'s ordinal in `SyncButton.svelte` moves to `tab-follow.ts` for both.
- `tests` (real alphaTab, `sync.gp`): the box is in `.tab-under` before the `svg`; over the right bar for a place 20 ms before its bar line; both passes of a repeat give the same drawn bar and the tooltip names the pass; two in one bar do not overlap; in row 0 none reaches
  past `width - 64 x zoom`; row heights, `tab view` line and number of shown rows are the same with and without bookmarks; right after zoom, paging, another lane, delete; none without a sync.
- `done when`: `npx vitest run src/ui/components/player/TablatureBox.test.ts` and `npm run check` pass.
- `routine: no`

### Task 9: the whole thing in the real app (after 7 and 8)
- `files`: `tests/gui_player_e2e.rs` (new test `player_bookmarks`, `#[ignore]` like the others)
- `does`: with `sync_dirs` and the capture backend, on the private display:
  1. playing, `ctrl+3`; later `3`: `position_ms` is the beat nearest to the capture's place at the key press; same track without a tempo: within 50 ms;
  2. `ctrl+3` elsewhere moves, `ctrl+shift+3` removes it from the log line of the marks and from `player.json`;
  3. close and start again: same places; `player.json` without `bookmarks` opens without a note;
  4. mouse: click, drag, right button and Delete, two bookmarks one beat apart clicked one by one;
  5. `ctrl+0` and `0`: the `player layout` line (width, box) stays the same, so nothing zoomed;
  6. `keyboard_layout("fr")`: `ctrl+3`, `3`, `ctrl+shift+3` by key code (`xdotool key 12`);
  7. while playing, 20 sets, moves and deletes: `assert_no_gap` on the capture;
  8. pictures `target/gui-shots/bookmarks-*.png`, looked at by the implementer: dark and light; marks alone, 2 and 3 on neighbouring beats, ten on one spot, on a section start and on loop edges; the drag with its readout; the popover; the tab with everything hidden at 50, 100 and 200 %, a bar with two numbers, the first row with the logo; the `?` list at 1024x640.
- `done when`: `npm run test:gui -- -- player_bookmarks` passes, then `npm run test:gui` as a whole; the pictures show readable numbers, a complete logo and no clipped mark.
- `routine: no` (needs eyes)

### Task 10: `docs/ui.md`
- `files`: `docs/ui.md`
- `does`: (a) in the gui-tablatures "Player keys" table, after the row of `F`, three rows: `| 1 ... 9, 0 | go to the bookmark |`, `| Ctrl + digit | set or move the bookmark to what is heard |`, `| Ctrl + Shift + digit | delete the bookmark |`;
  (b) the sentence "Nothing acts with Ctrl, Alt or Meta." becomes "Apart from the bookmarks nothing acts with Ctrl, Alt or Meta.";
  (c) at the end of the file exactly this:

  ```markdown
  - (gui-player-bookmarks) **Bookmarks**, ten per track. Digits are matched by the key's position, so they work in every layout; the numeric
    keypad has none. On a French keyboard 6 needs Shift, because `-` zooms the tab. On the waveform: violet triangles (`#a78bfa` dark,
    `#7c3aed` light) at the top, 24 px, the tip at the exact place; close ones lean so that every number can be read and clicked. Click
    jumps, drag moves, the right button offers "Delete bookmark N". The triangle wins over a section bar under it; below it the bar can be
    dragged as before. On the synced tab: the number in a violet box above the bar, under the drawing. With everything hidden the header
    row says for 3 s what was set, moved or deleted. A bookmark is a moment of the recording and goes to the nearest beat; when the tempo
    is changed it takes the nearest new beat.
  ```
- `done when`: `git diff --stat` shows only `docs/ui.md`; `grep -c 'gui-player-bookmarks' docs/ui.md` prints 1.
- `routine: yes`

## 4. Test strategy

- **Unit (Rust):** file format, snapping, places after tempo changes, heard time with a fake clock, output identical sample for sample.
- **Unit (vitest):** keys, slots, bar of a bookmark, queue and texts, triangles and tab numbers in jsdom, the tab with the real alphaTab and our own `sync.gp`.
- **End to end:** `player_bookmarks` in the real app. Sound goes to the capture file, never to a device; the synced tab and its recording are generated. The owner's tracks and tabs are not used.
- **Whole suite,** in `src/calliope-gui/`: `npm test`, then `npm run test:gui`.

## 5. Deployment

Only the laptop's app: `npm run build:app`. Nothing on the server changes, there is no new dependency and nothing to migrate.

## 6. Manual checks (owner)

1. Play a track with a tempo, press `Ctrl`+1 on a strong beat, go elsewhere, press 1: it goes on from that beat, without a pause.
2. The same in a track without a tempo, on a clear hit: 1 starts at the hit. If it is always early or late by the same amount, tell us: the sound card's time stamps are unproven.
3. Hide all (`H`), synced tab, your 200 %: set, move and delete by keys. Can you read the numbers over the bars and the text in the header from where you play?
4. Set two on neighbouring beats: can both be read and clicked?
5. Correct the BPM of a section with bookmarks: they are still at the right places in the music.
6. Close Calliope, start it again: the bookmarks are there.

## 7. Acceptance mapping

| Criterion / requirement | Tasks | Tests |
|---|---|---|
| `Ctrl`+3, later 3: nearest beat; without a tempo within 50 ms | 1, 2, 6 | `player_state`, `player_tests` (heard time), `player_bookmarks` 1 |
| moves; delete from waveform, tab and file | 1, 2, 6, 7, 8 | `BookmarkMarks.test`, `TablatureBox.test`, `player_bookmarks` 2 |
| same places after a restart (7) | 1, 2 | `player_tests` (reopen), `player_bookmarks` 3 |
| old `player.json` without a message | 1 | `player_state`, `player_bookmarks` 3 |
| two close ones read and clicked | 3, 7 | `markSlots`, `player_bookmarks` 4 and pictures |
| jump as a click on a bar; none: nothing; text fields (3) | 5, 6 | `player-keys.test`, `bookmarks.svelte.test`, `PlayerView.test` |
| triangles, colour (4), mouse (5) | 7 | `BookmarkMarks.test`, pictures |
| number over the bar (6) | 4, 8 | `bookmarkBar`, `TablatureBox.test`, pictures |
| playback not disturbed (8) | 2 | identical output, `player_bookmarks` 7 |
| on the beat (9) | 1 | `player_state` |
| `?` list (10) | 5 | `player-keys.test`, picture |

## 8. Open questions

None.
