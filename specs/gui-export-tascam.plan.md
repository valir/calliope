# Plan: Export backing tracks to the Tascam

Spec: `specs/gui-export-tascam.md`. Base: `b41c241` on branch `spec/gui-export-tascam`. Predecessors:
`specs/gui-loop-export-tascam.plan.md` (the drive, `MUSIC`, the setting, the loop kind), `specs/gui-export-rc500.plan.md`
(kinds, pane layout), `specs/gui-export-info.plan.md` (the record).

Paths without a folder are in `src/calliope-gui/src/`; frontend paths start with `ui/`. 1 rem = 18 px.

## 1. Summary

The Export view gets a fifth destination, "to Tascam". It writes the whole backing track, the same bytes as the RC-5 export,
to `<drive>/MUSIC/backing/<Band>/<Album>/<NN - Title>.wav`, on the drive the Player's "To Tascam" already remembers. It uses
the existing export job, folder dialog, overwrite question and export record. No new command, setting or dependency.

## 2. Design

### 2.1 What is reused, what is new

| Area | Reused unchanged | New / changed |
|------|------------------|---------------|
| Job (`export_job.rs`) | slot, token, part file + rename, cancel, `plan`, `start` | loop kind renamed; `created_dirs` for several levels; `Finished.base` |
| Audio | count-in, slow switch, pipeline, WAV writer | nothing |
| Rules (`export_rules.rs`) | `sanitize_component`, `has_music` | `fat_name`, `child_dir`, `tascam_track_target` |
| Record (`export_record.rs`) | lenient read, `set`, revision rule | a `tascam` entry |
| IPC | `prepare_export`, `start_export`, `choose_tascam_folder`, `tascam_dir` | target `{kind: "tascam"}`; `ExportInfo.tascam_dir` |
| Frontend | `exportTo`, confirmation, progress, result | the drive line, the new layout |

### 2.2 Two kinds: `tascam` is a track, `tascam-loop` is a loop

`ExportKind::Tascam` is renamed to **`TascamLoop`** (`"tascam-loop"` in `as_str`, serde and TypeScript) in a task of its own.
**`Tascam`** (`"tascam"`) then becomes the whole track. The name now agrees with the record key, the Library row, the target
request and TypeScript's `ExportKind`. The compiler points at every Rust `match`; the `===` tests in TypeScript are listed in task 1.

| | `Tascam` (track) | `TascamLoop` |
|---|---|---|
| Planned by | `plan` (tempo map, `ffprobe`, count-in at start) | `plan_loop` (`take`) |
| `mono_to_both`, end-of-loop length check | no | yes; both already depend on `take`, not on the kind |
| Recorded | yes | no |
| Result shown in | Export view | Player |
| Running: progress and Cancel | both views | both views |

- `ExportKind::is_tascam()` covers both, for the drive check, the created folders, `writes_wav`, `output_format`, `device` and
  `require`. Neither kind is a looper.
- **Export view:** hides the result of `tascam-loop` only (as today). A finished `tascam` job shows its result and refreshes the info.
- **Player:** while either Tascam kind runs, "To Tascam" reads "Cancel" and cancels it. The status is `Exporting... 42 %` for a loop,
  as today, and `Exporting track... 42 %` for a track. The result of a track is never shown in the Player. RC-5, RC-500, MP3 and
  OGG jobs still only disable the button there.
- **Log lines** of a loop say `target=tascam-loop`. `kind=tascam` in `export remembered` and `export change` means the drive and stays.

Rejected: a new name for the track kind (every record, row and type would need a mapping from it); a `loop: bool` beside the kind
(each place that forgets it is wrong silently).

### 2.3 Path (`export_rules.rs`)

```rust
pub fn fat_name(s: &str) -> String                                  // task 2, code given there
pub fn child_dir(parent: &Path, name: &str) -> PathBuf              // practice_dir's rule, for any name
pub fn tascam_track_target(base: &Path, t: &TrackRecord) -> PathBuf // the only place that knows the path
```

- **`fat_name`**: `sanitize_component` (`/ \ < > : " | ? *` and control characters become `_`, at most 75 bytes), then dots and spaces
  are trimmed from both ends until none is left, then a reserved device name (`CON PRN AUX NUL COM1-9 LPT1-9`, any case, also
  before a dot) gets a `_`: `AUX` gives `AUX_`. So `.` and `..` give an empty string, and a result never contains a separator:
  nothing can leave `backing/`. "R.E.M." becomes `R.E.M`.
- **`child_dir`**: the entry of `parent` named exactly `name`; else a *folder* equal to it ignoring case (Unicode `to_lowercase`), the
  first by name; else `parent/name`. `practice_dir` becomes `child_dir(&base.join("MUSIC"), "practice")`.
- **`tascam_track_target`**: `child_dir` for `backing`, then band, then album, each inside the folder found before it:
  - band: `fat_name(band)`, or `Unknown band` when that is empty;
  - album: `fat_name(album)`; when that is empty there is no album folder **and no number** (a number only means something in an
    album; the MP3 tags follow the same rule);
  - file: `{:02} - {title}` with an album and a position, else the title. Numbers from 100 on have three digits. The title is
    `fat_name(title)`, or `fat_name(track id)` when empty. `.wav` is added last, so cutting never removes the number.
- **File names in another case:** FAT finds `03 - song.wav` when asked for `03 - Song.wav`, so the overwrite question appears.
- **Two tracks at the same path** (same band, album, number and title, or titles that differ only in replaced characters): the
  second one asks before it replaces the first. Both keep their record, as two MP3 exports do.
