# Plan: Export a loop to the Tascam

Spec: `specs/gui-loop-export-tascam.md`. Base: `e5a0f28` on branch `spec/gui-loop-export-tascam`. Predecessors:
`specs/gui-export.plan.md` (job, part file + rename, tokens), `specs/gui-export-rc500.plan.md` (kinds, dialogs,
settings), `specs/gui-play-backing-track.plan.md` and the 2026-10-26 count-in decision (loops and their count-in).

Paths without a folder are in `src/calliope-gui/src/`; frontend paths start with `ui/`.

## 1. Summary

The Player's Loops group gets a "To Tascam" button that writes the current loop, at the original speed, to
`<root>/MUSIC/practice/<Title> - <Band> - loop <n>.wav` as a 32-bit float WAV, with the Player's count-in in front when
the loop's Count-In is on. It is a fifth kind of the existing export job: same slot, ffmpeg decode, WAV writer, part file
and rename, overwrite token and cancel. The drive is remembered in the settings, so after the first pick there is no dialog
while it is mounted. To make room, Sections and Loops become full-width groups of two rows each.

## 2. Design

### 2.1 What is reused, what is new

| Area | Reused unchanged | New / changed |
|------|------------------|---------------|
| Job (`export_job.rs`) | one slot, single-use token, re-checks at start, part file + fsync + rename, removal of created folders, snapshot / watch / cancel / shutdown | `ExportKind::Tascam`; `plan_loop(...)`; `Planned.take`; folder creation and WAV output no longer tied to `is_looper()` |
| Audio (`export_audio.rs`) | ffmpeg decode to f32 at 44.1 kHz stereo, frame dropping in Rust, tick mixing, `WavWriter` | the pipeline takes a small `Layout` (lead, skip, take, ticks) instead of `CountInPlan`; it stops after `take` frames |
| Loop rules (`player.rs`) | the rounding, first-beat floor and next-beat rule of the loop Play | moved to `loop_cut.rs` as pure functions that `Session` calls too, so the two cannot drift apart |
| Count-in | `metronome::count_in_plan(bpm, rate)`, `Click` | none. The export view's silence and slow count-in are **not** used |
| Dialog, settings | `Picker`, scripted picker, `start_dir` | `DialogKind::ExportTascam` (`export-tascam`), `Settings.tascam_dir` |
| IPC | `start_export`, `cancel_export`, `watch_export`, the events | `prepare_loop_export(id)`, `choose_tascam_folder()` |
| Frontend | `ex.snap`, `applyEvent`, `cancel`, `attachExport`, `ConfirmDialog`, `confirmText` | `ui/lib/loop-export.svelte.ts` (refusals, confirmation, texts of this feature) |

**Not recorded:** nothing goes into `track.json`, and nothing is cleared or refilled in the Export view. `on_done` returns
an empty `Recorded` with the plan's root. `TargetReq` does not get a Tascam case, so `prepare_export` cannot make such an
export.

Rejected: writing from the Player's in-memory PCM. It is 16-bit and may be at 22.05 or 48 kHz, so it would lose the
source's precision and need a second resampler.

### 2.2 What is cut: `loop_cut.rs`

```rust
pub const EXPORT_RATE: u32 = 44_100;
pub struct LoopCut { pub from: u64, pub frames: u64, pub count_in: Option<CountIn> } // frames at the given rate
pub struct LoopTake { pub id: String, pub number: usize, pub source: String, pub file: PathBuf, pub cut: LoopCut }
pub(crate) fn frame_of_ms(ms: f64, rate: u32, total: u64) -> u64          // body of Session::frame_of_ms_f
pub(crate) fn boundary_ms(tempo: &TempoMap, b: Boundary) -> f64           // body of Session::boundary_ms
pub(crate) fn beat_lead(tempo: &TempoMap, ms: f64, rate: u32, total: u64) -> u64 // body of Session::beat_lead
pub(crate) fn loop_cut(tempo: &TempoMap, l: &LoopRec, rate: u32, total: u64) -> Result<LoopCut, String>
```

`loop_cut` does what `Session::loop_play_with` does at 100 %:

1. No end: `Err(LOOP_INCOMPLETE)`.
2. `start_ms = boundary_ms(start).max(tempo.play_start_ms())`: a set first beat is the floor, as in the Player.
3. `start = frame_of_ms(start_ms)`, `end = frame_of_ms(boundary_ms(end))`, both `round(ms * rate / 1000)` clamped to
   `total`. `end <= start`: `Err("This loop has no audio to export")`.
4. Count-in only when the loop's flag is on, the map is not empty and the BPM at `start_ms` is above 0:
   `count_in_plan(bpm, rate)`, and `from = start + beat_lead(start_ms)`. Otherwise `from = start`, no count-in.
5. `frames = end - from`.

Consequences, all on purpose:
- **Count-In off** gives exactly the loop: no silence, fade or click.
- **Count-In on, loop on a beat** (the usual case): 4 beats with six ticks at 0, 1, 2, 2.5, 3 and 3.5 beats, then the whole
  loop, bit for bit. The last tick ends before beat 4 at every allowed BPM.
- **Count-In on, loop starting between beats:** the Player starts the music at the *next* beat, so the file does too. The
  part of the loop before that beat (under one beat) is not in the file. The spec asks for the Player's count-in, and
  keeping the fragment would put the count off the beat. With Count-In off nothing is dropped.
- **No beat inside the loop** (shorter than one beat): the whole loop follows the count-in, instead of an empty file.
- **No tempo (time mode):** the Player has no count-in there, so the flag is ignored and the file is the loop.
- **BPM:** that of the section at the loop start. Speed, Training, section Click and section Count In are never read.

`PlayerManager::loop_take(&self, id) -> Result<LoopTake, String>` runs under one lock. It refuses when there is no session
for `id` (`no player session for <id>`), when the source is switching (`The source is still loading`), without a current
loop (`There is no loop selected`) and without an end. It reads `state.source`, so a selected stem or original is what gets
exported. `number` is `loop_index() + 1`, from the same `PlayerState` as the range, so **the name and the audio always
agree**. `total` is `pcm.frames` rescaled: `round(frames * 44100 / pcm.rate)`.

