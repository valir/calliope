# calliope-gui

Rust desktop application with a Tauri 2 GUI and a Svelte 5 + Tailwind + shadcn-svelte frontend (built with Vite).
Run with no arguments it opens the application window (navigation, Track and Settings views, About dialog).

This crate lives in `src/calliope-gui/` of the calliope workspace. Run every command below from
this directory. Build output goes to the workspace's `target/` at the repository root
(`../../target/` from here).

## Prerequisites (Arch Linux)

* Rust toolchain (cargo)
* Packages: webkit2gtk-4.1, gtk3, base-devel, alsa-lib
* On a PipeWire desktop, also `pipewire-alsa` (needed to run, not to build): without it ALSA's
  default device is the sound card itself, which PipeWire already holds, so Play fails
* Node.js >= 22.18 with npm
* For GUI tests: xorg-server-xvfb (or, as a fallback, Xorg with xf86-video-dummy), i3, xdotool, maim
* `clang` (libclang, for the time-stretch binding): `sudo pacman -S clang`
* For Import: `sudo pacman -S yt-dlp ffmpeg` (see "Import and stem extraction"; the app runs without them, Import then says what is missing)

Run `npm ci` once after cloning and after `package-lock.json` changes.

## Build

```bash
npm run build:app
```

Produces `target/release/calliope-gui` at the repository root (`../../target/release/calliope-gui` from here).

Plain `cargo build` also works once `dist/` exists (built by `npm run build`). Without it, the build stops with a message saying the frontend is not built. If `src/ui/` is newer than `dist/`, a debug build only warns, but a release build fails; run `npm run build:app`.

## Run

```bash
npm run app                      # debug build, opens the window
../../target/release/calliope-gui   # release binary
calliope-gui --help
calliope-gui --version
```

Unknown options print an error plus help to `stderr` and exit with code 2.

## Dev mode

```bash
npm run dev:app
```

Starts the Vite dev server with hot reload plus the debug app. It uses a dev-only CSP from `tauri.dev.conf.json`; release builds never use it.

## Keyboard

* Alt+1 ... Alt+7: Library, Import, Editor, Playlists, Player, Export, Settings
* Ctrl+B: collapse navigation
* Player (Alt+5): see "Player keys" under Player; Ctrl+L collapses the track tree, Ctrl+F searches.
* Player waveform (click it or Tab to it): Up / Down select a tempo section, Left / Right move the selected
  change by 1/64 beat, Shift+Left / Shift+Right by one beat (limit 4 beats from where it was detected or
  added), Enter edits its BPM, Delete removes the change, `a` adds one at the playhead.
  Space and the other Player keys keep their meaning (Backspace resets the speed).
* Mix waveform (Editor) with detected tempo changes: click it or Tab to it, then Left / Right move the
  selected change by 1/64 beat, Shift+Left / Shift+Right by one beat (limit 4 beats from where it was
  detected), Up / Down select another change, Escape cancels a mouse drag.

## Track repository

The Library view manages the backing tracks stored in the track repository folder.
The default folder is `~/.local/share/calliope/`; change it in Settings > Track repository.

* `tracks/<track id>/track.json`: the track metadata (JSON, with a `schema_version`)
* `tracks/<track id>/`: the audio file and the tablature files named in `track.json`
* `tracks/<track id>/tablature.json`: the Player's choices for the tabs (file shown, lane, zoom)
* `trash/`: deleted tracks and removed tablatures; Calliope never empties it
* `calliope-repository.json`: marks the folder as a Calliope repository

To try the Library with sample data, copy `tests/fixtures/library-sample` to a new folder
and choose that folder in Settings.

Library keys: Ctrl+F search, Ctrl+E edit, Ctrl+S save, Escape cancel editing, Alt+Up / Alt+Down
move the focused track or album, Delete deletes the focused track or album (after a confirmation).

Tracks are shown in album order ("3. Hold On") and albums in the order you give them. Drag a track
between the other tracks of its album, or an album between the band's other albums, to reorder
it (not while a search is active). Imports take the order from the file's track-number tag.
Changing a track's band or album renames that band or album for all its tracks, after a
confirmation.

## Editor

The Editor view (Alt+3) mixes the stems of the track selected in the tree into a backing track.