- **Checks** (`check_destination`): `check_tascam_base` as today, then for a Tascam kind the target's parent must not be inside the
  repository (a link on the drive). Then, as today, each folder on the way must not be a file, and the target must not be a folder.

### 2.4 Folders: created and removed exactly

- `created_dirs` for a Tascam kind is every folder between `MUSIC` (excluded) and the file, outermost first: `backing`, band,
  album. For a loop that is `practice`, as today.
- `start` remembers a folder only when its own `create_dir` succeeded. `AlreadyExists` on a folder is fine and is **not**
  remembered (someone else made it in between).
- On cancel or failure `remove_dirs` runs deepest first with `remove_dir`, which refuses a folder that is not empty. So a folder
  that got other content stays, and its parents with it. Nothing is removed recursively.

### 2.5 One drive for both views

- `settings.json` `tascam_dir` stays the only memory of the drive. There is no quick folder and no `reuse` echo.
- `export_ipc.rs`: the "remembered folder if it passes the check, else the dialog" part of `do_prepare_loop_export` becomes the
  helper `tascam_drive(...) -> Option<(PathBuf, bool /* no dialog */)>`, used by both prepare functions. A picked folder is remembered after
  the plan succeeded, as today.
- **Shown:** `ExportInfo.tascam_dir: Option<String>` is the remembered folder when it passes `check_tascam_base` now, else null. The Export
  view is mounted anew at each visit and loads the info for the selected track, so a drive chosen in the Player is right there.
- **Frontend:** `ex.tascamDir` is null at the start of a visit and is set by `loadInfo`, by a plan (`plan.base`) and by "Change...".
  When a Tascam prepare is cancelled or refused, the info is loaded again: the drive may be gone.
- **"To:" and "Change..."** show only when there is a drive in use; without one, "to Tascam" opens the dialog anyway.
  "Change..." calls the existing `choose_tascam_folder`; a refusal shows as "Folder not changed: ...".

### 2.6 The record

`track.json`: `"exports": {"tascam": {"path": "MUSIC/backing/Band/Album/03 - Song.wav", "at": "2026-12-28T20:00:00Z"}}`.

- **Relative to the drive**, with `/`: the mount point says nothing about the drive and changes between systems. The spec asks for
  the "path on the drive".
- `record_finished` gets it by stripping the new `Finished.base` from the path.
- **Read leniently:** no object, an empty or an absolute path means no entry; a missing `at` is empty.
- `revision` ignores `exports`, so nothing conflicts with an open Library edit. **Older versions** keep the unknown key when they save
  the track or record another export (tested since `gui-export-info`), and show no row.
- **Library row** "Tascam", after RC-500: `MUSIC/backing/... (2026-12-28 22:00)`. **"Last:" line** in the Export view: the same path without
  `MUSIC/backing/`, which all of them share, to save a line.

### 2.7 Audio, level and size

- The file is **byte-identical to the RC-5 export** of the same track, and tests compare them. So a mono source goes through `-ac 2`
  and is 3 dB quieter than the Player's loop export of it, which keeps full level. The spec asks for the RC-5 audio here.
- **Full drive:** 4 minutes take about 85 MB. The writer's error becomes `Cannot write <part file>: No space left on device (os error
  28)`; the decoder is stopped, the part file and the created folders are removed. This works today and gets a test on
  `/dev/full`. No check of the free space beforehand: it would need a new dependency, and the error is clear.
- "Finishing" can take a while on a USB drive (`fsync`); a cancel still wins until the rename.

### 2.8 Layout

**Choice:** the second row of the group becomes Tascam | MP3 and OGG. The two file buttons share the right column, their
"Last:" lines below them. RC-5 and RC-500 keep their blocks.

```
1280x800, tree shown (group 632 px, two columns of 288 px)
 Band       The Example Band
 Album      Export Tests
 Title      Stem Mix
 Backing track: backings/backing.flac
 Count-in: 4 beats at 120 BPM, after 2.0 s of silence (adds 4.0 s; the 2.3 s
 before the first beat are left out)
 (o ) Slow count-in (half tempo)
+ Export... ------------------------------------------------------------------+
| [ to BOSS RC-5  ]                    [ to BOSS RC-500 ]  (o) Track 1        |
|                                                          ( ) Track 2        |
| Memory [ 3 ] [Change...]             Memory [ 8 ] [Change...]               |
| To: /run/media/vali/BOSS_RC-5        To: /run/media/vali/BOSS_RC-500        |
|                                                                             |
| Last: memory 3, 2026-12-28           Last: memory 8, track 1, 2026-12-28    |
|                                                                             |
| [   to Tascam   ] [Change...]        [  MP3 file  ] [  OGG file  ]          |
| To: /run/media/vali/DR-05XP          Last: /home/vali/Music/The Example     |
| Last: The Example Band/Export        Band - Stem Mix.mp3, 2026-12-28        |
| Tests/03 - Stem Mix.wav,             Last: /home/vali/Music/The Example     |
| 2026-12-28                           Band - Stem Mix.ogg, 2026-12-28        |
| (reason line)                                                               |
+-----------------------------------------------------------------------------+
 Written to /run/media/vali/DR-05XP/MUSIC/backing/The Example Band/Export Tests/
 03 - Stem Mix.wav. Eject the Tascam before you unplug it.