**When it is taken:** at `prepare_loop_export`, before the dialog. The plan keeps it, and `start_export` does not read the
loop again. Whatever the user edits while a dialog or the overwrite question is open, the file is the one that was named.
The frontend waits for loop commands still in flight first (2.6), because leaving a bar box by clicking the button commits
that box.

**Decoding the range:** ffmpeg always decodes from the start of the file, with the arguments of the other exports, and Rust
drops `from` frames and stops the decoder after `frames`. There is no `-ss`: seeking in MP3 or OGG is not frame-exact. The
Player decodes non-FLAC with the same demuxer, `-ar 44100` and `-ac 2`, so the frame origin (encoder delay included) is the
same. A source at another rate is resampled as a whole and then cut, so there is no filter edge at the loop start.

### 2.3 Pipeline and job

```rust
pub struct Layout { pub lead_frames: u64, pub skip_frames: u64, pub take_frames: Option<u64>, pub ticks: Vec<u64> }
impl From<&CountInPlan> for Layout  // take_frames: None; the current exports, byte for byte
impl From<&LoopCut> for Layout      // lead = count_in.start or 0, ticks = clicks or none, skip = from, take = Some(frames)
```

- `mix_ticks(block, channels, start, ticks: &[u64], click)`. `Pipeline.plan` and `Writer.plan` become `layout`.
- `run`: after dropping `skip`, a block is cut to what is left of `take`. When that reaches 0, the decoder is cancelled and
  waited for, its exit status is ignored, and the output is finished. A decoder that ends before that is judged by its
  status, as today.
- `Work::render`: for a loop, a file shorter than expected by more than 100 ms (4410 frames) fails with
  `<file> ended before the end of the loop`. A few frames of resampler rounding at the track end are accepted and not
  padded.
- `plan_loop(LoopPlanInput { track: &TrackRecord, take: LoopTake, chosen: &Path, repo_root: &Path, track_dir: PathBuf })`:
  busy, tools, target, `check_destination`, then `Planned` with `take: Some(..)`, 44100, 2 channels. There is no tempo check
  and no ffprobe run. It shares the "store the plan, make the token" end with `plan` through a private helper.
- `start` keeps its signature. With `take` it builds the `Layout` from the cut and ignores `tempo` and `slow`; else as
  today, `no-tempo` refusal included. `do_start_export` passes `&TempoMap::default()`, `false` and an empty `on_done` for
  `Tascam`, and does not touch the `TempoStore`.
- `ExportKind::writes_wav()` = looper or Tascam; used for the output and the fsync branch. `is_looper()` stays RC-5 / RC-500
  only, so quick folders and memories never see the Tascam.
- `created_dirs(kind, base, target)`: loopers `[ROLAND/WAVE, 0NN_t]`, Tascam `[MUSIC/practice]`, else none. The existing
  loop creates the missing ones and remembers them; `remove_dirs` removes only those, never recursively. A `practice`
  that existed, or that holds other files, always stays. `MUSIC` is never created.

### 2.4 Folder and names (`export_rules.rs`)

- `has_music(base) -> bool`: lists `base` and looks for an entry named exactly `MUSIC` that is a folder. `join("MUSIC")
  .is_dir()` is not enough: FAT ignores case, so it would accept `music`.
- `practice_dir(base) -> PathBuf`: lists `MUSIC`. An entry named exactly `practice`, else a folder equal to it ignoring
  ASCII case (`PRACTICE`), else `MUSIC/practice`. On FAT they are the same folder anyway; this way the path shown is the
  real one and it is never counted as created by the job.
- `tascam_file_name(title, band, number, fallback) -> String`, **the only place that knows the name**:
  `<Title> - <Band> - loop <n>.wav`. Title and band go through `sanitize_component` (FAT characters become `_`, each cut to
  75 bytes on a character boundary), an empty one is left out, and `fallback` (the track id) is used when both are empty.
  ` - loop <n>` is appended after the cut, so two loops of a track never share a name. The stem is at most about 165 bytes,
  so the hidden part-file name also fits in 255.
- `check_tascam_base(base, repo_root)` (`export_job.rs`), in order: `not-folder`; `no-music`: `No MUSIC folder (all capitals)
  in <base>: is the Tascam mounted?`; `inside-repo` for `base` and for `practice_dir(base)` (a link into the repository).
  `check_destination` adds: `practice` is a file (`not-folder`), the target is a folder (`is-folder`).

**The remembered folder.** `settings.json` gets `tascam_dir` (lenient like `rc5_dir`; kept when missing). It is written only
after a Rust-opened dialog and an accepted check. `do_prepare_loop_export`:

1. `busy`; 2. the loop take; 3. `require(Tascam)` (ffmpeg / ffprobe); 4. the track record (title, band);
5. `tascam_dir` passes `check_tascam_base`: no dialog. Otherwise the dialog "Choose the Tascam drive (the folder that holds
   MUSIC)", starting at `start_dir(tascam_dir, home)`; cancelled gives `Ok(None)`;
6. `plan_loop`; 7. after a dialog only, remember the folder.

This differs from the RC-5's skip, which lasts one visit, lives in memory and needs the frontend's echo (`reuse`). The spec
wants no dialog even after a restart, and Rust alone decides here, so no path comes from the frontend. The owner picks
another folder with a small folder button next to "To Tascam" (`choose_tascam_folder`: dialog, check, remember, no export).
A cancelled or refused pick keeps the old folder.

### 2.5 Other work going on at the same time

- **One export slot.** While any export runs, the button is disabled ("An export is running"), and Rust refuses (`busy`).
  A Tascam export running when the user opens the Export view shows there with its progress and Cancel, and disables the
  buttons, because it uses the one slot. Its *result* is not shown there, and it does not reload the Export pane's info or
  refill its boxes. An RC-5, MP3 or OGG job never shows its progress or result in the Player.
- **Another loop, track or view:** the job goes on. It owns its file path, range and names. The result shows in the Player
  when it ends, with the full path. Changing the track afterwards clears an old result.
- **Playback** is not touched: `loop_take` only reads under the lock, and decoding is a separate process.
- **The overwrite question** is closed as "No" when the Loops group goes away (view change).
- **The Editor saves or normalizes the track meanwhile:** the file is replaced by a rename, so ffmpeg reads the old one to
  its end.

### 2.6 Frontend