* One lane per stem: Play (solo that stem; pressing it again ends the solo), Unmute, a volume
  slider (-60 to +12 dB, tick at 0 dB; the dB value resets it to 0 dB).
* The pinned Mix lane has Play/Pause, Stop, the position slider, the time field (type a time, or
  use the mouse wheel to nudge by 100 ms, with Shift 10 ms), the CLIP badge, Save and Normalize. Save renders the mix
  of the unmuted stems to `backings/backing.flac` (the old file goes to the trash).
* Loudness: Save writes the backing normalized to -14 LUFS (integrated loudness, ITU-R BS.1770 /
  EBU R128). When that gain would push the true peak above the -1 dBTP ceiling, the gain stops at
  the ceiling and the backing ends up quieter than -14 LUFS (there is no limiter, so nothing is
  clipped or squashed). The result line under the Mix lane says what happened, for example
  "Saved, normalized to -14.0 LUFS (gain +3.2 dB)." or "... limited by the -1 dBTP peak ceiling".
  Normalize does the same for the backing file that exists already (the variant named in "Save
  as"), without rendering the stems again: a backing within 0.1 LU of the target is left as it
  is ("Already at the target"), otherwise the file is rewritten with the same length and format and
  the old one goes to the trash. It is disabled while the variant has no file yet, and during a
  Save, another Normalize or a beat detection. While it runs the button reads Cancel, and a
  cancelled run leaves the file exactly as it was. A track open in the Player is closed when the
  file is replaced and reopens, playing the new file, when you go back to it.
* Above the Mix lane the waveform shows the mix of the unmuted stems (it follows the checkboxes and
  volume sliders a moment after the last change) with the playhead.
* "Autodetect BPM" (needs the edge-AI server in Settings; the server needs a beat tracker, see
  `src/calliope-stems/README.md`) uploads the unmuted mix, finds the beats and stores the tempo
  sections in `player.json`. The sections show as amber bars with their BPM; drag a bar or use the
  keys (see Keyboard) to fine-tune it. Cancel stops a running detection. The Player uses the same
  tempo afterwards; a track open in the Player is closed while the Editor writes it and reopens
  (with its loops) when you go back to it.
* Keys: Space play/pause, Ctrl+S save, Ctrl+F search; Tab reaches every control.
* Audio output needs `alsa-lib` (the `cpal` backend, default device) and, on PipeWire,
  `pipewire-alsa`. Tests never open a sound
  device: unit tests use `ManualBackend`, the GUI tests use `NullBackend` (builds with
  `e2e-hooks` can only use it; `CALLIOPE_E2E_AUDIO=capture:<path>` also writes what would have
  been heard to a WAV).
* To try it: copy `tests/fixtures/library-editor` to a new folder and choose it in Settings.

## Player

The Player view (Alt+5) plays the track selected in the tree (the same tree as the Library and the Editor;
Ctrl+L folds it to a narrow rail).

* "Play:" chooses the audio: the backings, the plain audio, the original mix or one stem. Changing it
  stops playback and keeps the position.
* The waveform shows the whole source, the playhead and the loops (the current loop in amber, a loop
  without an end as a start mark only). Tempo sections (from Autodetect BPM in the Editor or a typed
  tempo) show as bars labelled with their BPM; the Player edits them (see Sections below).
* Under the waveform: the Sections pane (with the BPM field in its title row), the Loops pane and Playback,
  stacked at full width (in a wide window Sections and Loops sit side by side). BPM: type a tempo (20 to 300; 0
  clears it) to place it at the playback position. The bar fields of the loops need a BPM; without one they show times.
* Sections: the tempo can change along the song. Click a section in the waveform to select it (else the
  one at the playhead is used) and drag a change's bar to move it, or use the keys (see Keyboard). Click
  a label to type that section's BPM. The Sections group has Add (a new change at the playhead, you type its
  BPM), Remove (joins the section to the previous one), x2 and /2 (for a half- or double-time detection), and Prev /
  Next (go to the start of the previous / next section, like Start while playing: playback goes on).
  The metronome follows every edit from the next beat, also while playing. The sections are saved in
  `player.json` and shown in the Editor.