```

```
1024x640, tree shown (one column of about 338 px; the pane scrolls vertically)
+ Export... ----------------------------+
| [ to BOSS RC-5  ]                     |  RC-5      171
| Memory [ 3 ] [Change...]  To  Last    |
| [ to BOSS RC-500 ] (o) 1 ( ) 2        |  RC-500    171
| Memory [ 8 ] [Change...]  To  Last    |
| [   to Tascam   ] [Change...]         |  Tascam    126
| To: /run/media/vali/DR-05XP           |
| Last: The Example Band/Export Tests/  |
| 03 - Stem Mix.wav, 2026-12-28         |
| [   MP3 file   ] [   OGG file   ]     |  files     148.5
| Last: ...mp3                          |
| Last: ...ogg                          |
+---------------------------------------+
```

**Heights at 1280x800.** Today the content ends about 56 px above the footer (screenshot `export-rc500-1280.png`), with a one-line
count-in text.

| | px |
|---|---|
| Second row today: button 49.5 + gap 4.5 + "Last:" 45 | 99 |
| Second row new, right: buttons 49.5 + 4.5 + two lines 45 + 4.5 + two lines 45 | 148.5 |
| Second row new, left: button 49.5 + 4.5 + "To:" 22.5 + 4.5 + "Last:" 45 (three lines: 67.5) | 126 (148.5) |
| Growth | +49.5 |
| Count-in text on two lines (every track with a set first beat) | +22.5 |
| Saved by the spacing below | -31.5 |
| **Left free of the 56** | **about 16** |

Enough for one line of `info_error` too. **Spacing that pays for it** (no text or button gets smaller, the blocks keep their order):
pane `gap-3` to `gap-2` (13.5), Band / Album / Title grid `gap-y-1` to `gap-y-0` (9), fieldset `gap-2` to `gap-1` (4.5) and `pb-3` to
`pb-2` (4.5).

| Other options | Result |
|---|---|
| Tascam in a full-width row, MP3 and OGG below as today | about 108 px more: scrolls by about 42 even with the savings |
| Tascam, MP3, OGG in three columns of 186 px | the Tascam's "Last:" takes five lines |
| RC-5, RC-500, Tascam in one row | RC-500 needs 293 px for its button and Track choice |
| Smaller buttons | no: read and used from 1-2 m |

**Structure** (grid order RC-5, RC-500, Tascam, files; the container query stays):
- **Tascam:** `flex min-w-0 flex-col gap-1`, `role="group"`, `aria-label="Tascam"`, `data-testid="export-tascam"`:
  - row `flex min-h-11 flex-wrap items-center gap-2`: the button (`h-11 w-40`, `export-tascam-button`), "Change..." (`size="sm"
    variant="outline" shrink-0`, `export-tascam-change`, disabled like the other two). The gap is 9 px: 180 + 9 + 93 = 282 of 288 px;
  - `min-h-5 text-sm break-all` "To: <dir>" (`export-tascam-folder`), the full text also as title;
  - `min-h-10 text-sm break-all text-muted-foreground` "Last: ..." (`export-last-tascam`).
- **Files:** `flex min-w-0 flex-col gap-1`: row `flex gap-2` with the two buttons (`h-11 min-w-0 flex-1`), then `flex min-h-[5.25rem]
  flex-col gap-1` with the two "Last:" lines, without a height of their own: a single one sits right under the buttons. Texts and test
  ids do not change; the file extension tells them apart.
- **Reserved heights** keep everything below in place in the usual cases. With more text (a "To:" on two lines *and* a "Last:" on three,
  or an MP3 path of three lines) the row grows, as a long path does today.
- `export geometry` gets ` tascam=<x>,<y> tascam_change=<x>,<y>` (`none` without the button).

**Expected centres at 1280x800** (the implementer confirms them on the log line and a screenshot):

| Constant | Today | Expected |
|---|---|---|
| `SLOW_SWITCH` | (655, 216) | (655, 202) |
| `BTN_RC5`, `BTN_RC500` | (739, 308), (1045, 308) | y 290 |
| `MEMORY_BOX`, `RC500_MEMORY_BOX` | (761, 358), (1067, 358) | y 340 |
| `RC500_TRACK1`, `RC500_TRACK2` | (1158, 295), (1158, 322) | y 277, 304 |
| `BTN_MP3`, `BTN_OGG` | (739, 488), (1045, 488) | (1026, 472), (1174, 472) |
| to Tascam, Change... | - | (739, 472), (885, 472) |

**If the measured `overflow` is not 0** with every line shown: first the "Export..." group's top padding `p-4` to `pt-3` (4.5), then the
job area's `min-h-[3.5rem]` to `min-h-[3rem]` (9). Never smaller text or buttons.

### 2.9 Log lines

- `export prepare target=tascam ...`, `export start ... target=tascam rate=...`, `export refused target=tascam reason=...`,
  `dialog start|skipped kind=export-tascam`, `export remembered kind=tascam dir=<p>`: the existing formats.
- New: `calliope: export recorded id=<id> target=tascam path=<relative> at=<t>`; frontend `export drive dir=<p|none>` when it changes.
- Changed: loops say `target=tascam-loop`.

## 3. Tasks

Implementers run only the tests named in the task; the orchestrator runs the full `npm test` once per task. Rust is formatted with
`cargo fmt --all`; `cargo clippy -p calliope-gui --all-targets -- -D warnings` is clean after each Rust task. Tests use temp folders
and the scripted picker only. Texts, paths and bytes of the other exports do not change.

**Order and parallel work.** Task 1 first. Then three lines that touch different files: **2 → 4**, **3** and **8**. Then 5 (needs 1, 4) → 6 (needs
3, 5) → 7; 9 (needs 8) → 10 → 11 (needs 6 too); 12 last. So 2, 3 and 8 can run at the same time, and later 5-6-7 beside 9-10. Work at
the same time needs a git worktree each: half-finished Rust in one task breaks the build of another.

### Task 1: The loop kind gets its own name
- files: `export_rules.rs`, `export_job.rs`, `export_ipc.rs`, `export_job_tests.rs`, `ui/lib/ipc.ts`, `ui/lib/export-state.svelte.ts`,
  `ui/lib/export-format.ts`, `ui/lib/loop-export.svelte.ts`, `ui/components/export/ExportPane.svelte`,
  `ui/components/player/LoopsSection.svelte`; the tests that name the target (`export-format.test.ts`, `loop-export.test.ts`,
  `ControlBar.test.ts`, `ExportView.test.ts`, `tests/gui_player_e2e.rs`)
- does: a rename with no change in behaviour.
  - Rust: `ExportKind::Tascam` becomes `TascamLoop`, with `#[serde(rename = "tascam-loop")]` and `as_str` `"tascam-loop"`. In
    `export_ipc.rs` a small `dir_name(kind)` (`rc5`, `rc500`, `tascam`, `file`) replaces every `kind=` value of the `export remembered`
    lines, so that they stay as they are.
  - TypeScript: `target: ExportKind | 'tascam-loop'`, and the `'tascam'` comparisons in `export-state` (1), `export-format` (1),
    `loop-export` (2), `ExportPane` (1) and `LoopsSection` (1). The frontend's `export prepare target=` lines of a loop say
    `tascam-loop`; `export change kind=tascam` stays.
  - Tests: only the kind and the three `export prepare target=` strings in `gui_player_e2e.rs`.