- `ipc.ts`: `prepareLoopExport(id): Promise<ExportPlan | null>`, `chooseTascamFolder(): Promise<string | null>`,
  `Settings.tascam_dir?`, `ExportSnapshot.target: ExportKind | 'tascam'`. `ExportKind` itself stays as it is, so the Export
  view's types cannot request a Tascam export.
- `export-state.svelte.ts`: the middle of `start` becomes `launch(plan): Promise<string | null>` (exported: clears the
  snapshot, starts, takes the snapshot, returns the error text), used by `start` and by the new module. `applyEvent` skips
  `loadInfo` for `tascam`.
- `player-state.svelte.ts`: `loop()` chains its calls into a promise; `loopSettled()` returns it.
- `loop-export.svelte.ts`:
  - `tx = $state({ message: '', error: false, confirm: null as ExportPlan | null, hidden: null as string | null })`;
  - `exportLoop()`: returns when an export runs, `ex.preparing` or `tx.confirm`; sets `ex.preparing` (this also locks the
    Export view's buttons), awaits `loopSettled()`, returns when the track changed, calls `prepareLoopExport(pl.trackId)`,
    then `launch` or `tx.confirm = plan`. Refusals and start errors go to `tx`, never to `ex.message`;
  - `answerLoopConfirm(yes)`, `changeTascamFolder()`, `clearLoopExport()` (drops `tx.message` and hides a finished job by id);
  - `loopExportLine(): { text: string; error: boolean } | null` and `loopExportShort(): string` (texts below).
- Texts. Long line: `Written to <path>. Eject the Tascam before you unplug it.` (from `resultText`), `Export failed:
  <message>`, `Export cancelled; nothing was written.`, `Tascam folder: <path>`, `Folder not changed: <message>`. Short:
  `Exporting... 42 %`, `Export done`, `Export failed`, `Export cancelled`.
- `PlayerView` calls `attachExport()` on mount when `ex.snap` is null and nothing is being prepared (webview reload).

### 2.7 Layout

**Choice:** Sections and Loops each take the full width, one above the other, and both get two rows. Two wide Loops rows need
about 730 px, so they cannot stay beside Sections; and a full-width Loops only fits in height if Sections gives up the two
rows it no longer needs at that width.

```
1280x800, tree folded (pane 965 px, groups 929 px, 898 px inside)
+ waveform ------------------------------------------------------------------------------+
+ Sections ------------------------------------------------------------------------------+
| Sections  BPM [120] [ ]V  [Name this section]   Start [0] /64 +0:00.000 [Find start] [Detect BPM] |
| [+] [-] [x2] [/2] [Prev] [|<] [>|] [Next]   [Click] [Count In]  Section 1 of 1 - 120 BPM |
| message line                                                                           |
+ Loops ---------------------------------------------------------------------------------+
| Loops [Prev] [+] [1/2] [-] [Next]    [>] [17.1.0] ======slider====== [25.1.0] [<]      |
| [Play] [Loop On] [Count-In] [Train...] [To Tascam] [folder]   status, up to two lines  |
+ Playback (unchanged, same place) ------------------------------------------------------+
```

**Height at 1280x800** (padding and border of a group: 31 px; measured today: Sections and Loops 269.5 px side by side,
placeholder 110.5 px with a minimum of 40.5 px):

| Option | Sections + Loops | More than today | Placeholder left |
|---|---|---|---|
| **Both full width, two rows each (chosen)** | 161.5 + 9 + 152.5 = 323 | 53.5 | 57, no scrollbar |
| Loops full width, Sections as it is | 269.5 + 9 + 152.5 = 431 | 161.5 | scrolls by about 91 |
| Side by side, narrower Sections | Sections needs 465 px inside for its buttons, two Loops rows need about 730; 898 exist | - | does not fit |
| Second option, with Playback on one line | transport, slider and speed need about 1250 px; 898 exist | - | does not fit |

Sections: 31 + 40.5 + 4.5 + 58.5 + 4.5 + 22.5. Loops: 31 + 58.5 + 4.5 + 58.5. Button heights and text sizes do not change.

**Width at 1280x800** (898 px inside):
- Sections row 1: title 84, BPM 174, name box, Start row 450, three gaps of 13.5: 748.5 without the name box, which gets the
  other 149.5 px (180 today).
- Sections row 2: eight buttons 443 (gap 6.75 instead of 9), Click and Count In 187, two gaps of 9: 250 px for the status
  ("Section 10 of 12 · 93.4 BPM" needs about 240).
- Loops row 1: list 381.5, gap 13.5, range 503, of which the slider gets about 179 (69 today).
- Loops row 2: Play 72, Loop On 99, Count-In 105, Train... 87, To Tascam 117, folder 49.5, five gaps of 6.75: 563. The status
  gets 321 px after a 13.5 px gap.

**Structure** (every control keeps its label, accessible name, size and group name):
- `PlayerPane`: the wrapper of the two groups becomes `flex flex-col gap-2`; both groups are `w-full`.
- `SectionsSection`: row 1 `flex flex-wrap items-center gap-x-3 gap-y-1` holds the title, `BpmSection`, the name box
  (`min-w-24 max-w-40 flex-1 basis-24`, so that it shrinks before the row wraps) and `SectionOffset`. Row 2, `flex flex-wrap
  items-center gap-x-2 gap-y-1`, holds the eight buttons in `flex min-w-0 max-w-full flex-wrap gap-x-1.5 gap-y-2`, the "This
  section" group, and the status (`min-w-0 flex-1 basis-40 truncate`, with its text as title). The message line stays.
- The invalid-BPM note (`bpm-note`) moves from the title row to the message line, in place of the message: in the row it would
  wrap the Start controls to a new line and cause a scrollbar. Same text, `role="alert"` and test id.
- `LoopsSection`: without `max-w-[24rem]` and `basis-[23rem]`; two rows with `gap-1`. Row 1 `flex flex-wrap items-center gap-x-3
  gap-y-2` holds the groups "Loop list" (`min-w-0 max-w-full`) and "Loop range" (`min-w-0 flex-1 basis-72`). Row 2, same
  classes, holds "Loop playback" and the status.
- **To Tascam**, in "Loop playback" after Train...: outline, `h-[3.25rem] w-[6.5rem] px-2 text-lg`, a fixed width so that nothing
  moves when it reads "Cancel". Then the folder button: `h-[3.25rem] w-11 px-0`, lucide `folder` icon, `aria-label` and
  title "Choose another Tascam folder", disabled while an export runs.
- **While a Tascam export runs** the button reads "Cancel" (as Detect BPM does). A click with `event.detail > 1` is ignored
  then, so a double click on "To Tascam" does not cancel.
- **Disabled titles**, first that applies: "Open a track first", "Set the loop end first", "An export is running".
- **Status** (`data-testid="loop-status"`, `role="status"`, `min-h-5` kept): `min-w-0 flex-1 basis-48 text-base leading-tight
  line-clamp-2`, its text as title. Two lines are 45 px, less than the buttons, so it never adds height. Priority: loop error,
  `Exporting... n %`, Training progress, short export result.
- **The Player's message box** (the dashed "tablature" placeholder) shows the full export result, refusal or folder, where the
  `player.json` messages already appear: `role="alert"` and `text-destructive` for errors, else `role="status"`,
  `data-testid="loop-export-line"`, `text-base leading-tight [overflow-wrap:anywhere]`, its text as title. Alone it may take two
  lines (`line-clamp-2`, about 200 characters); with another message, each takes one line.
- **The pane's other messages** (`Loading... n%`, the load error, the inactive message, the audio error) move into the same box,
  same texts and roles, `text-base leading-tight`. Today each is a 40.5 px line above the box; only 16.5 px of slack is left,
  so the scrollbar would flash at every track load. The box has `min-h-fit` when it shows a message.
- **1024x640:** the rows wrap: tree folded, to about today's rows; tree shown, To Tascam and the folder button fit beside
  Train... on the line it already has. The pane scrolls vertically as today, `hscroll` stays 0. Loops can be far from the
  message box there; the short status tells the outcome.
- **Wide windows (owner, 2026-12-28):** when the pane is wide enough for both groups with their two rows unwrapped, they sit
  side by side: a container query on `PlayerPane`'s wrapper (its own width, not the viewport's, so the folded or shown tree
  counts) switches it from `flex-col` to a row with equal heights. Estimated need: Sections about 875 px and Loops about
  800 px, so a pane of about 1720 px, that is a window of about 2040 CSS px with the tree folded. The implementer measures the
  real widths and sets the threshold so that no row wraps just above it. Below it nothing changes from the sketch above.
  Display scaling counts: a 2560x1600 screen has 2560 CSS px at 100 %, but 1280x800 at 200 %.