* Per section (Sections group, for the selected section): the name box next to "Section 2 of 3 - 93 BPM"
  (Enter or leaving the box saves it, Escape drops the edit; it is shown in the box and spoken by the waveform; the Editor does
  not show names), "This section" Click (the section's metronome clicks; off makes the section silent)
  and Count In (six ticks over the 4 beats at this section's tempo just before it, replacing the end of the section
  before, and skipped where a repeating loop ends at the section; Play pressed anywhere in a section with
  Count In counts in at its tempo, also in the first section), and Start / End (jump to the section's
  first beat / its last frame, just before the next section; playing continues without a pause). There is no global
  metronome switch: a section clicks only when its Click is on.
* First beat: the first section starts where the music starts. The first time a track is opened with its
  first beat still at 0:00, the Player looks for the start by itself (the "Find start" button in the Sections pane
  does it again on demand: the line under the Sections shows "Finding the start..." and then
  "First beat at 0:01.200"). Drag the first bar or use the keys on it (Left / Right move it 1/64 beat, with Shift
  1 beat) to fine-tune it, from 0:00 up to one beat before the next section; the keys show the same readout as a drag for a
  moment. The "Start" field in the title row of the Sections pane takes the offset of the section under the playhead
  in 1/64 beats (from the found start; for later sections from the detected position or the previous section's
  start), clamped like
  a drag; "Find start" works in the first section. The audio before the first beat is
  dimmed in the waveform, is not played and is not exported (the Export pane says how much is left out). Tracks
  saved before this feature are unchanged until their start is found or the first bar is moved.
* Detect BPM (in the Sections pane, after "Find start"): sends up to 3 bars from the playhead to the end of the section
  the pane shows (the one under the playhead, or the one selected on the waveform, from its start), from the source
  selected in the dropdown, to the edge-AI server and sets the section's BPM to the result (playback goes on; the
  button reads "Cancel" while it runs and Cancel stops it; an edit of the section meanwhile drops the result). Less
  than 1 bar is refused. The status gives the old and the new BPM and the time range used; when the result is about
  twice or half the old BPM, it suggests /2 or x2.
* Playback: Rew / FF jump 5 s, the time field takes a time (the mouse wheel nudges by 100 ms, with Shift 10 ms), the
  slider seeks.
* Loops: "+" starts a loop at the position and ends it where the next tempo section starts (or at the end of
  the track), ">" and "<" set the start and end at the position, Prev/Next select, "-" removes. The loop Play
  button plays the current loop; Loop On repeats it, Count-In counts in before every pass.
* "To Tascam" (Loops pane) writes the current loop to a Tascam player mounted as a USB drive, as
  `MUSIC/practice/<Title> - <Band> - loop <n>.wav` (32-bit float stereo WAV, 44.1 kHz), always at the original
  speed. With the loop's Count-In on, the count-in comes first; with it off the file is exactly the loop.
  With Count-In on, a loop that starts between two beats starts at the next beat in the file, as in the Player.
  The first time, choose the drive (the folder that holds `MUSIC`); after that it is used without asking while it
  is mounted, and the folder button next to it picks another one. The number is the one in the Loops box: it can
  change when loops are added or removed, and an existing file is only replaced after a question. Eject the
  Tascam before you unplug it.
  To repeat a file on the DR-05XP (a loop, or a whole track from the Export view): MENU > PLAY SETTING > REPEAT > 1
  REPEAT, then start it from the main or the browse screen. Playback started in the PB CONT screen stops at the end of
  the file: to change the speed, set it there, go back to the main screen and start playback again; it then repeats at
  the new speed.
* Speed (Playback pane): "-" and "+" change the speed in 5 % steps from 25 % to 200 % (keys "[" and "]"), the
  box takes a whole number, Reset returns to 100 %. The pitch stays the same, positions and loops stay in song
  time, and the metronome follows. With a tempo the pane shows the BPM being played. Speed training ("Train..."
  in the Loops pane): set start %, end %, step % and repeats for a loop and switch Training on; the loop's Play
  then plays it at the start speed and moves one step after the given repeats until the end speed. Stopping the
  loop returns to the track speed. Both are saved with the track.
* Everything is saved by itself in `player.json` next to `track.json` (source, tempo sections with their settings,
  loops, position) and restored the next time the track is opened.
* Audio output and tests: as for the Editor. To try it, copy `tests/fixtures/library-player` to a new
  folder and choose it in Settings.

