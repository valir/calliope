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
while it is mounted.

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

Measured from the current screenshots at 1280x800: the Loops group is as tall as Sections and has about 40 px free under
its third line, today holding the 22.5 px status line. The third line itself is full.

```
| [Play] [Loop On] [Count-In] [Train...]          |  third line, unchanged
| [To Tascam] [folder icon]  status text          |  fourth row, h-8 (36 px), in place of the status line
```

- **Row:** `flex h-8 items-center gap-2`, `role="group"` `aria-label="Loop export"`. "To Tascam": outline, `h-8 px-2 text-sm`
  (the size of the Start row's buttons). Folder button: `h-8 w-8`, lucide `folder` icon, `aria-label` and title "Choose
  another Tascam folder". Row bottom at about y 555 against 559 available, so the group does not grow and **no other control
  moves**. If `overflow` is not 0 or a coordinate moves, use `h-7`.
- **While a Tascam export runs** the button reads "Cancel" (as Detect BPM does). A click with `event.detail > 1` is ignored
  then, so a double click on "To Tascam" does not cancel.
- **Disabled titles**, first that applies: "Open a track first", "Set the loop end first", "An export is running".
- **Status text** keeps `data-testid="loop-status"`, `role="status"` and `min-h-5`, gets `min-w-0 flex-1` and the title of its
  text. Priority: loop error, `Exporting... n %`, Training progress, short export result. Training stays `text-base` and
  truncated; the others are `text-sm leading-tight line-clamp-2`, so the longest loop message still fits in about 255 px.
- **The full result, refusal or folder** goes into the Player's message box (the dashed "tablature" placeholder), where the
  `player.json` messages already appear: about 110 px high and 930 px wide at 1280x800, so a long path wraps without moving
  anything. `text-base`, `min-w-0 [overflow-wrap:anywhere]`, `role="alert"` with `text-destructive` for errors, else
  `role="status"`, `data-testid="loop-export-line"`. The box uses `min-h-fit` then, and the placeholder text is hidden.
- **At 1024x640** the pane scrolls vertically as before and Loops may be far from the box; the short status beside the
  button tells the outcome. `hscroll` stays 0.
- **Check:** the existing `player layout` line, with ` tascam=<x>,<y> tascam_folder=<x>,<y>` appended (button centres in
  window pixels). Its existing fields do not change.

Rejected: a row of its own under the status line (24 px taller, every coordinate below the waveform moves); a popover (one
more click on each export); the long result in the status line (it would be cut before "Eject").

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

### Task 9: The button, the texts and the layout
- files: `ui/components/player/LoopsSection.svelte`, `ui/components/player/PlayerPane.svelte`, `ui/views/PlayerView.svelte`,
  `ui/components/export/ExportPane.svelte`, `ui/components/player/ControlBar.test.ts`, `ui/views/ExportView.test.ts`
- does: 2.7, the `ConfirmDialog` with `confirmText(plan.path)` in `LoopsSection`, `clearLoopExport()` when `pl.trackId`
  changes, the confirmation dropped on destroy, the attach in `PlayerView`, the two `player layout` fields. `ExportPane`: no
  result line for a finished Tascam job. Tests:
  - `ControlBar.test.ts`, in `describe('loops')`: disabled without a loop, without an end and while an RC-5 job runs, with the
    titles; a click sends `prepare_loop_export {id}`; Cancel while running, a second click of a double click ignored; the
    status priority; the result, error and folder lines in the placeholder box; the confirmation names the path; the folder
    button; a track change clears the result. The existing status-line test passes unchanged;
  - `ExportView.test.ts`: a running Tascam job disables the buttons and shows its progress; a finished one shows no result
    and does not refill the Memory box.
- done when: `npx vitest run src/ui/components/player/ControlBar.test.ts src/ui/views/ExportView.test.ts
  src/ui/views/PlayerView.test.ts` passes, `npm run check` is clean and `npm run build` succeeds.
- routine: no

### Task 10: GUI test, measurement and visual review
- files: `src/calliope-gui/tests/gui_player_e2e.rs`, `src/calliope-gui/tests/common/mod.rs`
- does:
  - `common/mod.rs`: `start_player_with(dirs, env)`; `start_player` calls it with no extra variables.
  - `loop_export_tascam`, on a copy of the Player fixture and a temp folder `T/MUSIC`, with the scripted answer
    `export-tascam <T>`. Click positions come from the `player layout` line:
    1. open "With Tempo" (loop 1, source Guitar); start playback, press To Tascam: one dialog, `export done`, the WAV
       `With Tempo - The Example Band - loop 1.wav` has 176400 frames, and `player transport` still says playing;
    2. Next (loop 2, Count-In on): `dialog skipped`, the file of loop 2 is longer than the loop by 117600 frames;
    3. To Tascam again: the question; Escape, the file is byte-identical;
    4. layout with the result shown: 1280x800 `overflow=0 loops_beside=1 hscroll=0`; 1024x640 `hscroll=0`, tree shown and
       folded; screenshots `player-tascam-1280`, `player-tascam-1024`;
    5. restart: no dialog for the next export (confirm Yes). Rename `MUSIC`: `dialog start kind=export-tascam`, with no
       answer left, so nothing is written;
    6. the last run uses `CALLIOPE_E2E_EXPORT_PACE` and a fresh drive: Cancel in the middle leaves `MUSIC` empty.
  - Run the existing tests of `gui_player_e2e` and `gui_player_acceptance_e2e`: every coordinate stays as it is at 1280x800.
    At 1024x640, and with the tree shown, the Loops group is about 14 px taller; adjust `TRAIN_OPEN_1024` / `train_pos` only
    if a test misses.
  - Look at the screenshots: nothing cut or overlapping in the fourth row, the long line readable up to "unplug it.", the
    question names the file.
- done when: in `src/calliope-gui`, `npm run test:gui -- -- loop_export_tascam` passes, then the two Player GUI binaries pass
  in full; the screenshots were reviewed.
- routine: no

### Task 11: Documentation
- files: `docs/ui.md`, `docs/architecture.md`, `src/calliope-gui/README.md`
- does:
  - `docs/ui.md`: a `(gui-loop-export-tascam)` bullet with 2.7 as built, the texts and the measured values.
  - `docs/architecture.md`, snapshot parts only (the decisions are already there): a component row for `src/loop_cut.rs`; the
    export rules, job, audio, settings and dialog rows; the two commands; `target=tascam` and the log lines of 2.8;
    `tascam_dir` in the settings file; the Tascam path in **Exports**.
  - `README.md`: in "## Player", right after the "Loops:" bullet, insert:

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
- **Frontend:** vitest with mocked IPC (8, 9). **GUI:** `loop_export_tascam` on a private display with the capture audio
  fake (10).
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
8. **Look:** at your usual window size nothing in the Player moved and there is no scrollbar.

## 7. Acceptance mapping

| Criterion | Tasks | Tests |
|---|---|---|
| No loop or no end: disabled | 1, 9 | `player_tests` refusals; `ControlBar.test.ts` |
| Bars 17 to 25, Count-In off: one float stereo 44.1 kHz WAV, exact length and audio | 1, 3, 4, 7, 10 | `loop_cut` (exactly these bars); `export_audio` slices; `ac_tascam` 1, 4; GUI 1 |
| Count-In on: the Player's count-in, then the same audio | 1, 3, 7, 10 | `loop_cut` clicks; `export_audio`; `ac_tascam` 2; GUI 2 |
| 70 % speed or Training: same file | 1, 7 | `player_tests`; `ac_tascam` 3 |
| `music` or no `MUSIC`: refused, nothing created | 2, 4, 7 | `has_music`; `check_tascam_base`; `ac_tascam` 5 |
| Next export, also after a restart: no dialog | 2, 5, 7, 10 | `export_ipc`; `ac_tascam` 6; GUI 2, 5 |
| Remembered folder gone: dialog | 5, 7, 10 | `export_ipc`; `ac_tascam` 6; GUI 5 |
| File exists: the question names it, No keeps it byte-identical | 4, 7, 8, 9, 10 | `export_job`; `ac_tascam` 7; vitest; GUI 3 |
| Two loops: two files with the title | 1, 2, 7, 10 | names; `ac_tascam` 6; GUI 1, 2 |
| `/`, `:`, `?` in the title: valid FAT name | 2, 7 | `tascam_file_name`; `ac_tascam` 8 |
| Cancelled: no file, no new folder | 3, 4, 7, 10 | `export_job`; `ac_tascam` 9; GUI 6 |
| 1280x800 no scrollbar; 1024x640 no horizontal scroll | 9, 10 | GUI 4 (`player layout`) |

Requirement 11 (playback goes on, the Export view and the stored loops unchanged): GUI 1, `ExportView.test.ts`, the
unchanged existing export tests, and `track.json` byte-identical in task 5.

## 8. Open questions

None. Decided here; the owner can overrule any of them:
- **Loop between beats with Count-In on:** the music starts at the next beat, as in the Player (2.2).
- **A few frames at the very end of a resampled track** may be missing rather than padded with silence (2.3).
- **The full result** shows in the tablature placeholder box, a short one beside the button. When `gui-tablatures` fills that
  box, the messages need a new place, as the `player.json` messages do.
- **The Export view** shows a running Tascam export, because there is one export slot, but not its result.