- **Training popover:** still opens to the left of Train..., now at about x 280..640, inside the window.
- **Check:** the `player layout` line, with ` tascam=<x>,<y> tascam_folder=<x>,<y>` appended (button centres in window
  pixels). `loops_beside` stays in the line: 0 at 1280x800, 1 in a wide window; at 1280x800 tree folded `sections_w`, `loops_w` and
  `playback_w` are all 929.
- **Tab order** follows the new visual order: the Start controls come before the section buttons.

**Fallbacks**, only if the measured `overflow` at 1280x800 is not 0, in this order: the box's `py-1` to `py-0.5`; the groups' `p-3` to
`p-2.5` (9 px in all). Never smaller buttons or text.

**What moves at 1280x800, tree folded** (expected centres; the implementer confirms them on a screenshot). The source row, the
Playback group and the tree do not move.

| Constant | Today | Expected |
|---|---|---|
| `WAVE_BAR`, `WAVE_SECTION0`, `WAVE_SECTION1` | y 252 | y 198 |
| `WAVE_LABEL0` | (370, 286) | (370, 232) |
| `BPM` | (534, 341) | (534, 287) |
| `SEC_NAME` | (723, 341) | (708, 287) |
| `SEC_OFFSET`, `FIND_START`, `SEC_DETECT` | x 432, 643, 746; y 511 | x 881, 1092, 1195; y 287 |
| `SEC_ADD`, `SEC_REMOVE`, `SEC_DOUBLE`, `SEC_HALVE` | x 373, 432, 490, 549; y 394 | x 373, 429, 485, 542; y 341 |
| `SEC_PREV`, `SEC_START`, `SEC_END`, `SEC_NEXT` | x 607, 666, 724, 782; y 394 | x 598, 654, 710, 767; y 341 |
| `SEC_CLICK`, `SEC_COUNT_IN` | x 384, 481; y 458 | x 836, 933; y 341 |
| `LOOP_ADD` | (1009, 350) | (504, 467) |
| `MARK_START`, `MARK_END` | x 881, 1219; y 418 | x 770, 1219; y 467 |
| `LOOP_PLAY`, `LOOP_ON`, `LOOP_COUNT_IN` | x 889, 981, 1090; y 485 | x 384, 476, 585; y 530 |
| `TRAIN_OPEN` | (1194, 485) | (689, 530) |
| To Tascam, folder | - | (798, 530), (888, 530) |

Rejected: a fourth Loops row (owner); a popover for the export (one more click each time); the long result only beside the
button (321 px would cut it before "Eject").

### 2.8 Log lines (existing lines unchanged)

- `dialog start kind=export-tascam from=<last|home|none> dir=<p|none>`, `dialog kind=export-tascam result=...`,
  `dialog skipped kind=export-tascam dir=<p>`, `export remembered kind=tascam dir=<p>`
- `export start job=<j> id=<id> target=tascam path=<p> source=<key> loop=<n> from=<f> frames=<f> lead_frames=<f>
  count_in=<b> overwrite=<b>`; `export refused target=tascam reason=<busy|loop|tools|not-folder|no-music|inside-repo|is-folder|exists>`
- frontend: `export prepare target=tascam result=<plan|cancelled|refused> exists=<b>`, `export confirm answer=...` (as
  today), `export change kind=tascam result=<picked|cancelled|refused>`, and the two `player layout` fields

## 3. Tasks

Implementers run only the tests named in the task; the orchestrator runs the full `npm test` once per task. Rust is
formatted with `cargo fmt --all`, and `cargo clippy -p calliope-gui --all-targets -- -D warnings` is clean after each Rust
task. Tests use temp folders and the scripted picker only: never a real Tascam, a drive, the user's repository, a system
dialog or an audio device. No `symphonia`. No task changes an existing RC-5 / RC-500 / MP3 / OGG text, path, log line or byte.