### Tablature

The Player shows the selected track's tab above the waveform, also for a track without audio.

* To add one: press "Browse..." (a track without a tab) or "Add tablature" and choose the file. It is copied into
  the track, as with Add in the Library, and shown. Both are disabled while the Library edits the track. Updating,
  exporting and removing tabs stay in the Library.
* Formats that are shown: Guitar Pro (`.gp`, `.gp3`, `.gp4`, `.gp5`, `.gpx`) and MusicXML (`.musicxml`, `.mxl`,
  `.xml`), up to 8 MB.
* TuxGuitar (`.tg`) and Power Tab (`.ptb`) files cannot be shown (the Library still takes them): open the file in
  TuxGuitar, save it as `.gp5` and add that file.
* Only tablature with rhythm marks is drawn. Lanes without strings, such as drums, are not offered. With several
  lanes a second dropdown chooses one; at first it is the first guitar.
* `-` and `+` zoom (50 to 200 %). The wheel and Page Up / Page Down move through the tab by whole rows. Once synced
  (below), the tab follows the music.
* "Hide panels" hides Sections and Loops, "Hide all" also the waveform and Playback; the header row then shows the
  loop and, with Hide all, playing or paused, position and speed. This is remembered for all tracks. The file shown,
  the lane of each file and the zoom are remembered per track.

#### Tab sync

"Sync tab" compares the notes of the tab with the track's stems (without stems: with the plain audio or the original
mix) and finds the time of every bar, on this computer; no server and no network. It takes a few seconds, shows its
progress, can be cancelled, and playback goes on. The result is saved per tab file in `tablature.json` and counts as
long as the tab and those audio files are unchanged. A tab that does not fit the recording is refused.

* A blue cursor shows what is heard and the row being played stays on top. Wheel or Page Up / Down while playing stops
  that; `F`, "Follow", a click on a bar or the next Play starts it again.
* A click on a bar plays from there (in a repeat: the pass nearest to the present position).
* If a bar is off, say where it starts: `D` for the bar line at the cursor, Shift + click for that bar, `U` to undo.
  The bars around it are matched again. For an exact point, pause and turn the mouse wheel over the time, with Shift
  for 0.01 s. When the recording has changed, "Sync tab" keeps the points if its files are still as long, and else
  says how many it dropped.
* Red notes mean "look here": the pitch is not heard, or the bar may be out of time or is not in the recording. **No
  red does not mean right**; most wrong bars are not marked, a riff one repeat off cannot be seen at all.
* Tabs with one guitar only and no drums are much less exact ("Few instruments to compare: check it by ear.").
  Without stems a right tab may be refused.

### Player keys

Press `?` in the Player for this list. The keys work with panels shown or hidden.

| Key | Does |
|---|---|
| Space | play / pause |
| S | stop: pause and go to the start |
| `,` / `.` | Rew / FF 5 s |
| `[` / `]` | slower / faster |
| Backspace | speed back to 100 % |
| P | play / stop the current loop |
| L, Shift+L | Loop On |
| C | Count-In of the loop |
| T | Train on / off |
| Left / Right | previous / next loop |
| N | new loop |
| B / E | mark the loop's start / end |
| Home / End | start / end of the section |
| M | metronome of the section |
| `+` / `-` | zoom the tab |
| Page Up / Page Down | move through the tab |
| D | synced tab: the bar at the cursor starts here |
| U | synced tab: undo the last point |
| F | synced tab: follow the music |
| H | hide all / show all |

A focused control keeps the keys it uses itself (a button Space and Enter; a dropdown, slider, the waveform and the
track tree also the arrows and some others). Text fields, dialogs and open lists keep every key. After a mouse click
on a button, Space plays again.

## Export

The Export view (Alt+6) copies the backing track of the track selected in the tree to the BOSS RC-5 or BOSS RC-500
loop station or to a Tascam player, or saves it as an MP3 or an OGG file. It needs `ffmpeg` and `ffprobe` and a
tempo map (set it in the Player; a track without one cannot be exported). A stem track needs a saved mix (the
Editor); a plain backing track is exported as it is.