- done when: `cargo test -p calliope-gui --lib export_` and `cargo test -p calliope-gui --test acceptance_export ac_tascam` pass; in
  `src/calliope-gui`, `npx vitest run src/ui/lib/export-format.test.ts src/ui/lib/loop-export.test.ts
  src/ui/components/player/ControlBar.test.ts src/ui/views/ExportView.test.ts` passes and `npm run check` is clean;
  `grep -rn "=== 'tascam'\|!== 'tascam'\|ExportKind::Tascam\b" src tests` finds nothing.
- routine: no

### Task 2: `fat_name`
- files: `src/calliope-gui/src/export_rules.rs` (this file only)
- does: two insertions, nothing else.
  1. Directly **before** the line `// ---- 2.4: ffprobe, output format, tags, encoders ----` insert:

     ```rust
     /// `s` as one folder or file name (without extension) that is valid on FAT: made safe and cut
     /// like the parts of an export folder name, no dots or spaces at either end, and a `_` after a
     /// reserved device name (`AUX` gives `AUX_`). Empty when nothing is left, so also for `.` and `..`.
     pub fn fat_name(s: &str) -> String {
         let safe = sanitize_component(s);
         let name = safe.trim_matches(|c: char| c == '.' || c.is_whitespace());
         let device = name.split('.').next().unwrap_or("").trim_end();
         let upper = device.to_ascii_uppercase();
         let numbered = upper.len() == 4
             && (upper.starts_with("COM") || upper.starts_with("LPT"))
             && matches!(upper.as_bytes()[3], b'1'..=b'9');
         if numbered || matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
             format!("{device}_{}", &name[device.len()..])
         } else {
             name.to_string()
         }
     }

     ```
  2. In the `mod tests` block of the same file, directly **before** the two lines `    #[test]` and
     `    fn stream_info_from_ffprobe_json() {`, insert:

     ```rust
         #[test]
         fn fat_names() {
             for (text, want) in [
                 ("Song", "Song"),
                 ("  Two words  ", "Two words"),
                 ("AC/DC: live?", "AC_DC_ live_"),
                 ("a\\b<c>d\"e|f*g\th", "a_b_c_d_e_f_g_h"),
                 ("Motörhead", "Motörhead"),
                 ("R.E.M.", "R.E.M"),
                 ("...And Justice", "And Justice"),
                 ("a. .", "a"),
                 (". .x", "x"),
                 (".", ""),
                 ("..", ""),
                 (". ..", ""),
                 ("   ", ""),
                 ("", ""),
                 ("../../etc", "_.._etc"),
                 ("AUX", "AUX_"),
                 ("con", "con_"),
                 ("nul.live", "nul_.live"),
                 ("Con .x", "Con_ .x"),
                 ("com1", "com1_"),
                 ("LPT9", "LPT9_"),
                 ("com0", "com0"),
                 ("COM10", "COM10"),
                 ("Aux Raus", "Aux Raus"),
                 ("Console", "Console"),
             ] {
                 assert_eq!(fat_name(text), want, "{text:?}");
             }
             // 300 bytes: cut to 75 at most, between two characters.
             assert_eq!(fat_name(&"é".repeat(150)), "é".repeat(37));
         }

     ```
  The function starts in column 1 and the test is indented by 4 spaces, like the code around them. Run the check once, then
  stop. Do not commit.
- done when: `cargo fmt --all` changes nothing else in the file; `cargo test -p calliope-gui --lib fat_names` reports 1 passed;
  `git diff --stat` shows this one file with insertions only.
- routine: yes (the code and the test were compiled and run while planning)