### Task 1: The loop cut, shared with the Player
- files: `loop_cut.rs` (new), `lib.rs`, `player.rs`, `player_tests.rs`
- does: the module of 2.2 (`pub mod loop_cut;`) with its unit tests; `Session::frame_of_ms_f`, `boundary_ms` and
  `beat_lead` become one-line calls to it; `PlayerManager::loop_take`.
  - Unit tests in `loop_cut.rs`, rate 44100:
    - 120 BPM from 0, ticks 1024..1536 (bars 17 to 25): `from 1411200, frames 705600`; Count-In on: the same range,
      `count_in.start == 88200` and clicks `[0, 22050, 44100, 55125, 66150, 77175]`;
    - a start 4 ticks after a beat: off keeps the start; on moves `from` 12 ticks (16537 or 16538 frames, equal to
      `beat_lead`) and keeps the end;
    - a loop of 4 ticks between two beats with Count-In on: the whole loop;
    - an `Ms` loop on an empty map with the flag on: no count-in, `2500..6000` ms gives `110250, 154350`;
    - a set first beat after the loop start is the floor; a loop wholly before it is refused;
    - an end past `total` is clamped; no end is refused; a loop in a second section uses that section's BPM.
  - `player_tests.rs`: `loop_take` of "With Tempo" is number 1, source `stem:guitar`, `from 110250, frames 176400`; after
    selecting loop 2 it is number 2 with a 90 BPM count-in; adding a loop before both makes the next number follow the new
    order; speed 70 % and Training on give the same take; loop 3 (no end), no loop and a wrong id are refused.
- done when: `cargo test -p calliope-gui --lib loop_cut` and `cargo test -p calliope-gui --lib player::` pass, the existing
  player tests unchanged.
- routine: no

### Task 2: Setting, dialog kind, folder and name rules
- files: `settings.rs`, `picker.rs`, `export_rules.rs`
- does:
  - `Settings.tascam_dir: Option<PathBuf>` as the last field, in the lenient `*_dir` loop, with `set_tascam_dir`. Extend the
    existing tests: `json_shape` ends with `,"tascam_dir":null`; the RC-500 round-trip / lenient test also covers it and its
    independence from the other folders.
  - `DialogKind::ExportTascam` (`export-tascam`) in `as_str` and `parse`; one case added to the existing RC-500 kind test.
  - `has_music`, `practice_dir`, `tascam_file_name` (2.4). Tests: `MUSIC` accepted; `music`, `Music`, a file `MUSIC`, nothing
    and a missing base refused; `practice_dir` for missing, `practice`, `PRACTICE`, both, and a file `practice`; names
    `Song - Band - loop 3.wav`, no band, `AC/DC: live?` gives `_`, nothing left gives the id, a 300-byte `é` title keeps
    ` - loop 12.wav` and differs from loop 13, at most 200 bytes.
- done when: `cargo test -p calliope-gui --lib settings`, `--lib picker` and `--lib export_rules` pass.
- routine: no

### Task 3: The pipeline takes a layout and can stop early
- files: `export_audio.rs`, `export_audio_tests.rs`, `export_job.rs` (only the construction of `Pipeline`)
- does: `Layout`, its two `From` impls, `mix_ticks` over a slice, `take_frames` in `run` (2.3). The existing tests change only
  in how they pass the plan. New tests on fixture files:
  - a cut of the FLAC, the MP3 and the 48 kHz fixture equals the same slice of `reference(src, 44100, 2)`, bit for bit, with
    exactly `frames` frames;
  - with a count-in: `lead` frames holding only the six clicks, then the same slice;
  - a fake decoder that never ends (`cat /dev/zero`) finishes once `take` is reached and leaves no child;
  - `take` longer than the source returns the frames that exist; a cancel while frames are still being dropped returns
    `CANCELLED`.
- done when: `cargo test -p calliope-gui --lib export_audio` and `cargo test -p calliope-gui --lib export_job` pass.
- routine: no

### Task 4: The Tascam kind in the job
- files: `export_rules.rs` (the enum, `output_format`, their tests), `export_job.rs`, `export_job_tests.rs`, `export_ipc.rs`
  (compile only: `(ExportKind::Tascam, ..) => None` first in `record_finished`)
- does: `ExportKind::Tascam` (`"tascam"`, `device()` `"Tascam"`, not a looper), `writes_wav`, `check_tascam_base`,
  `created_dirs`, `plan_loop`, `start` with a take, the shortage check, the log line (2.3, 2.4, 2.8). Tests on the existing rig:
  - the file is `MUSIC/practice/<name>`; other files on the drive are byte-identical; `Finished.kind` is `Tascam`; both quick
    folders stay `None`;
  - cancel (paced) and failure (fake ffmpeg) leave the drive as it was: without `practice` when the job made it, with it and
    its files when it was there. An existing `PRACTICE` is used and kept;
  - `check_tascam_base` reasons and exact message, a `practice` link into the repository included; nothing is created on refusal;
  - `exists` without overwrite is refused and the file unchanged; with overwrite it is replaced;
  - busy both ways with an RC-5 job; a stale token; `MUSIC` removed between plan and start is refused; a source that ends
    early fails with the text of 2.3.
- done when: `cargo test -p calliope-gui --lib export_rules`, `--lib export_job` and `--lib export_ipc` pass.
- routine: no

### Task 5: Commands
- files: `export_ipc.rs`, `export_ipc_tests.rs`
- does:
  - `pub fn do_prepare_loop_export(repo, settings, export, take: impl FnOnce() -> Result<LoopTake, String>, home, id)`
    (2.4; a take error is logged with reason `loop`), and `prepare_loop_export(app, id)`, which gets the take from
    `Arc<PlayerHost>` with `with(|m| m.loop_take(&id))`;
  - `do_choose_tascam_folder` and `choose_tascam_folder(app)` through the existing `do_choose_folder`, with the per-kind
    settings access moved to `remembered_dir(&Settings, kind)` and `remember_dir(&SettingsStore, kind, dir)`, both also used
    by `do_prepare_export` (log lines unchanged);
  - `do_start_export`: the `Tascam` branch (2.3).
  - Tests: the first prepare asks at home and remembers; the second, also with a reopened `SettingsStore`, asks nothing;
    `MUSIC` gone or renamed to `music` asks again; a refused pick is not remembered; a cancelled dialog gives `None`; choose:
    picked, cancelled, refused, busy, no export; the other folders in the settings are untouched; a take error opens no
    dialog; after `done`, `track.json` is byte-identical and `records` is empty.