* "to BOSS RC-5": press the button, choose the root folder of the RC-5 drive (the one that holds
  `ROLAND/`), and the file is written to `ROLAND/WAVE/<NNN>_1/<NNN>_1.WAV` (32-bit float stereo WAV).
  The Memory box (1 to 99) is the RC-5 memory number; it shows the track's remembered memory, else
  the last one used plus one (1 at first). The dialog starts in the drive you chose last.
  Eject the RC-5 before unplugging it.
* Several tracks in a row: once an RC-5 export has succeeded, the next "to BOSS RC-5" presses
  in the Export view write to the same drive without asking, as long as it is still mounted
  there (it still holds `ROLAND/`); otherwise the folder dialog opens again. The line
  "To: <folder>" under the button shows that drive, and "Change..." picks another one. The
  overwrite question is still asked. Leaving the Export view or closing the app forgets it, and
  the next RC-5 export asks again.
* "to BOSS RC-500": the same as the RC-5, with its own Memory box and a choice of
  "Track 1" or "Track 2". Memory 7, track 2 is written to `ROLAND/WAVE/007_2/007_2.WAV`
  (track 1 to `007_1/007_1.WAV`); the other track's file is never touched. The RC-500
  has its own remembered drive, its own last memory (the box suggests it plus one, with
  Track 1) and its own "To: <folder>" line and "Change...", independent of the RC-5.
  A track exported to the RC-500 shows its memory and track again when selected, and the
  Library shows an "RC-500" row. One track per memory and track: exporting to memory 7,
  track 2 removes the RC-500 entry of any other track on memory 7, track 2 (not track 1,
  and not the RC-5 entries).
* "to Tascam": writes the whole track, with the count-in, to a Tascam player mounted as a USB drive,
  as `MUSIC/backing/<Band>/<Album>/<NN - Title>.wav` (the same WAV as for the RC-5, about 21 MB per
  minute). `NN` is the track's position in the album; without a position there is no number, and
  without an album neither album folder nor number. A track without a band goes to `Unknown band`.
  Characters that a FAT drive does not allow are replaced or removed, and an existing folder is reused
  whatever its case. The drive is the one "To Tascam" in the Player uses: the first time, choose the
  folder that holds `MUSIC`; after that it is used without asking while it is mounted, across restarts.
  The line "To: <folder>" shows it and "Change..." picks another one, for both views. An existing file
  is only replaced after a question. Eject the Tascam before you unplug it. To repeat the file on the
  DR-05XP, see "To Tascam" under Player; it is the same for loops and whole tracks.
* "MP3 file" / "OGG file": choose a folder; the file is named `Band - Title.mp3` (or `.ogg`) and
  carries the title, band, album, track number and year as tags.