### Task 3: The `tascam` entry of the export record
- files: `src/calliope-gui/src/export_record.rs`, `src/calliope-gui/src/repository.rs`
- does: these edits, in this order. Each follows what `mp3` does in the same place.
  1. `export_record.rs`, `struct TrackExports`: after the line `    pub rc500: Option<Rc500Export>,` add
     ```rust
         /// Its path is relative to the drive's root.
         pub tascam: Option<FileExport>,
     ```
  2. `enum ExportEntry`: after the line `    Rc500 { memory: u8, track: u8 },` add
     ```rust
         Tascam { path: String },
     ```
  3. Directly before the comment line above `pub fn read(` (it starts with `/// Reads the`), add
     ```rust
     /// As `file_entry`, for a file on a drive: the path is relative to the drive's root.
     fn drive_entry(o: Option<&Value>) -> Option<FileExport> {
         let o = o?.as_object()?;
         let path = o.get("path")?.as_str()?;
         if path.is_empty() || Path::new(path).is_absolute() {
             return None;
         }
         Some(FileExport {
             path: path.to_string(),
             at: at_of(o),
         })
     }

     ```
  4. `fn read`, in the final `TrackExports { ... }`: after the line `        rc500,` add
     ```rust
             tascam: drive_entry(obj.get("tascam")),
     ```
  5. `fn set`, in the `match entry`: directly before `        ExportEntry::Mp3 { path } => (` add
     ```rust
             ExportEntry::Tascam { path } => (
                 "tascam",
                 Map::from_iter([("path".to_string(), Value::from(path.as_str()))]),
             ),
     ```
  6. `repository.rs`, `fn record_export`, in the `match entry`: directly before `            ExportEntry::Mp3 { path } => {` add
     ```rust
                 ExportEntry::Tascam { path } => {
                     eprintln!("calliope: export recorded id={id} target=tascam path={path} at={at}")
                 }
     ```
  7. `export_record.rs`, test `serializes_missing_kinds_as_null`: in the expected JSON put `"tascam": null, ` between
     `"rc500": null, ` and `"mp3": `.
  8. `export_record.rs`: directly before the two lines `    #[test]` and `    fn serializes_missing_kinds_as_null() {` add
     ```rust
         #[test]
         fn reads_and_sets_the_tascam_entry() {
             let mut o = obj(json!({"exports": {"mp3": {"path": "/a.mp3", "at": "old"}, "flac": 5}}));
             let path = "MUSIC/backing/B/A/03 - S.wav";
             set(&mut o, &ExportEntry::Tascam { path: path.into() }, "t");
             assert_eq!(o["exports"]["tascam"], json!({"path": path, "at": "t"}));
             assert_eq!(o["exports"]["mp3"], json!({"path": "/a.mp3", "at": "old"}));
             assert_eq!(o["exports"]["flac"], 5);
             let e = read(o.get("exports")).tascam.unwrap();
             assert_eq!((e.path.as_str(), e.at.as_str()), (path, "t"));
             // Anything wrong is just absent; a missing time is empty.
             for bad in [
                 json!("x"),
                 json!({}),
                 json!({"path": ""}),
                 json!({"path": "/abs/a.wav"}),
                 json!({"path": 5}),
             ] {
                 assert_eq!(read(Some(&json!({"tascam": bad}))).tascam, None, "{bad}");
             }
             let e = read(Some(&json!({"tascam": {"path": "MUSIC/a.wav"}})));
             assert_eq!(e.tascam.unwrap().at, "");
         }

     ```
  Then run `cargo fmt --all`. Run the check once, then stop. Do not commit.
- done when: `cargo test -p calliope-gui --lib export_record` passes (one test more than before), `cargo build -p calliope-gui` succeeds, and
  `git diff --stat` shows only these two files.
- routine: yes (the edits were tried on a copy while planning)

### Task 4: Folders and the target path
- files: `export_rules.rs`
- does: `child_dir`, `practice_dir` through it, and `tascam_track_target` (2.3). The existing `practice_folder` test passes unchanged. New tests
  in a temp folder, on the test module's `rec(...)`:
  - `backing/The Example Band/Export Tests/03 - Stem Mix.wav`; position 100 gives `100 - `; no position, no number;
  - no album, also with a position: the band folder and `Stem Mix.wav`; album `...` counts as none;
  - no band, and band `..`: `Unknown band`; empty title: the id; title `Con` without a number: `Con_.wav`;
  - band `../x`, album `a/b`, title `c:d?`: exactly three levels below `MUSIC/backing`, no `..` component;
  - existing `BACKING/the example band/EXPORT TESTS` is used at each level, also `MOTÖRHEAD` for `Motörhead`; the exact name wins; a
    *file* in another case is not used.
- done when: `cargo test -p calliope-gui --lib export_rules` passes.
- routine: no

### Task 5: The whole-track kind in the job
- files: `export_rules.rs` (the enum and its tests), `export_job.rs`, `export_job_tests.rs`, `export_audio_tests.rs`, `export_ipc.rs`
  and `export_ipc_tests.rs` (compile only)
- does: `ExportKind::Tascam`, `is_tascam()`, `target_of`, `created_dirs`, the repository check, the `create_dir` rule, `Finished.base` (2.2-2.4).
  `record_finished` returns `None` for `Tascam` until task 6. Watch the `_ =>` arms: `export_ipc.rs` treats every other kind as MP3/OGG in
  the dialog, the start folder and `dir_name`. Tests, extending the existing Tascam ones:
  - `tascam_writes_the_track_file`: the path; the file equals the RC-5 file of the same track byte for byte, for the mix (401) and the
    mono fixture (404), normal and slow; other files on the drive are untouched; `Finished` has the kind and the base; no quick folder
    is set; `exists` without overwrite is refused and changes nothing;
  - `tascam_cancel_and_failure_leave_the_drive_as_it_was` also runs with the track kind: nothing there before (three levels removed), band
    folder there before (it stays, the album goes), and a file put into the new band folder while the job runs (that folder and
    `backing` stay, the album goes);
  - `check_tascam_base_reasons_and_refused_plans`: plus `backing` as a file, the band folder as a link into the repository, the target
    as a folder; nothing is created;
  - `export_audio_tests.rs`: `Output::Wav` on `/dev/full` returns an error that starts with `Cannot write ` and contains `No space left on
    device`, and leaves no decoder running.