- done when: `cargo test -p calliope-gui --lib export_ipc` passes.
- routine: no

### Task 6: Register the two commands
- files: `src/calliope-gui/build.rs`, `src/calliope-gui/src/gui.rs`, `src/calliope-gui/capabilities/main.json`
- does: insertions only, nothing else:
  - `build.rs`: after the line `    "choose_rc500_folder",` add the two lines
    ```
        "prepare_loop_export",
        "choose_tascam_folder",
    ```
  - `src/gui.rs`: after the line `            export_ipc::choose_rc500_folder,` add the two lines
    ```
                export_ipc::prepare_loop_export,
                export_ipc::choose_tascam_folder,
    ```
  - `capabilities/main.json`: after the line `    "allow-choose-rc500-folder",` add the two lines
    ```
        "allow-prepare-loop-export",
        "allow-choose-tascam-folder",
    ```
  Each new line has the same indentation as the line it follows.
- done when: `cargo test -p calliope-gui --test frontend` passes, `cargo build -p calliope-gui` succeeds, and
  `git diff --stat` shows 6 insertions, 0 deletions in these three files (generated files under `gen/` and `permissions/`
  aside).
- routine: yes

### Task 7: Headless acceptance tests
- files: `src/calliope-gui/tests/acceptance_export.rs`
- does: `ac_tascam_*` tests on the existing `Env`, with the real local ffmpeg. New helpers: `tascam(name)` (a temp folder with
  `MUSIC/`), `take(n)` (opens the track in a `PlayerManager` on a `ManualBackend` and calls `loop_take`),
  `export_loop(n, base)`. `player.json` is written with the existing `write_tempo`, with loops added. The Player's session
  writes `player.json`, so close it before comparing the repository.
  1. a loop of whole bars, Count-In off: byte-exact WAV header, exact frame count, both channels equal to
     `decode(source)[from..from + frames]`; on the FLAC, MP3, mono and 48 kHz tracks;
  2. Count-In on: the Player's six clicks in 4 beats, then exactly the samples of test 1;
  3. speed 70 % and Training on: byte-identical to test 1;
  4. the selected source is exported: a stem instead of the backing;
  5. `music`, or no `MUSIC`: refused, the folder tree unchanged;
  6. two loops give two files, no second dialog, also after a restart; with the drive gone, the dialog opens;
  7. overwrite: the plan's path names the file; without a confirmation it is byte-identical;
  8. title `A/B: C?`: the file is there under a FAT-valid name;
  9. cancel: the tree of the drive is as before.
- done when: `cargo test -p calliope-gui --test acceptance_export` passes.
- routine: no

### Task 8: Frontend state
- files: `ui/lib/ipc.ts`, `ui/lib/export-state.svelte.ts`, `ui/lib/export-format.ts`, `ui/lib/player-state.svelte.ts`,
  `ui/lib/loop-export.svelte.ts` (new), `ui/lib/loop-export.test.ts` (new), `ui/lib/ipc-export.test.ts`,
  `ui/lib/export-format.test.ts`
- does: 2.6 without the components. `resultText` gets the Tascam sentence. `loop-export.test.ts` (mocked IPC): plan, start and
  done with the long and short texts; `exists` opens the confirmation, No starts nothing, Yes starts with overwrite; a refusal
  shows here and leaves `ex.message` empty; the prepare is sent only after a pending `player_loop` has answered; a cancelled
  dialog leaves no message; `done` calls no `export_info`; an RC-5 snapshot gives no line here; `clearLoopExport` hides a
  finished job, not a running one. The two existing test files get one case each (the new wrappers; `resultText`).
- done when: in `src/calliope-gui`, `npx vitest run src/ui/lib/loop-export.test.ts src/ui/lib/ipc-export.test.ts
  src/ui/lib/export-format.test.ts src/ui/lib/player-state.test.ts src/ui/views/ExportView.test.ts` passes and
  `npm run check` is clean.
- routine: no

### Task 9: Sections and Loops at full width, two rows each
- files: `ui/components/player/PlayerPane.svelte`, `SectionsSection.svelte`, `BpmSection.svelte`, `LoopsSection.svelte`,
  `ControlBar.test.ts` (same folder), `ui/acceptance_player.test.ts`; `tests/gui_player_e2e.rs`,
  `tests/gui_player_acceptance_e2e.rs`, `tests/gui_editor_e2e.rs`
- does: the layout of 2.7 without the export button, folder button and export line; the messages and the BPM note move here.
  No behaviour changes.
  - Frontend tests: existing ones change only where they look for something in its old place. Add to `ControlBar.test.ts`: the
    loading, load error and audio error texts are inside the `placeholder` box with their roles; the BPM note replaces the
    section message and goes away again.
  - GUI coordinates, from the table in 2.7, confirmed on a screenshot:
    - `gui_player_e2e.rs`: the constants in the table; `wave_box` `tall` 72 becomes 18; `train_pos` for (1280, 800, shown),
      (1024, 640, folded) and `TRAIN_OPEN_1024`, read again from the screenshots;
    - `gui_player_acceptance_e2e.rs`: `BPM`, `SEC_CLICK`, `SEC_COUNT_IN`, `LOOP_ADD`, `MARK_END`, `LOOP_PLAY`;
    - `gui_editor_e2e.rs`: `PLAYER_LOOP_ADD`.
  - `player_speed` closes the training popover with a click at `WAVE_SECTION0`, which the popover now covers: click at
    (750, 198) instead (still section 0) and correct the comment there.
  - Layout assertions: the `loops_beside == "1"` checks in `visual_review`, `player_phase3`, `player_speed`,
    `qa_p3_layout_never_clips_sideways`, `player_first_beat` and `assert_tuning_layout` become: `sections_w`, `loops_w` and
    `playback_w` are equal, and `overflow` is 0. In `assert_tuning_layout` this replaces `w <= 496`. Correct the comments that
    say "side by side". `qa_p3_layout_never_clips_sideways` also asserts `hscroll=0` for its four cases.
  - Wide window (2.7): one GUI check at 2560x1600, tree folded: `loops_beside=1`, `overflow=0`, `hscroll=0`, plus a screenshot; and
    one just below the measured threshold: `loops_beside=0`, no wrapped row. If the tests' private display is smaller than that,
    give this check a larger one of its own; do not resize the display of the other tests. The button for the export is added in
    task 10, so leave its width (To Tascam and folder, about 180 px) in the threshold already.