* Count-in: every export starts with silence, then a count-in of six ticks at the track's
  tempo (the last one half a beat before the track's first beat), then the track. The silence
  is as long as the count-in (4 beats), so the file is 8 beats longer than the track from its
  first beat on. That leaves time to get ready after pressing play on the RC-5.
* "Slow count-in (half tempo)": for fast tracks. With this switch on, the six ticks are twice
  as far apart (the count-in is 4 beats at half the tempo, 8 beats of the track) and the
  silence before them is twice as long too. The switch is remembered per track (in the
  track's `track.json`, under `exports`), so re-exporting a track keeps its choice. The line
  above the switch says which count-in will be written and how much it adds.
* An existing file is only replaced after you confirm. Cancel stops a running export and leaves
  nothing behind.
* What is remembered: after a successful export the track's `track.json` gets an `exports` entry per
  kind: the RC-5 memory number, the RC-500 memory and track, the Tascam path on the drive, or the
  MP3 / OGG file path, and the time. The Library shows them as read-only rows (RC-5, RC-500, Tascam,
  MP3, OGG; only the kinds exported) and the Export view as "Last:" lines (a long path is shortened
  there; the tooltip has all of it). Nothing else in the repository changes, and a pending edit in
  the Library is kept. If the entry cannot be saved (for example a read-only track folder) the file
  is still written and the Export view says so.
* Exporting again replaces the entry of that kind. The Memory box shows the track's remembered
  memory, so a re-export goes to the same place, and the folder dialog for MP3 / OGG starts in the
  folder of the last file of the track.
* RC-5: one track per memory. Exporting a track to a memory number that another track holds
  (after you confirm the overwrite) removes the RC-5 entry of the other track.

## Import and stem extraction

The Import view (Alt+2) > "Stem Extraction" turns a song into a new "stem" track with six
FLAC stems (vocals, drums, bass, guitar, piano, other):

1. Pick the source: a URL (anything `yt-dlp` supports), a local audio file or a local video file
   (its first audio track is used). Tracks longer than 15 minutes are refused. For a local file,
   type or paste its full path (`/...`, `~/...`, a quoted path or a `file://` link) in the path box,
   or let Browse fill it in, then press Extract or Enter. Browse opens in the folder of the path in
   the box (a file's folder, or the folder itself), else in the folder of your last local import,
   else in your home folder. **Local Directory** imports every audio file directly inside a
   folder (not its subfolders, not videos), one after another in file-name order, each with its
   own tags (the file name is the title when there is none) and without the edit step. The page
   shows `File N of M: name`, the current file's progress and the files done. A file that fails
   is listed and the next one starts. Cancel stops the current file and skips the rest; tracks
   already saved stay. At the end a summary lists the saved tracks and the failed files. A folder
   without audio files gives `Directory <dir> has no audio files`. A path that cannot be used is
   reported under the box and nothing is imported:
   * empty box: `Enter the path of a file or choose one with Browse`
   * relative path: `Enter the full path, starting with / or ~/`
   * `No file found at <path>`
   * `<path> is a folder, not a file`
   * `<path> is not a regular file`
   * `Cannot read <path>` (for example `(permission denied)`)
   * wrong kind of file: `"<name>" is not an audio file` (or `... not a video file`)
2. Check the pre-filled band, album, title, composers, year, source link and copyright.
3. Extract. The audio is converted to FLAC, uploaded to the edge-AI server (`calliope-stems`),
   separated there and downloaded; "Working..." shows the progress. Cancel stops it and nothing
   is saved. A cancelled or failed URL download can be resumed the next time you enter the same URL.

Every import first brings the song to the same loudness as the backing tracks: -14 LUFS integrated
(ITU-R BS.1770), with the true peak at most -1 dBTP and no limiter. The step is shown as "Normalizing the
audio..." and its result appears in the track details before you press Extract, for example "Normalized to
-14.0 LUFS (gain +6.0 dB)", "Normalized to -16.2 LUFS (gain +3.1 dB, limited by the -1 dBTP peak ceiling)",
"Already at -14.0 LUFS; not changed" or "Too quiet or too short to normalize; imported as is". A directory
import lists the result of each file. The stems are made from the normalized mix, and the kept original
(original.flac) is the normalized mix. The result is not stored in track.json.

Needs:

* `yt-dlp` (URL source) and `ffmpeg`/`ffprobe` on the PATH: `sudo pacman -S yt-dlp ffmpeg`.
  Settings > External tools shows what was found and its version. They are never bundled.
* A running `calliope-stems` server on your network, set in Settings > Stem extraction (for
  example `http://archserver:8765`, plain http only); "Test connection" checks it, the footer
  shows "Edge-AI: connected". Building, running and deploying the server is described in
  [`src/calliope-stems/README.md`](../calliope-stems/README.md).
* Settings > Stem extraction > "Keep the original mix with the stems" (off by default) also stores
  the normalized mix as `original.flac` in the track folder.

Where files go: the finished track is a new folder in the track repository
(`tracks/<id>/` with `track.json` plus `stems/*.flac`, and `original.flac` if kept). While a job
runs, its working files (downloads, converted audio, the normalized mix normalized.flac and its normalize.json) live in `<repository root>/import-tmp/` and
are removed when the job finishes or is discarded; only a cancelled or failed URL download is
kept there for the resume prompt. Your source files are never modified or moved. Licences of the
external tools: [`docs/licences.md`](../../docs/licences.md).

## Settings files

* `~/.config/app.calliope.gui/settings.json` (theme, repository folder, edge-AI address, keep-original, last import folder, last RC-5 drive and export folder, last RC-5 memory, RC-500 drive and memory, Tascam drive, what the Player hides)
* `~/.config/app.calliope.gui/.window-state.json`
* `~/.local/share/calliope/`: default track repository (see above)

## Version scheme

`YY.MM.BBBB`

* `YY.MM` is the UTC build date (or from `SOURCE_DATE_EPOCH` if set).
* `BBBB` is the build number, zero-padded to 4 digits:
  * `CALLIOPE_BUILD_NUMBER` env var if set (0-9999)
  * otherwise the git commit count (`git rev-list --count HEAD`)
  * otherwise 0

Example:

```bash
CALLIOPE_BUILD_NUMBER=42 cargo build --release
```

## Tests

```bash
npm test                         # whole headless suite: svelte-check, vitest, vite build, cargo test, clippy
npm run test:gui                 # GUI tests in parallel: one private X display (+ i3) per test binary
DISPLAY=:1 npm run test:gui:serial   # the same tests one after the other on an existing display
```

`npm run test:gui` (`scripts/test-gui.sh`) builds once, starts one Xvfb (or Xorg with the dummy
driver) per test binary from display `:90` up, runs each binary with `--ignored
--test-threads=1`, and prints a summary with the time per binary. It never uses `$DISPLAY`. Output per binary is in `target/gui-logs/<binary>.log`. To run one test:
`scripts/test-gui.sh -- <test name>` (the filter goes to every binary).

GUI test screenshots go to `target/gui-shots/` at the repository root. The player's visual
review sweep (dark and light, 1280x800 and 1024x640, tree shown and collapsed, inactive, active
counting in, section selected with its toggles and name, BPM overlay open, and the pane scrolled: 46
screenshots) only runs with `CALLIOPE_GUI_SHOTS=1`, e.g.
`CALLIOPE_GUI_SHOTS=1 npm run test:gui`; by default it takes one screenshot.

## Layout of this crate

Paths are relative to `src/calliope-gui/`. The workspace root holds `Cargo.toml` (members
only), `Cargo.lock`, `target/`, `docs/` and `specs/`.

```
package.json, package-lock.json    npm project of the GUI
vite.config.ts                     root: src/ui, outDir: dist/, $lib alias, vitest config
svelte.config.js                   vitePreprocess
tsconfig.json                      strict TS, paths $lib -> src/ui/lib
components.json                    shadcn-svelte CLI config
dist/                              build output of `vite build` (gitignored), embedded by Tauri
Cargo.toml, build.rs, tauri.conf.json, icons/, capabilities/
tauri.dev.conf.json                dev-only config (used only by npm run dev:app)
.taurignore                        keeps tauri dev from rebuilding Rust on frontend edits
src/*.rs                           Rust: lib (module list), main (thin binary), cli, version, gui, ipc, settings, repository, import, tools, media
src/ui/index.html                  Vite entry HTML
src/ui/main.ts                     bootstrap: CSP listener, load theme, mount App
src/ui/app.css                     Tailwind v4 + tw-animate-css + Inter font + theme tokens
src/ui/App.svelte                  shell: NavBar | view | StatusFooter, global shortcuts
src/ui/components/                 NavBar, StatusFooter, AboutDialog, ViewPlaceholder
src/ui/views/                      LibraryView ... SettingsView (one file per view)
src/ui/lib/views.ts                view registry + shortcut mapping
src/ui/lib/ipc.ts                  the only module importing @tauri-apps/api
src/ui/lib/theme.ts                applyTheme()
src/ui/lib/app-state.svelte.ts     shared rune state
src/ui/lib/utils.ts                shadcn cn() helper
src/ui/lib/components/ui/          shadcn-svelte components
src/ui/**/*.test.ts                vitest tests next to the code
scripts/                           test-gui.sh (GUI tests), tab-events.mjs (a tab file's notes as played, as JSON)
tests/                             cargo tests (cli, frontend, acceptance, gui_*); also the shared
                                   test fixtures and stubs used by calliope-lib and calliope-stems
```

Sibling crates: `../calliope-lib/` (shared library), `../calliope-tabsync/` (matches a tab with a recording) and
`../calliope-stems/` (edge-AI stem server).

To try the matching without the app (writes nothing; the first command needs Node 22.18):

```bash
node scripts/tab-events.mjs <tab file> > /tmp/events.json
cargo run --release -p calliope-tabsync --example align -- /tmp/events.json <folder with guitar.flac, bass.flac, ...>
```

The example's options (`--full-audio`, `--reference`, `--bars`) and output are described at the top of
`../calliope-tabsync/examples/align.rs`.