- done when: `cargo test -p calliope-gui --lib export_` passes.
- routine: no

### Task 6: Commands, the shared drive and the record
- files: `export_job.rs` (`TargetReq::Tascam`), `export_ipc.rs`, `export_ipc_tests.rs`
- does: 2.5 and 2.6: `TargetReq::Tascam` (`{"kind": "tascam"}`), `tascam_drive`, `ExportInfo.tascam_dir`, `record_finished` with
  `ExportEntry::Tascam` and the path relative to `f.base` (before the "not valid UTF-8" arm: only the mount point can be that).
  No new command, so `build.rs`, `gui.rs` and the capabilities stay. Tests:
  - the first prepare asks at home and remembers; then neither a track nor a loop asks, also with a reopened `SettingsStore`; the same
    starting from a loop, and from `do_choose_tascam_folder`;
  - `MUSIC` gone: the info has no `tascam_dir` and the prepare asks; a refused or cancelled pick remembers nothing; the settings of the other
    exports are untouched;
  - no tempo, no mix, busy: refused without a dialog;
  - `start_records_all_kinds_...`: plus the Tascam, with the relative path; `track.json` changes only in `exports`, `revision` is the same; the
    existing "a finished loop export records nothing" test passes unchanged;
  - `target_without_reuse_deserializes`: plus `{"kind":"tascam"}`.
- done when: `cargo test -p calliope-gui --lib export_` passes.
- routine: no

### Task 7: Headless acceptance tests
- files: `tests/acceptance_export.rs`
- does: `ac_tascam_track_*` on the existing `Env`, real ffmpeg; `Env::answer` learns `export-tascam`.
  1. `03 - Stem Mix.wav` at its path, equal to the RC-5 file, on the FLAC mix, MP3, mono and 48 kHz tracks, with the slow switch and with a
     set first beat;
  2. without number, album, band; band, album and title with `/ : ?`: the drive's tree has only FAT-valid names, all below `MUSIC/backing`;
  3. drive chosen by a loop export, then a track after `restart()`, and the other way round: one dialog in all; drive removed: the dialog;
  4. `music`, or no `MUSIC`: refused, tree unchanged;
  5. overwrite: the plan names the file; without a confirmation it is byte-identical;
  6. cancel and a failing ffmpeg: the tree is as before, with and without an existing band folder; a read-only `MUSIC`: `Cannot write to ...`, tree
     unchanged (skipped as root);
  7. a second track of the album (give 403 a position): same folder, the first file byte-identical; then a track moved to the first one's band,
     album, number and title: `exists` is true;
  8. the record: relative path, nothing else in the repository changed; a loop export leaves it alone.
- done when: `cargo test -p calliope-gui --test acceptance_export` passes.
- routine: no

### Task 8: Types, Library row and "Last:" text
- files: `src/calliope-gui/src/ui/lib/ipc.ts`, `src/calliope-gui/src/ui/lib/export-format.ts`,
  `src/calliope-gui/src/ui/lib/export-format.test.ts`
- does: these edits (after task 1, which introduced `'tascam-loop'`):
  1. `ipc.ts`, `interface TrackExports`: after the line `  rc500?: Rc500Export | null;` add
     ```ts
       /** Its path is relative to the drive. Optional for the same reason. */
       tascam?: FileExport | null;
     ```
  2. `ipc.ts`: `export type ExportKind = 'rc5' | 'rc500' | 'mp3' | 'ogg';` becomes
     `export type ExportKind = 'rc5' | 'rc500' | 'tascam' | 'mp3' | 'ogg';`
  3. `ipc.ts`, `type ExportTargetReq`: before the line `  | { kind: 'mp3' }` add the line `  | { kind: 'tascam' }`
  4. `ipc.ts`, `interface ExportInfo`: before the line `  last: TrackExports;` add
     ```ts
       /** The Tascam drive in use: remembered and mounted now; null = the next export asks. */
       tascam_dir?: string | null;
     ```
  5. `export-format.ts`, `resultText`: the condition `snap.target === 'tascam-loop'` becomes
     `snap.target === 'tascam' || snap.target === 'tascam-loop'`
  6. `export-format.ts`, `exportRows`: directly before the line that starts with `  if (exports.mp3)` add
     ```ts
       if (exports.tascam) rows.push(row('track-export-tascam', 'Tascam', exports.tascam.path, exports.tascam.at));
     ```
     and in the comment above the function, `RC-5, RC-500, MP3, OGG` becomes `RC-5, RC-500, Tascam, MP3, OGG`.
  7. `export-format.ts`, `lastText`: the line that starts with `  const what =` becomes
     ```ts
       // All of the Tascam's files are in MUSIC/backing: leaving it out saves a line.
       const path = 'path' in e ? e.path.replace(/^MUSIC\/backing\//, '') : '';
       const what = 'track' in e ? `memory ${e.memory}, track ${e.track}` : 'memory' in e ? `memory ${e.memory}` : path;
     ```
     (MP3 and OGG paths are absolute, so they start with `/` and stay as they are.)
  8. `export-format.test.ts`: in the test `resultText`, before the line `    expect(resultText(snap({ phase: 'failed', message: 'disk full' })))...`, add
     ```ts
         expect(resultText(snap({ phase: 'done', target: 'tascam', path: '/t/MUSIC/backing/B/A/03 - S.wav' })))
           .toBe('Written to /t/MUSIC/backing/B/A/03 - S.wav. Eject the Tascam before you unplug it.');
     ```
     and directly before the line `  it('lastText', () => {` add
     ```ts
       it('the Tascam row and its Last: line', () => {
         const tascam = { path: 'MUSIC/backing/B/A/03 - S.wav', at: '2026-10-24T18:33:00Z' };
         expect(exportRows({ ...last, tascam })).toEqual([
           { id: 'track-export-rc5', label: 'RC-5', value: 'memory 7 (2026-10-24 21:30)' },
           { id: 'track-export-tascam', label: 'Tascam', value: 'MUSIC/backing/B/A/03 - S.wav (2026-10-24 21:33)' },
           { id: 'track-export-mp3', label: 'MP3', value: '/m/A - B.mp3 (2026-10-24 21:32)' },
         ]);
         expect(lastText('tascam', { ...last, tascam })).toBe('Last: B/A/03 - S.wav, 2026-10-24');
         expect(lastText('tascam', { ...last, tascam: { path: 'MUSIC/BACKING/S.wav', at: '' } })).toBe('Last: MUSIC/BACKING/S.wav');
         expect(lastText('tascam', last)).toBe('');
       });
     ```
  Run the two checks once, then stop. Do not commit.