- done when: in `src/calliope-gui`, `npx vitest run src/ui/components/player/ControlBar.test.ts src/ui/acceptance_player.test.ts
  src/ui/views/PlayerView.test.ts` passes, `npm run check` is clean, `npm run build` succeeds; the binaries `gui_player_e2e` and
  `gui_player_acceptance_e2e` and the `gui_editor_e2e` test that uses `PLAYER_LOOP_ADD` pass; the four `qa-p3-*` screenshots,
  `player-speed-layout` and `player-training-popover` were looked at: nothing cut, no unexpected wrap at 1280x800.
- routine: no

### Task 10: The button and the texts
- files: `ui/components/player/LoopsSection.svelte`, `ui/components/player/PlayerPane.svelte`, `ui/views/PlayerView.svelte`,
  `ui/components/export/ExportPane.svelte`, `ui/components/player/ControlBar.test.ts`, `ui/views/ExportView.test.ts`
- does: To Tascam / Cancel, the folder button, the status priority and the export line of 2.7, the `ConfirmDialog` with
  `confirmText(plan.path)` in `LoopsSection`, `clearLoopExport()` when `pl.trackId` changes, the confirmation dropped on
  destroy, the attach in `PlayerView`, the two `player layout` fields. `ExportPane`: no result line for a finished Tascam
  job. Tests:
  - `ControlBar.test.ts`, in `describe('loops')`: the button is in the "Loop playback" group after Train...; disabled without
    a loop, without an end and while an RC-5 job runs, with the titles; a click sends `prepare_loop_export {id}`; Cancel while
    running, a second click of a double click ignored; the status priority; the result, error and folder lines in the
    placeholder box, alone and with another message; the confirmation names the path; the folder button; a track change clears
    the result. The existing status-line test passes unchanged;
  - `ExportView.test.ts`: a running Tascam job disables the buttons and shows its progress; a finished one shows no result
    and does not refill the Memory box.
- done when: `npx vitest run src/ui/components/player/ControlBar.test.ts src/ui/views/ExportView.test.ts
  src/ui/views/PlayerView.test.ts` passes, `npm run check` is clean and `npm run build` succeeds.
- routine: no

### Task 11: GUI test of the export and visual review
- files: `src/calliope-gui/tests/gui_player_e2e.rs`, `src/calliope-gui/tests/common/mod.rs`
- does:
  - `common/mod.rs`: `start_player_with(dirs, env)`; `start_player` calls it with no extra variables.
  - `loop_export_tascam`, on a copy of the Player fixture and a temp folder `T/MUSIC`, with the scripted answer
    `export-tascam <T>`. Click positions come from the `player layout` line:
    1. open "With Tempo" (loop 1, source Guitar); start playback, press To Tascam: one dialog, `export done`, the WAV
       `With Tempo - The Example Band - loop 1.wav` has 176400 frames, and `player transport` still says playing;
    2. Next (loop 2, Count-In on): `dialog skipped`, the file of loop 2 is longer than the loop by 117600 frames;
    3. To Tascam again: the question; Escape, the file is byte-identical;
    4. layout with the result shown: 1280x800 `overflow=0 hscroll=0`, the three group widths equal and `tascam` at the y
       of `LOOP_PLAY` (one row); 1024x640 `hscroll=0`, tree shown and folded; screenshots `player-tascam-1280`, `player-tascam-1024`;
    5. restart: no dialog for the next export (confirm Yes). Rename `MUSIC`: `dialog start kind=export-tascam`, with no
       answer left, so nothing is written;
    6. the last run uses `CALLIOPE_E2E_EXPORT_PACE` and a fresh drive: Cancel in the middle leaves `MUSIC` empty.
  - Run the existing tests of both Player binaries: the positions of task 9 still hold with the button in place.
  - Look at the screenshots: To Tascam on the playback row, nothing cut or overlapping, the long line readable up to
    "unplug it.", the question names the file.
- done when: in `src/calliope-gui`, `npm run test:gui -- -- loop_export_tascam` passes, then the two Player GUI binaries pass
  in full; the screenshots were reviewed.
- routine: no

### Task 12: Documentation
- files: `docs/ui.md`, `docs/architecture.md`, `src/calliope-gui/README.md`
- does:
  - `docs/ui.md`: a `(gui-loop-export-tascam)` bullet with 2.7 as built, the texts and the measured positions. Correct what the
    layout made wrong (`grep -n 'side by side\|loops_beside\|third Loops\|fourth row\|row 4\|third line' docs/ui.md`): the control
    bar bullet (three full-width groups), the Sections group (two rows and the message line), the Loops group (two rows), the
    Training button's place, the measured `player layout` line and coordinates, and the Find start / Start / Detect BPM
    positions in the first-beat, tuning and detect bullets. Leave the Export view's "side by side" alone.
  - `docs/architecture.md`, snapshot parts only (the decisions are already there): the frontend row's Player
    layout (Loops under Sections, two rows each, the export button); a component row for `src/loop_cut.rs`; the
    export rules, job, audio, settings and dialog rows; the two commands; `target=tascam` and the log lines of 2.8;
    `tascam_dir` in the settings file; the Tascam path in **Exports**.
  - `README.md`: the "Under the waveform" bullet says that Sections, Loops and Playback are stacked at full width, and "the
    'Find start' button in the Start row" becomes "in the Sections pane". In "## Player", right after the "Loops:" bullet, insert:

    ```
    * "To Tascam" (Loops pane) writes the current loop to a Tascam player mounted as a USB drive, as
      `MUSIC/practice/<Title> - <Band> - loop <n>.wav` (32-bit float stereo WAV, 44.1 kHz), always at the original
      speed. With the loop's Count-In on, the count-in comes first; with it off the file is exactly the loop.
      The first time, choose the drive (the folder that holds `MUSIC`); after that it is used without asking while it
      is mounted, and the folder button next to it picks another one. The number is the one in the Loops box: it can
      change when loops are added or removed, and an existing file is only replaced after a question. Eject the
      Tascam before you unplug it.
    ```