- done when: in `src/calliope-gui`, `npx vitest run src/ui/lib/export-format.test.ts` passes (one test more than before) and `npm run check` is
  clean; `git diff --stat` shows only these three files.
- routine: yes (the edits were tried on a copy while planning)

### Task 9: Frontend state
- files: `ui/lib/export-state.svelte.ts`, `ui/lib/loop-export.svelte.ts`, `ui/lib/loop-export.test.ts`,
  `ui/components/player/LoopsSection.svelte`, `ui/components/player/ControlBar.test.ts`
- does:
  - `ex.tascamDir` with the rules of 2.5 and the log line of 2.9; `changeTascamDrive()`. The bodies of `changeRc5Folder` and
    `changeRc500Folder` become one private helper that the third function uses too (log lines unchanged).
  - Player (2.2): `exporting` in `LoopsSection` is true for both Tascam kinds, and `loopExportShort` gives `Exporting track... 42 %` for a
    running track export; its result gives no text at all.
  - Tests: `loop-export.test.ts`, "says nothing about another kind of export": plus a finished `tascam` job (nothing) and a running one (the
    text). `ControlBar.test.ts`: a running `tascam` job reads "Cancel" and sends `cancel_export`; afterwards no line and no status.
- done when: in `src/calliope-gui`, `npx vitest run src/ui/lib src/ui/components/player/ControlBar.test.ts src/ui/views/ExportView.test.ts`
  passes and `npm run check` is clean.
- routine: no

### Task 10: The pane
- files: `ui/components/export/ExportPane.svelte`, `ui/views/ExportView.test.ts`, `ui/views/TrackPane.test.ts`, `tests/gui_export_e2e.rs`
- does: the layout of 2.8. The constants of the table in `gui_export_e2e.rs` (from the `export geometry` line, confirmed on a screenshot), with the new
  `BTN_TASCAM` and `TASCAM_CHANGE`, and `tascam` in the guard list of `export_view_buttons`. Tests:
  - `ExportView.test.ts`, `describe('Tascam')`, with `choose_tascam_folder` in the mock: enabled and disabled with the others, the no-tempo reason
    included; a click sends `{kind: 'tascam'}`; "To:" and "Change..." come from the info and are missing without a drive; a plan shows its
    base; a cancelled dialog loads the info again; Change... picks, keeps on cancel, shows a refusal; a second visit shows the drive of the
    new info; the question, No and Yes; the done text, the "Last:" line and the refreshed info.
    The existing "a Tascam export shows its progress ... but no result" test stays, as `tascam-loop`.
  - `TrackPane.test.ts`: the RC-500 row test also has the Tascam row, between RC-500 and MP3.
- done when: `npx vitest run src/ui/views/ExportView.test.ts src/ui/views/TrackPane.test.ts` passes, `npm run check` is clean, `npm run build`
  succeeds; `npm run test:gui -- -- export_` passes; `export-rc500-1280.png` and `export-last-lines.png` were looked at.
- routine: no

### Task 11: GUI test and visual review
- files: `tests/gui_export_e2e.rs`
- does: one test, `export_tascam_flow`. The drive is a `tempfile` folder, so that its path is about as short as a real mount point. Before the
  start, the copy of "Stem Mix" gets `exports` entries for RC-5, RC-500, MP3 and OGG, and a set first beat (as `first_beat_tempo` in
  `acceptance_export.rs` writes it), so that every line shows and the count-in takes two lines.
  1. to Tascam: one dialog; the WAV is at `MUSIC/backing/The Example Band/Export Tests/03 - Stem Mix.wav`; the drive line in the log;
  2. layout with "To:", all "Last:" lines and the result: 1280x800 `overflow=0 hscroll=0`, 1024x640 `hscroll=0`; screenshots
     `export-tascam-1280`, `export-tascam-1024`;
  3. again: `dialog skipped`, the question; Escape leaves the file byte-identical;
  4. Library: `track exports ... rows=rc5,rc500,tascam,mp3,ogg`; screenshot `library-tascam-row`.
  Look at the screenshots: every line of the sketch is there, nothing cut or overlapping, "Change..." beside the button, the "Last:" lines are
  easy to tell apart.
- done when: `npm run test:gui -- -- export_` passes (in `src/calliope-gui`) and the screenshots were reviewed.
- routine: no