- done when: `git diff --stat` shows only these three files, each still ends with a newline, and
  `grep -c '"To Tascam" (Loops pane)' src/calliope-gui/README.md` prints 1.
- routine: no (long files)

## 4. Test strategy

- **Unit (Rust):** the cut and its parity with the Player (1), settings / dialog / names / folder rules (2), the pipeline (3),
  the job (4), the commands (5).
- **Acceptance (Rust, headless):** `ac_tascam_*` in `tests/acceptance_export.rs` (7), with real ffmpeg on fixture copies. The
  Tascam is a temp folder with `MUSIC/`; "unplugged" is that folder removed; "restart" is a new `SettingsStore` on the same
  file; "no dialog" is `ScriptedPicker::starts()` not growing. The current `ac_*` tests are the regression for the other exports.
- **Frontend:** vitest with mocked IPC (8, 9, 10). **GUI:** the existing Player tests on the new layout (9) and
  `loop_export_tascam` (11), on a private display with the capture audio fake.
- **Not covered by a fake:** FAT itself (case-insensitive names, its character set). The rules avoid relying on the file
  system's case handling, and manual check 1 covers the rest.
- **Whole suite**, in `src/calliope-gui`: `npm test`, then `npm run test:gui`.

## 5. Deployment

The laptop app only: `npm run build:app` in `src/calliope-gui`, installed as before. `settings.json` gains `tascam_dir`, which
older builds ignore. `track.json`, `player.json` and the server do not change.

## 6. Manual checks (owner, with the real DR-05XP)

1. **First export:** connect the DR-05XP as USB storage. In the Player pick a track and a loop with Count-In off, press "To
   Tascam" and choose the drive (the folder that holds `MUSIC`). "Written to .../MUSIC/practice/<Title> - <Band> - loop
   1.wav. Eject the Tascam before you unplug it." appears. If it says there is no `MUSIC` folder although you can see
   one, tell us how the file manager writes its name.
2. **On the Tascam:** eject, unplug, open `practice` and play the file. It plays, and you can tell the title and the loop number
   apart on the small screen. Try a title with accents too.
3. **Repeat:** switch on the Tascam's repeat. The loop comes round in time. If you hear a gap at the seam, tell us: the file
   has none, so it would come from the player.
4. **Count-in:** switch Count-In on for a tricky loop and export it. The count matches the Player's, and is heard at every
   repeat. For a loop that starts *between* two beats, the music starts at the next beat, as in the Player.
5. **No dialog:** export another loop, then restart Calliope and export again: no dialog. Unplug the Tascam and export: the
   dialog opens; cancel it.
6. **Replace:** export the same loop again. The question names the file; No changes nothing. Remember that loop numbers follow
   the order in the track: after you add an earlier loop, "loop 2" may be another passage.
7. **Speed:** at 70 % or with Training on, the exported file is still at the original speed.
8. **Look:** Sections and Loops are now full-width, one under the other, with two rows each; To Tascam is on the Play row. At your
   usual window size there is no scrollbar, also while a track loads, and you find every section control again (the Start
   controls are at the right of the first row, Click and Count In at the right of the buttons). Open Train...: its panel
   opens to the left and is fully visible.

## 7. Acceptance mapping

| Criterion | Tasks | Tests |
|---|---|---|
| No loop or no end: disabled | 1, 10 | `player_tests` refusals; `ControlBar.test.ts` |
| Bars 17 to 25, Count-In off: one float stereo 44.1 kHz WAV, exact length and audio | 1, 3, 4, 7, 11 | `loop_cut` (exactly these bars); `export_audio` slices; `ac_tascam` 1, 4; GUI 1 |
| Count-In on: the Player's count-in, then the same audio | 1, 3, 7, 11 | `loop_cut` clicks; `export_audio`; `ac_tascam` 2; GUI 2 |
| 70 % speed or Training: same file | 1, 7 | `player_tests`; `ac_tascam` 3 |
| `music` or no `MUSIC`: refused, nothing created | 2, 4, 7 | `has_music`; `check_tascam_base`; `ac_tascam` 5 |
| Next export, also after a restart: no dialog | 2, 5, 7, 11 | `export_ipc`; `ac_tascam` 6; GUI 2, 5 |
| Remembered folder gone: dialog | 5, 7, 11 | `export_ipc`; `ac_tascam` 6; GUI 5 |
| File exists: the question names it, No keeps it byte-identical | 4, 7, 8, 10, 11 | `export_job`; `ac_tascam` 7; vitest; GUI 3 |
| Two loops: two files with the title | 1, 2, 7, 11 | names; `ac_tascam` 6; GUI 1, 2 |
| `/`, `:`, `?` in the title: valid FAT name | 2, 7 | `tascam_file_name`; `ac_tascam` 8 |
| Cancelled: no file, no new folder | 3, 4, 7, 11 | `export_job`; `ac_tascam` 9; GUI 6 |
| 1280x800 no scrollbar; 1024x640 no horizontal scroll | 9, 11 | the layout checks of the existing Player GUI tests; GUI 4 (`player layout`) |

Requirements 1 and 12 (To Tascam on the playback row, Loops in two rows): `ControlBar.test.ts` (10), GUI 4 (11).

Requirement 11 (playback goes on, the Export view and the stored loops unchanged): GUI 1, `ExportView.test.ts`, the
unchanged existing export tests, and `track.json` byte-identical in task 5.

## 8. Open questions

None. Decided here; the owner can overrule any of them:
- **Loop between beats with Count-In on:** the music starts at the next beat, as in the Player (2.2).
- **A few frames at the very end of a resampled track** may be missing rather than padded with silence (2.3).
- **The full result** shows in the tablature placeholder box, a short one beside the button. When `gui-tablatures` fills that
  box, the messages need a new place, as the `player.json` messages do.
- **Sections is reflowed too** (2.7): without it, two full-width Loops rows scroll by about 91 px at 1280x800. The tablature
  placeholder shrinks from about 110 to 57 px.
- **The Export view** shows a running Tascam export, because there is one export slot, but not its result.