### Task 12: Documentation
- files: `docs/ui.md`, `docs/architecture.md`, `src/calliope-gui/README.md` (it has uncommitted lines of the owner about REPEAT: keep them)
- does:
  - `docs/ui.md`: a `(gui-export-tascam)` bullet with 2.8 as built and the measured centres; correct the measured positions in the
    `gui-export-rc500` bullet and, in the `gui-loop-export-tascam` bullet, what the Player shows while a track export runs.
  - `docs/architecture.md`, snapshot parts only (the decisions are already there): the export rules, record, job and frontend rows; the
    `export_info` and `prepare_export` commands; `target:` values; `exports.tascam` in the `track.json` format; the log lines of 2.9; the
    path in **Exports**.
  - `README.md`, "## Export": the first sentence names the Tascam; a "to Tascam" bullet after the RC-500 ones (path, number, `Unknown band`,
    shared drive, "Change...", overwrite question, about 21 MB per minute, eject); "What is remembered" and the list of rows name the Tascam.
- done when: `git diff --stat` shows only these three files, `grep -c '"to Tascam"' src/calliope-gui/README.md` prints at least 1, and the
  README still has the line about `PLAY SETTING`.
- routine: no (long files)

## 4. Test strategy

- **Unit (Rust):** names (2), record (3), paths (4), job, folders and full drive (5), commands (6).
- **Acceptance (Rust, headless):** `ac_tascam_track_*` (7). The Tascam is a temp folder with `MUSIC/`; "gone" is that folder removed; "restart" is
  `Env::restart` on the same settings file. The current `ac_*` tests are the regression for the other exports and the loop export.
- **Frontend:** vitest with mocked IPC (8, 9, 10). **GUI:** the existing export tests at the new positions (10), `export_tascam_flow` (11).
- **Not covered by a fake:** FAT itself, and a full drive end to end. `/dev/full` stands in for the write error, a failing ffmpeg for the
  clean-up.
- **Whole suite**, in `src/calliope-gui`: `npm test`, then `npm run test:gui`.

## 5. Deployment

The laptop app only: `npm run build:app` in `src/calliope-gui`, installed as before. `settings.json` does not change; `track.json` may gain
`exports.tascam`, which older builds keep and ignore.

## 6. Manual checks (owner, with the real DR-05XP)

1. **First export:** connect the DR-05XP as USB storage. In the Export view pick a track with a number in its album. "To:" already shows the
   drive if you used "To Tascam" in the Player. Press "to Tascam": "Written to .../MUSIC/backing/<Band>/<Album>/03 - <Title>.wav. Eject the
   Tascam before you unplug it."
2. **On the Tascam:** eject, unplug, browse to `backing`, the band, the album. You can read the names on the small screen, and
   the file plays. Try a band or title with accents.
3. **Order:** export two or three more tracks of the album. The Tascam lists them in album order.
4. **Count-in:** it sounds as on the RC-5, also with "Slow count-in". With REPEAT on it is heard at every repeat.
5. **One drive:** "Change..." in the Export view, then "To Tascam" in the Player: it uses the new drive, without a dialog. Unplug the Tascam and
   export: the dialog opens; cancel it.
6. **Replace and cancel:** export the same track again; the question names the file, No changes nothing. Cancel the export of a track of a new band:
   its folder is not on the drive.
7. **Library:** the track has a "Tascam" row; the Export view shows "Last: ..." under the button.
8. **Look:** MP3 and OGG are now side by side at the right of "to Tascam". At your usual window size there is no scrollbar.
9. **Full card** (only if it happens): the message says "No space left on device", and no new file or folder is left.

## 7. Acceptance mapping

| Criterion | Tasks | Tests |
|---|---|---|
| `T/MUSIC/backing/Band/Album/03 - Song.wav`, audio and count-in of the RC-5 | 4, 5, 7, 11 | byte equality in `export_job`, `ac_tascam_track` 1; GUI 1 |
| No number, no album, no band | 4, 7 | `tascam_track_target`; `ac_tascam_track` 2 |
| `/`, `:`, `?`: valid on FAT, nothing outside `backing/` | 2, 4, 7 | `fat_names`; `tascam_track_target`; `ac_tascam_track` 2 |
| Drive chosen in the Player or here: no dialog, also after a restart | 6, 7 | `export_ipc`; `ac_tascam_track` 3 |
| Remembered drive gone: dialog | 6, 7 | the same |
| `music` or no `MUSIC`: refused, nothing created | 5, 7 | `check_tascam_base...`; `ac_tascam_track` 4 |
| File exists: the question names it, No keeps it | 5, 7, 10, 11 | `ac_tascam_track` 5; vitest; GUI 3 |
| Cancelled or failed: no file, no created folder; others stay | 5, 7 | `tascam_cancel_and_failure...`; `/dev/full`; `ac_tascam_track` 6 |
| Second track of the album: same folder, first file unchanged | 7 | `ac_tascam_track` 7 |
| "Tascam" row and "Last:" line; a loop changes neither | 3, 6, 7, 8, 10, 11 | record tests; `ac_tascam_track` 8; vitest; GUI 4 |
| No tempo: disabled, same reason | 6, 10 | `export_ipc`; `ExportView.test.ts` |
| 1280x800 no scrollbar with every line; 1024x640 no horizontal scroll | 10, 11 | GUI 2 (`export layout`) |

Requirement 10 (the other exports and the loop export unchanged): the existing export tests; only the loop's internal kind name changes (1).

## 8. Open questions

None. Decided here; the owner can overrule any of them:
- **MP3 and OGG** share one column, with buttons about 140 px wide instead of 180, and their "Last:" lines below both (2.8).
- **Mono sources** are 3 dB quieter than in the Player's loop export, because the file is the RC-5's (2.7).
- **A number without an album** is left out of the name (2.3). In an album of 100 tracks or more, `100 - ` sorts after `10 - `.
- **"Last:"** leaves out `MUSIC/backing/`; the Library shows the whole path (2.6).
- **The Player** shows a running track export (progress and Cancel on "To Tascam"), but not its result (2.2).
