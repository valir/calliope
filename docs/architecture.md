# Architecture

<!-- Maintained by the architect agent. It records the technical decisions that span
     features, so each new feature stays consistent with the previous ones. You can edit
     it too; the architect treats your edits as decisions. -->

**Paths in this document.** The repository is a Cargo workspace of four crates in
`src/calliope-gui/`, `src/calliope-lib/`, `src/calliope-tabsync/` and `src/calliope-stems/`. Paths that start with
`src/calliope-<crate>/` are relative to the repository root, and so are `target/`, `docs/` and
`specs/`. All other paths (`src/*.rs`, `src/ui/...`, `tests/...`, `build.rs`,
`tauri.conf.json`, `package.json`, `capabilities/`, `dist/`, `node_modules/`) are relative to
the GUI crate, `src/calliope-gui/`.

## Components
<!-- name | runs on | responsibility | language/stack | code location -->

| Name | Runs on | Responsibility | Stack | Code location |
|------|---------|----------------|-------|---------------|
| calliope-gui (CLI front) | Laptop | Parses arguments before any GUI init; prints `--help` / `--version` | Rust, hand-written parser (no clap) | `src/main.rs` (thin binary), `src/cli.rs` |
| calliope-gui (version) | build time + Laptop | Formats the `YY.MM.BBBB` version; shared by `build.rs` and the crate | Rust, no deps | `src/version.rs`, `build.rs` |
| calliope-gui (GUI shell) | Laptop | Tauri 2 app: main window, plugins, managed state, IPC handler registration | Rust + Tauri 2 (webkit2gtk-4.1 on Linux), `tauri-plugin-window-state` | `src/gui.rs`, `tauri.conf.json` |
| calliope-gui (IPC commands) | Laptop | All `#[tauri::command]` functions; thin wrappers over pure modules. The Player's and the Export view's commands are in their own files | Rust | `src/ipc.rs`, `src/player_ipc.rs`, `src/export_ipc.rs` |
| calliope-gui (settings) | Laptop | Loads/saves user settings (theme, repository root, edge-AI server URL, keep-original switch, the last local import folder, the RC-5 root and the MP3/OGG folder of the last exports, the last RC-5 memory, the RC-500 root and last RC-500 memory (gui-export-rc500), the Tascam root (`tascam_dir`, gui-loop-export-tascam), what the Player hides (`player_hidden`: none, panels, all; gui-tablatures), the zoom of the tablatures (`tab_zoom`); MIDI/audio later) as JSON | Rust + serde | `src/settings.rs` |
| calliope-gui (fs helpers) | Laptop | Atomic writes, no-clobber copies, file-name validation, moving to the repository trash (`FileTrash::move_in`) or keeping a hard link (copy where links fail) of a file about to be replaced (`FileTrash::link_in`), `FileStamp` (len, mtime, dev+ino of a regular file: "unchanged since" checks), FNV-1a revisions | Rust, std only | `src/fsutil.rs` |
| calliope-gui (track metadata) | Laptop | `track.json` schema (version 2: track type, stems, optional `position` / `album_position` read leniently, a backing variant's optional `loudness` record read leniently), validation, v1→v2 migration in memory, `apply_patch` (band/album/positions), ids (UUIDv7), RFC 3339 timestamps, the content `revision` (FNV-1a of the canonical JSON without `exports`) | Rust + serde, `uuid` | `src/track_meta.rs` |
| calliope-gui (track repository) | Laptop | Repository layout, scan, save transaction (incl. the main track's positions), delete-to-trash, batch delete (`delete_tracks`: each track on its own, failures reported), revision-checked field patches in two phases (`prepare_patches` refuses the whole batch on any conflict, `commit_patches` writes only changed tracks, one after the other: a track whose write fails is reported in `failed` with its reason and the rest are still written, with no rollback, so a failure can leave mixed old/new positions; the frontend reloads the library after a reported failure so the user sees the real state; `apply_patch` holds only the fields the patch sets to the strict text rules and the rest of the track to the read-level rules, so hand-edited padded names do not block a reorder), export, staged (atomic) creation of new tracks, the export info: `TrackRecord.exports`, `record_export` (one kind's entry, written at the JSON level) and `clear_rc5_holders` (the other tracks naming an RC-5 memory; each on its own, failures reported); the export's slow count-in switch: `TrackRecord.slow_count_in`, `set_slow_count_in` (`exports.slow_count_in` only, JSON level, no write when unchanged; gui-export-slow-count-in); the backing writes: `save_backing` (with the variant's `loudness` record), `replace_backing_audio` (Normalize: variant and `FileStamp` checks, old file hard-linked into the trash, part renamed over the name, `track.json` written, undone by renaming the trash link back) and `record_backing_loudness` (record only, `modified` kept) | Rust, pure (no Tauri) | `src/repository.rs` (+ `src/repository_tests.rs`) |
| calliope-gui (file dialogs) | Laptop | Native open/folder/save dialogs opened from Rust (tablatures, repository root, exports (track folder, RC-5 root, RC-500 root, Tascam drive, MP3/OGG folder), import audio/video/directory); pick tokens; scripted picker for e2e (`e2e-hooks` feature) that also records each request's start folder | Rust + `tauri-plugin-dialog` | `src/picker.rs` |
| calliope-gui (local source paths) | Laptop | Typed/pasted local paths for the import (trim, quotes, `~/`, `file://`), the file and folder checks with exact messages, the audio/video extension lists, the dialog's start folder (`browse_start`: typed path's folder > last import folder > home) and the audio files directly inside a folder (`list_audio_files`, name order) | Rust, pure (std + `url`) | `src/local_source.rs` |
| calliope-gui (import temp space) | Laptop | `<root>/import-tmp/` job folders, resume lookup, safe cleanup (the normalizing step's files live in the same folders; gui-import-normalize) | Rust, pure | `src/import_tmp.rs` |
| calliope-gui (external tools) | Laptop | Finds `yt-dlp`/`ffmpeg`/`ffprobe` on `PATH`, version checks; runs them with `calliope_lib::process` (the export also checks `ffmpeg -encoders` for libmp3lame / libvorbis) | Rust | `src/tools.rs` |
| calliope-gui (media) | Laptop | ffprobe JSON → audio check/duration/tags → `TrackEdits`, track-number tag → album position (`position_from_tags`); ffmpeg → FLAC 44.1 kHz stereo | Rust, pure | `src/media.rs` |
| calliope-gui (download) | Laptop | URL validation/normalisation (`url` crate), yt-dlp args, progress/error parsing, `info.json` mapping | Rust | `src/download.rs` |
| calliope-gui (import job) | Laptop | The single import job: state machine, events, cancel, shutdown; the preparation ends with the normalizing step (gui-import-normalize: `normalize_step`, phase `normalizing`, the result in `ready`, the snapshot and saved batch items; pace knob `with_normalize_pace`); the directory batch (one job in the same slot that runs each file's preparation + extraction in turn, without the edit pane) | Rust, pure (std threads) | `src/import_job.rs`, `src/import_batch.rs` (child module) |
| calliope-gui (import normalize) | Laptop | gui-import-normalize: brings the converted `audio.flac` of an import to -14 LUFS / at most -1 dBTP with the backing rule (`loudness::decide`, `Purpose::Normalize`): measure (`backing_render::measure_mix`), unchanged cases keep `audio.flac`, otherwise a 24-bit scaled copy `normalized.flac` (`render_flac`, part file + rename); the `normalize.json` marker and `resume` (a valid marker is reused, so a resumed import never normalizes again); cancel, progress 0..0.4 measuring, 0.4..1 writing | Rust, pure (no Tauri) | `src/import_normalize.rs` (+ `src/import_normalize_tests.rs`) |
| calliope-gui (stem audio) | Laptop | FLAC stem probing/compatibility rules, decoding into memory as 16-bit for playback, full-precision streaming reader for rendering (also reads a backing for Normalize; `channels()`, `md5()` from STREAMINFO), the empty-stem decision for imports (`check_stem` over `calliope_lib::flac_level` with early stop at 15 s, `check_reported` for server-reported audible time, `EMPTY_STEM_MIN_AUDIBLE_MS = 15_000`) | Rust, `claxon`, `calliope-lib` | `src/stem_audio.rs` |
| calliope-gui (mixer) | Laptop | Pure mixing shared by playback and Save: dB gains (-60 = Off .. +12), unmuted, mono->stereo, `sum` (unclipped, for the loudness measurement), `mix` (= sum + hard clip with clipped-sample count), quantise | Rust, std only | `src/mixer.rs` |
| calliope-gui (transport) | Laptop | Play/pause/stop/seek state machine with the 0.3 s scrub-resume rule; time injected | Rust, pure | `src/transport.rs` |
| calliope-gui (audio output) | Laptop | `OutputBackend` trait: `CpalBackend` (default device), `NullBackend` (paced, optional WAV capture; the only backend in `e2e-hooks` builds), `ManualBackend` (unit tests) | Rust, `cpal` (ALSA on Linux) | `src/audio_out.rs` |
| calliope-gui (WAV writer) | Laptop | Float32 stereo WAV with exactly a 16-byte `fmt ` and a `data` chunk (44-byte header patched on finish); used by the capture backend and the RC-5 / RC-500 / Tascam exports | Rust, std only | `src/wav.rs` |
| calliope-gui (editor engine) | Laptop | Editor sessions: load stems, lock-free render callback, transport, transient solo, clip indicator, events, remembered mixes, one backing job slot (Save or Normalize, `JobKind`; shared cancel/shutdown; the `PlayerGate` and the test pace it passes to the jobs), the mix waveform (0.3 s debounce, worker thread), the session's tempo map, the beat-detection job's start/cancel/outcome | Rust (std threads) | `src/editor.rs` (+ `src/editor_tests.rs`) |
| calliope-gui (mix waveform) | Laptop | `mix_peaks` (2048 max-abs buckets of the checked stems' mix, the playback mixer's maths, cancellable) and `Debounce` (restartable 300 ms deadline, injected `Instant`s) | Rust, pure | `src/mix_waveform.rs` |
| calliope-gui (tempo detection) | Laptop | Beats + downbeats (from the edge-AI server) → tempo sections: glitch repair, optimal segmentation (sections ≥ 1 bar, > 4 % apart), absorbing glitch sections and folding 2x/0.5x octave errors into the neighbour's tempo, BPM per section (0.1), anchor on the first downbeat, each change snapped to the previous section's 1/64-beat step and recorded as detected; `piece_bpm` (gui-section-bpm-detect): one BPM from the beats of a short piece (≥ 1 bar of beats, 4 at most and 3 at least, every interval within 15 % of the median, least-squares period, 0.1, folded into 20..300) | Rust, pure | `src/tempo_detect.rs` |
| calliope-gui (first beat) | Laptop | Finds where the music starts (`find_start`: 10 ms power envelope, threshold 30 dB below the loudest 50 ms, 3 of 5 windows above it, 1 ms refinement 6 dB lower; 0.0 when nothing rises) and which file to analyse (`analysis_source`: first backing variant, else `audio`, else `original`, else the loaded source) | Rust, pure | `src/first_beat.rs` |
| calliope-gui (tempo store) | Laptop | `TempoStore` (load/replace a track's tempo map): `FileTempoStore` on `player.json`; the app's `PlayerTempoStore` works under the `PlayerHost` lock: `load` flushes an open Player session first, `replace` flushes and closes it (`PlayerManager::release`) before writing the file | Rust | `src/tempo_store.rs`, `src/player_ipc.rs` |
| calliope-gui (beat detection job) | Laptop | Renders the drums + bass + guitar stems (`other` without a guitar, else all stems) at unity gain to a part file, uploads it to `POST /v1/beats`, waits, fetches and validates the beats, derives the sections, saves them through the `TempoStore`; phases, cancel, cleanup. Its server part (`check_beats_server`, `upload_and_wait`, `client_stop`) is shared with the section BPM job | Rust (own std thread) | `src/beat_detect.rs` (+ `src/beat_detect_tests.rs`) |
| calliope-gui (section BPM detection) | Laptop | gui-section-bpm-detect: the piece (`piece`: from the playhead, 3 bars at the section's BPM, cut at the section's end, refused under 1 bar), the ×2/÷2 hint (`hint`, ±8 %), `encode_piece` (a slice of the Player's in-memory PCM of the selected source → 16-bit FLAC with `flacenc`), the job thread (health, part file in the track folder, `POST /v1/beats`, wait, fetch, `piece_bpm`; phases, cancel); never touches the manager | Rust (own std thread) | `src/section_bpm.rs` (+ `src/section_bpm_tests.rs`) |
| calliope-gui (backing render) | Laptop | Offline render of the mix to FLAC and the save job: pass 1 `measure_mix` (unclipped sum → loudness meter), the normalization gain folded into the stem gains, pass 2 `render_flac` (clip, quantise, encode, STREAMINFO MD5), commit through the `PlayerGate` and the repository lock; the `PlayerGate` trait (`NoPlayer` default) | Rust, `flacenc` | `src/backing_render.rs` (+ `src/backing_render_tests.rs`) |
| calliope-gui (loudness) | Laptop | gui-backing-normalize: ITU-R BS.1770-4 integrated loudness and true peak (`Meter` over `ebur128`, the only module naming it), target -14 LUFS / ceiling -1 dBTP / 0.1 LU tolerance, `decide` (gain = min(target - L, ceiling - TP); untouched / too-quiet rules), `db_to_gain`, the IPC `LoudnessResult` and the `track.json` record builder | Rust, pure, `ebur128` (MIT) | `src/loudness.rs` (+ `src/loudness_tests.rs`) |
| calliope-gui (backing normalize) | Laptop | gui-backing-normalize: the Normalize job for the variant shown in "Save as": file checks, the record shortcut (same target/ceiling and STREAMINFO MD5), measure, scaled copy to a part file with `render_flac`, atomic swap through the `PlayerGate` and the repository lock, or a record-only write; cancel, pace | Rust (own std thread) | `src/backing_normalize.rs` (+ `src/backing_normalize_tests.rs`) |
| calliope-gui (loop cut) | Laptop | gui-loop-export-tascam: what a loop covers in its source, as pure functions the Player's session and the loop export share (`frame_of_ms`, `boundary_ms`, `beat_lead`, `loop_cut` -> `LoopCut {from, frames, count_in}`): frame rounding, the first-beat floor, and with the loop's Count-In the 4-beat count-in and a start at the next beat; `EXPORT_RATE` = 44.1 kHz; `LoopTake` (track, loop number, source file, cut), built by `PlayerManager::loop_take(id)` | Rust, pure | `src/loop_cut.rs` |
| calliope-gui (export rules) | Laptop | Which file a track exports (first backing variant, else `audio`) or why not, RC-5 memory numbers and paths, RC-500 paths (`rc500_target(base, n, track)` = `ROLAND/WAVE/0NN_<track>/0NN_<track>.WAV`, `parse_track`, `rc500_slot_for`: the recorded memory + track, else last RC-500 memory + 1 and track 1; gui-export-rc500), `ExportKind` (`rc5`, `rc500`, `mp3`, `ogg`, `tascam` = a whole track, `tascam-loop` = one loop; `is_looper()` = RC-5 or RC-500, `is_tascam()` = both Tascam kinds, `writes_wav()` = a looper or Tascam, `device()`), the Tascam's folders and file names (`has_music`: a folder named exactly `MUSIC`, found by listing; `fat_name`: a FAT-safe folder or file name, empty for `.` and `..`; `child_dir(parent, name)`: the exact entry, else a folder equal ignoring case, else a new one; `practice_dir`; `tascam_file_name`: `<Title> - <Band> - loop <n>.wav` (gui-loop-export-tascam); `tascam_track_target(base, track)` = `MUSIC/backing/<Band>/<Album>/<NN - Title>.wav`, `Unknown band` without a band, no album folder and no number without an album, the track id without a title; gui-export-tascam), MP3/OGG file names, output rate/channels per target, tags, ffprobe stream info, ffmpeg encoder list, memory suggestion (`memory_for`: the track's recorded memory, else last used + 1), dialog start folder (`file_start_dir`: the recorded file's folder for MP3/OGG, else the remembered one), the quick folder check (`quick_rc5_dir`, used by both looper kinds: the frontend's `reuse` equals the remembered quick folder of that kind, which is still a folder with `ROLAND/`; gui-export-rc5-quick) | Rust, pure | `src/export_rules.rs` |
| calliope-gui (export record) | Laptop | The `track.json` `exports` object: `TrackExports` (`rc5` {memory, at}, `rc500` {memory, track, at} (gui-export-rc500), `tascam` {path, at} with the path relative to the drive (gui-export-tascam), `mp3`/`ogg` {path, at} with absolute paths), lenient read, JSON-level `set` / `clear_rc5` / `clear_rc500` that touch nothing else; the slow count-in key `slow_count_in` (`slow_count_in` reads only `true`, `set_slow_count_in` removes the key when off and an emptied `exports`; not part of `TrackExports`; gui-export-slow-count-in) | Rust, pure (serde_json) | `src/export_record.rs` |
| calliope-gui (export audio) | Laptop | The export count-in in exact frames (`count_in_plan(map, rate, slow)`: lead silence as long as the count-in, then the count-in of 4 beats, or 8 beats with the slow count-in (`SLOW_SPACING = 2`, gui-export-slow-count-in), then the original; 6 ticks at `silence + first + {0, 1, 2, 2.5, 3, 3.5}·f` beats, the first beat half a beat (slow: one beat) after the last tick; with a set first beat the decoded audio before it is dropped (`skip_frames`), so the file is silence + count-in + the audio from the first beat; `LEAD_BEATS` / `TICK_BEATS` come from `metronome.rs` and are unchanged for the Player), tick mixing, ffmpeg decoder/encoder argv, the pipeline ffmpeg decode → Rust lead + ticks → WAV writer or ffmpeg encoder stdin, cancel; what goes into the output is a `Layout {lead_frames, skip_frames, take_frames, ticks}`, made from the export count-in (to the end of the source) or from a `LoopCut` (the decoder is stopped once `take_frames` are written; gui-loop-export-tascam) | Rust (std threads), external `ffmpeg` | `src/export_audio.rs` |
| calliope-gui (export job) | Laptop | One export at a time: single-use plans from the chosen folder, part file in the destination + rename, folders it created removed on failure/cancel, the `on_done` hook after the rename (remembers the memory of the looper kind, records the export info and clears other RC-5 holders of the memory, or other RC-500 holders of the memory + track; its `Recorded` result goes into `done` and the snapshot), events, snapshot/watch, shutdown; the in-memory quick folders, one per looper kind (`rc5_quick`, `rc500_quick`, `quick_dir(kind)`: the base of the last successful export of that kind or the last folder accepted by its Change...; never persisted; gui-export-rc5-quick, gui-export-rc500); `check_looper_base(kind, ...)` / `check_rc5_base` (not-folder / no-roland (the message names the device) / inside-repo); the RC-500 is the RC-5 path with `0NN_<track>` (every RC-5 rule applies to `is_looper()` kinds); `start(token, overwrite, tempo, slow, ...)`: the count-in is computed at start from the tempo map and the track's slow switch as they are then; `plan_loop(LoopPlanInput)` plans a `tascam-loop` export, which keeps the `LoopTake` read at prepare and ignores tempo and slow switch; a loop that ends more than 100 ms short fails; `check_tascam_base` (not-folder / no-music / inside-repo; the file's folder must not lead into the repository either); for a Tascam kind only folders below `MUSIC` are created (`practice`, or `backing`, band and album), and on failure/cancel those this job itself created are removed, deepest first, only while empty (gui-loop-export-tascam, gui-export-tascam); `Finished.base` is the planned folder, from which the record takes the Tascam path on the drive | Rust (own std thread) | `src/export_job.rs` (+ `src/export_job_tests.rs`) |
| calliope-gui (tempo map) | Laptop | Tempo segments, beat grid in 1/64-note ticks (16 per beat, `beats_per_bar` default 4), ms<->tick, snapping, "set BPM at position", beats in a range, loop boundary re-snapping; detected changes (`Segment.detected_ms`) and placed changes (`Segment.on_beat`, added or moved in the Player) both start their section on a beat: beat-rounded tick base, stretched last beat. Section operations: `move_change` (1/64-beat steps of the left tempo; detected: ±256 from the detected position, widened to the current offset; others: counted from the left section's start, no limit), `set_section_bpm`, `scale_section` (×2/÷2), `add_change` (on the split section's 1/64-beat grid), `remove_change`; every section ≥ 1 beat of its own tempo; `set_change_offset` (the Editor's, detected only). The first beat (gui-first-beat): `Segment.found_ms` on the first segment = the first beat is *set* (`first_beat_set`, `play_start_ms`: its start when set, else 0), `needs_first_beat` (start exactly 0.0, not set), `first_beat_limits` (0 .. next section or track end − 1 beat), `place_first_beat` (Find start), `move_first_beat` (1/64-beat steps of the first section's tempo from `found_ms`, else from the old start, which becomes `found_ms`; edges land exactly on 0 and the limit); moving it makes the second segment a placed change and leaves the other starts alone; `section_jump_ms(0, Start)` = `play_start_ms`. Per-section settings `Segment.meta: SectionMeta {name, metronome, count_in}` (flattened; carried through edits, Remove drops the joined section's; `SectionMeta::default()` = what a missing key means (Click on), every newly created section uses `SectionMeta::new_section()` = Click off (gui-player-transport): the first BPM, a BPM-box split, Add, `tempo_detect`, and `with_play_settings_of` turns every Click off and carries only the old first Count In), `nearest_beat_ms(ms, end_ms)` (gui-player-transport: the nearest beat of `beats_in`, the metronome's grid, inside 0..end; ties go to the earlier beat; `None` without a tempo), `set_section_flags`, `set_section_name`, `section_jump_ms` (start, or end; the player lands End on the last frame inside the section) | Rust, pure | `src/tempo_map.rs` |
| calliope-gui (player state) | Laptop | `player.json` schema 7 (reads 1-7, migrating the old global metronome of 1-4; `found_ms` kept on the first segment only; lenient read, strict write, newer schema read-only), the track speed (stored as a factor 0.25..2.0, used as a whole percentage), loop list operations (a new loop ends at the next tempo section or the track end), per-loop speed-training settings (Training on also sets Loop On; Loop On off ends Training), ten bookmarks (gui-player-bookmarks: stored as times, their beat worked out on use), source choice rule, load/save | Rust + serde, pure | `src/player_state.rs` |
| calliope-gui (speed rules) | Laptop | Speed percentages (25..200, `-`/`+` to the next multiple of 5, typed whole numbers), factor ↔ percent, speed-training settings (`Training`: on, start, end, step, repeats; validation) and their pass schedule (`pass_speed`, `progress`) | Rust, pure | `src/speed.rs` |
| calliope-gui (time-stretch) | Laptop | `Stretcher`: real-time time-stretch with the pitch kept (stereo f32), latencies, the alignment rule (seek pre-roll ending at target + input latency, discard the output latency); no allocation after `new` | Rust over `signalsmith-stretch` (MIT; vendored Signalsmith Stretch C++, MIT) | `src/stretch.rs` |
| calliope-gui (player sources) | Laptop | Dropdown entries of a track (backing variants, `audio`, `original`, stems), decoding one into memory (FLAC: `claxon`; other formats: external `ffmpeg` piped to memory), waveform peaks (2048) | Rust | `src/player_source.rs` |
| calliope-gui (metronome) | Laptop | Synthesised click (own sound), count-in plan (at `bpm × speed`), placing clicks in an output block, `section_clicks` (the song's click list: beats of sections whose metronome is on, with each section count-in replacing the clicks before that section; skipped at the end of a repeating loop) | Rust, pure | `src/metronome.rs` |
| calliope-gui (tablatures) | Laptop | `tablature.json` schema 1 (active tab, lane per tab, and each tab's `sync`; lenient read, unknown keys kept, newer schema never overwritten) and its commands: the bytes of a listed tab (at most 8 MiB), the view state, adding a tab from the Player. Knows nothing about what is inside a tab (gui-tablatures) | Rust + serde | `src/tablature_state.rs`, `src/tablature_ipc.rs`, `Repository::add_tablature` |
| calliope-gui (tab renderer) | Laptop (webview) | `tab-sheet.ts`, the only module that knows alphaTab: parses a tab, lists its lanes, lays one lane out as whole rows, draws a row, gives the place of each bar. `tab-svg.ts` makes a row's SVG safe and CSP-clean; `tab-format.ts` recognises the format by the first bytes; `tab-paging.ts` holds the paging and zoom rules (gui-tablatures) | TypeScript + `@coderline/alphatab` (MPL-2.0), loaded on demand | `src/ui/lib/tab-*.ts` |
| calliope-tabsync (tab matching) | Laptop | gui-tablature-sync: finds the time of every played bar of a tab in the track's stems: checks the untrusted events, audio and tab features at 50 frames per second, tempo and key search, coarse pass (5 per second, with jumps at bar lines) and fine pass of dynamic time warping, bar times, the "does it fit" limits, red notes (`judge`), points set by hand. Pure: samples in, times out; no files, no Tauri. A crate of its own for `opt-level = 3` in dev and tests; feature `synth` = the generated test band | Rust, `realfft` (MIT) | `src/calliope-tabsync/` |
| calliope-gui (tab sync) | Laptop | gui-tablature-sync: the sync job (one at a time, own thread, progress, cancel, keeps the features of the last synced tab), its commands, and the `sync` entry of a tab in `tablature.json`, bound to the content of the tab and of the audio files | Rust | `src/tab_sync_job.rs`, `src/tab_sync_ipc.rs`, `src/tab_sync_store.rs` |
| calliope-gui (tab following) | Laptop (webview) | `tab-events.ts`: a tab as events in played order, by alphaTab's `MidiFileGenerator`; `tab-follow.ts` (pure): which bar at which time, which pass; `tab-sync.svelte.ts`: state of the sync and the heard position between transports; `SyncButton.svelte`: button, panel, question; `tab-marks.ts`: cursor, tint and point markers under a row; clicks and red notes in `TabRows.svelte` / `tab-sheet.ts`. `scripts/tab-events.mjs` writes a tab file's events (Node 22.18) | TypeScript | `src/ui/lib/tab-{events,follow,marks,sync.svelte}.ts`, `src/ui/components/player/SyncButton.svelte`, `scripts/tab-events.mjs` |
| calliope-gui (player engine) | Laptop | Player sessions: one decoded source, a callback-owned `Engine` (playback, count-in, loop repeats, metronome, fades; bypass mode at 100 % and stretch mode otherwise: song-time timeline delayed by the stretcher latency, clicks and wraps placed at the heard song position, crossfade into stretch mode; the speed-training run with per-pass speeds switched at the loop start) fed by a bounded command channel, the track speed (`speed` actions, refused during a training run), transport + scrub rule, events, debounced `player.json` writes, `edit_sections(id, SectionEdit)` (Player tempo-section edits, section flags and names applied live: new click grid, loops re-snapped, debounced write; stale-index guard), `jump_section` (instant jump to a section's start or last bar), `jump_to(id, ms, beat)` (gui-player-transport: To start and the waveform click; an instant `Cmd::Jump`, to the nearest beat when `beat` and there is a tempo, clamped to the song and the floor), the grid sent to the engine is `section_clicks` (re-sent when the repeating loop changes; the engine's metronome flag only means "has a tempo" since gui-player-tempo-sections phase 3), the Play pre-roll comes from the Count In of the section under the playhead and loop Play's from the loop's Count-In, `release(id)` (flush + close + `closed` event when the Editor writes the tempo), `release_for_audio(id)` (the same before a backing file is replaced: no newer-schema refusal, read-only sessions close without a flush, a pending open of the id is cancelled; the app's `PlayerFileGate` in `player_ipc.rs` runs the file swap inside the same `PlayerHost` lock), `finish_open` re-reads a `player.json` changed since its off-lock load; the playback floor (gui-first-beat): every position the manager sets is clamped to the first beat when it is set (`Session::floor`, loop starts too, the end-of-track restart; the engine gets it as `Cmd::SetStart`), `place_first_beat(id, ms, Auto|Button)`, `first_beat_input`, the first bar's move (`SectionEdit::Move` index 0); the section BPM detection run (gui-section-bpm-detect, child module `player_bpm`): owned by the session (dropped = cancelled with it), started with refusals checked under the lock, cancelled at once, reaped in `tick` and applied through `edit_sections(SectionEdit::Bpm)` only when the section is unchanged; snapshot `read_only` and `bpm_detect`; `loop_take(id)` (gui-loop-export-tascam: the current loop of the selected source for an export, refused without a session, while a source loads, without a loop or without its end) | Rust (std threads) | `src/player.rs`, `src/player_bpm.rs` (+ `src/player_tests.rs`) |
| calliope-gui (frontend) | Laptop (embedded webview) | Navigation shell, views (Library: track tree (album / track order, "3. Title" labels; Library only: pointer drag and drop and Alt+Up/Down reordering, a Delete icon button and the Delete key for tracks and albums) + track pane (read-only Position; read-only export rows "RC-5" / "RC-500" / "Tascam" / "MP3" / "OGG" for the kinds recorded; band/album edits rename the whole band/album after a confirmation, planned by `library-rename.ts`); Import: stem extraction steps (the source page and the batch progress show the Normalizing step with a bar; the edit pane's Loudness row and the batch lists show the import's loudness result, `importLoudnessText` in `loudness-format.ts`; gui-import-normalize); Editor: shared track tree + stem mixer + Mix lane with the mix waveform (tempo sections, draggable changes), Autodetect BPM, and the Save row (Save, Normalize (gui-backing-normalize), the target or the progress; the running job's button reads Cancel; the loudness result line); Player: shared track tree (Ctrl+L rail) + header row (source dropdown, title, status of hidden panels, all the pane's messages), tablature box (gui-tablatures; sync button, cursor and red notes: gui-tablature-sync), canvas waveform (loops + editable tempo sections incl. the first bar: a click outside markers and labels selects the section and jumps to the nearest beat, or to the clicked position without a tempo (gui-player-transport, Player only, `onseek`); drag, keys (the drag readout also shows for key moves, 1.5 s after the last key), BPM label overlay; the lead-in before a set first beat dimmed, also in the Editor), under the waveform three full-width groups, one below the other: Sections, two rows (gui-loop-export-tascam): the BPM group, the section name box and the Start controls, then Add, Remove, ×2, ÷2, Prev, Start, End, Next (gui-first-beat-tuning: Prev / Next jump to the neighbouring section's start); the section's Click / Count In toggles and the status, then the message line; the Start controls are the target section's offset field (1/64 beats from the drag readout's reference, unit "/64", with the time), Find start (first section only) and Detect BPM (gui-section-bpm-detect: the section under the playhead; it reads Cancel while running; status in the message line); no global metronome; then Loops, two rows: the loop list and range, then Play, Loop On, Count-In, "Training…" (opens the speed-training popover), "To Tascam" (Cancel while a Tascam export of either kind runs; a whole track shows only "Exporting track... <p> %", never its result) with its folder button, and the status (loop error, export progress, training progress or short export result); a container query on the control area (1760 px) puts Sections and Loops side by side in wide windows; the pane's messages, including the full export result (`loop-export.svelte.ts`), show in the header row, then Playback at the bottom (transport: To start, Rew, Play/Pause, FF, the time box and the slider (gui-player-transport); then the Speed group: `-`, % box, `+`, Reset and the played-BPM readout, wrapping to a second line in narrow panes); the Player's keys from `player-keys.ts`); Export: shared track tree (read-only) + export pane (band/album/title, source and count-in lines, the "Slow count-in (half tempo)" switch under them (gui-export-slow-count-in: per track, saved at once, disabled while a dialog, an overwrite question or an export is open), the "Export..." group, a two-column grid (gui-export-rc500; one column below a 576 px wide group): to BOSS RC-5 | to BOSS RC-500 (with the Track 1 / Track 2 radios), each with its Memory row (the box filled from the track's record, and Change... once that kind has a quick folder), its reserved "To: <folder>" row (gui-export-rc5-quick: the folder the next export of that kind uses without the dialog, during this visit of the view) and its "Last: ..." line; then Tascam ("to Tascam", with Change... and "To: <drive>" while a drive is in use (`ex.tascamDir`, from `export_info`, a plan or Change...), and its "Last: ..." line) | MP3 file and OGG file side by side over their two "Last: ..." lines; the Tascam, MP3 and OGG "Last:" lines take two lines at most, a path over 50 characters loses the end of its folder part (`shortPath` / `lastShort`, `export-format.ts`) and the whole text is the tooltip (gui-export-tascam); the result of a `tascam-loop` job is not shown here; the `export geometry` probe for GUI tests; progress + Cancel, result line, the "export info wasn't saved" line, overwrite confirmation); Settings), theme, keyboard shortcuts (Alt+1..Alt+7) | Svelte 5 + TypeScript + Vite 8, shadcn-svelte (bits-ui, Tailwind v4), Inter font; built to `dist/` and embedded at compile time | `src/ui/` |
| calliope-lib (shared lib) | Laptop + archserver | "calliope-stems API v1" types, validation (incl. the beats document, `check_beats`), FLAC STREAMINFO parser, FLAC audible-time scan (`flac_level`: 100 ms windows, RMS of the loudest channel above `AUDIBLE_LEVEL_DBFS = -40`, integer sum-of-squares comparison, peak for display; no 15 s decision), HTTP client (feature `client`), child-process runner (argv only, process group, PDEATHSIG, cancel; stdin closed, or piped with `spawn_with_stdin`). No Tauri/GTK | Rust; `serde`, `libc`, `claxon`, `ureq` 3 without TLS (feature) | `src/calliope-lib/` |
| calliope-stems (edge-AI stems service) | archserver (LAN), deployed by hand as a systemd user unit | HTTP server for "calliope-stems API v1": validates FLAC uploads (≤ 15 min), queues jobs (1 running), runs a configurable separator command, measures each stem's audible time, serves the stems, cleans up; beat jobs (`POST /v1/beats`) run a configurable beat-tracker command in the same queue; `--measure FILE...` prints audible times without starting a server. No Tauri/GTK; the GUI doesn't depend on it | Rust; `tiny_http`, `calliope-lib` | `src/calliope-stems/` |
| separator adapter | archserver | `<sep> <input.flac> <out_dir> <model>` → `<out_dir>/<stem>.flac`; the real one runs the owner's audio-separator venv with `htdemucs_6s` (frees VRAM from Ollama first) | bash | `src/calliope-stems/separators/audio-separator.sh` |
| yt-dlp, ffmpeg, ffprobe | Laptop | External executables, installed by the user, never bundled | upstream | system `PATH` |
| audio-separator, Demucs, PyTorch | archserver | The real separation model, the owner's existing install in `~/edge-ai/stems/.venv`; never bundled, never run by tests | upstream (Python) | outside this repo |
| beat-tracker adapter | archserver | `<tracker> <input.flac> <out_dir>` → `<out_dir>/beats.json`; the real one runs Beat This! (`Audio2Beats`, checkpoint `final0`, CUDA with CPU fallback) from the beats venv | bash + embedded Python | `src/calliope-stems/trackers/beat-this.sh` |
| Beat This! (beat-this 1.1.0, MIT code and weights), PyTorch, soundfile | archserver | The beat/downbeat model, the owner's install in its own venv `~/edge-ai/beats/.venv`, checkpoint `~/edge-ai/beats/models/final0.ckpt`; never bundled, never run by tests | upstream (Python) | outside this repo |
| test stand-ins | dev machine | `tests/support/stub-separator` (canned stems, failure modes; copies each input to `<work dir>/stub-inputs/NNN.flac` when that folder exists, gui-import-normalize) and `tests/support/stub-beat-tracker` (beats computed from the input's duration: two tempos 120→90, steady, any tempo `bpm:<v>`, irregular, failure modes; copies its input to `stub-tracker-last.flac` next to its mode file) used with the real `calliope-stems` on 127.0.0.1; `tests/support/bin/yt-dlp` (fake downloader) | bash / Python 3 stdlib | `tests/support/` |

## Interfaces
<!-- Between components and with external gear: protocol, message/data formats, timing. -->

- **Command line**: `calliope-gui` (no args) opens the GUI. `--help` prints the help text to
  stdout and exits 0. `--version` prints `calliope-gui YY.MM.BBBB\n` and exits 0. Any other
  argument prints a message plus help to stderr and exits 2. The CLI path never initialises
  GTK/Tauri, so it works without a display.
- **Version string**: `YY.MM.BBBB`. `YY.MM` is the UTC build date (`SOURCE_DATE_EPOCH` is
  used if set). `BBBB` is `CALLIOPE_BUILD_NUMBER` if set (0..=9999), else
  `git rev-list --count HEAD`, else 0, zero-padded to 4 digits. `build.rs` exposes it as the
  compile-time env `CALLIOPE_VERSION`. The Cargo/Tauri package version is separate (semver,
  currently `0.1.0`).
- **Rust <-> frontend (Tauri IPC)**. The pattern every feature follows:
  - Rust: commands live in `src/ipc.rs` as thin `#[tauri::command]` wrappers that delegate to
    pure, unit-tested modules (e.g. `src/settings.rs`), and are registered in `src/gui.rs` with
    `tauri::generate_handler![...]`. They use snake_case names. Fallible commands return
    `Result<T, String>`, with a human-readable error. Shared state is `app.manage(...)`'d in
    `setup` and taken as `tauri::State<'_, T>`. Payload types derive serde
    `Serialize`/`Deserialize`; enums are lowercase strings.
  - Frontend: `src/ui/lib/ipc.ts` is the **only** module importing `@tauri-apps/api`. It has
    one typed wrapper per command, with TS types mirroring the Rust types. Components call the
    wrappers, never `invoke` directly, and tests fake IPC with `@tauri-apps/api/mocks`.
  - Permissions (ACL): `build.rs` declares an app manifest
    (`tauri_build::Attributes::app_manifest(AppManifest::new().commands(&COMMANDS))`), which
    autogenerates `allow-<command>` permissions into `permissions/autogenerated/` (gitignored).
    `capabilities/main.json` grants exactly those to window `main`, local origin only. No
    `core:*`, `dialog:*` or `fs:*` permission is granted: plugins are used from Rust only.
    **Every new command** must be added in three places: `generate_handler!` in `src/gui.rs`,
    `COMMANDS` in `build.rs`, and `capabilities/main.json`. A static test in `tests/frontend.rs`
    checks they match.
  - Commands that do file IO or open dialogs are `async`, and their blocking work runs in
    `tauri::async_runtime::spawn_blocking`. Command argument names are single words (Tauri maps
    JS camelCase to Rust snake_case).
  - Commands today: `app_version() -> String` (same value as `--version`),
    `get_settings() -> Settings`, `set_theme(theme) -> Result<Settings, String>`,
    `frontend_log(message)` (prints `calliope-ui: <message>` to stderr); repository:
    `get_repository() -> RepoInfo`, `choose_repository_root() -> Option<PickedRoot>`,
    `set_repository_root(token) -> RepoInfo`, `reset_repository_root() -> RepoInfo`,
    `list_tracks() -> Library`, `pick_tablature(purpose) -> Option<Picked>`,
    `save_track(request) -> SaveResult` (request may carry `position`, `album_position` and `group: [TrackPatch]`, the other tracks of a band/album rename, checked before and written after the main save; the result then has `updated` and `failed`), `delete_track(id, revision)`,
    `update_tracks(patches: [TrackPatch{id, revision, band?, album?, position?, album_position?}]) (position fields: absent = unchanged, JSON `null` = clear, a number 1..9999 = set; the same for `save_track`'s `position`/`album_position`) -> UpdateResult{tracks, failed: [{id, title, message}]}`,
    `delete_tracks(items: [{id, revision}]) -> DeleteResult{deleted: [id], failed}` (gui-library-album-order plan §2.4-2.5),
    `export_track(id) -> Option<String>`, `export_tablature(id, name) -> Option<String>`;
    tablatures (gui-tablatures plan §2.5-2.6, in `src/tablature_ipc.rs`): `read_tablature(id, name)` (raw bytes as
    `tauri::ipc::Response`, only a regular file listed in the track, at most 8 MiB), `get_tablature_view(id) -> TabView{active,
    lanes: {name: index}, note}`, `set_tablature_view(id, change: {active?, lane?: {name, lane}}) -> TabView`, `add_tablature(id) ->
    Option<{root, track, name}>` (dialog and copy in one step, no revision needed); `set_player_hidden(hidden) -> Settings`,
    `set_tab_zoom(zoom) -> Settings` (50 to 200, one zoom for all tabs);
    tab sync (gui-tablature-sync plan §2.13, in `src/tab_sync_ipc.rs`): `get_tab_sync(id, name) -> SyncState{view, note, running}`,
    `start_tab_sync(id, name, events, keep, progress)`, `cancel_tab_sync()`, `set_tab_point(id, name, events, bar, ms|null, progress)`; the results
    come over the `progress` channel (`{phase: progress, fraction} | {phase: done, view, dropped} | {phase: failed, message} |
    {phase: cancelled}`; reading is 0 to 45 %, matching to 95 %). `name` is the tab file. `events` is `TabEvents{bars:
    [start tick, end tick, drawn bar][] (played order, 960 ticks per quarter), tempo: [tick, BPM][], lanes: {index, program,
    drums}[], notes: [tick, length, key, lane][]}`, untrusted: refused without bars or with over 5,000, over 100,000 notes,
    10,000 tempo changes or 64 lanes, bars that have no length or do not follow each other, a tempo outside 10 to 1000, a
    program or key over 127, two lanes with one number, a note of an unknown lane or starting outside the bars, over 30 minutes
    (a note ringing past the end is cut). Recordings over 20 minutes (and FLAC over 192 kHz) are refused. `bar` is a played
    bar from 0, `ms: null` removes its point; `keep` keeps the points of a sync that still counts;
    edge-AI and import (gui-stem-extraction plan §2.10): `set_edge_ai_url(url)`, `set_keep_original(keep)`,
    `check_edge_ai()`, `check_tools()`, `prepare_url_import(url)`,
    `start_url_import(url, resume, events)`, `pick_import_file(kind: audio|video|directory, typed) -> Option<PickedFile{path, name}>`
    (the start folder comes from `typed`, the last import folder or home; gui-import-local-batch plan §2.3),
    `import_path(kind, path, events)` (gui-existing-track-import plan §2.4), `import_directory(path, events)` (a batch job,
    gui-import-local-batch plan §2.4-2.5),
    `start_stem_extraction(job, edits)`, `cancel_import(job)`, `discard_import(job)`,
    `get_import_job()`, `watch_import(events)`; editor (gui-backing-track-editor plan §2.7):
    `open_editor(id, events)`, `close_editor()`, `get_editor()`, `watch_editor(events)`, `editor_play(id)`,
    `editor_lane_play(id, name)` (check + solo + play), `editor_end_solo(id)`, `editor_pause(id)`,
    `editor_stop(id)`, `editor_seek(id, position)`, `editor_nudge(id, delta)` (ms),
    `editor_set_stem(id, name, gain, unmuted)` (gain in dB or null = Off), `save_backing(id)`,
    `cancel_backing_save(id)` (stops the running Save or Normalize), `normalize_backing(id) -> EditorSnapshot` (gui-backing-normalize plan §2.9: the variant shown in
    "Save as"; refused without its file, during a job or a beat detection; the snapshot carries `job: save|normalize|null` while one runs; events `saving {progress, job}`,
    `saved {.., loudness}`, `normalized {file, loudness, changed, track|null, warnings}`, `save-failed {message, job}`, `save-cancelled {job}`; `loudness` =
    `{outcome: normalized|limited|at-target|at-ceiling|too-quiet, lufs|null, true_peak|null, gain_db, target, ceiling}`), beat detection and tempo (stems-beat-autodetect plan §2.11): `editor_detect(id)` (renders the
    drums, bass and guitar stems at unity gain and starts the detection job), `editor_cancel_detect(id)`, `editor_tempo(id, action)` (`move` {index, steps: absolute
    offset from the detected position, -256..256; index 0 = the first beat, steps from `found_ms` (else its start), limited to 0 .. one beat before the next section} | `reload`); player (gui-play-backing-track plan §2.9, in `src/player_ipc.rs`):
    `open_player(id, events)`, `close_player()`, `get_player()`, `watch_player(events)`,
    `player_select_source(id, source)` (stops playback, keeps the position), `player_play(id)`, `player_pause(id)`, `player_seek(id, position)`,
    `player_nudge(id, delta)` (both with the 0.3 s scrub rule), `player_skip(id, delta)` (instant, Rew/FF), `player_jump(id, position, beat)` (gui-player-transport: instant jump to `position` ms (f64), snapped to the nearest beat when `beat` and the track has a tempo, clamped to 0..end and the set first beat; To start = `(0, false)`, a waveform click = `(ms, true)`, a bookmark or a bar of the synced tab = `(ms, false)`),
    `player_bookmark(id, action) -> PlayerSnapshot` (gui-player-bookmarks; `set` {n: 0..9, ms|null; null = what is heard now} | `delete` {n}; never sends the engine
    a command; the snapshot carries `bookmarks: [{n, ms|null}]`, null = after the end of the loaded source),
    `player_leave(id)` (pause + close output + flush), `player_tempo(id, action)` (`set-bpm` | `find-start` (gui-first-beat: analyses the backing off the lock and places the first beat) | `speed-step` {steps} |
    `speed-reset` | `speed-set` {percent} (gui-player-speed plan §2.8; refused during a training run) | the section edits of gui-player-tempo-sections plan §2.5: `section-bpm` {index, at, bpm}, `scale-section`
    {index, at, factor: double|halve}, `add-change` {position, bpm}, `remove-change` {index, at}, `move-change` {index, at,
    steps} (index 0 = the first beat, gui-first-beat plan §2.1); phase 2: `section-flags` {index, at, metronome, count_in}, `section-name` {index, at, name}, `jump-section`
    {index, at, edge: start|end}; `at` = the section's current `start_ms`, a mismatch is refused as stale), `player_loop(id, action)` (tagged action: add, remove,
    select, mark, set, flags, training {on, start, end, step, repeats}, play, stop; loops may have no end yet). The
    Player transport carries `bpm` (song BPM at the playhead), `played_bpm` (× the speed heard), `speed_pct` (the speed
    heard: the training speed during a run) and `training` (`{loop, speed_pct, repeat, of|null}` or null); the snapshot
    carries the track speed `speed_pct` and each loop's `training`. Actions are tagged objects to keep the command list
    short. BPM detection of the whole track runs from the Editor (Autodetect BPM, stems-beat-autodetect). The Player detects
    one section (gui-section-bpm-detect plan §2.5-2.7): `player_detect_bpm(id, index, at) -> PlayerSnapshot` (the section
    under the playhead; refused without a tempo, read-only, busy, without a server URL, while a source loads, stale `at`,
    playhead elsewhere, or a piece under 1 bar, which never reaches the server) and `player_cancel_detect(id) -> PlayerSnapshot`.
    The snapshot carries `read_only` and `bpm_detect: {serial, index, at, from_ms, to_ms, source, phase: checking|uploading|waiting|detecting}|null`;
    the Player channel carries `bpm-detect {detect}` (phases) and `bpm-detected {result: {serial, index, outcome:
    applied|failed|dropped, old_bpm, new_bpm, from_ms, to_ms, hint: double|half|null, message}, snapshot|null}`.
    Export (gui-export plan §2.8, in `src/export_ipc.rs`): `export_info(id) -> {id, available, reason, source, count_in:
    {bpm, first_beat_ms, slow, count_in_bpm (bpm, or bpm/2 when slow), lead_ms (the count-in: 4 beats at count_in_bpm), silence_ms (the silence before it, = lead_ms), skip_ms (the audio left out before a set first beat, else 0)}|null, memory, rc500_memory, rc500_track, last: TrackExports, tascam_dir: string|null}` (`tascam_dir`: the remembered Tascam drive while it passes `check_tascam_base` now, gui-export-tascam; `available: false` without a tempo map; `memory` = the recorded RC-5 memory, else last used + 1; gui-export-info plan §2.6; `rc500_memory` / `rc500_track` = the recorded RC-500 slot, else the last RC-500 memory + 1 and 1; gui-export-rc500), `prepare_export(id, target: {kind: rc5, memory: "<text>", reuse?: string|null}|{kind: rc500, memory: "<text>", track: 1|2, reuse?: string|null}|{kind: mp3}|{kind: ogg}|{kind: tascam})
    -> Option<{token, path, exists, base}>` (checks the memory number, ffmpeg/ffprobe, the encoder, the backing and the tempo map
    before opening the folder dialog, then the folder; `path` and `base` (the chosen folder) are for display only; an RC-5
    `reuse` equal to Rust's quick folder, still a folder with `ROLAND/`, skips the dialog, anything else opens it;
    gui-export-rc5-quick plan §2.4; the RC-500 the same with its own quick folder, `export-rc500` dialog and `rc500_dir`; a `tascam` target takes the drive as `prepare_loop_export` does, below), `choose_rc5_folder() -> Option<string>` (Change...: the RC-5 dialog, `check_rc5_base`,
    then the quick folder and `rc5_dir`; never exports; refusals as errors), `choose_rc500_folder() -> Option<string>` (the same for the RC-500: dialog `export-rc500`, its quick folder, `rc500_dir`; gui-export-rc500), `start_export(token, overwrite, events) -> ExportSnapshot`
    (re-reads the tempo map and the track's slow switch), `set_slow_count_in(id, on) -> ExportInfo` (writes `exports.slow_count_in` under the
    repository lock, then returns the fresh info; gui-export-slow-count-in),
    `cancel_export(job)`, `get_export()`, `watch_export(events)`; for a loop (gui-loop-export-tascam):
    `prepare_loop_export(id) -> Option<{token, path, exists, base}>` (takes the current loop of the Player session, then the
    drive: the remembered `tascam_dir` while it passes `check_tascam_base`, else the `export-tascam` folder dialog, the same
    helper for a track from the Export view (gui-export-tascam); started with `start_export`, recorded nowhere) and
    `choose_tascam_folder() -> Option<string>` (the Player's folder button and the Export view's Change...: dialog, check,
    `tascam_dir`; never exports); events are tagged by `phase`: `writing {progress}`,
    `finishing`, `done {path, clipped, root, records: [TrackRecord], info_error: string|null}` (the re-read records of the exported track and of the tracks whose RC-5 entry was cleared; the frontend merges them into its library when `root` matches; the snapshot also carries `info_error`), `failed {message}`, `cancelled`. `TrackRecord` carries `exports: {rc5: {memory, at}|null, rc500: {memory, track, at}|null, tascam: {path, at}|null, mp3: {path, at}|null, ogg: {path, at}|null}`; snapshots and `done` carry `target: rc5|rc500|mp3|ogg|tascam|tascam-loop`.
    Import events and snapshot (gui-import-normalize plan §2.6): the phase `normalizing` (event `normalizing {progress}`,
    0..1, between `preparing` and `ready`; skipped when a resumed URL import finds a valid `normalize.json`); `ready` carries
    `loudness` (the `LoudnessResult` of the editor's Normalize: `{outcome, lufs, true_peak, gain_db, target, ceiling}`, the
    values of the mix the import goes on with); `JobSnapshot.loudness` (null before `ready`, reset per batch file) and the saved
    `BatchItem.loudness`. A failure of the step is a `failed` event with `stage: prepare` and "Cannot normalize the audio: ...".
    Types are in `src/ui/lib/ipc.ts` and in the plans (tracks-repository §2.7, stem-extraction §2.10,
    backing-track-editor §2.7, play-backing-track §2.9, stems-beat-autodetect §2.11, export §2.6-2.8).
  - **Long-running jobs and progress**: a command that starts a job takes a
    `tauri::ipc::Channel<Event>` argument (`events`), returns a snapshot at once and runs the
    work on its own std thread; progress goes over the channel (tagged JSON, `phase` field,
    throttled to ≤ 10 messages/s). Channels need no capability permission (the channel-data
    fetch is exempt from the ACL in Tauri 2.12), whereas `emit`/`listen` would need
    `core:event:*`, which we don't grant. Each job kind keeps a snapshot command (`get_*`) and a
    `watch_*(events)` command to re-attach after a webview reload. Pure job modules emit to a
    `Fn(Event)` sink so they are tested without Tauri. Only one import job runs at a time;
    `RunEvent::Exit` cancels it (2 s cap).
  - **The frontend never sends file-system paths.** Files and folders the user chooses come
    from native dialogs opened by Rust, which returns an opaque token (plus the bare file name).
    Commands that consume a choice take the token. **One exception**: the import's local-file
    source is a path box (typed, pasted or filled by Browse via `pick_import_file`, which returns
    the full path for display), and `import_path(kind, path, events)` takes that text. It only
    reads: `local_source::resolve` requires an absolute path to a regular, readable file with an
    audio/video extension, and the file then goes through ffprobe/ffmpeg exactly as before.
    `import_directory(path, events)` (gui-import-local-batch) is the same exception for a folder:
    `local_source::resolve_dir` + `list_audio_files` read the folder's direct entries only, and each
    audio file goes through the same read-only preparation. `pick_import_file`'s `typed` text is only
    used to choose the dialog's start folder (metadata only). No other command accepts a path, and
    no path from the frontend is ever written, created or deleted. Track ids and file names sent by the
    frontend are validated and resolved strictly inside `<root>/tracks/<id>/`.
  - The frontend never keeps time. Audio/MIDI/sync logic stays in Rust; the frontend displays
    state and sends commands. Audio is played by Rust (`cpal`), never by the webview (no Web
    Audio, no `<audio>`, so the CSP needs no `media-src`/`blob:`). Playback position reaches the UI
    as `transport` events on the editor/player channel (on every change, else every 100 ms while playing). The Player's
    also carry `heard_ms` (gui-tablature-sync: what is heard now; `position_ms` is what was given to the sound card).
    Only one engine sounds at a time: Player Play stops the Editor and Editor Play pauses the Player. Both
    share one `Arc<dyn OutputBackend>` from `select_backend()`.
- **Frontend log lines** (stderr, prefix `calliope-ui: `), used by the GUI tests:
  `ready view=<id> theme=<t> version=<v>`, `view=<id>`, `theme=<t>`,
  `csp-violation directive=<d> blocked=<uri>`, `error <context>: <msg>`; Library:
  `library root=<p> status=<s> tracks=<n> problems=<m>`, `select id=<id>`, `mode=edit|view id=<id>`,
  `saved id=<id> tablatures=<n> warnings=<w>`, `deleted id=<id>`, `exported id=<id>`,
  `tab-staged <add|update|remove> name=<n>`, `repository root=<p> default=<bool>`; order and delete (gui-library-album-order):
  `reorder tracks album=<key> id=<id> from=<i> to=<j> via=<drag|key> written=<n> failed=<k>`,
  `reorder albums band=<key> album=<key> from=<i> to=<j> via=<drag|key> written=<n> failed=<k>`,
  `reorder none key=<k> via=<drag|key> reason=<search|edit|busy|band|no-album|first|last|same|outside>`, `drag start key=<k>`,
  `drag target key=<k> gap=<g|none>`, `rename kind=<band|album> from="<a>" to="<b>" tracks=<n> merged=<b> failed=<k>`,
  `rename cancelled`, `rename refused reason=<clear-band|clear-album|both>`, `deleted album band="<b>" album="<a>" tracks=<n> failed=<k>`,
  `delete cancelled key=<k>`, `delete none key=<k> reason=<band|no-album|none|edit|busy>`.
  Import: `import mode=stem-extraction`, `import source=url|audio|video|directory`, `import path-picked kind=<audio|video|directory>`,
  `import phase=<phase> job=<job>`, `import error stage=<s> message=<m>`,
  `import saved id=<id> stems=<n> original=<b> dropped=<a,b|none>`, `import loudness outcome=<o> gain=<g> lufs=<x|none>` (gui-import-normalize: on `ready` and on attaching to a job with a result); directory batch: `import batch file=<i>/<n> name=<name>`,
  `import batch item=<i> result=saved id=<id> dropped=<..>|failed stage=<s> message=<m>`, `import batch finished saved=<a> failed=<b>`,
  `import batch cancelled saved=<a> of=<n>`, `import batch loudness item=<i> outcome=<o> gain=<g>` (after a saved item's line).
  Editor: `editor active id=<id> stems=<n>`, `editor inactive id=<id|none>`,
  `editor play|pause|stop position=<ms>`, `editor solo name=<n|none>`, `editor leave stop`,
  `editor seek position=<ms>`, `editor nudge delta=<ms>`,
  `editor stem name=<n> gain=<db|off> unmuted=<b>`, `editor saved id=<id> file=<f> clipped=<n> outcome=<o|none> gain=<g|none>`,
  `editor normalize start`, `editor normalized id=<id> outcome=<o> gain=<g> changed=<b>`, `editor layout mix=<px> overflow=<px> width=<px>`,
  `editor waveform peaks=<count> max=<0..1>`, `editor detect start|cancel`, `editor detect phase=<p>`,
  `editor detected segments=<k> bpm=<a,b,..>`, `editor detect error message=<m>`,
  `editor tempo move index=<i> steps=<s> applied=<s'>`, `editor tempo reload segments=<k>`, `player reopen id=<id>`.
  Player: `player active id=<id> source=<key> sources=<n> mode=<bpm|time> loops=<n> position=<ms>`, `player inactive id=<id|none>`,
  `player source key=<key>`, `player play|pause position=<ms>`, `player seek position=<ms>`, `player skip delta=<ms>`, `player to-start position=<ms>`, `player jump position=<ms> requested=<ms>`,
  `player bpm value=<v> position=<ms>`,
  `player loop <action> index=<n|none> count=<n> complete=<b>`, `player tree collapsed=<b>`, `player leave pause`,
  `player section <bpm|scale|add|remove|move> index=<i> …`, `player section flags index=<i> metronome=<b> count_in=<b>`,
  `player section name index=<i> length=<n>`, `player section jump index=<i> edge=<start|end> position=<ms>[ via=<prev|next>]`,
  `player section offset index=<i> text=<t> steps=<s>[ unchanged]`, `player section offset refused text=<t>`,
  `player speed percent=<n> via=<minus|plus|reset|typed|key>`, `player speed refused text=<t>`,
  `player training index=<i> on=<b> start=<s> end=<e> step=<t> repeats=<r>`, `player first-beat find`, `player first-beat start=<ms>`, `player readout bpm=<text|none> speed=<pct>`,
  `player detect start index=<i>`, `player detect phase=<p>`, `player detected index=<i> old=<a> new=<b> hint=<double|half|none>`,
  `player detect dropped index=<i>`, `player detect error message=<m>`, `player detect cancel`
  (`player active` ends with ` speed=<pct>`),
  `player sections segments=<k> bpm=<a,b,..> starts=<ms,..> metronome=<1|0,..> count_in=<1|0,..> named=<n>`.
  Export: `export target id=<id|none> kind=<track|group|none> available=<b>`, `export prepare target=<rc5|rc500|mp3|ogg|tascam> result=<plan|cancelled|refused> exists=<b>`,
  `export confirm answer=<yes|no> path=<p>`, `export phase=<p>`, `export done path=<p>`, `export failed message=<m>`, `export layout overflow=<px> width=<px> hscroll=<px>`,
  `export quick dir=<p|none>`, `export change result=<picked|cancelled|refused>` (RC-5), `export quick kind=rc500 dir=<p|none>`, `export change kind=rc500 result=<picked|cancelled|refused>`,
  `export geometry rc5=<x>,<y> memory=<x>,<y> rc500=<x>,<y> rc500_memory=<x>,<y> track1=<x>,<y> track2=<x>,<y> mp3=<x>,<y> ogg=<x>,<y> slow=<x>,<y> tascam=<x>,<y> tascam_change=<x>,<y>|none` (window coordinates of the controls, logged after each `export layout` line; GUI tests take their click positions from it),
  `export slow id=<id> on=<b> result=<saved|failed>`, `export count-in id=<id> slow=<b> text=<count-in line>`,
  `export last id=<id> memory=<box> rc5=<n|none> mp3=<path|none> ogg=<path|none>`, `export last-rc500 id=<id> memory=<box> track=<1|2> recorded=<m>/<t>|none`, `export info-error message=<m>`, `track exports id=<id> rows=<rc5,rc500,tascam,mp3,ogg|none>`,
  `export prepare target=tascam-loop result=<plan|cancelled|refused> exists=<b>` (gui-loop-export-tascam), `export change kind=tascam result=<picked|cancelled|refused>` (either view), `export drive dir=<p|none>` (the Export view's drive line; gui-export-tascam),
  `player layout overflow=<px> width=<px> loops_beside=<0|1> sections_w=<px> loops_w=<px> hscroll=<px> playback_w=<px> tascam=<x>,<y>|none tascam_folder=<x>,<y>|none` (button centres in window pixels).
  Rust lines (prefix `calliope: `): `dialog kind=<add-tablature|update-tablature|repository-root|export-track|export-tablature|import-audio|import-video|import-directory|export-rc5|export-rc500|export-audio|export-tascam> result=<picked|cancelled>`,
  `dialog start kind=<import-audio|import-video|import-directory|export-rc5|export-rc500|export-audio|export-tascam> from=<typed|last|home|none|recorded|quick> dir=<p|none>`, `dialog skipped kind=<export-rc5|export-rc500|export-tascam> dir=<p>`, `import last-location dir=<p>`, `import last-location forgotten`,
  `import job=<job> phase=<phase>` (incl. `Normalizing`), `import job=<j> normalized outcome=<o> measured_lufs=<x|none> measured_tp=<x|none> gain=<g> lufs=<x|none> tp=<x|none> bits=<16|24> clipped=<n> changed=<b> via=<measure|resume>` (gui-import-normalize), `import path kind=<audio|video> result=<accepted|rejected>[ reason=<empty|invalid|relative|missing|folder|not-file|unreadable|extension>]`,
  `import path kind=directory result=accepted files=<n>|rejected reason=<empty|invalid|relative|missing|unreadable|not-folder|no-audio>`,
  `import batch job=<j> files=<n>`, `import batch job=<j> file=<i>/<n> name=<name> result=started|saved id=<id> dropped=<..>|failed stage=<s> message=<m>|cancelled`,
  `import batch job=<j> finished saved=<a> failed=<b>`, `import batch job=<j> cancelled saved=<a> skipped=<k>`,
  `tool <name> found=<bool> version=<v>`, `track deleted id=<id> trash=<folder>`, `track delete failed id=<id> message=<m>`,
  `tracks deleted deleted=<n> failed=<k>`, `tracks updated written=<n> unchanged=<u> failed=<k>`, `track update failed id=<id> message=<m>`,
  `audio backend=<cpal|null|capture> rate=<hz>`, `editor open id=<id> stems=<n> duration_ms=<ms>`,
  `editor transport playing=<b> audible=<b> position_ms=<ms> solo=<n|none> clipping=<b>` (changes only),
  `editor saved id=<id> file=<f> bits=<b> clipped=<n> outcome=<o> lufs=<x|none> tp=<x|none> gain=<g>`,
  `editor measured id=<id> job=<save|normalize> lufs=<x|none> tp=<x|none>`, `editor normalized id=<id> file=<f> outcome=<o> lufs=<x|none> tp=<x|none> gain=<g> changed=<b> via=<record|measure>`,
  `editor normalize failed id=<id> message=<m>`, `editor normalize cancelled id=<id>`, `player released id=<id> reason=backing`, `editor peaks id=<id> gen=<n> ms=<ms>`,
  `editor detect id=<id> phase=<checking|mixing|uploading|waiting|detecting|applying>`,
  `editor detected id=<id> beats=<n> downbeats=<m> bar_beats=<b> sigma_ms=<s> segments=<k> bpm=<..> starts_ms=<..>`,
  `editor detect failed id=<id> message=<m>`, `editor detect cancelled id=<id>`, `player released id=<id> flushed=<b>`,
  `tempo saved id=<id> segments=<k> detected=<n>`, `player open id=<id> source=<key> duration_ms=<ms> rate=<hz> position_ms=<ms>`,
  `player transport playing=<b> counting_in=<b> loop=<n|none> position_ms=<ms>` (changes only),
  `player count-in clicks=6 beat_ms=<ms>`, `player wrap loop=<index, 0-based> count_in=<b>`, `player state saved id=<id>`,
  `player state error id=<id> message=<m>`, `player section <bpm|scale|add|remove|move|flags|name> id=<id> index=<i> segments=<k> bpm=<..>[ steps=<s> applied=<s'>] metronome=<1|0,..> count_in=<1|0,..>`,
  `player section jump id=<id> index=<i> edge=<start|end> position_ms=<ms>`, `player jump requested_ms=<ms> beat=<1|0> position_ms=<ms>`, `player speed id=<id> percent=<n>`,
  `player training loop=<i> pass=<n> speed=<pct> repeat=<r>/<of|end>`, `player training end loop=<i> speed=<pct>`,
  `player first-beat id=<id> via=<auto|button> source=<key> found_ms=<ms> start_ms=<ms> clamped=<b>`, `player first-beat skipped id=<id> reason=<set|not-at-zero|read-only|decode>`,
  `player detect id=<id> index=<i> source=<key> from_ms=<ms> to_ms=<ms> frames=<n> bpm=<old>`, `player detect id=<id> phase=<p>`,
  `player detected id=<id> index=<i> beats=<n> old=<a> new=<b> hint=<double|half|none> applied=<b>[ reason=changed]`,
  `player detect failed id=<id> message=<m>`, `player detect cancelled id=<id> reason=<button|closed>`,
  `player detect refused id=<id> reason=<no-tempo|read-only|busy|no-server|loading|stale|too-short>`;
  tab sync: `tabsync start id=<id> name=<file> notes=<n> bars=<n> stems=<n, 0 = full audio>`,
  `tabsync done id=<id> ms=<ms> key=<semitones> tempo=<f> margin=<m> q=<q> bars=<n> missing=<n> holes=<n> out_of_time=<n> unheard=<n>`,
  `tabsync refused margin=<m> q=<q>`, `tabsync point bar=<played, from 0> ms=<ms|none> moved_ms=<old - new|none>`,
  `tabsync failed id=<id> <message>`, `tabsync cancelled`; frontend: `tab sync view bars=<n> red=<bars of the lane> points=<n>`,
  `tab cursor bar=<played> row=<n>` (when the bar changes), `tab follow=<on|off> via=<sync|click|play|key|button|panel|wheel>`,
  `tab click bar=<played> pass=<n> ms=<ms>`, and `player layout` has `tab_sync=<x>,<y>`;
  export: `export start job=<j> id=<id> target=<rc5|rc500|mp3|ogg|tascam> path=<p> rate=<hz> channels=<c> count_in=<bpm> slow=<b> first_beat_ms=<ms> silence_frames=<n> lead_frames=<n (silence + count-in)> skip_frames=<n> overwrite=<b>`, `export start job=<j> id=<id> target=tascam-loop path=<p> source=<key> loop=<n> from=<f> frames=<f> lead_frames=<f> count_in=<b> overwrite=<b>`, `export count-in id=<id> slow=<b> changed=<b>`,
  `export done job=<j> path=<p> frames=<n> clipped=<n>`, `export failed job=<j|none> message=<m>`, `export cancelled job=<j>`,
  `export refused target=<t> reason=<memory|track|loop|tools|encoder|not-folder|no-roland|no-music|inside-repo|is-folder|exists|busy|no-backing|no-tempo|stale>`,
  `export remembered kind=<rc5|rc500|file|tascam> dir=<p>`, `export remembered memory=<n>` (RC-5), `export remembered kind=rc500 memory=<n>`,
  `export recorded id=<id> target=rc5 memory=<n> at=<t>` / `export recorded id=<id> target=rc500 memory=<n> track=<t> at=<t>` / `export recorded id=<id> target=<tascam|mp3|ogg> path=<p> at=<t>` (`tascam`: the path on the drive), `export record failed id=<id> message=<m>`,
  `export cleared id=<id> memory=<n>` (RC-5), `export cleared id=<id> target=rc500 memory=<n> track=<t>`, `export clear failed id=<id> memory=<n> message=<m>` / `export clear failed id=<id> target=rc500 memory=<n> track=<t> message=<m>`, `export clear skipped id=<id> reason=<m>`,
  `export quick unavailable reason=<none|other|gone|no-roland> dir=<p|none>` (RC-5) / `export quick unavailable kind=rc500 reason=<...> dir=<p|none>`, `export quick dir=<p>` (RC-5) / `export quick kind=rc500 dir=<p>`.
- **Settings file**: `$XDG_CONFIG_HOME/app.calliope.gui/settings.json` (Tauri
  `app_config_dir()`), e.g. `{"theme": "dark", "repository_root": null, "edge_ai_url": null, "keep_original": false, "last_import_dir": "/music/rock", "rc5_dir": "/run/media/me/BOSS_RC-5", "export_dir": null, "rc5_memory": 7, "rc500_dir": "/run/media/me/BOSS_RC-500", "rc500_memory": 12, "tascam_dir": "/run/media/me/DR-05XP"}`
  (`repository_root`: `null`/absent = the default root, must be an absolute path;
  `edge_ai_url`: `null` = not configured, else `http://host[:port][/path]`, no TLS/userinfo/query;
  `keep_original`: keep the original full mix as `original.flac` with imported stems (the normalized mix since gui-import-normalize);
  `last_import_dir`: `null` or an absolute path, the folder of the last accepted local import (a file's folder; an imported
  directory itself), shared by audio, video and directory Browse, cleared when Browse finds it missing;
  `rc5_dir` / `export_dir`: `null` or an absolute path, the RC-5 root / MP3-OGG folder last picked and accepted, where the
  export dialogs start; kept when missing (an unplugged drive), the dialog then starts in home;
  `rc5_memory`: `null` or 1..99, the memory of the last successful RC-5 export, the box suggests it plus one, 99 stays 99;
  `rc500_dir` / `rc500_memory` (gui-export-rc500): the same for the RC-500, kept separately; the track is not remembered here;
  `tascam_dir` (gui-loop-export-tascam): `null` or an absolute path, the Tascam root last picked and accepted, used without
  a dialog while it still holds `MUSIC`; kept when missing). Missing or invalid files give the defaults;
  writes are atomic (tmp + rename); unknown fields are ignored. Window geometry is in
  `.window-state.json` in the same directory (written by `tauri-plugin-window-state` on
  graceful exit).
- **Track repository on disk** (layout version 1, `track.json` schema 2; details and rules in
  `specs/gui-tracks-repository.plan.md` §2.2-2.4 and `specs/gui-stem-extraction.plan.md` §2.3-2.4):
  ```
  <root>/                         default <data_dir>/calliope (Linux: ~/.local/share/calliope)
    calliope-repository.json      {"schema_version": 1}
    tracks/<track-id>/            folder name == track id (UUIDv7 for new tracks)
      track.json                  metadata, "schema_version": 2 (1 still read)
      <audio>, <tablatures>       plain file names listed in track.json
      stems/<name>.flac           stems of a "stem" track, listed as "stems/<name>.flac"; 1..16 of them
                                  (an import leaves out empty stems, so often fewer than the model's 6)
      original.flac               the full mix, only when kept at import (setting); the normalized mix (gui-import-normalize)
      backings/<variant-id>.flac  backing-track variants of a stem track made in the Editor (listed in
                                  `backings`); this feature writes `backings/backing.flac` (`backing-2`..
                                  if a user file already has the name)
      .calliope-backing-<uuid>.part  a backing being rendered or normalized (removed on success/failure/cancel)
      player.json                 the Player's settings for this track (reserved name; see below)
      tablature.json              the tablature view's choices for this track (reserved name; see below)
    tracks/.staging-<id>/         a new track being assembled (marker .calliope-staging);
                                  renamed to tracks/<id> in one step; scan skips dot names
    import-tmp/                   Calliope's own import working space
      url-<fnv16hex>/             per URL (resumable): job.json, download.<ext>[.part], info.json, audio.flac,
                                  normalized.flac + normalize.json (gui-import-normalize)
      file-<uuid>/                per local-file import: job.json, audio.flac, normalized.flac + normalize.json
                                  (audio.flac = the ffmpeg conversion, never modified; .normalized.flac.part while
                                  writing; normalized.flac only when the gain is not 0; normalize.json written last)
    trash/<UTCstamp>-<id>[-tablatures|-backing]/   deleted tracks / removed tablatures / replaced backing files; never emptied
      (a deleted track folder is renamed to trash/<stamp>-<id>/ itself, no extra nesting; all
      tablature files removed or replaced in one save go into ONE trash/<stamp>-<id>-tablatures/,
      a name clash inside it suffixes the file as `name (2).ext`; `-2`.. suffix on folder clash)
  ```
  `track.json` fields: `schema_version, id, type ("backing"|"stem"), band, album, album_position?, title, position?,
  composers[], year, source_url, copyright, audio (required for backing, null allowed for stem),
  original (optional plain file name of the kept full mix), stems[{name, file}], stem_model,
  tablatures[], imported, modified` (RFC 3339 UTC), the optional `exports` object (gui-export-info plan §2.2: `{"rc5": {"memory": 1..99, "at"}, "rc500": {"memory": 1..99, "track": 1|2, "at"}, "tascam": {"path": <relative to the drive, `MUSIC/backing/...`>, "at"}, "mp3": {"path": <absolute>, "at"}, "ogg": {...}, "slow_count_in": true}` (`rc500`: gui-export-rc500), each key only when that kind has an entry, the whole object omitted when empty; the last successful export of each kind; `slow_count_in` (gui-export-slow-count-in) is the Export pane's switch, present only when on, written by `set_slow_count_in`; additive, no schema bump; kept in `TrackMeta.extra`, so every save keeps it verbatim, as older builds do; read leniently, a bad entry = no entry; written only by the export job and the slow count-in switch, at the JSON level, without touching `modified` or any other field), and the optional list `backings[{id, name, file,
  created, modified, sample_rate, bits, mix: {stems[{name, gain_db (number on a 0.5 dB grid, -59.5..12,
  or null = Off), unmuted}]}}]` of backing-track variants of a stem track. `id` is a stable slug
  (stem-name rules, unique) and names the file `backings/<id>.flac`; `name` is the display name
  (editable later without renaming files). A stem track keeps `type: "stem"`, its stems and
  `audio: null` (`audio` stays the single file of a plain backing track; the Player picks a variant from
  `backings`, the first being the default). `backings` is additive (no schema bump), omitted when empty;
  ids and file names are validated on read (unsafe ones make the track a problem), backing files count
  in `missing`, `mix` is read leniently. The Editor's Save creates or replaces one variant (default id
  `backing`, name "Backing"), changes only `backings` and `modified`, refuses (`conflict:`) if the stems
  list changed on disk since the Editor loaded it, and moves a replaced file to
  `trash/<stamp>-<id>-backing/`.
  **Loudness** (gui-backing-normalize plan §2.5): a variant may carry `"loudness": {"lufs": <number|null>, "true_peak":
  <number|null>, "gain_db", "target", "ceiling", "md5": "<32 lowercase hex>"}`: the file's integrated loudness (LUFS) and
  true peak (dBTP) as written (null = too quiet to measure), the gain the last write applied, the rule's target/ceiling
  and the STREAMINFO MD5 of the audio it describes. Written by Save (every save is normalized) and by Normalize; additive,
  no schema bump; read leniently (a bad record = no record, never a problem); older builds ignore it on read and drop it
  when they rewrite `track.json`, which is harmless because it is only a shortcut (Normalize measures without it).
  Normalize replaces `backings/<id>.flac` by `rename` of a part file after hard-linking the old file into
  `trash/<stamp>-<id>-backing/`, then writes `track.json` (variant `loudness` + `modified`); it changes nothing else.
  **Order** (gui-library-album-order plan §2.2): `position` = the track's place in its album and `album_position` = its album's
  place among the band's albums (1..9999, omitted when unset; additive, no schema bump, so schema-2 builds keep them in
  unknown fields). Read leniently (any other value = unset, never a problem), validated on write. The album's place is the
  minimum `album_position` of its tracks (grouping = the tree's trimmed, case- and accent-insensitive names); an album reorder
  writes it to every track of the band's albums. Tracks of "(no album)" ignore `position`. Imports set `position` from the
  `track` / `tracknumber` tag ("3", "3/12") when the track has an album, never `album_position`, and never touch other tracks.
  Ordered tracks/albums come first (by number, then name), then the others alphabetically.
  **Schema migration**: v1 files are migrated in memory (`type: "backing"`, `stems: []`) and are
  never rewritten by scans, lists, exports or imports; a Library Save writes schema 2 (lazy
  migration). Older builds show such a track as "written by a newer Calliope" and leave it
  alone. The repository marker stays at 1 because the layout additions are invisible to
  older builds. Calliope deletes only its own `import-tmp/<job>` folders (name pattern +
  `job.json`) and `.staging-*` folders (marker), never through symlinks. Unknown fields are kept
  on save. Lenient on read, strict on write: loading only fails for things that make a track
  unusable or unsafe (invalid JSON, wrong field types, newer `schema_version`, id/folder
  mismatch, empty title, bad `audio`/tablature file names); those tracks are reported as
  problems and never rewritten. Cosmetic issues (padded or control-char text, odd years, any
  or missing `imported`/`modified` text such as `+02:00` offsets) load fine and are never
  rewritten for that reason. Saving applies the strict rules to the edited fields, keeps
  `imported` verbatim and sets `modified` to now in canonical `YYYY-MM-DDTHH:MM:SSZ`. Writes: `write_atomic` (unique `.<name>.<pid>.<n>.tmp` created with
  `create_new` + fsync + rename + dir fsync; a user's own `track.json.tmp` is never touched). New files: no-clobber copies (part file + `hard_link`). Calliope never deletes
  user files: removals are `rename`s into `trash/`. Concurrency: one Mutex per app instance,
  and an optimistic `revision` check against other writers: FNV-1a of the file's canonical JSON (`serde_json::to_vec` of the parsed value, sorted keys) without the top-level `exports` (raw bytes when it doesn't parse), so recording export info never causes a conflict (gui-export-info plan §2.3). No file
  watcher; the Library rescans each time it is shown. A configured root that doesn't exist is
  never created (it may be an unmounted disk); the default root is created on first use.
- **Tablature view file `tablature.json`** (gui-tablatures plan §2.6), next to `track.json`: `{"schema_version": 1, "active": <file name>,
  "tabs": {"<file name>": {"lane": <track index in the file>}}}`. Independent of the Player's session, so a
  track without audio has it too. A `zoom` from before 2026-12-30 is an unknown key: the zoom is in the settings (`tab_zoom`). No file = defaults. Unknown keys are kept, also inside a tab's entry; entries of files no longer listed are dropped at the next write; a newer schema is never overwritten. Folder
  export copies it, Delete moves it.
  **`sync` in a tab's entry** (gui-tablature-sync, `src/tab_sync_store.rs`; its own `version` 1, the file's schema stays 1):
  `{"version": 1, "method": 1, "tab": {"size", "fnv"}, "audio": [{"file", "id": <STREAMINFO MD5>, "frames"} | {"file", "size",
  "fnv"}], "bars": [ms|null, ...], "end": ms, "holes": {"<bar>": ms}, "points": {"<bar>": ms}, "key": <semitones the tab is above
  the recording>, "tempo": <factor>, "margin", "q", "weak": <b>, "doubtful": {"<bar>": "hole"|"missing"|"time"}, "unheard":
  [[lane, tick], ...]}`; bars are played bars from 0. The webview gets the same without `version`, `method`, `tab`, `audio`
  (`SyncView`). It counts only while the tab's bytes and the audio files are the same: other tab bytes drop it at the next
  write, another recording gives a note instead. A broken one counts as none and leaves the rest of the file; a newer
  `version` is neither used nor overwritten.
- **Player settings file `player.json`** (gui-play-backing-track plan §2.3-2.5), next to `track.json`:
  `{"schema_version": 7, "source": "backing:<id>"|"audio"|"original"|"stem:<name>", "position_ms": <int>, "tempo": {"beats_per_bar": 4,
  "segments": [{"start_ms": <number>, "bpm": <20..300>[, "found_ms": <number> (first segment only)][, "detected_ms": <number>][, "on_beat": true][, "name": <string>][, "metronome": false][, "count_in": true]}]}, "speed": <0.25..2.0>,
  "loops": [{"id", "start": {"tick": <int>}|{"ms": <number>}, "end": <same>|null, "repeat", "count_in"[, "training": {"on", "start", "end", "step", "repeats"}]}], "current_loop": <id|null>[, "bookmarks": [{"n": <0..9>, "ms": <number>}]]}`.
  `end: null` = a loop whose end is not set (no repeat, Play disabled, only its start mark drawn). Since gui-player-tempo-sections
  phase 3, `+` sets the end at once: the next tempo section's start tick after the loop start, else the track end (ms in
  timestamp mode); `end` is null only when there is no room, or after `>` moved the start past the end.
  The playback position is saved per track (on pause/seek/leave/switch/exit and every 10 s while playing).
  No segments = BPM 0 = timestamp mode; loop boundaries are ticks (1/64 notes from the first segment's start) in BPM
  mode and ms in timestamp mode, re-snapped (keeping their time) whenever the tempo map changes. One state per track,
  shared by all sources (stems and backings are sample-aligned). Written with `write_atomic` 500 ms after the last
  change and at once on track switch, view leave, close and exit; never creates the track folder. Lenient on read
  (bad parts dropped, unknown fields kept), a newer `schema_version` is never overwritten. Library scans ignore it,
  Export copies it, Delete moves it with the folder. `player.json` is reserved as a file name like `track.json`
  (`fsutil::validate_file_name`).
  **Schema 2** (stems-beat-autodetect plan §2.3): a segment may carry `detected_ms`, the position beat detection gave that
  tempo change (never on the first segment). Such a *detected change* starts its section on a beat: its tick base is rounded
  to the nearest whole beat of the global count and the 16 ticks of the left section's last beat are spread linearly up to
  `start_ms` (a stretched beat of 1/2..3/2 beats); it moves in 1/64-beat steps of the left tempo, at most ±256 steps from
  `detected_ms`. Typed changes keep the tick rule; loops still snap to 1/64 notes. Schema 1 files are read as before
  (they have no detected changes); writes are schema 5 since gui-player-tempo-sections phase 3 (below), so older builds treat the file as newer and never overwrite it.
  Typing a BPM at a detected change's start, or anywhere inside the stretched last beat before it, replaces that change's
  BPM and keeps its position and `detected_ms` (so the tick bases stay strictly increasing; `bases()` also clamps them as a
  safety net); removing or merging a segment drops it; a new
  detection replaces the whole map.
  **Schema 3** (gui-player-tempo-sections plan §2.3): a segment may carry `"on_beat": true`, a *placed change* (added in the
  Player, or a typed change once moved there). It starts its section on a beat exactly like a detected change (same base
  and stretch rules), but has no detected position and no move limit; it moves in 1/64-beat steps of the left tempo counted
  from the left section's start. `on_beat` is read only as JSON `true` and never on the first segment. This build reads
  1-3 and wrote 3 (schema 4 since phase 2, below); schema-2 builds treat the file as newer and never overwrite it (they would otherwise drop `on_beat`
  and re-round the bars). Player section edits (BPM of one section, ×2/÷2, add, remove, move) go through the open Player
  session (no release): the engine gets the new grid at once (the metronome follows from the next beat, playback is not
  interrupted), loops are re-snapped keeping their time, and the file is written 500 ms later.
  **Schema 4** (gui-player-tempo-sections plan §10.2): a segment may carry per-section settings, written only when not the
  default: `name` (trimmed, no control characters, ≤ 40 characters), `"metronome": false` (this section doesn't click) and
  `"count_in": true` (three clicks at this section's tempo replace the previous section's last clicks, never on the first
  segment: schema 4 only, superseded by schema 5 below). In schema 4 the top-level `metronome.on` was the master switch for all clicks and `metronome.count_in` the
  Play / loop pre-roll. Schema 1-3 files read with every section clicking, no count-in and no names; schema-3 builds
  treat schema-4 files as newer and never overwrite them (their parser would drop the keys).
  **Schema 5** (gui-player-tempo-sections plan §18.3, owner decisions 2026-10-18): there is no global metronome;
  the top-level `metronome` object is no longer written. A section clicks only when its `metronome` is not false, and
  `count_in` is allowed on the first segment, where it means only the Play pre-roll. Play counts in when the section under
  the playhead has `count_in`; loop Play only with the loop's `count_in`. Schema 1-4 files are migrated on read: master
  `on` false (or missing) → every section `metronome: false` and `count_in: false`; master `on` true → the section flags
  kept; then master `count_in` true → the first section's `count_in: true`. A v<=4 file with an empty tempo map has nothing to
  migrate, so its old master state is dropped. Schema-4 builds treat the file as newer and never overwrite it.
  **Schema 6** (gui-player-speed plan §2.7): `speed` is the track speed as a factor of a whole percentage, 0.25..2.0
  (read as `round(speed × 100)` clamped to 25..200 %, so older files, always 1.0, open at 100 %); a loop may carry
  `training` (`on`, `start`/`end` 25..200, `step` 1..175, `repeats` 1..99, whole percentages), written once set, dropped
  as a whole when damaged. Schema 6 because a schema-5 build clamps `speed` to 0.5..1.5 and would write it back. This
  build reads 1-6 and writes 6; schema-5 builds treat the file as newer and never overwrite it.
  **Schema 7** (gui-first-beat plan §2.1): the first segment may carry `found_ms`: the first beat is *set* (placed by Find
  start, automatically or by the button, or moved by hand; a hand move of a never-found first beat stores its old position).
  A set first beat is where the Player's playback and the export start (the audio before it is dimmed, never played, never
  exported; the files are not changed) and the reference of the first bar's offset readout. Read only on the segment that is
  first, as a finite number 0..1e9; dropped elsewhere. Without it (every file of schema ≤ 6) the track plays from 0:00 and
  exports the original + 4 beats (5 before 2026-10-26). The Player's automatic search runs at open only when the first segment starts at
  exactly 0.0 and has no `found_ms`; storing `found_ms` (also 0.0) is what makes it run once. This build reads 1-7 and
  writes 7; schema-6 builds treat the file as newer and never overwrite it (they would drop `found_ms`).
  **New sections start with Click off** (gui-player-transport): no format change and no schema bump. A missing
  `metronome` key still reads as on (every file written before, and every "on" section written since), `false` is off;
  new sections are simply created with `false`. The previous build reads and writes these files identically.
  **The track's one tempo map** (stems-beat-autodetect plan §2.2): `tempo` in `player.json` is also written by the Editor
  (Autodetect BPM, moving a detected change) through `TempoStore::replace`, entirely under the `PlayerHost` lock: if the
  Player holds the track, its pending state is flushed and its session closed (`PlayerEvent::Closed`; the Player view
  reopens the track when it is shown), then the file is loaded → tempo replaced (loops re-snapped keeping their time,
  speed, position and other fields kept; until gui-player-speed `speed` was reset to 1.0) → `write_atomic`. A failed flush refuses the write. The Player's
  `finish_open` re-reads a `player.json` whose revision changed since its off-lock load, so neither side loses the
  other's write. The Editor reads the map through the store (flushing an open Player session) at open and on each Editor
  view entry.
- **Edge-AI stems protocol ("calliope-stems API v1")**, types and client in
  `calliope-lib` (`stems_api`, `stems_client`), server `calliope-stems`; plain HTTP on the
  LAN, base URL from settings (e.g. `http://archserver:8765`); full table in the
  gui-stem-extraction plan §2.7:
  `GET /v1/health` → `{"service":"calliope-stems","api":1,"version","models":[...],"default_model":"htdemucs_6s","busy","max_duration_s":900,"max_upload_bytes"}`;
  `POST /v1/jobs?model=<m>` (body = FLAC, `Content-Type: audio/flac`, `Content-Length`) →
  `202 {"job","state":"queued"}` (400 model, 411 no length, 413 size/duration, 415 not FLAC,
  503 queue full);
  `GET /v1/jobs/<id>` → `{"job","state":"queued|running|done|failed|cancelled","progress","stems","error"[,"stem_levels"]}` (404 unknown);
  `stem_levels` (additive, gui-stem-extraction-active-time plan §2.2; it replaced the never-released
  `stem_peaks`, which clients ignore if a server-peaks build still sends it) is present only when `done`
  and measured: `[{"name","audible_ms" (integer, multiple of window_ms),"level_dbfs" (integer, -40),
  "window_ms" (100),"peak_dbfs" (display only, null = digital silence)}]`; a stem without an entry was
  not measured; no key = an older server or `--no-stem-levels`. The client validates it only on `done`
  (`stems_api::check_stem_levels`; names in `stems`, unique, window_ms 1..=1000, level -150..=0,
  audible_ms ≤ 24 h and a multiple of window_ms; otherwise "bad stem level list") and uses an entry
  only when its level and window equal its own `flac_level` constants;
  `GET /v1/jobs/<id>/stems/<name>` → FLAC (409 not done); `DELETE /v1/jobs/<id>` → 204 (cancel + cleanup).
  **Beats (additive, stems-beat-autodetect plan §2.4):** health gains `"tasks": ["stems"]` or `["stems","beats"]` (absent =
  stems only); `POST /v1/beats` (FLAC body, same checks as jobs; 501 without a tracker) → `202 {"job","state"}`; the job's
  status has `"kind":"beats"` (stem jobs have no `kind` key, unchanged JSON) and `"stems": null`;
  `GET /v1/jobs/<id>/beats` → `{"beats":[s..],"downbeats":[s..],"tracker"}` (409 not done, 404 unknown or not a beats job);
  `stems/<n>` of a beats job → 404. Beats document (`stems_api::check_beats`, on server and client): seconds, finite,
  0..duration+1 s, strictly increasing, ≤ 20 000 beats, each downbeat equals a beat within 1e-6 s, `tracker` ≤ 100 chars,
  JSON ≤ 1 MiB. Beat jobs share the queue and the single worker with separation jobs. The app derives tempo sections
  itself (`tempo_detect`); the server only reports beats.
  Errors are `{"error": "..."}`. **No auth** (LAN only, owner-approved default). Client:
  connect 5 s / request 30 s timeouts, 1 s polling, job id and stem names validated, ≤ 16
  stems, ≤ 1 GiB each, FLAC magic checked. "running" = the server confirmed processing start
  (UI shows "Working..."). A protocol conformance suite (`src/calliope-stems/tests/conformance.rs`)
  pins it. The protocol never promises a stem count. The GUI decides which stems are empty
  (`audible_ms < stem_audio::EMPTY_STEM_MIN_AUDIBLE_MS`, 15 s): stems the server reports empty are not
  fetched; every fetched stem is measured locally (early stop at 15 s; local emptiness wins)
  (active-time plan §2.4; logs carry `audible_s=…`, `source=server|local` and
  `server_levels=<n>/<total>`): `ImportEvent::Saved` and `JobSnapshot` carry
  `dropped: [{name, audible_ms}]`; the finished page says "Dropped empty stems: …"; an all-empty result
  fails the import (stage `server`, "Every stem is empty (less than 15 s above -40 dBFS), so no track
  was saved").
- **`calliope-stems` command line**: `--listen ADDR:PORT` (default `0.0.0.0:8765`; prints
  `calliope-stems listening addr=…` on stderr), `--work-dir` (default
  `~/.local/state/calliope-stems`), `--separator PATH` (**required**, so nothing starts the real
  model by accident), `--model` (`htdemucs_6s`), `--max-upload-mb` (300), `--max-duration-s`
  (900), `--queue` (2 waiting; 1 running, fixed), `--separator-timeout-min` (30),
  `--retention-hours` (24), `--no-stem-levels` (don't measure or report `stem_levels`), `--beat-tracker PATH` (optional;
  enables `POST /v1/beats`; a missing or non-executable path logs a warning and runs with beats off, a missing value is an error), `--beat-timeout-min` (10; hidden test knob `--beat-timeout-ms`, min 100); `--measure FILE...` (diagnostic: print each FLAC file's `audible_ms`/`windows`/`peak_dbfs` and exit, no `--separator` needed). Jobs live in memory; job folders `<work>/jobs/<uuid>/` carry a
  marker and are the only things it deletes. Logs on stderr (journald), prefix `calliope-stems: `.
  **Separator contract**: `<separator> <input.flac> <out_dir> <model>`, writes
  `<out_dir>/<stem>.flac`, optional stdout `progress <0..1>`, exit 0; outputs are validated.
  **Beat-tracker contract**: `<tracker> <input.flac> <out_dir>`, writes `<out_dir>/beats.json` (the beats document), optional
  `progress <0..1>` lines, exit 0; validated with `check_beats`; killed (process group) on cancel, timeout and server exit.
- **Track length limit**: 15 minutes, checked by Calliope before upload and by the server
  (`MAX_DURATION_S` in `calliope-lib`).
- **External tools** (not bundled, found on `PATH` once at start-up, versions checked):
  `yt-dlp` ≥ 2023.01 (`--ignore-config`, `--` before the URL, output only into the job
  folder), `ffmpeg`/`ffprobe` ≥ 5 (inputs as `file:<abs path>`, `-nostdin`, `-n`). Always argv
  arrays, never a shell. Children run in their own process group with PDEATHSIG (Linux).
- **Exports** (gui-export plan §2.3-2.6): from the Export view only the backing track leaves Calliope: the first
  `backings` variant of a stem track, else a plain track's `audio`; stems, `original` and tablatures never (the Player's
  loop export below takes the selected source). **BOSS RC-5**: the user picks the drive's
  root; it must hold a `ROLAND` folder ("No ROLAND folder in <base>: is the RC-5 mounted?"); memory N (1..99) is written as
  `<root>/ROLAND/WAVE/0NN_1/0NN_1.WAV` (`WAVE` and `0NN_1` created when missing, other files left alone): IEEE float 32-bit,
  stereo, 44.1 kHz (resampled by ffmpeg, mono duplicated), exactly `RIFF`/`WAVE` + 16-byte `fmt ` (format 3) + `data`,
  written by Calliope (`src/wav.rs`), never by ffmpeg's WAV muxer (it adds `fact`/`LIST`). **BOSS RC-500** (gui-export-rc500): the same drive check, WAV and writes; memory N (1..99), track T (1|2) is written as `<root>/ROLAND/WAVE/0NN_T/0NN_T.WAV` (only `WAVE` and `0NN_T` are created; the other track's folder is never touched); "No ROLAND folder in <base>: is the RC-500 mounted?". **MP3 / OGG**:
  `<folder>/<Band> - <Title>.mp3|.ogg` (invalid characters → `_`), ffmpeg libmp3lame `-q:a 2` (ID3v2.3, no ID3v1) or
  libvorbis `-q:a 6`, at the backing's own rate (MP3: ≤ 48 kHz), mono kept, tags title/artist/album/track (only with an
  album)/date. **Count-in** (required: a track without a tempo map
  cannot be exported): read from the Player's tempo map at export time (`TempoStore::load`, so an open Player session is
  flushed first; nothing cached). At the output rate R (gui-export-slow-count-in): `beat = round(R·60/bpm)` (first section's BPM, speed and
  `beats_per_bar` ignored), `f = 2` with the track's slow count-in (`exports.slow_count_in`), else 1, `count_in = LEAD_BEATS·f·beat`
  (`LEAD_BEATS = 4`), `silence = count_in`, `lead = silence + count_in`, `first = round(segments[0].start_ms·R/1000)`, `skip = first`
  when the first beat is set (`found_ms`, gui-first-beat), else 0. The file is `lead` zero frames + the decoded original after
  dropping `skip` frames; the Player's click (no accent) starts at output frames `silence + (first − skip) + round(k·f·beat)`,
  k = 0, 1, 2, 2.5, 3, 3.5, so the first beat is at `lead + first − skip`, half a beat (slow: one beat) after the last tick. At 120 BPM:
  normal = 2.0 s silence, ticks from 2.0 s, first beat at 4.0 s; slow = 4.0 s silence, ticks 1 beat apart from 4.0 s, first beat at 8.0 s.
  The flag is read at start, like the tempo map. Samples under a
  tick are clamped to ±1, all others bit-exact. **Writes**: a `.<name>.calliope-<pid>-<n>.part` file in the
  destination folder (created with `create_new`; ffmpeg encoders write it with `-y`), fsync, `rename` over the target
  (an existing target only after the user confirmed; otherwise exists-check + rename, since FAT has no hard links),
  directory fsync; a failure or cancel removes the part and the folders the export created. Destinations inside the
  repository root are refused. The only repository writes are the slow count-in switch (`exports.slow_count_in`, written by the pane, never by the job) and the export info (gui-export-info): after the rename, under the repository mutex, the job records `exports.<kind>` in the exported track's `track.json` (in the repository the plan was made for) and, for the RC-5, removes `exports.rc5` from every other track naming the same memory (one track per memory); for the RC-500, removes `exports.rc500` from every other track naming the same memory and track (one track per slot; RC-5 and RC-500 records never clear each other). A failure there doesn't fail the export: `done` carries `info_error` ("The export info wasn't saved: ..." / "The RC-5 info of \"<title>\" (memory <n>) wasn't cleared: ..."). Cancelled, refused or failed exports write nothing. **Quick RC-5 exports** (gui-export-rc5-quick): after a successful RC-5 export in the current visit of the Export view, the next RC-5 exports skip the folder dialog and use the same folder while it is still a folder with `ROLAND/`; every other check and the overwrite confirmation still run (decision 2026-10-28 below). The RC-500 has the same behaviour with its own quick folder, independent of the RC-5's (gui-export-rc500). **Tascam track export** (gui-export-tascam, from the Export view): the same bytes as the RC-5 export (count-in and slow switch included) are written as `<root>/MUSIC/backing/<Band>/<Album>/<NN - Title>.wav` (`tascam_track_target`; `<root>` as for the loops below), on the drive both views share; recorded as `exports.tascam` with the path relative to the drive, clearing no other track's record. **Tascam loop export** (gui-loop-export-tascam, from the Player): the current loop of the selected source, at the original speed, is written as `<root>/MUSIC/practice/<Title> - <Band> - loop <n>.wav` (the same float32 stereo 44.1 kHz WAV and writes; `<root>` must hold a folder named exactly `MUSIC`; an existing `practice` in another case is used). With the loop's Count-In on, the Player's count-in precedes the audio, else the file is exactly the loop; no tempo map is needed, the lead silence and slow count-in above do not apply, and nothing is recorded in `track.json`.
- **Window**: label `main`, title `calliope`, default 1280x800 centred, minimum 1024x640,
  created hidden and shown by the window-state plugin after it restores the geometry.

## Repository layout

```
Cargo.toml                workspace only: members = the four crates below,
                          default-members = calliope-gui, resolver 2
Cargo.lock, target/       one lock (committed) and one build dir for the whole workspace
specs/, docs/             specs, plans, architecture, UI guide (docs/ui.md), licences (docs/licences.md)
CLAUDE.md, .claude/       agent instructions and settings
src/                      ALL source (owner requirement), one folder per crate
  calliope-gui/           the desktop app (package calliope-gui); npm project + Tauri app
    Cargo.toml, build.rs  version generation, frontend-built check, tauri_build::build()
    capabilities/main.json  ACL: the app's own commands for window `main` (no plugin/core permissions)
    permissions/autogenerated/  generated by build.rs from the app manifest (gitignored)
    tauri.conf.json       Tauri 2 config (frontendDist = "dist", strict CSP, bundling disabled; never devUrl/devCsp)
    tauri.dev.conf.json   dev-only overlay (devUrl, beforeDevCommand, devCsp), used only by `npm run dev:app`
    .taurignore           keeps `tauri dev` from rebuilding Rust on frontend edits
    package.json / -lock  the GUI's npm project (scripts below; lock committed)
    vite.config.ts        Vite root = src/ui, outDir = dist/, $lib alias, vitest config
    svelte.config.js, tsconfig.json, components.json (shadcn-svelte CLI config)
    icons/                app icons
    README.md             build, run, test and usage of the GUI
    src/lib.rs            declares all modules (library crate `calliope_gui`); main.rs is the thin binary
    src/*.rs              Rust modules (cli, version, gui, ipc, settings, fsutil,
                          track_meta, repository (+ repository_tests), picker, local_source, import_tmp,
                          tools, media, download, import_job (+ import_batch), import_normalize (+ import_normalize_tests), stem_audio, mixer, transport,
                          audio_out, editor (+ editor_tests), backing_render (+ backing_render_tests), loudness (+ loudness_tests),
                          backing_normalize (+ backing_normalize_tests), tempo_map,
                          player_state, player_source, metronome, player (+ player_tests),
                          player_ipc, tablature_state, tablature_ipc, tab_sync_store, tab_sync_job, tab_sync_ipc, mix_waveform, tempo_detect, tempo_store,
                          beat_detect (+ beat_detect_tests), section_bpm (+ section_bpm_tests), player_bpm,
                          first_beat, speed, stretch, wav, loop_cut, export_rules,
                          export_audio, export_job (+ export_job_tests), export_ipc, export_record, ...)
    src/ui/               frontend: index.html, main.ts, app.css, App.svelte,
                          components/ (library/ = tree, pane, tablature panel;
                          import/ = source page (URL box, or local file/folder path box + Browse +
                          Extract), edit pane, extraction progress, batch progress (BatchProgress);
                          editor/ = EditorPane, StemLane, MixLane, TimeField (also used by the Player);
                          player/ = PlayerPane, PlayerHeader (source, title, status line, messages), HideButtons,
                          TablatureBox (TabTopRow with SyncButton, TabRows), ShortcutsDialog, SourceSelect, BookmarkMarks (triangles, given to WaveformView as `overlay`), WaveformView (shared with the Editor's Mix lane, props-driven;
                          Player mode `freeMove` edits sections), SectionBpmInput (BPM overlay), BpmSection, SectionsSection (+ SectionOffset: the Start row),
                          PlaybackSection (+ SpeedControl), LoopsSection (+ TrainingPopover) (Sections with BPM inside, Loops, then
                          Playback with the Speed group, stacked; Sections beside Loops in wide windows);
                          export/ = ExportPane;
                          library/TrackBrowser.svelte = tree column shared by Library, Editor, Player and Export;
                          TrackFields.svelte shared by Library and Import),
                          views/ (one file per main view),
                          lib/ (ipc.ts, views.ts, theme.ts, app-state.svelte.ts,
                          fuzzy.ts, library-tree.ts, track-draft.ts, library-state.svelte.ts,
                          library-order.ts (reorder patches, drop gaps, neighbour after delete),
                          library-rename.ts (band/album rename plans), library-ops.svelte.ts (reorder/delete actions),
                          url-check.ts, import-state.svelte.ts, editor-state.svelte.ts, time-format.ts,
                          player-state.svelte.ts, player-messages.svelte.ts, player-keys.ts, tab-state.svelte.ts,
                          tab-sheet.ts, tab-svg.ts, tab-format.ts, tab-paging.ts, tab-events.ts, tab-follow.ts, tab-marks.ts, tab-sync.svelte.ts, bookmarks.svelte.ts, export-state.svelte.ts, export-format.ts, loudness-format.ts, bar-format.ts, bpm-format.ts, speed-format.ts, waveform-geometry.ts,
                          utils.ts, components/ui/ = shadcn components owned by us),
                          *.test.ts next to the code
    dist/                 generated by `vite build`, gitignored, embedded into the binary
    tests/                cargo integration tests (cli, frontend, acceptance_* (incl. acceptance_export, acceptance_section_bpm, acceptance_backing_normalize, acceptance_import_normalize), gui_smoke, gui_e2e,
                          gui_library_e2e, gui_import_e2e, gui_editor_e2e, gui_player_e2e, gui_export_e2e, player_realtime); fixtures/library-sample/ = sample
                          repository (v1), library-v2/ = mixed v1/v2 incl. a stem track,
                          import/ = generated audio/video/stem fixtures (make-fixtures.sh),
                          library-editor/ = stem tracks for the Editor (editor/make-fixtures.sh),
                          library-player/ = tracks for the Player incl. an MP3 backing and a player.json
                          with two tempos and loops (player/make-fixtures.sh), library-export/ = export cases:
                          mix, no mix, MP3, mono, 48 kHz, tempo with/without padding, missing mix, odd names
                          (export/make-fixtures.sh), first-beat/noisy-intro.flac = 1.2 s of
                          low noise then a 440 Hz tone (first-beat/make-fixtures.sh; tests copy it into their temp
                          repositories), tablature/ = small tabs of our own music (make-fixtures.mjs), never real songs
      support/            test-only stand-ins: stub-separator (bash), stub-beat-tracker (Python 3 stdlib),
                          bin/yt-dlp (Python 3 stdlib)
  calliope-lib/           shared library (package calliope-lib, lib calliope_lib): Cargo.toml,
                          src/{lib,stems_api,stems_client,flac_level,process}.rs, tests/; no Tauri
  calliope-tabsync/       matching a tab with a recording (package calliope-tabsync): Cargo.toml,
                          src/{lib,events,stft,features,coarse,fine,bars,align,judge,points,synth}.rs, tests/{align,red}.rs,
                          examples/align.rs (matches one song from the command line, writes nothing); no Tauri
  calliope-stems/         the edge-AI stems server: Cargo.toml, src/*.rs, tests/conformance.rs,
                          separators/audio-separator.sh, trackers/beat-this.sh,
                          deploy/calliope-stems.service, README.md;
                          no Tauri
```

All source lives under `src/` (an owner requirement), one folder per crate; further crates go
in `src/<crate>/` and into the workspace `members`. Each crate keeps its own config files next
to its `Cargo.toml`. The shared test fixtures and stand-ins live in the GUI crate's `tests/`,
and the tests of `calliope-lib` and `calliope-stems` reference them as
`../calliope-gui/tests/...`. A static test keeps Tauri/GTK out of the server and lib crates and
the server out of the GUI.

## Build and run

- All `npm` commands run in `src/calliope-gui/`; build output goes to the workspace
  `target/` at the repository root. `cargo` commands work from anywhere in the repository
  (`-p <crate>` or `--workspace` pick the crate).
- Prerequisites: Rust, `webkit2gtk-4.1 gtk3 base-devel alsa-lib clang` (clang = libclang for the time-stretch binding's
  bindgen; the C++ compiler comes with base-devel), Node.js >= 22.18 with npm; run
  `npm ci` (in `src/calliope-gui/`) once after cloning and after `package-lock.json` changes. At run time the import
  needs `yt-dlp` and `ffmpeg` (`pacman -S yt-dlp ffmpeg`); tests need `ffmpeg`, `python3` and
  `unshare`/`ip` (util-linux, iproute2), never yt-dlp or the real separation model.
- Server: `cargo build --release -p calliope-stems` gives `target/release/calliope-stems`
  (needs no Tauri/GTK/npm). Deployment to archserver is manual (README in
  `src/calliope-stems/`, example unit `deploy/calliope-stems.service`, `systemctl --user`).
- Build: `npm run build:app` (= `vite build && cargo build --release`) gives
  `target/release/calliope-gui`.
- Run: `npm run app` (= `vite build && cargo run`).
- Plain `cargo build` does not run npm. It works once `dist/` exists. If
  `dist/index.html` is missing, `build.rs` stops with a message naming `npm run build:app`.
  If `src/ui/` is newer than `dist/index.html`, a debug build prints a `cargo:warning` and a
  release build fails (naming `npm run build:app`).
  Vite/Vitest cache lives in the GUI crate's `node_modules/.vite` (`cacheDir`), not in `src/ui/`,
  because build.rs watches `src/ui`.
- The workspace `Cargo.toml` builds `calliope-tabsync` with its FFT, `claxon`, `flacenc`, `ebur128` and `signalsmith-stretch` (its vendored C++ is compiled by the
  crate's build script with the package's opt-level) with `opt-level = 3` even in the dev profile, so debug builds and
  tests decode/encode/measure/stretch audio at a usable speed.
- Dev: `npm run dev:app` (= `tauri dev --config tauri.dev.conf.json`, with `@tauri-apps/cli`
  as an npm dev-dependency). It starts the Vite dev server on `http://localhost:5173` (hot
  reload), then `cargo run` with the dev overlay passed in `TAURI_CONFIG`. The overlay has a
  dev-only `devCsp` = the production CSP plus `'unsafe-inline'` in `style-src` and
  `ws://localhost:5173` in `connect-src`, and nothing else.
- Release/normal builds are plain cargo without `TAURI_CONFIG`. Plain cargo builds are
  `tauri::is_dev()` (no `custom-protocol` feature), so Tauri would honour a devUrl/devCsp
  found in the config. Hence:
  - `tauri.conf.json` never contains `devUrl`/`devCsp`/`beforeDevCommand` (static test);
  - `build.rs` fails a release build whose `TAURI_CONFIG` mentions `devUrl`/`devCsp`, and
    skips the `dist/` checks only in debug dev runs.

## Frontend rules

- CSP-safe code (the production build runs under the strict CSP; dev mode's looser `devCsp`
  must not hide violations, so check with `npm run app` too): no inline `<script>`/`<style>` in HTML, no static `style="..."` attributes in
  `.svelte` files (Svelte parses them from an HTML template, so the CSP blocks them). Use
  Tailwind classes or `style:` directives (CSSOM, which is allowed). No `data:` assets
  (`assetsInlineLimit: 0`). No remote URLs. No libraries that inject inline scripts/styles
  at runtime (e.g. `mode-watcher`, `sonner` as shipped). alphaTab does it too, so only its low-level renderer is used,
  and `tab-svg.ts` moves the `style` attributes of its SVG to the CSSOM.
- Keys of the Player: one table, `src/ui/lib/player-keys.ts`, for the handler and the `?` list. Matched by character
  (`e.key`; AltGr and, for punctuation, Shift allowed). A focused control keeps only the keys it uses; only text fields,
  dialogs and open lists keep all. A mouse click on a Player button does not keep the focus. Exception: the bookmarks'
  digits go by position (`e.code`), after the table, because Shift and the layout change their character (gui-player-bookmarks).
- Messages of the Player: in its header row (`player-messages.svelte.ts`), whose height is fixed. A hidden panel's own
  messages show there too. Only what is about the tab file (why it cannot be shown, no room for a row) is in the tablature
  box; the file's error moves to the header when the box has no room for text. Hidden panels stay mounted (`display: none`).
- Tablature rows: the wheel is counted in notches by `wheelDeltaY` (120 per notch), with `deltaY` only as the fallback:
  WebKitGTK's `deltaY` of a notch grows with the window's height. With panels hidden the rows area (not the box) has a
  minimum height of 10.75 rem. A tab is read and parsed again when the track's `revision` changes, so that a file the
  Library updated under the same name is shown anew.
- Tablature that follows (gui-tablature-sync): cursor, tint, point markers and bookmark numbers lie **under** the row's SVG, so nothing ever covers alphaTab's
  logo; clicks are handled on the row. Red (`#ff5c5c` dark, `#dc2626` light) means "does not fit the recording", blue is the cursor, violet (`--bookmark`) the bookmarks, amber stays the app's accent.
  Colours of notes go through alphaTab's `NoteStyle` and a repaint of the row, never through its SVG group names.
  For the place of the music use `heard_ms` of the transport (what is heard now), not `position_ms` (what was given to the sound card).
- Theme: `.dark` class on `<html>` (static in `index.html`, so first paint is dark), toggled
  by `src/ui/lib/theme.ts`. Tokens live in `src/ui/app.css` (shadcn neutral + amber accent).
- Shared UI state: `src/ui/lib/app-state.svelte.ts` (module-level `$state`). Views go in
  `src/ui/views/`; the view registry and shortcuts are in `src/ui/lib/views.ts`.
- Every view's heading is `<h1 id="view-heading" tabindex="-1">` (focus target after a
  shortcut).
- Look and behaviour: `docs/ui.md` (including "Decided by the team").

## Testing without hardware
<!-- Simulators/fakes per device, and how to run them. -->

- Whole headless suite: `npm test` (= `npm run check && npm run test:ui && npm run build && cargo test && cargo clippy --all-targets -- -D warnings`).
- Pure logic (parsing, formatting, settings, metadata, later: timing math) is unit-tested in
  its Rust module. The repository is tested on temp repositories (`tempfile`) in
  `src/repository_tests.rs`. These are module tests of the library target (they run once, in
  the `lib` test binary).
  Each test also checks that a sibling "outside" folder is unchanged. The committed sample
  repository `tests/fixtures/library-sample/` is always copied to a temp dir first.
- **Tests never touch the user's data**: no test reads or writes `~/.local/share/calliope`,
  `~/.config/app.calliope.gui` or the OS trash. Rust tests take paths as parameters (no env
  lookups), frontend tests fake IPC, and GUI tests use temp XDG dirs and assert that the
  repository root is under `target/`.
- `calliope-gui` is a library (`src/lib.rs`, crate `calliope_gui`, declares all modules) plus a
  thin binary (`src/main.rs`: CLI dispatch, then `gui::run()`). Integration tests in `tests/`
  `use calliope_gui::...` (no `#[path = "../src/..."]` includes, which re-ran every module's unit
  tests in each test file). Modules the tests need are `pub mod`; items they need are `pub`,
  the rest stays `pub(crate)`. Test doubles the integration tests need (`ManualBackend`,
  `ScriptedPicker`) are `#[doc(hidden)] pub` and always compiled; only the env-driven
  `ScriptedPicker::from_env` stays behind `e2e-hooks`. `build.rs` still includes `version.rs`
  by `#[path]` (it cannot depend on the crate).
- CLI behaviour is tested headlessly by running the built binary (`CARGO_BIN_EXE_calliope-gui`)
  with `DISPLAY`/`WAYLAND_DISPLAY` removed.
- Static checks (`tests/frontend.rs`): strict production CSP (no `'unsafe-inline'`/`'unsafe-eval'`/`ws:`), no `devCsp`/`devUrl` in `tauri.conf.json`, `devCsp` in `tauri.dev.conf.json` = production CSP plus only the two allowed tokens, window config, no
  inline code in `src/ui/index.html` or `dist/index.html`, no static `style=` in `.svelte`,
  all assets local (woff2 bundled, no `http(s)://` or `data:` URLs in CSS).
- Native file dialogs in GUI tests: the cargo feature `e2e-hooks` (only `npm run test:gui`
  enables it) plus the env var `CALLIOPE_E2E_DIALOG_ANSWERS=<file>` replace the dialogs with a
  scripted picker (one line per dialog: `<kind> <abs path>|CANCEL`; kinds include
  `import-audio`, `import-video`, `import-directory`). The scripted picker records each request's start folder
  (`ScriptedPicker::starts()`, used through `Arc<ScriptedPicker>` in Rust tests); GUI tests assert the start folder from
  the `calliope: dialog start` log line. Without the env var the
  real GTK dialogs open; one test checks a real dialog by screenshot and Escape. `build.rs`
  fails a release build with `e2e-hooks`, and a static test keeps it out of the release npm
  scripts and the default features.
- Frontend logic and components: vitest + jsdom + @testing-library/svelte, with IPC faked by
  `mockIPC` from `@tauri-apps/api/mocks` (`src/ui/**/*.test.ts`). Type check: `svelte-check`.
- **GUI on a real display**: agents have X display `:1` (i3, 1920x1200). `gui-shot <out.png>
  [window-regex] [timeout]` takes a screenshot (the agent then views the PNG), `xdotool` sends
  keys and clicks, and `i3-msg` floats, resizes and closes windows (i3 tiles windows and
  ignores the requested size/position unless they're floating). GUI tests are `#[ignore]`d
  cargo tests (`tests/gui_smoke.rs`, `tests/gui_e2e.rs`, `tests/gui_library_e2e.rs`,
  `tests/gui_import_e2e.rs`, `tests/gui_export_e2e.rs`, ...), run with
  `npm run test:gui` (built with `--features e2e-hooks`; see "Parallel GUI runs" below). Library e2e tests also
  assert on the files on disk. They launch the real binary with temporary
  `XDG_CONFIG_HOME`/`XDG_DATA_HOME`/`XDG_CACHE_HOME` (never the user's real config), assert
  on the `calliope-ui:` stderr lines and on the settings/window-state files, fail on any
  `csp-violation`, and save screenshots to `target/gui-shots/` for visual review. "Offline"
  is a launch under `unshare -rn` (no network namespace; X11 still reachable). Agents never
  open windows on any other display. (The earlier note that agents have no display server is
  outdated.)
- **Parallel GUI runs**: `npm run test:gui` runs `scripts/test-gui.sh`: build once (`npm run
  build`, `cargo build -p calliope-stems`, `cargo test --no-run --features e2e-hooks`), then
  every GUI test binary on its own private X display (Xvfb, or `/usr/lib/Xorg` with the dummy
  driver when Xvfb is not installed; displays `:90` and up, each with its own `i3` because the
  tests float windows with `i3-msg`), with `--ignored --test-threads=1` inside a binary (tests of
  one binary stay serial). The user's `$DISPLAY`, `WAYLAND_DISPLAY` and `XAUTHORITY` are not
  passed on and `HOME` is a folder under `target/gui-e2e/`. Binaries don't share state: each
  test owns `target/gui-e2e/<test>/` (test names are unique across binaries, keep it so),
  screenshot names are unique, `calliope-stems` is only started inside `unshare -rn` (its fixed
  port 8765 is per network namespace, so it also never meets a real server on the host), and the
  tests are built once. Logs: `target/gui-logs/<binary>.log`. `DISPLAY=:1 npm run
  test:gui:serial` runs the same binaries one after the other on an existing display. The script unsets `I3SOCK`:
  inherited from a shell inside i3, it would send the tests' `i3-msg` commands (also `kill`) to the user's own i3
  instead of the i3 of `$DISPLAY`.
- **Screenshot sweeps** (themes x sizes x states) only run with `CALLIOPE_GUI_SHOTS=1`
  (`gui_player_e2e::visual_review`); by default each test takes its normal screenshots only.
- **Beat detection** → the real `calliope-stems` with `--beat-tracker tests/support/stub-beat-tracker` (modes
  `ok` (120 BPM from 0.5 s for whole bars up to half the input, then 90 BPM), `steady`, `bar-end`, `bpm:<v>`, `slow-bpm:<v>`, `irregular`, `few`, `fail`, `slow`, `hang`,
  `bad-output`, via `STUB_TRACKER_MODE` or `<work dir>/stub-tracker-mode`; argv to `$STUB_TRACKER_LOG`) and
  `--beat-timeout-ms`; an "old server" is the binary without `--beat-tracker`. The real adapter is only syntax-checked
  (`bash -n` and `ast.parse` of its embedded Python); no test runs Beat This! or PyTorch. Tempo sections are tested on
  synthetic beat lists (`tempo_detect`), the mix waveform's 0.3 s debounce with injected `Instant`s and a blocking peaks
  hook (`EditorManager::set_peaks_fn`), the detection job against the real server with 50 ms polling.
- **Player tempo-section edits** → pure `tempo_map` tests (operations, refusals, monotonic `ms_at`/`tick_near` around
  placed changes), `player_tests` (grid upload, 500 ms write, stale guard) and `tests/acceptance_player_backend.rs` `ts*`
  (ManualBackend: click onsets at exact frames before/after an edit, source samples continuous across an edit while
  playing, reopen from disk); fixture maps with detected changes are written into the temp copy as `player.json`. The GUI
  test `gui_player_e2e::player_tempo_sections` checks the clicks in the capture WAV. The Player pane logs
  `calliope-ui: player layout overflow=<px> width=<px>` after its size settles, so GUI tests assert the scroll target
  instead of judging scrolled screenshots only.
- Test-only server option `--separator-timeout-ms N` (hidden like `--janitor-interval-ms`, min
  100, wins over `--separator-timeout-min`) lets the acceptance test exercise the separator
  timeout in about a second.
- Rust suites run with `--workspace` (`cargo test --workspace`, `cargo clippy --workspace
  --all-targets -- -D warnings`); `npm test` builds `calliope-stems` first.
- **Edge-AI server** → the real `calliope-stems` binary (`target/debug/calliope-stems`, or
  `CARGO_BIN_EXE_calliope-stems` in its own tests) with `--listen 127.0.0.1:0` (port printed
  on stderr) and `--separator tests/support/stub-separator` (canned stems from
  `tests/fixtures/import/stems/`; modes `ok|fail|slow|hang|bad-output|not-flac|sparse|silent|undecodable|boundary`
  (the canned `stems/` are 16 s tones, 16 s audible; `sparse`: piano all zeroes, other = short loud
  bursts (9.5 s audible, peak -8 dBFS), guitar = eight 2 s phrases (16 s audible), from
  `tests/fixtures/import/stems-quiet/` and `stems-activity/`; `boundary`: guitar 15.0 s, other 14.9 s,
  piano bursts; `silent`: all six all zeroes; `undecodable`: piano is `fLaC` + junk, so the server
  cannot measure it, other is a 1 s quiet tone; `seq:M1,M2,..`: run n (counted in `<work dir>/stub-runs`) uses the n-th
  mode, the last repeats, so one file of a directory batch fails (`seq:ok,fail,ok`) or hangs (`seq:ok,hang`)) via
  `STUB_SEPARATOR_MODE` or `<work dir>/stub-mode`; argv logged to `$STUB_SEPARATOR_LOG`). The
  real adapter is only syntax-checked (`bash -n`); no test runs audio-separator or the model.
  The conformance suite `src/calliope-stems/tests/conformance.rs` checks every endpoint with
  raw HTTP and with the shared client. An "old server" is the real binary with `--no-stem-levels`
  (or the scripted fakes in `tests/acceptance_silent_stems.rs` (pre-peaks) and
  `tests/acceptance_server_levels.rs` (server-peaks era, sends only `stem_peaks`)); "a stem was never downloaded" is
  asserted on the server's stderr request log (`request method=GET path=…/stems/<name>`).
- **YouTube / yt-dlp** → `tests/support/bin/yt-dlp` (fake; refuses any host not ending in
  `.example`; behaviours by URL path: `ok`, `http403`, `offline`, `slow`, `no-total`; resumes
  `.part` files; logs its argv to `$FAKE_YTDLP_LOG`). Rust tests pass its path explicitly;
  GUI tests put `tests/support/bin` first on `PATH`.
- ffmpeg/ffprobe are the real local tools (no network) on self-generated fixtures.
- **Typed local paths**: `local_source` is tested on temp files (FIFO, dangling symlink,
  `chmod 000`, folders, wrong extensions) with an injected home (no test reads the real `~`); the same for the start-folder
  rules and the folder listing (hidden files, subfolders, symlinks, FIFOs, name order);
  `tests/acceptance_existing_track_import.rs` drives typed paths (plain, quoted, `file://`) through
  the real import with the stub server, and also holds the directory-batch and Browse start-folder acceptance tests
  (`ac_*`; an app restart = reopening the `SettingsStore` from the same file); GUI tests type absolute paths under
  `target/` only (`media/album/`, `media/three/`, `media/no-songs/` are created by `import_dirs`).
- **No test reaches the internet or the LAN.** Import GUI tests run the app under
  `unshare -rn` with only loopback up, and `calliope-stems` (stub separator) inside the same
  namespace on 127.0.0.1:8765; tests use `127.0.0.1` and `.example` URLs only. Agents never
  deploy, install or start `calliope-stems` with the real separator.
- **Audio output** → `src/audio_out.rs` backends. Unit tests use `ManualBackend` (the test pulls
  samples from the real render callback and compares them with the expected mix). Builds with
  `e2e-hooks` (GUI tests) can only use `NullBackend`, which consumes audio in real time on a thread;
  `CALLIOPE_E2E_AUDIO=capture:<abs path>` also writes what would have been heard to a float32 WAV
  that tests analyse (tone energy per stem frequency). `CpalBackend` (the real device) is never
  constructed by any test (a static test limits where it is referenced), so no test can make a sound
  or needs a sound card. Timing rules (0.3 s resume) are tested with injected `Instant`s, not sleeps.
  Rendered files are decoded and compared sample by sample. Real playback is a manual check.
- **Player audio** → the same backends. The player's `Engine` is tested directly (`apply`/`render`) and through
  `ManualBackend`: exact source samples, 3 ms fades at jumps, click onsets at exact frames, count-in timing, loop
  repeats. GUI tests analyse the capture WAV: tone presence per source frequency (330/440/550/660 Hz fixtures) and
  click onsets in the 1.5-2 kHz band. Non-FLAC sources go through the real local `ffmpeg` on a generated MP3 fixture.
  **Speed** (gui-player-speed): the stretcher on synthetic tones (440 Hz ± 2 Hz at 50-200 %, duration ± 1 %, burst
  alignment ± 10 ms); the engine's click-on-beat rule by two renders with the same commands (clicks over a silent source,
  beat bursts without clicks: same timeline, onsets compared); continuity as "no 10 ms window below 50 % of the tone's
  RMS" across speed changes, wraps and training passes; `tests/player_realtime.rs` counts Rust allocations on the render
  thread (must be zero after construction; C++ allocations are covered by code reading). At 100 % the engine stays
  bit-exact. Listening quality is a manual check.
- **Tab sync** (gui-tablature-sync): `calliope-tabsync`'s feature `synth` makes a band with a known, wandering tempo (events, bar times, one track per
  stem); all bars must come back within 50 ms (that proves the arithmetic, not the accuracy on real songs). The GUI crate writes its FLAC stems from the same generator and `tablature/sync-events.json` (our own music).
  Real songs never enter the repository: `examples/align.rs` compares them with the owner's trial outside of it, run by the orchestrator. The output's delay is
  tested with a fake clock (`ManualBackend::set_ahead`); the real one is a manual check. `gui_player_e2e::player_tab_sync` runs
  the sync and the following in the app and compares the cursor with the capture WAV; its numbers go to `target/gui-shots/tabsync.txt`.
- **Library order and delete** (gui-library-album-order): planners are pure TS (`library-order`, `library-rename`) tested in
  vitest; component tests drive pointer drags with `fireEvent` on `window` and stubbed `getBoundingClientRect`. GUI tests
  use seeded temp repositories (`tests/common` `seed_dirs`: only the given schema-2 tracks), drag with `drag_xy`
  (xdotool mousedown, stepped mousemove, mouseup), use `alt+Up`/`alt+Down`/`Delete` keys, and wait on the `reorder`/`drag`/
  `deleted`/`rename` log lines. A track that cannot be deleted is made by changing its `track.json` after the Library
  loaded (revision conflict); Rust tests also use `chmod 0555` on the track folder (skipped as root, e.g. under
  `unshare -r`). Tagged import sources are made at test time with the local `ffmpeg -c copy -metadata track=…`
  (`tagged_copy`).
- **Exports** (gui-export): the **BOSS RC-5** is a temp folder with a `ROLAND/` subfolder (without it = "not the RC-5's
  root", `chmod 0555` = an unwritable drive, removed between plan and start = unmounted); MP3/OGG destinations are temp
  folders. The real local `ffmpeg`/`ffprobe` decode and encode the committed `library-export` fixtures; fake ffmpeg scripts
  in temp dirs stand for an ffmpeg without encoders and for hanging/failing encoders. Audio is checked by decoding the
  result (sample equality for 44.1 kHz sources, exact click frames for the count-in, Goertzel tone checks after
  resampling, durations ± 30 ms for MP3/OGG) and by reading the WAV header bytes; every export test asserts the repository
  copy is byte-identical afterwards (refused, cancelled and failed exports), or identical apart from `exports` (successful ones: `track.json` compared as JSON without `exports`, every other file byte for byte). GUI tests answer the `export-rc5` / `export-audio` dialogs with the scripted picker and
  slow an export to real time with `CALLIOPE_E2E_EXPORT_PACE=1` (`e2e-hooks` only) to press Cancel. A real RC-5 is a manual
  check.
  Export info (gui-export-info): the RC-5's previous holder and "one track per memory" are set up by writing `exports` into fixture copies at test time; an unwritable `track.json` is `chmod 0555` on the track folder (skipped as root); the MP3/OGG start folder is read from `ScriptedPicker::starts()` headless and from the `dialog start ... from=recorded` line in GUI tests; GUI tests read `export last` / `track exports` / `export recorded` / `export cleared` lines.
  Quick RC-5 exports (gui-export-rc5-quick): "no dialog" is proved headless by `ScriptedPicker::starts()` (no new request, the answers file untouched) and in GUI tests by the `dialog skipped` line, no new `dialog start` line and no unused or mismatched answer; an unplugged RC-5 is `ROLAND/` (or the folder) removed; leaving the view is a real Alt+5 / Alt+6 in GUI tests and an unmount/re-render in vitest; the layout is checked by `export layout ... hscroll=` and screenshots at 1280x800 and 1024x640.
  RC-500 (gui-export-rc500): a temp folder with `ROLAND/`, the same fake as the RC-5; "track 1 untouched" = pre-written `007_1/007_1.WAV` and a dummy `ROLAND/DATA` file compared byte for byte; the RC-500 file of track 1 is compared byte for byte with an RC-5 export of the same track; dialogs are answered with `export-rc500 <dir>` lines; the other holders are set up with `write_exports`; GUI click positions come from the `export geometry` line, and `export_view_buttons` checks the constants against it (± 4 px).
  Slow count-in and lead silence (gui-export-slow-count-in): exact WAV frames (zeros before the first tick, tick onsets ± 3 frames, bit-exact audio from the first beat) for both settings on fixture copies; MP3/OGG by duration, a quiet lead and Goertzel ticks; "restart" = new state objects on the same temp repository headless and a second app run in GUI tests; GUI tests click the switch and read `export slow` / `export count-in` lines and `track.json`.
- **Tablatures** (gui-tablatures): `tests/fixtures/tablature/` holds tabs written by us with alphaTab's own exporter (band with drums,
  one lane, drums only, cut in half, a fake `.tg`); **the owner's tab files are never copied into the repository**. alphaTab runs for real
  in vitest (jsdom has no canvas, it uses its width tables); the CSP and the look are checked in the GUI tests. "Playback is not disturbed" = the
  capture WAV has no gap while a tab is opened, zoomed and changed.
- **First beat** (gui-first-beat): the detector on synthetic PCM built in the tests (LCG noise, tones, clicks, fades) and on
  `tests/fixtures/first-beat/noisy-intro.flac`; the automatic run and Find start through the IPC bodies
  (`player_ipc_tests`), the floor and the count-in at the first beat with `ManualBackend` (exact frames), the trimmed export
  with the real local ffmpeg (bit-exact from the cut); the manager-level `PlayerManager::open` never runs the detector, so
  older tests keep their maps. GUI: capture WAV (ticks, then the 440 Hz onset 4 beats after the first tick) and screenshots
  of the dimmed lead-in.
- **First beat tuning** (gui-first-beat-tuning): frontend only. The keyboard readout's lifetime is tested with vitest fake
  timers (`KEY_READOUT_MS`); the field's clamp (`clampMoveSteps`) is checked against the Rust clamps' values; Prev / Next
  are checked to send the same `jump-section` payload as Start of the neighbouring section. GUI: `player_first_beat_tuning`
  (typed offsets checked in `player.json`, jump positions from the logs, Next and Start while playing on the capture WAV,
  the layout log) and readout screenshots in the Player and the Editor. The Player's controls grew by one row, so the
  window-coordinate constants below the tablature box in `gui_player_e2e.rs` / `gui_player_acceptance_e2e.rs` were
  measured again; any later change to the Player's height must do the same.
- **Section BPM detection** (gui-section-bpm-detect): the real `calliope-stems` on 127.0.0.1 with the stub tracker's
  `bpm:<v>` (steady beats at any tempo from 0.25 s), `slow-bpm:<v>` (about 2 s, for Cancel and edits during a run),
  `irregular` (no steady beat) and `few` (too few beats); a closed port is "server down", the binary without
  `--beat-tracker` an old server. When its mode comes from a `stub-tracker-mode` file the stub copies its input to
  `stub-tracker-last.flac` next to it, so tests check the piece really sent (frames = the slice, samples or tone = the
  selected source). The manager's guards use a fake run finished by the test (`BpmShared::finish`); the live application
  is checked with ManualBackend click onsets; `tests/acceptance_section_bpm.rs` holds one test per acceptance criterion;
  GUI: `gui_player_e2e::player_section_bpm_detect` (`common::start_player_stems`). The Start row did not change height,
  so only `FIND_START` and the new `SEC_DETECT` positions were measured again.
- **Loudness and Normalize** (gui-backing-normalize): no external test files. `loudness_tests.rs` synthesises the EBU
  Tech 3341 signals: cases 1-5 (stereo 1 kHz tones and level sequences, ±0.1 LU) at 48 and 44.1 kHz (case 1 also at
  22.05 kHz), a left-only tone (channel weights, -26.0), and the true-peak cases 15-19 (sines at fs/4, fs/6, fs/8 with phase
  offsets, ±0.1 dB) with 20 ms raised-cosine fades: an abrupt tone start makes any band-limited interpolator overshoot (up to
  +0.65 dB on case 18), which is a property of the signal, not of the meter. Tech 3342 (loudness range) is not used. Files are
  written with `flacenc`, decoded with claxon and compared sample by sample against `quantise(x · db_to_gain(gain_db))`
  (the gain is folded into the stem gains in f32, so tests rebuild it in the same order). Cancel during the write pass uses
  the job pace (`EditorManager::set_job_pace`; GUI: `CALLIOPE_E2E_BACKING_PACE=<ms per block>`, `e2e-hooks` only). The Player
  reopen is checked with `ManualBackend` samples (headless) and the capture WAV's tone power (GUI). The Mix lane logs
  `editor layout mix=<px> overflow=<px> width=<px>`, so GUI tests assert the lane never grows.
- **Import normalization** (gui-import-normalize): no committed audio. Tests synthesise 44.1 kHz stereo FLACs with a known
  loudness (stereo 1 kHz sines scaled to an exact LUFS with the meter, EBU Tech 3341 case-1 style; a quiet tone with a
  faded -3 dBFS burst for the ceiling; a loud full-scale signal; digital silence; a 0.3 s tone) so the ffmpeg conversion is
  lossless and "the converted file" equals the fixture; GUI tests make theirs with the local ffmpeg (`aevalsrc`). "The mix
  sent for extraction" is the stub separator's copy in `<work dir>/stub-inputs/NNN.flac`. Cancel during the step uses the
  pace knob (`ImportState::with_normalize_pace`; GUI: `CALLIOPE_E2E_IMPORT_PACE=<ms per block>`, `e2e-hooks` only); a
  failure is a directory created at `.normalized.flac.part` while the step measures; a restart is a second `ImportState`
  on the same root resuming the URL. `tests/acceptance_import_normalize.rs` holds one test per acceptance criterion.
- **Player transport** (gui-player-transport): `tempo_map` tests check `nearest_beat_ms` against `beats_in`; `player_tests`
  check `jump_to` (To start, beat and no-tempo jumps, range and floor clamps) with exact `ManualBackend` PCM, and that a
  first BPM plays without clicks; `player_state` tests check that old on/off sections survive a load and save. GUI:
  `gui_player_e2e::player_transport` (logs, capture WAV, the layout line's `hscroll` / `playback_w` fields). The To start
  button moved Play, FF and the time box, so the Playback-row coordinate constants were measured again.
- MIDI: no fake yet. Each feature that adds hardware must also add a simulator/fake and list it here.

## Decision log
<!-- Newest last. Format:
### YYYY-MM-DD: <decision>   (feature: <spec>)
Context, the choice, alternatives considered, consequences. -->

### 2026-10-04: Single Cargo package at the repo root, all source in `src/`   (feature: gui-skeleton)
The owner requires source under `src/`. The standard Tauri layout (`src-tauri/` for Rust,
`src/` for JS) would break that. Choice: one package at the root, Rust in `src/*.rs`,
frontend in `src/ui/`. Alternative considered: the standard Tauri layout, rejected because of
the requirement. Consequence: `tauri.conf.json` sits at the root next to `Cargo.toml`.
**Extended** by gui-stem-extraction: the root is now also a workspace with members in
`src/<crate>/` (see the workspace entry below).

### 2026-10-04: Static frontend, no node/npm toolchain   (feature: gui-skeleton)
The skeleton only shows a greeting, and the overview puts the logic (timing, MIDI) in Rust.
Choice: plain HTML/JS in `src/ui/`, embedded with `frontendDist`, built with plain
`cargo build`. tauri-cli isn't needed either. Alternative: Vite plus a JS framework; we can
revisit if the UI gets complex (tablature rendering may be the trigger).
**Superseded** by the gui-frontend-foundation toolchain decision below.

### 2026-10-04: Hand-written argument parser   (feature: gui-skeleton)
The help text has an exact owner-specified format. clap's generated help can't match it
without fighting the library, and there are only two flags. Revisit when the CLI grows.

### 2026-10-04: Version = build date + git commit count   (feature: gui-skeleton, confirmed by the owner)
`YY.MM.BBBB`, computed in `build.rs`. Choice: the git commit count, overridable with
`CALLIOPE_BUILD_NUMBER`. Alternatives: a committed counter file (dirty tree, merge
conflicts) or a per-compile counter (not reproducible, unreliable with cargo's build-script
caching). Consequence: the number goes up with the commit history and never resets (owner decision:
no counter file, 4 digits zero-padded in both `--help` and `--version`); `YY.MM` only updates when the build script reruns. The Cargo version stays semver
(`0.1.0`) because `26.10.0042` isn't valid semver.

### 2026-10-04: Parse CLI before GUI init   (feature: gui-skeleton)
`--help`/`--version` must work in terminals and in headless CI/agent shells, so
`main` dispatches on the arguments before touching Tauri/GTK.

### 2026-10-04: Strict CSP for Tauri windows   (feature: gui-skeleton, reviewer follow-up)
Tauri windows run with a strict CSP (`app.security.csp` in `tauri.conf.json`: everything
`'self'`, `object-src 'none'`, no `unsafe-inline`/`unsafe-eval`; only the `ipc:` schemes are
allowed beyond `'self'`). Loosening it requires an explicit decision. Tauri's automatic
nonce/hash injection stays enabled. Enforced by a test in `tests/frontend.rs`.

### 2026-10-04: Frontend toolchain: Svelte 5 + TypeScript + Vite + shadcn-svelte   (feature: gui-frontend-foundation, owner decision)
Revisits "Static frontend, no node/npm toolchain": real views are coming (tablature with
alphaTab, editors, player). Stack chosen by the owner: Svelte 5 + TS + Vite 8, with
shadcn-svelte (bits-ui + Tailwind v4) components copied into `src/ui/lib/components/ui/`.
npm is the package manager (the only one installed); `package-lock.json` is committed.
TypeScript is pinned to ^6 because svelte-check 4.7 doesn't accept TS 7 yet. Inter is bundled
via @fontsource (no CDN).

### 2026-10-04: npm project at the root, Vite root `src/ui`, output `dist/`   (feature: gui-frontend-foundation)
Keeps all source in `src/` and `node_modules/` out of it. Config files sit next to
`Cargo.toml`. `dist/` is generated and gitignored. Alternative: package.json inside
`src/ui/` (rejected: `node_modules` inside `src/`, and two project roots).

### 2026-10-04: Plain cargo stays the Rust build; no tauri-cli; build.rs guards `dist/`   (feature: gui-frontend-foundation)
`npm run build:app` = `vite build && cargo build --release`. `build.rs` does not invoke
npm (keeps cargo fast, hermetic, and node-free for Rust-only work); it fails with a clear
message if `dist/index.html` is missing, and warns if it is stale (fails in release builds). Alternative: the
`@tauri-apps/cli` npm package (`tauri build/dev`). Rejected for now: a large native
dependency only needed for bundling, which is out of scope. Revisit with installers.
Consequence: binaries are built without the `custom-protocol` feature (`tauri::is_dev()` is
true); with no `devUrl` the assets are embedded anyway.

### 2026-10-04: CSP unchanged; frontend written to fit it   (feature: gui-frontend-foundation)
Checked the sources of Svelte 5.57 and bits-ui 2.19: dynamic styles go through CSSOM (allowed);
component `<style>` blocks are extracted to CSS files by `vite build`; Svelte 5 transitions
use WAAPI. What would break the strict CSP, so we avoid it: static `style="..."` attributes,
`mode-watcher`'s inline script, Vite's `data:` asset inlining, and the Vite dev server/HMR.
The dev server is allowed only with a dev-only `devCsp` (see the next entries). A
`securitypolicyviolation` listener reports violations to stderr, and the GUI tests fail on them.

### 2026-10-04: IPC pattern: commands in `src/ipc.rs`, typed wrappers in `src/ui/lib/ipc.ts`, no capabilities   (feature: gui-frontend-foundation)
See Interfaces. With one module per side, the full surface is visible at a glance and the
frontend tests can fake it in one place. No capabilities are defined, because app commands
from the local origin are allowed by Tauri when there is no app ACL manifest. This is the
smallest possible surface.
**The "no capabilities" part is superseded** by the gui-tracks-repository ACL entry below.

### 2026-10-04: Settings owned by Rust in `app_config_dir()/settings.json`; window geometry via tauri-plugin-window-state   (feature: gui-frontend-foundation)
The theme is the first persisted setting. It's stored by Rust (not `localStorage`) because
the later settings (MIDI device, audio output, edge-AI server) are consumed by Rust, and a
plain JSON file is easy to inspect, hack, and redirect in tests via `XDG_CONFIG_HOME`.
Window size and position use the official `tauri-plugin-window-state` (saves on graceful
exit, restores before showing the hidden window) instead of hand-written code.

### 2026-10-04: GUI testing on display `:1`   (feature: gui-frontend-foundation)
Replaces the "no display server" assumption from gui-skeleton. Agents run `#[ignore]`d GUI
tests on `:1` with temporary XDG dirs, use `xdotool`/`i3-msg` for input and window
management, use structured `calliope-ui:` stderr lines for assertions, and use `gui-shot`
screenshots for visual review. No WebDriver (tauri-driver) is needed at this stage.

### 2026-10-04: Dev-only `devCsp` for the Vite dev server with hot reload   (feature: gui-frontend-foundation, owner decision)
The owner allowed relaxing the CSP **for dev runs only**, so the Vite dev server with hot
reload can be used. The production `app.security.csp` stays strict and unchanged. The
`devCsp` adds exactly `'unsafe-inline'` to `style-src` (Vite injects `<style>` elements) and
`ws://localhost:5173` to `connect-src` (HMR websocket); widening it further needs the
owner again. It lives in `tauri.dev.conf.json`, which only `npm run dev:app` merges in
(through tauri-cli `--config` and the `TAURI_CONFIG` env var), never in `tauri.conf.json`,
because plain cargo builds count as Tauri "dev" builds and would otherwise pick it up. A
static test compares the two CSPs, and `build.rs` refuses dev config in release builds.
`@tauri-apps/cli` is added as an npm dev-dependency for `tauri dev` only (beforeDevCommand,
waiting for the dev server, Rust rebuilds); release builds stay plain cargo.

### 2026-10-04: Navigation order Library, Import, Track, Playlists, Player, Settings   (feature: gui-frontend-foundation, owner decision)
Alt+1...Alt+6 follow this order (Alt+4 = Playlists, Alt+5 = Player). The single source is
`VIEWS` in `src/ui/lib/views.ts`.

### 2026-10-05: Track repository = plain folders + versioned `track.json` per track   (feature: gui-tracks-repository)
The overview asks for something "not so complicated and easy to hack with"; the spec asks
for JSON with a version number. Choice: `<root>/tracks/<id>/track.json` next to the track's
files, plus a `calliope-repository.json` marker with its own `schema_version` for whole-layout
changes. No database or index file: scanning a few hundred small JSON files is fast, and there is
no index to get out of sync. Alternatives: SQLite (rejected: not hand-editable, and it
duplicates the files' truth) or one big library JSON (rejected: one corrupt write loses
everything, and it merges badly). Consequences: a problems list for unreadable folders;
unknown fields are preserved; newer-schema files are read-only to older builds; a migration
hook exists from v1.

### 2026-10-05: Track ids are UUIDv7; folder name = id; flat layout   (feature: gui-tracks-repository, default; the owner didn't object)
Unique without coordination, time-ordered, standard, and not tied to the metadata (req 6).
Hand-made folders with simple names are accepted as ids too. No sharding: a flat folder of
thousands of entries is fine on current file systems, and easier to browse by hand.

### 2026-10-05: Nothing is deleted: removals go to `<root>/trash/`   (feature: gui-tracks-repository, confirmed by the owner 2026-10-05)
The repository is the user's real data. Deleting a track or removing/replacing a tablature
`rename`s it into the repository's own trash folder (same file system, so atomic, and it
works the same on every OS and in tests). Alternative: the freedesktop/OS trash (`trash`
crate), rejected for now because it is harder to sandbox in tests and differs per OS. Calliope
never empties the trash.

### 2026-10-05: Save transaction order and optimistic concurrency   (feature: gui-tracks-repository)
Copy new files in first (no-clobber), then write `track.json` atomically, then move old files to
the trash. A failure before the metadata write undoes only Calliope's own new copies; a
failure after it only leaves orphans, reported as warnings. External changes (another instance,
hand edits) are detected with a content revision (FNV-1a of `track.json`) sent back on
save/delete. There are no lock files or file watchers.

Accepted limits (fix round 1):
- No cross-instance lock: two instances are protected only by the revision check and unique
  temp names (they never share or truncate a temp file), not by mutual exclusion.
- A crash between the trash move and the part-file rename during a same-name tablature
  replace leaves the new version as `.<name>.part` in the track folder and the old one in
  `trash/`. Nothing is lost.
- Trash moves act on the link itself (never a symlink's target) and refuse a `trash/` that is
  not a real folder. Export refuses any destination inside the repository root. The export
  folder name is capped at 240 bytes (75 bytes per part, cut on a UTF-8 boundary).
- A save conflict keeps edit mode and the draft; Cancel/Escape then discards and reloads.

### 2026-10-05: Native dialogs opened from Rust; the frontend only handles tokens   (feature: gui-tracks-repository)
`tauri-plugin-dialog` is used from Rust only (`blocking_*` inside async commands). Picks
return opaque tokens, so the webview never supplies a path that Calliope reads or writes.
This keeps the JS ACL empty of plugin permissions, and a compromised webview can't exfiltrate
or overwrite arbitrary files. Alternative: the JS dialog + fs plugins with scoped
permissions, rejected because they need broad fs scopes for user-chosen files and make the
frontend handle paths.

### 2026-10-05: App ACL manifest and `capabilities/main.json`   (feature: gui-tracks-repository)
Supersedes "no capabilities" from gui-frontend-foundation, now that commands reach the file
system (reviewer follow-up). Every app command gets an autogenerated `allow-*` permission,
granted only to window `main` from the local origin. No core/plugin permissions are granted.
A static test keeps the handler list, the build.rs list and the capability in sync.

### 2026-10-05: Test-only dialog injection behind the `e2e-hooks` cargo feature   (feature: gui-tracks-repository)
GUI e2e tests can't operate GTK file choosers reliably. A scripted picker is compiled in only
with `--features e2e-hooks` and is active only with `CALLIOPE_E2E_DIALOG_ANSWERS` set.
Release builds with the feature fail in `build.rs`. Alternative: a `debug_assertions` gate,
rejected because `npm run app` debug builds would also carry the hook.

### 2026-10-05: Library search is our own token matcher   (feature: gui-tracks-repository)
"Fuzzy" = each whitespace token must match band, album or title as a substring, or as a
subsequence that starts at a word start; case- and diacritic-insensitive. The tree stays
alphabetical (no ranking), so the matcher is deliberately stricter than fzf-style matching.
It is small enough to write ourselves (no dependency, no copied code; see the overview's IP
constraint).

### 2026-10-06: `track.json` schema 2 with a track `type`; lazy migration   (feature: gui-stem-extraction)
Stem tracks have no single audio file, so v2 adds `type` (`backing`|`stem`), `stems[{name,
file}]` (files in `stems/`), `stem_model`, and makes `audio` optional for stem tracks. v1 files
are migrated in memory only and rewritten as v2 only when the user saves them; scans, imports
and exports never rewrite them. Alternatives: an eager migration of the whole repository on
first start (rejected: it rewrites every file of the user's real data at once, and a bug would
damage all of it), or keeping v1 and putting stems in unknown fields (rejected: older builds
would happily save a stem track and could lose the meaning of its fields). Consequence: a
track saved by this build is read-only for older builds. The repository marker stays at 1.

### 2026-10-06: Imports work in `<root>/import-tmp/` and new tracks appear with one rename   (feature: gui-stem-extraction)
The spec puts temporary files inside the repository. One folder per URL (keyed by a hash of
the normalised URL) makes resuming a download a lookup; local-file imports get a UUID folder.
New tracks are assembled in `tracks/.staging-<id>/` (dot name: invisible to scans) and renamed
to `tracks/<id>` at the end, so the Library never shows a half-written track. Calliope deletes
only folders it can prove are its own (name pattern + `job.json`, or the staging marker),
never through symlinks. Alternative: the OS temp dir (rejected: the spec asks for the
repository, and `/tmp` may be a small tmpfs or a different file system, which breaks the atomic
rename).

### 2026-10-06: Long-running work = one std thread per job + a Tauri `Channel` for progress   (feature: gui-stem-extraction)
Downloads, conversions and the edge-AI round trip take minutes. The start command returns a
snapshot at once; the job thread reports over a `tauri::ipc::Channel` passed as a command
argument. Channels need no capability permission, while `emit`/`listen` would require granting
`core:event:*` (we grant no core permissions). Alternatives: polling a status command
(simpler, but laggy progress and extra IPC traffic), events (rejected for the permission).
One import job at a time (the GPU processes one song at a time); closing the app cancels it.

### 2026-10-06: External tools yt-dlp and ffmpeg/ffprobe, run as processes, not bundled   (feature: gui-stem-extraction)
They are the standard tools for downloading and decoding every format; reimplementing them is
out of the question, and linking FFmpeg libraries would bring LGPL/GPL obligations and native
build pain. Run as separate executables found on `PATH`, they put no licence obligations on
Calliope as long as they are not bundled (recorded in `docs/licences.md`). Always argv arrays,
`--ignore-config` for yt-dlp, `--` before URLs, `file:` inputs for ffmpeg, own process group
plus PDEATHSIG so nothing survives a cancel or a crash. All audio is normalised to FLAC
44.1 kHz stereo before upload, so the server accepts one format. Limits are enforced by the
tools themselves, not only afterwards: yt-dlp gets `--max-filesize 1G` and
`--match-filter "!is_live & duration <=? 900"` (a skipped video is reported with a clear
message); ffmpeg/ffprobe get `-protocol_whitelist file,pipe` and the conversion `-t 905`.
`--no-plugin-dirs` is not used: it needs a yt-dlp newer than our minimum (2023.01).

Known limits (accepted, LAN-only and no-auth being owner decisions): the server has no read
timeout on uploads and one thread per connection, so a few stalled uploads can hold every
queue slot until the clients go away (`finding_stalled_uploads_lock_the_queue`, ignored,
documents it). `PR_SET_PDEATHSIG` only covers direct children when the GUI is SIGKILLed
(grandchildren such as yt-dlp's helpers are not covered), and if the app dies mid-job the
server keeps separating until its own timeout.

### 2026-10-06: Edge-AI stems: "calliope-stems API v1" and our own `calliope-stems` server   (feature: gui-stem-extraction, owner decision Q1)
archserver had Ollama (localhost only, not used for stems) and the CLI `stems/backing`, but no
network service for stems. The owner approved the proposed minimal job protocol (health, upload
FLAC, poll, fetch stems, delete; "looks good as a starter") and asked to build the server in this
feature as a separate Rust binary, kept cleanly separated because it may get its own spec later.
Choices: plain HTTP on the LAN, no auth (bounded by FLAC-only uploads, size/duration caps, a
queue of 2, no client-supplied paths or commands); `tiny_http` (synchronous, one client, no
async runtime); one job running at a time (one GPU); in-memory job state (a restart drops jobs,
clients retry); the separation itself is a **configurable separator command** with a small
contract, so the model can change without touching the server, and tests use a stub. The
`--separator` flag has no default so nothing can start the real model by accident. Client:
`ureq` (blocking, no TLS). Alternatives: a Python service in the existing venv (rejected by the
owner's choice of Rust and to keep one toolchain), SSH + remote CLI (needs keys, no clean
progress/cancel). Deployment is manual by the owner (systemd user unit).

### 2026-10-06: Cargo workspace with shared `calliope-common`; GUI and server never depend on each other   (feature: gui-stem-extraction)
The server must not pull in Tauri/GTK, and the GUI must not depend on server code. A second
`[[bin]]` in the root package would share Tauri and `build.rs` (frontend checks), so the server
is a workspace member `src/calliope-stems/`; protocol types, the client (feature `client`) and
the child-process runner live in `src/calliope-common/`, the only crate both use. This follows
the existing rule "more crates → workspace, crates in `src/<crate>/`". `default-members` keeps
`cargo build` / `npm run build:app` GUI-only; test and clippy commands use `--workspace`. A
static `cargo metadata` test enforces the separation.

### 2026-10-06: Keep the original mix optionally; 15-minute limit   (feature: gui-stem-extraction, owner decisions Q3, Q4)
A Settings switch "Keep the original mix with the stems" (default off) stores the normalised
FLAC as `original.flac` in the track folder and records it as `original` in `track.json` v2. The
maximum track length is 15 minutes, checked by Calliope before uploading and by the server
(`MAX_DURATION_S` in `calliope-common`, server from the FLAC STREAMINFO).

### 2026-10-06: URL import through yt-dlp for personal use   (feature: gui-stem-extraction, owner decision Q2)
Any http/https URL that yt-dlp supports is accepted. The overview's IP constraint (never copy
other products' code, graphics, icons or text) is not affected by calling an external tool.
yt-dlp is installed by the owner and never bundled; Calliope shares nothing and uploads only to
the owner's own edge-AI server.

### 2026-10-06: Network-isolated GUI tests for features that talk to the network   (feature: gui-stem-extraction)
The import GUI tests start the app inside `unshare -rn` with only loopback up and run
`calliope-stems` (with the stub separator) inside the same namespace, while the fake yt-dlp
comes first on `PATH`. Even a
bug in the code or a misconfigured test cannot reach YouTube or the LAN.

### 2026-10-07: One folder per crate: `src/calliope-gui`, `src/calliope-lib`, `src/calliope-stems`   (owner decision)
The GUI package used to be the repository root, with the other crates nested in its `src/`.
The owner wants the three crates side by side. Choice: a virtual workspace `Cargo.toml` at
the root (members + `default-members = ["src/calliope-gui"]`); the whole GUI package (Rust,
frontend, npm project, Tauri config, tests) moved to `src/calliope-gui/`; `calliope-common`
renamed to `calliope-lib` (lib `calliope_lib`). One `Cargo.lock` and `target/` stay at the root.
npm commands now run in `src/calliope-gui/`. The shared test fixtures stay in the GUI crate's
`tests/` (moving them to a neutral place is possible later). This replaces the layout parts
of "Single Cargo package at the repo root" (2026-10-04), "npm project at the root" (2026-10-04)
and the crate name in "Cargo workspace with shared `calliope-common`" (2026-10-06); their
other content still applies.


### 2026-10-08: The Track view is renamed Editor   (owner decision)
The third main view (Alt+3) is called **Editor**: nav label and heading "Editor", view id
`editor` (log line `view=editor`), component `EditorView.svelte`. It hosts the per-track
editing work (stems, assembly, BPM/sections, tablature, MIDI cues; see
`specs/gui-backing-track-editor.md`). This replaces the name "Track" in "Navigation order
Library, Import, Track, Playlists, Player, Settings" (2026-10-04); the order is unchanged.
The Library's track pane and the "Track repository" settings card keep their names.

### 2026-10-08: Audio playback in Rust with `cpal`; the CSP stays unchanged   (feature: gui-backing-track-editor)
The Editor plays and mixes stems. Choice: Rust plays audio through `cpal` (ALSA on Linux, reaching
PipeWire/PulseAudio via the default device); the webview only shows state. Reasons: the existing rule
that the frontend never keeps time, the coming audio-output setting and MIDI/tablature sync in the
Player, and no CSP change. Alternatives: Web Audio in the webview (rejected: WebKitGTK/GStreamer
latency, no device choice, needs `media-src`/`blob:` or large IPC transfers), `rodio` (rejected: several
sinks can't be kept sample-synchronous and seeking/position are coarse). The default output device is
used until the Player feature adds the "Audio output" setting. Position = frames handed to the device
(device latency, tens of ms, is not compensated; the Player feature must revisit this for sync).

### 2026-10-08: Stems decoded into memory as 16-bit for playback; full precision for Save   (feature: gui-backing-track-editor)
Each stem of the open track is decoded once (`claxon`, Apache-2.0) into interleaved `i16`. The audio
callback mixes directly from memory: sample-exact instant seeks, gain/mute/solo effective within one
device buffer, no decoder threads or ring buffers, lock-free (atomics; the position advances with a
compare-exchange so a seek always wins). Cost: about 10.6 MB per stereo stem-minute at 44.1 kHz;
a 1.5 GiB cap refuses larger sets with a message. Save re-reads the files at full precision and uses the
same `mixer::mix`, so the file matches what was heard (except 24-bit stems being rounded for listening).
Alternative: streaming decode with a ring buffer: less memory, but a more complex engine; and the
usual Rust streaming decoder (`symphonia`) is excluded (next entry).

### 2026-10-08: `symphonia` (MPL-2.0) is rejected   (owner decision)
The owner rejected `symphonia` permanently; no MPL-2.0 decoder is used. (Note 2026-10-11: the rejection came from its
MPL-2.0 licence. Calliope itself is now MPL-2.0, see the licence entry below, so the owner can reconsider; the rule
stands until the owner lifts it.) FLAC is decoded with `claxon`.
The Player and later features must handle other formats (e.g. imported `backing.mp3`) another way, such
as converting once with the external `ffmpeg` (already required for imports) to FLAC.

### 2026-10-08: Gain in dB with boost; hard clip with a visible indicator   (feature: gui-backing-track-editor, owner decision on the dB scale)
Lane volume is -60 dB (= Off) to +12 dB in 0.5 dB steps, default 0 dB. Boost can exceed full scale, so
`mixer::mix` hard-clips at +/-1.0 and returns the clipped-sample count; playback and Save share it, so
both clip identically. Playback shows a CLIP indicator (held 1 s in Rust), and Save reports the count
inline. A limiter was rejected: it changes the sound in ways that are hard to test exactly, and the
indicator lets the user fix the gains.

### 2026-10-08: Lane Play = transient solo; playback stops on track or view change   (feature: gui-backing-track-editor, owner decisions)
Lane Play checks the stem (spec), solos it and plays. Solo is a listening state in the Rust session
only: it never changes other lanes' checkboxes or gains and is never saved. It ends on Mix Play, the
same lane's button again, unchecking the stem, Stop/end of track, a track change or leaving the Editor;
Pause keeps it; another lane's Play moves it. Selecting another track stops and closes the session (the
mix is remembered for the app run); leaving the Editor view calls `editor_stop` from the frontend's
view switch (Rust knows nothing about views). A never-saved track starts with every stem unchecked at
0 dB, so Mix Play stays disabled until a stem is checked; a saved variant restores its mix.

### 2026-10-08: Backing tracks = a list of named variants in `backings/`, `audio` untouched   (feature: gui-backing-track-editor, owner decisions)
The owner plans several named backing variants per stem track, in FLAC. `track.json` gets `backings`
(id, name, file, timestamps, format, mix per variant); files are `backings/<id>.flac`, with the id a
stable slug so renaming a variant never renames files, and `-2`, `-3`.. on clashes so it scales to many
variants without overwriting user files. `audio` is not used for stem tracks: it is one file and would
duplicate or contradict the list. This feature creates/replaces only the default variant (`backing`,
"Backing"); naming and choosing variants is a later UI. The rendered FLAC uses the stems' rate, stereo,
16-bit (24-bit if a stem is), no dither, encoded in-process with `flacenc` (Apache-2.0), so the Editor
needs no ffmpeg. Re-saving moves the old file to the repository trash (no dialog). The save checks the
stems list instead of the whole-file revision, so a Library edit made meanwhile doesn't block it.
Alternatives: `audio: "backing.flac"` (rejected: single-valued), a new track of type `backing`
(rejected: the spec wants the backing next to the stems, and metadata would be duplicated), WAV (large).

### 2026-10-08: GUI tests can never open a real audio device   (feature: gui-backing-track-editor)
The agents' machine is the owner's laptop with live PipeWire; a test must never make a sound. Builds
with the `e2e-hooks` feature (only `npm run test:gui`) always use `NullBackend`, whatever the
environment says, and every GUI test asserts that the logged backend is not `cpal`. Unit tests use
`ManualBackend`.

### 2026-10-08: The Editor reuses the Library's tree column and selection   (feature: gui-backing-track-editor)
The Library's tree column is the shared component `TrackBrowser.svelte`, and both views use the same
`lib` state, so the selected track is the same in the Library and the Editor (one "current track"
concept, which the Player can reuse). A Library edit in progress locks the tree in both views.

### 2026-10-09: Silent stems are dropped by the GUI at import; "silent" = sample peak below -50 dBFS   (feature: gui-stem-extraction, increment clear-empty; threshold is an owner decision; the peak criterion is superseded by the 2026-10-10 audible-time entry)
Requirement 8 asks that empty stems are not kept. Demucs leaks faint noise into the stems of absent
instruments, so the owner set "empty" to "below -50 dBFS" instead of all zeroes. Measure: the sample
peak over the whole stem, all channels (`max|s| / 2^(bits-1)`), and a stem is dropped only if it is
strictly below `stem_audio::SILENT_STEM_DBFS` (-50.0, the single place the number lives). Peak was
chosen over RMS/loudness because dropping is irreversible and a whole-stem average would discard an
instrument that plays only briefly; peak is also the direct generalisation of "all zeroes". Decoding
stops at the first loud sample. The check runs in the GUI import job on each downloaded `.part` in the
staging folder (silent ones are removed with `Staging::discard_stem_part`, Calliope's own staging
file, not user data), not in `calliope-stems`: API v1 already allows 1..16 stems, the deployed server
needs no update, the GUI already has `claxon`, and the GUI can tell the user what was dropped
("Dropped silent stems: ..." on the finished page, plus a log line with each peak). A stem that cannot
be decoded is kept (only proven silence is dropped). If every stem is silent the import fails with a
clear message and creates nothing (a stem track needs at least one stem; the prepared audio stays for
a retry). Existing tracks are not re-measured or rewritten. `original.flac` is unaffected.
Alternatives: in the server (rejected: needs a FLAC decoder dependency and a redeploy, and the client
would not learn the peaks without an API addition), RMS/LUFS threshold (rejected: drops sparse parts),
keeping all stems when all are silent (rejected: contradicts requirement 8 and saves a useless track).

### 2026-10-10: The server measures stem peaks; the app skips stems it reports silent   (feature: gui-stem-extraction, increment server-peaks; owner direction; `stem_peaks`/`flac_peak` are replaced by `stem_levels`/`flac_level` in the audible-time entry below, the structure and trust model stay)
Requirement 9: silent stems should not be downloaded. Owner direction: the server only measures and
reports; the keep/drop decision and the -50 dBFS threshold stay in the app; the change is additive and
works across old/new app and server. The integer peak scan moved from the GUI into
`calliope_lib::flac_peak` (`claxon` added to the lib; still no Tauri/GTK/HTTP server there), so server
and app share one implementation, including `limit(bits, dbfs)` and `is_below`. After the separator
succeeds the server decodes every stem in full (no threshold, so no early exit), outside the job lock,
checking cancel/stop between stems, and only then marks the job `done`; a stem that cannot be decoded
gets no entry and the job still succeeds. The job status gains optional `stem_peaks` with the **integer
peak and bit depth** (plus `peak_dbfs` for humans), so the app applies exactly the same integer rule as
its own scan; a float dB value on the wire could round differently at the boundary. "Not measured" is
a missing entry, digital silence is `peak: 0`. The key is omitted (not null) when absent, so
`--no-stem-peaks` reproduces the old JSON byte for byte and doubles as the test stand-in for an old
server. The app still measures every stem it downloads (early exit makes audible stems nearly free, and
the fallback is the same code); only stems the server reports silent are skipped. This supersedes "silent
stems are still downloaded" in the 2026-10-09 entry; the threshold, the all-silent failure and
"undecodable = kept" are unchanged. Alternatives: the server drops stems itself (rejected by the owner:
the decision belongs to the app), sending only `peak_dbfs` (rejected: float boundary drift),
`stems` as objects (rejected: breaks old clients), a new endpoint or API v2 (rejected: unnecessary for an
additive field), trusting server peaks for kept stems without a local check (rejected: no saving worth a
second code path).
Trust model: the app drops stems it never downloads on the server's word. Accepted because the server is
LAN-only, unauthenticated by design, and already supplies the stem audio itself. A server claiming every
stem silent makes the import fail visibly; a stem claimed audible but actually silent is still caught by
the local check. The user sees dropped stems in the dropped list (the server-reported level is in the log).

### 2026-10-10: Empty stems are judged by audible time; the server reports `stem_levels`   (feature: gui-stem-extraction, increment active-time; criterion is an owner decision)
Requirement 9 was rewritten after two real htdemucs_6s imports: empty stems kept separation artifacts
with peaks up to -8.7 dBFS (a 9 s tonal burst in "other"), while real parts were audible for 200-362 s
in total but in runs as short as 15 s. A stem is now empty when it is audible for less than 15 s **in
total**. The measure is `calliope_lib::flac_level`: back-to-back windows of `sample_rate/10` frames
(always counted as 100 ms; a trailing partial window is ignored), per channel the integer sum of
squares, the loudest channel decides, and a window is audible when `S > floor(n·4^(bits-1)·10^(T/10))`
with T = `AUDIBLE_LEVEL_DBFS` = -40. For levels that are multiples of 10 dB this limit is exact integer
arithmetic, so server and app agree bit for bit. `audible_ms` is an integer (windows × 100), so 14.9 s
is empty and 15.0 s kept. The level and window are lib constants (what is measured); the 15 s decision
is `stem_audio::EMPTY_STEM_MIN_AUDIBLE_MS` in the app only. The server scans fully (no threshold) and
reports `stem_levels: [{name, audible_ms, level_dbfs, window_ms, peak_dbfs}]`; the app uses an entry
only when level and window equal its constants, so a server built from another version can only cause
a fallback to downloading. The app's local check stops at 15 s audible (cheap for real parts; a full
scan only for empty stems, about 0.2 s per 4-minute stem). `stem_peaks`, `flac_peak` and
`--no-stem-peaks` were removed rather than kept: never released, and a peak can no longer decide
anything; the new key name means a deployed server-peaks build is simply treated as a server without
audible time (everything downloaded and checked locally, as the spec asks). `DroppedStem` carries
`audible_ms`; the UI says "empty" instead of "silent". `calliope-stems --measure FILE...` prints the
same numbers for any FLAC file, so the owner can check existing tracks. The canned test stems became
16 s long (1 s stems would all be empty) and `stems-activity/` fixtures cover bursts, phrases and the
14.9/15.0 s boundary. Alternatives: longest continuous run (rejected: a sung part's longest run was
14.9 s), peak or whole-stem RMS/LUFS (rejected: artifacts are loud, sparse parts are quiet on average),
the app sending the level per job as a query parameter (rejected: more protocol for no gain while both
binaries come from one repository; the echoed level already protects against skew), a per-level
histogram in the report (rejected as premature; the roadmap item `stems-empty-detection` may change the
measure itself), using a server-peaks build's `stem_peaks` as a shortcut (peak < -40 dBFS implies empty;
rejected: extra code path for a never-released server), keeping a trailing partial window (rejected:
needs its own limit and changes at most 99 ms).

### 2026-10-10: Local-file import takes a typed path; Browse fills the box   (feature: gui-existing-track-import)
The spec asks for a text box for the path next to Browse for local audio and video files. The
import itself is unchanged: local files go through stem extraction exactly like URLs (owner
clarification); there is no as-is import. Choice: Browse (`pick_import_file`) only fills the box
with the full path, and Extract/Enter starts `import_path(kind, path)`. The box always shows what
will be imported and can be corrected, the usual "path field + Browse" pattern. This is a narrow
exception to "the frontend never sends paths" (2026-10-05): one read-only command, validated in
pure `local_source` (absolute after `~/`/quotes/`file://`, regular file, readable, audio/video
extension; no canonicalisation, the path reaches ffmpeg as `file:<abs>` like a dialog path).
Risk accepted: a compromised webview could at most have a media file's audio uploaded to the
owner's own edge-AI server, which Browse already allows. Every other command keeps tokens.
Check-then-open window: a file swapped for a FIFO after the check could block ffprobe; cancel still works.
`import_file` (dialog then immediate start) was removed rather than kept beside the new
commands, so there is one way to start a local import. Alternatives: Browse keeps starting at once
and the box is a second way in (rejected: two behaviours on one row, and the box would not show
the browsed file), and a token for browsed files plus a path for typed ones (rejected: two code
paths for the same thing, with no security gain once typed paths are accepted). A video's first
audio stream is used (`-map 0:a:0`, unchanged).

### 2026-10-11: Player settings live in `player.json` next to `track.json`   (feature: gui-play-backing-track; owner-confirmed)
The Player saves every adjustment (source, tempo map, speed, per-section Click / Count In flags, loops, playback position) with no Save button. Writing
`track.json` that often would change its revision on each loop edit, so a Library edit in progress would hit a
save conflict, and the Library would rescan "modified" tracks. Choice: a separate `player.json` in the track folder,
debounced (500 ms) atomic writes, lenient read, unknown fields kept, a newer schema never overwritten, the name
reserved like `track.json`, copied by Export, moved with the folder by Delete, ignored by scans. One state per track,
shared by all sources, because stems and backings are sample-aligned (owner-confirmed). Changing the source stops
playback and keeps the position (owner). Alternatives: a `player` object in
`track.json` (rejected for the conflicts), a per-source state (rejected: duplicated tempo maps and loops that drift
apart), a hidden dot file (rejected: not "easy to hack with"). The tempo map may move into `track.json` when
`gui-manipulate-backing-track` makes tempo part of the track metadata.

### 2026-10-11: The Player is its own engine; its playback state lives in the audio callback   (feature: gui-play-backing-track)
Count-ins, loop repeats and metronome clicks must happen at an exact sample, without waiting for the 20 ms ticker,
so the Editor's "atomics + manager-side transport" model is not enough. The Player's `Engine` (a pure struct with
`apply(cmd)` and `render(out)`) is owned by the callback and receives commands through a bounded
`std::sync::mpsc::sync_channel` (array flavour: no allocation per message); replaced `Arc`s go back through a second
channel to be freed off the audio thread; status leaves through atomics. The manager keeps the resting state while
no output is open and builds the engine from it on open. The Editor engine is unchanged; both share the output
backend and only one sounds at a time. Alternatives: extending `EditorManager` (rejected: the Editor mixes many stems
with solo, the Player plays one source with timing features, and a merged engine would be harder to test), a
lock-free ring-buffer crate such as `rtrb` (not needed; std's bounded channel suffices), a mutex shared with the
callback (rejected: priority inversion on the audio thread).

### 2026-10-11: Tempo map with a 1/64-note grid; loops stored as ticks or ms by mode   (feature: gui-play-backing-track; 4/4 owner-confirmed, time signatures come with the tablatures)
A tempo map is a list of segments `{start_ms, bpm}`; none = BPM 0 = timestamp mode. The first segment's start is
bar 1, beat 1 (typing a BPM while paused on the first downbeat sets both tempo and grid); its tempo extends
backwards. A tick is a 1/64 note (16 per quarter-note beat); `beats_per_bar` is stored (default 4). Later tempo
changes snap to the nearest tick of the current grid, so tick bases are integers and conversions are exact. Loop
boundaries are `{tick}` in BPM mode and `{ms}` in timestamp mode (the spec's rule) and are re-snapped, keeping their
time, whenever the tempo map changes, so a loop stays on the audio the user marked. Speed is one factor per track;
the BPM shown is `bpm_at(position) * speed`. At BPM 0 there is no speed change (`-`/`+`/`Reset` disabled, owner).
(**The speed part is superseded** by the 2026-10-18 gui-player-speed entries: a percentage independent of the tempo map,
also without one; the BPM field shows the song BPM and a separate readout the played BPM.)
A loop is created with `+` at the position and **no end** (owner): it is "incomplete" (stored `end: null`, never
repeats, Play/Loop On/Count-In disabled, start mark only) until `<` sets an end after the start; `>` at or after the end
moves the start and clears the end again, so a loop is never silently reversed.

### 2026-10-11: Metronome and count-in are rendered in the playback stream   (feature: gui-play-backing-track)
The click is our own synthesis (decaying 2 kHz / 1.5 kHz sine, -6 dBFS) mixed by the same callback that plays the
track, after any speed change, so ticks are sample-aligned with the music whatever the device latency. This settles
the Editor-era note "device latency is not compensated; the Player must revisit": for audio-to-audio sync no
compensation is needed. Displayed positions still lag by the device latency (tens of ms); the tablature cursor and
MIDI clock features must compensate when they need tighter visual/MIDI sync.

### 2026-10-11: Non-FLAC sources are decoded by the external ffmpeg into memory   (feature: gui-play-backing-track)
Plain backing tracks may have MP3/OGG/... audio, and `symphonia` is rejected. The Player runs `ffmpeg` (already a
runtime prerequisite) with argv only, `-protocol_whitelist file,pipe`, `file:<abs>` input, `-f s16le -ac 2 -ar 44100`
to a pipe and reads the PCM into memory; no cache file is written. FLAC sources keep using `claxon`.

### 2026-10-11: Calliope is licensed under MPL-2.0 (was Apache-2.0)   (owner decision; applied by gui-play-backing-track plan task 18)
The owner switches all three crates and the npm project to the Mozilla Public License 2.0. `LICENSE` holds the exact
official MPL-2.0 text; `package.license` in the workspace `Cargo.toml` (inherited by every crate) and `license` in
`package.json` say `MPL-2.0`; the README carries the MPL Exhibit A notice (no per-file headers, which MPL allows when
the notice is where recipients will look). The third-party notices generator no longer takes the Apache-2.0 standard
text from `LICENSE` but from `licence-templates/Apache-2.0.txt`. Apache-2.0, MIT, ISC, BSD and OFL dependencies stay
compatible (MPL is file-level copyleft and covers only Calliope's own files). Consequences: MPL-2.0 dependencies
(e.g. Bungee for time-stretch) no longer clash with the project licence, and the "no symphonia" rule, which came from
symphonia's MPL-2.0 licence, may be reconsidered by the owner (not lifted). LGPL code linked statically would still
bring relinking obligations for distributed binaries.

### 2026-10-11: Beat detection = Beat This! on archserver behind additive `calliope-stems` endpoints; the app derives the tempo sections   (feature: stems-beat-autodetect; owner decision, training-data note accepted)
The spec delegates AI processing to `calliope-stems`. Beat This! 1.1.0 (CPJKU) finds beats and downbeats without assuming
one tempo; its code and published weights are MIT (some training data is not, noted in `docs/licences.md`). Choice: a
configurable **beat-tracker command** with a small contract (`<tracker> <input.flac> <out_dir>` → `beats.json`), exactly
like the separator, so the model can change without touching the server and tests use a stub; additive endpoints
(`POST /v1/beats`, `GET /v1/jobs/<id>/beats`, `tasks` in health, `kind` in a beats job's status) in the one job queue (one GPU);
the real adapter runs in its own uv venv `~/edge-ai/beats/.venv` (an upgrade can't break Demucs) with a pre-downloaded
checkpoint, CUDA with CPU fallback. The server only reports beats (validated by the shared `check_beats`); the app turns
them into sections (`tempo_detect`), the same "server measures, app decides" split as `stem_levels`. Alternatives: a local
non-AI detector in Rust (weaker on real music and tempo changes), madmom (non-commercial models), aubio/Essentia (GPL/AGPL),
librosa (one tempo only), a new API version (unnecessary for additive routes).

### 2026-10-11: One tempo map per track, in `player.json`; the Editor's writes close the Player's session   (feature: stems-beat-autodetect; owner decisions 1 and 8a)
The detected tempo serves the metronome and count-in, which read `player.json`, and all sources of a track are
sample-aligned, so the Editor writes the same `tempo`. Choice (owner): no live hand-over. `TempoStore::replace` runs under
the `PlayerHost` lock, flushes and closes a Player session holding the track, then rewrites the file from its flushed
content (only `tempo` and the loops' ticks re-expressed at the same times change; `speed` was reset too until
gui-player-speed, which keeps it). The Player reopens the track
when next shown; `finish_open` re-reads a file whose revision changed since its off-lock load. So the Editor never loses
the Player's loops or position, and the Player can never write the old tempo back. Detection replaces the whole map
without a dialog; the raw beats are not stored. Alternatives: pushing the new map into the open session (rejected by the
owner), `track.json` (Player change, revision churn on every typed BPM), a copy per backing variant (goes stale). The
2026-10-11 `player.json` entry's note still holds: the map may move into `track.json` with `gui-manipulate-backing-track`.

### 2026-10-11: Detected tempo changes: 1/64-beat positions in ms with a stored detected position; `player.json` schema 2   (feature: stems-beat-autodetect; owner decisions 4-6)
The owner set the move step to 1/64 of a beat (4 beats = 256 steps) and the limit to ±4 beats from the detected position
in total, and allowed sections of one bar. The tick grid (1/16 beat) holds the Player's loops, so it stays. Choice: change
positions stay in `start_ms` (as before) and a detected change also stores `detected_ms`; it is placed and moved in
`fine_ms = 60000/(bpm*64)` steps of its left section's tempo, always measured from `detected_ms` (the frontend sends the
absolute offset). A detected change starts its section on a beat: its tick base rounds to the nearest whole beat and the
left section's last beat is stretched to reach it, keeping `ms_at`/`tick_near` monotonic and inverse. Typed changes, loop
snapping and existing maps are unchanged. `player.json` becomes schema 2 so older builds can't drop `detected_ms` or
re-round bases. Sections come from an optimal segmentation (least-squares line per section, PELT, penalty from the measured
beat jitter), at least 4 beats long, merged when within 4 %; isolated missed/double beats are repaired first. A 1-bar
section is found when it differs by > 4 % and the jitter is ≤ about 10 ms. Alternatives: raising `TICKS_PER_BEAT` to 64
(changes how every loop snaps, needs a loop migration), a second fine tick grid (two grids to keep consistent), the
earlier median rule (cannot see a 1-bar section), per-gesture limits (rejected by the owner).

### 2026-10-11: The Editor's mix waveform is computed in Rust, debounced 0.3 s, on a worker thread   (feature: stems-beat-autodetect)
The frontend never keeps time, so the 0.3 s restartable wait is a pure `Debounce` in the editor session driven by the
20 ms ticker with injected `Instant`s. The peaks are the playback mixer's own maths over the in-memory i16 stems (what Play
and Save produce), on a worker thread that never takes the manager lock, with a generation number and a cancel flag, so
IPC, playback and the audio callback never wait. 2048 buckets, same bucket rule as the Player's peaks. The Player's canvas
component became props-driven and is shared; the Player shows the tempo sections read-only (owner 8b, 8c; made editable by the 2026-10-14 gui-player-tempo-sections entries). Alternatives: summing per-stem peak envelopes
(wrong: max of a sum is not a sum of maxes), recomputing in the webview (needs the PCM in JS), a frontend timer (keeps time
in JS).

### 2026-10-14: The Player edits tempo sections live in its own session   (feature: gui-player-tempo-sections; plan §2.2, owner Q1: (a), 2026-10-14)
The user corrects sections while hearing the metronome against the song, so an edit must take effect at once and must not
stop playback. Choice: the five section edits are new kinds of the existing `player_tempo` action and run in
`PlayerManager::edit_sections`, the same live path as a typed BPM (`apply_tempo_change` → `Cmd::SetGrid` → `sync_loop` →
debounced write); the Editor's `TempoStore::replace` (flush + close the Player session) stays the Editor's path only.
Index-based actions carry the section's current `start_ms` and are refused when it no longer matches, so quick repeated
clicks never hit the wrong change. The actions are reached through a "Sections" group in the control bar (acting on the
selected section, else the one at the playhead), clicks on the waveform's BPM labels (an input drawn over the label) and
keys on the focused waveform; Space, b, e and L keep their Player meaning there. Alternatives: releasing the session like
the Editor does (stops playback, contradicts the spec), a context menu (hidden, mouse-only), new commands (the tagged
action keeps the command list short and needs no ACL change).

### 2026-10-14: Player-added tempo changes start on a beat (`on_beat`), `player.json` schema 3   (feature: gui-player-tempo-sections; plan §2.3-2.4, owner Q2-Q4: recommended answers, 2026-10-14)
A change placed by the user must make the metronome's first click of the new section land on it. The typed-BPM tick rule
continues the old beat count, so the first click could land up to 15/16 beat later. Choice: a per-segment `on_beat` flag
that applies the detected-change rule (beat-rounded base, stretched last beat) without a detected position; such changes
sit on the left section's 1/64-beat grid counted from its start and move freely between neighbours (every section ≥ 1 beat
of its own tempo). Detected changes keep the ±256-step limit from `detected_ms`, widened to their current offset so a later
change of the left BPM never forces a jump. A typed change becomes `on_beat` when first moved; the BPM field itself is
unchanged. Section BPM edits never merge equal neighbours (a same-tempo change still re-aligns the beat). Schema 3
because the schema-2 parser drops unknown segment keys and would re-round the bars. Alternatives: the tick rule for added
changes (no schema bump, clicks off the bar), making every change beat-aligned (changes the meaning of existing typed
maps and their loop ticks), storing placed changes as detected ones with a "free" key (confusing data, old builds would
silently limit them).

### 2026-10-17: Per-section metronome and count-in are a click list built by the manager; Metronome On/Off is the master switch; `player.json` schema 4   (feature: gui-player-tempo-sections phase 2; plan §10.2-10.6, recommended answers to phase-2 Q1-Q9, confirmed by the owner 2026-10-17; the master switch and the global Count In are superseded by the 2026-10-18 entry)
Each tempo section can be named, silenced and given a count-in that plays while the song runs into it. Choice: the three
settings live in the section's segment (`SectionMeta`, flattened, defaults not written) so they move with their change
through every edit; the manager turns the map into the list of click frames (`metronome::section_clicks`: beats of
sections whose metronome is on, then for each section with count-in three clicks at its tempo ending one beat before
its first beat (six ticks over 4 beats since 2026-10-26, 5 from 2026-10-25), replacing the clicks in that span, skipped when a repeating loop ends there) and sends it with the
existing `Cmd::SetGrid`. The engine and its real-time rules are unchanged, and the engine's existing metronome flag
(top-level `metronome.on`) becomes the master switch. `Count In` stays the pre-roll before Play and loop Play. Schema 4
because the schema-3 parser drops unknown segment keys. Alternatives: per-beat flags evaluated in the audio callback
(more real-time code, harder to test), settings in a separate list keyed by section index (goes out of step on every
Add/Remove), dropping the master switch (no quick way to silence everything while playing).

### 2026-10-18: No global metronome: per-section Click and Count In only, Play counts in per section; `player.json` schema 5   (feature: gui-player-tempo-sections phase 3; plan §18.3-18.6; spec requirement 14; confirmed by the owner 2026-10-18, phase-3 Q1-Q8; Autodetect's copy of the old Click is superseded by the 2026-11-21 entry: new sections start with Click off)
The owner removed Metronome On/Off and the global Count In: what clicks is decided per section only. Choice: the engine's
metronome flag now only gates "has a tempo" and `section_clicks` alone decides the clicks; Play's pre-roll is taken from
the Count In of the section under the playhead (allowed on the first section, where it means only that pre-roll); loop
Play uses only the loop's Count-In; the `player_metronome` command and the top-level `metronome` object go. Schema 5,
because a schema-4 build would read a missing master as Off and drop the first section's count-in. Old files are migrated
so that they sound the same (master Off → every section silent without count-ins; master Count In → the first section's
Count In); Play mid-song counts in through the Count In of the section under the playhead, and only the old global
pre-roll before loop Play is not carried (loop Play uses the loop's own Count-In). Autodetect copies the old first section's Click to every new section and its Count In to the new first
section, so a re-detection keeps a quiet track quiet. A new loop ("+") ends at the next tempo section's start tick, or
at the track end. Alternatives: keep the top-level object as a hidden master (contradicts the spec), migrate the master
Count In to every section (adds count-ins while playing through), leave old files unmigrated (tracks with Metronome Off
would start clicking). Layout (owner, Q8): under the waveform two full-width rows, Sections (with the BPM group) beside
Loops, then Playback at the bottom; the pane logs `player layout overflow=… loops_beside=…` so GUI tests check that the
pane scrolls at most 14 px at 1280x800 with the tree folded and that Loops sits beside Sections there; narrower
windows wrap Loops below Sections, never sideways.

### 2026-10-18: Time-stretch with Signalsmith Stretch through `signalsmith-stretch` (MIT), behind `stretch.rs`   (feature: gui-player-speed; plan §2.2)
The Player needs a real-time speed change from 25 % to 200 % with the pitch kept, under a permissive licence (spec), in the
existing callback, no symphonia. Choice: Signalsmith Stretch 1.3.1 (MIT C++, vendored in the MIT binding
`signalsmith-stretch` 0.1.3), wrapped by our `Stretcher` so the binding can be swapped or vendored in one file. Measured on the
laptop: 0.8 % of one core (release, stereo 44.1 kHz) at any speed, 60 + 60 ms latency, a 440 Hz tone stays 440 Hz (440.9 at
25 %). Costs: `clang`/libclang at build time (bindgen) and a C++ compiler; dev builds compile the C++ at opt-level 3; the two
C++ licence texts sit in sub-folders, so the notices generator lists them explicitly. Alternatives: Bungee (MPL-2.0, not
permissive as the spec asks, CMake), SoundTouch (LGPL) and Rubber Band (GPL) excluded, pure-Rust `timestretch` (unproven on
guitar) and `wsola` / an own WSOLA (audible doubling on chords and full mixes), an own phase vocoder (weeks of tuning). The
earlier plan's `Stretcher` trait is dropped: one implementation, one module.

### 2026-10-18: The engine plays stretched audio on a song-time timeline; clicks are placed after the stretch   (feature: gui-player-speed; plan §2.4)
Clicks, count-ins, wraps, the playhead and training passes must stay on the music although the stretcher delays it.
Choice: at exactly 100 % (no training run) the engine keeps today's bit-exact bypass path; otherwise it feeds the stretcher
in sub-blocks (≤ 256 frames, cut at loop and track ends) and records, in a fixed ring, which song frame each output frame
plays (fed position − input latency, heard output latency later). The heard song position drives `Shared.position`, the
click list (clicks are synthesised after the stretch, so they are never stretched and stay on the beats), wraps and ends.
Every discontinuity (Play, Jump, Resume, PlayLoop, wrap with count-in) aligns the stretcher: seek with a pre-roll ending at
target + input latency, then process and discard the output latency (the library's own `exact()` method; verified with
bursts at 50/85/150 %, within one 10 ms window). Speed changes while playing only change the feed ratio; entering stretch
mode from bypass crossfades over 3 ms. Loop wraps without count-in feed straight on (the stretcher overlaps the ends);
ends with count-in, loops played once and the track end let the tail be heard before acting. Alternatives: always
stretching (loses bit-exactness and every exact test), placing clicks by the fed position (they would run ~120 ms early),
re-aligning at every wrap (an audible seam each pass), stretching the clicks with the music (smeared clicks).

### 2026-10-18: Speed is a whole percentage per track, independent of the tempo map; `player.json` schema 6   (feature: gui-player-speed; plan §2.3, §2.7; replaces gui-play-backing-track requirement 14's BPM steps)
The spec asks for 25..200 % in 5 % steps, typed values and Reset, also without a tempo map, saved per track. Choice: the
track speed is a whole percentage (`speed.rs` rules; `-`/`+` snap to the 5 % grid), stored as the existing `speed` factor
(now 0.25..2.0), so old files (always 1.0) open at 100 %. Typing a BPM and Autodetect no longer reset it (it no longer
derives from a BPM). The Sections BPM box shows the song BPM; the Playback pane shows `bpm × speed` read-only. Schema 6,
because a schema-5 build would clamp and rewrite the speed. Alternatives: a new `speed_pct` key (two keys for one value
across versions), keeping schema 5 (old builds would turn 25 % into 50 %).

### 2026-10-18: Speed training runs in the engine; absolute percentages; the run ends with the loop's Play   (feature: gui-player-speed; plan §2.6, §2.11; owner decisions 2026-10-18)
Each new speed must start exactly at the loop start without a gap, which the 20 ms ticker cannot guarantee. Choice: the
loop's settings travel in `LoopSpec` as a plan; on the loop's own Play the engine runs `pass_speed(pass)` and switches the
fed speed at each wrap on the feed side, while the timeline publishes the pass and speed when they are heard (atomics, so
the manager shows "70 % · 2/4"). Training percentages are absolute (not scaled by the track speed). A run always uses
stretch mode, ends on Pause, loop Stop, leaving the loop, another loop or Training/Loop On off, and then returns to the
track speed; the speed control is disabled while it runs. Training needs repeats, so Training on switches Loop On on.
The settings are edited in a non-modal popover from a "Training…" button in the Loops pane (owner, 2026-10-18; Escape,
click outside or Close close it, keyboard reachable), so the Loops pane keeps three lines.
Alternatives: the manager sending `SetSpeed` on each wrap (late by up to a tick), relative percentages (what is heard
differs from what is shown), training by any playback that wraps the loop (surprising speed changes during normal play).

### 2026-10-19: Browse starts in the typed path's folder, else the last import folder, else home; one shared `last_import_dir` setting   (feature: gui-import-local-batch; plan §2.3; spec Q2, Q3: proposed defaults)
Browse used to open the dialog in home every time. The starting folder is now chosen in Rust by the pure
`local_source::browse_start(typed, last, home)`: the box text goes through the same `normalise` as Extract, then an existing
folder gives itself and any other existing entry its parent; invalid text falls through silently. Next comes
`settings.last_import_dir` if it is still a folder (otherwise it is cleared), then home. `pick_import_file` takes the box text
(`typed`) for this only. The folder is remembered when a local import is *accepted* (the job started): a file's folder, or the
imported directory itself (owner answer to open question 1 of the plan). One field is shared by audio, video
and directory Browse (spec Q2). The dialog only opens the folder and never preselects the file (spec Q3). Alternatives:
keeping the start folder in the frontend (rejected: the webview would have to send and receive paths for this, and
`settings.json` is Rust's), and one last folder per kind (rejected by the spec's proposed default: three settings for one
habit). Tests read the start folder from the scripted picker's recorded requests and from the `calliope: dialog start` log line.

### 2026-10-19: A directory import is one batch job in the import slot; each file reuses the single-file steps without the edit pane   (feature: gui-import-local-batch; plan §2.4-2.5; spec Q1: proposed default)
"Several imports at the same time" is out of scope, and the GPU does one song at a time, so the batch is **one** job
(`SourceKind::Directory`) in the existing single job slot. It is active until it ends (blocking other imports and
root changes) and shares one `Cancel`. Its thread runs, for each audio file directly inside the folder (`list_audio_files`:
`AUDIO_EXTENSIONS`, case-insensitive, no subfolders, no hidden files, case-insensitive name order), the
same `prepare_file` + `extract_cleaned` code as a single Local Audio File import, in its own `import-tmp/file-<uuid>/`.
The tags give the metadata (the file name is the title fallback), with **no edit pane** (spec Q1), so the batch runs
unattended. A file's failure becomes a `BatchItem` with `result: failed` and the batch goes on. Cancel stops the current
file through the existing paths (killed tools, deleted server job, abandoned staging) and skips the rest, and committed
tracks stay. The snapshot gains `batch {dir, files, current, items}` (omitted for single jobs, whose JSON is
unchanged), and the events gain `batch-file`, `batch-item` and `finished`. The single-import `ready`/`saved`/`failed` events
are never sent in a batch. `import_directory(path)` is the second command that takes a path (read-only, like
`import_path`). Alternatives: a frontend-driven loop over `import_path` + `start_stem_extraction` (rejected: the frontend
would orchestrate a long job, a webview reload would stop the batch, and the files would have to be listed to the webview),
and a queue of separate jobs (rejected: two job concepts, and "one import at a time" would need new rules). Tests use the
stub separator's new `seq:` mode to fail or hang one file of a batch.

### 2026-10-20: Album and track order live in each `track.json` (`position`, `album_position`), additive, no schema bump   (feature: gui-library-album-order; plan §2.2)
The tree must show tracks in the publisher's order and a band's albums in chronological order. Choice: two optional
integers per track, `position` (place in the album) and `album_position` (the album's place in the band, copied on every
track of the album; the tree takes the minimum). This keeps the repository "plain folders + one `track.json` per track":
no index file to get out of sync, Export carries the order, and hand edits stay possible. Alternatives: one
repository-level order file keyed by band/album names (rejected: it breaks on every rename, needs its own concurrency and
leaves stale entries after deletes), and a schema bump to 3 (rejected: schema-2 builds already preserve unknown keys and
would then treat every reordered track as read-only). Consequences: an album reorder rewrites every track of the band
(small files, revision-checked); reading is lenient (a bad value = unset), writing strict (1..9999); an album whose tracks
carrying the value were all deleted loses its place until the next reorder.

### 2026-10-20: Group changes are planned by the frontend and applied by Rust as revision-checked batches   (feature: gui-library-album-order; plan §2.4-2.5, §2.8)
Reorders, band/album renames (with merges) and album deletes touch many tracks. The frontend already builds the tree the
user acts on, so it computes the exact per-track changes (`library-order.ts`, `library-rename.ts`) and sends them with each
track's revision. Rust stays a dumb, safe applier: `update_tracks` (and `save_track`'s `group`) checks every track first and
refuses the whole batch on any conflict, then writes only changed files, reporting write failures per track;
`delete_tracks` deletes each track independently and reports failures with their reason (the spec wants the others deleted).
Alternatives: grouping in Rust (rejected: it would duplicate the tree's case- and accent-insensitive grouping without a
Unicode-normalisation crate and could disagree with what the user sees) and a frontend loop over `save_track` (rejected: no
upfront conflict check, many round trips). Consequence: a batch is checked-then-written, not atomic as a whole; after a
partial failure the frontend rescans and shows the true state.

### 2026-10-20: Tree drag and drop uses pointer events, not HTML5 drag and drop   (feature: gui-library-album-order; plan §2.7, open question 6)
HTML5 drag and drop is unreliable in WebKitGTK (drop events missing unless `setData` is called, WebKit bug 265857, also
seen in Tauri), shares GTK machinery with Tauri's file-drop handler, and synthetic xdotool drags through GTK drag and drop
are flaky. The tree implements its own drag with pointer events (5 px threshold, window-level move/up listeners, Escape
cancels, drop gap from the sibling rows' rects via the pure `gapAt`, an inset line as the marker, edge auto-scroll), as the
Player waveform already does. Consequences: no OS drag image (the dragged row is dimmed in place); it works the same with
mouse and touchpad, in jsdom and under xdotool; no Tauri config change. Reordering and deleting exist only in the Library's
tree (`TrackBrowser editable`); the Editor and Player show the same order read-only.

### 2026-10-22: A count-in is placed on the beat grid, not on the start position   (fix: count-in alignment)
A Play or loop count-in was three clicks one beat apart with the audio on the 4th beat, timed from the start
position. From a start between two beats, the song's next beat (and its click) then came up to a beat late: 1.5
beats after the third click instead of one. Choice: the plan keeps its three clicks at `bpm × speed`, but the audio
starts `lead` output frames before the 4th beat, `lead` being the song frames from the start to the next beat of
the tempo map divided by the speed (`CountIn::lead_in`, kept under one beat). The manager computes it for Play
(`plan_at`) and for a loop start (`LoopSpec::count_in_lead`, rescaled by the engine for each pass's speed). A start on
a beat, or within half a frame of one, keeps the audio on the 4th beat.

### 2026-10-23: Navigation: Export at Alt+6 after Player, Settings at Alt+7   (feature: gui-export, spec requirement 11)
The order is Library, Import, Editor, Playlists, Player, Export, Settings (`VIEWS` in `src/ui/lib/views.ts`, `Alt+1`..`Alt+7`).
This amends "Navigation order Library, Import, Track, Playlists, Player, Settings" (2026-10-04) for the digits of Settings.

### 2026-10-23: Exports: ffmpeg decodes, Rust adds the count-in, Calliope writes the RC-5 WAV itself, ffmpeg encodes MP3/OGG from stdin   (feature: gui-export; plan §2.3-2.5)
Every export needs the same steps: decode any backing format (FLAC, MP3, …), resample for the RC-5, mix a count-in, write
the result. Choice: one pipeline. The external `ffmpeg` (already required; symphonia is rejected) decodes to f32 at the
target rate and channel count; Rust prepends the silence the count-in needs and adds the Player's click at exact frames
(testable sample by sample); the RC-5 file is written by our own `WavWriter` (the capture writer moved to `src/wav.rs`),
because ffmpeg's WAV muxer always adds a `fact` chunk for float data (and `LIST` without `-bitexact`) and the spec forbids
extra chunks; MP3/OGG are encoded by a second `ffmpeg` reading raw f32 from stdin (new
`calliope_lib::process::spawn_with_stdin`) and writing the part file itself (seekable, so libmp3lame's VBR/gapless header
is right). Streaming keeps memory flat (no whole-track buffer). Alternatives: ffmpeg alone with a filter graph mixing a
click file (levels and timing harder to control and to test), in-process encoders (`lame`/`vorbis` bindings: native build
dependencies and LGPL/BSD code linked into Calliope, against the "external tools, not bundled" rule), decoding FLAC with
claxon (resampling still needs ffmpeg; one decoder path is simpler), an intermediate WAV for the encoder (doubles the
writes on a USB drive). Missing tools or encoders are refused before the folder dialog with a message naming them.

### 2026-10-23: Export count-in = 4 beats of silence before the original, six ticks ending on the first beat; a tempo map is required   (feature: gui-export; plan §2.3; spec requirement 12; owner answers 1-5, 2026-10-23)
The owner fixed the layout strictly on the song's beat grid: every exported file is exactly 4 beats (at the first section's
BPM, at 100 %: the Player's speed and `beats_per_bar` are ignored) of silence followed by the original, unchanged from its
0:00 (an intro before the first beat is kept as is). The six ticks (the Player's click, no accent) are at output time
`segments[0].start_ms + {0, 1, 2, 2.5, 3, 3.5}` beats, so the count ends exactly on the first beat; they are mixed over
whatever is there (the silence, or the intro). Everything is in whole frames at the output rate, the beat rounded once
(`round(R·60/bpm)`, as the Player's `count_in_plan`), the half-beat ticks rounded half away from zero; only samples under
a tick are clamped. The first beat is read from the tempo map at export time (prepare and again at start), because a later
Editor feature will let the user place it precisely. A track without a tempo map cannot be exported: the buttons are
disabled with "Set a tempo in the Player first: the export starts with a count-in", and Rust refuses (`no-tempo`).
Consequence: "the same length" in the export spec means the original + 4 beats (superseded on 2026-10-24: 5 beats). Alternatives considered before the
answers: prepending only the missing silence (file length would depend on the intro), cutting the intro, exporting
without a count-in when there is no tempo.

### 2026-10-24: Export count-in lead is 5 beats, the last silent   (fix: export count-in; owner, after testing on the RC-5)
After trying the export on the real RC-5 the owner wants the count-in to start one beat earlier. The lead before the original
is now `LEAD_BEATS = 5` beats (still the first section's BPM, speed ignored): the six ticks keep their positions relative to
the file start (`first + round(k·beat)`, k = 0, 1, 2, 2.5, 3, 3.5), the original starts after `5·beat` frames of silence, so the
first beat is at `lead + first = first + 5·beat` and the 5th beat of the lead is silent (like the Player's count-in). The file is
the original + 5 beats. This supersedes the 2026-10-23 "4 beats ending on the first beat"; everything else of that entry stands. (For a set first beat, the audio before it is now dropped: 2026-10-25 gui-first-beat export entry.)

### 2026-10-23: Export writes = part file in the destination folder + rename; one export job at a time   (feature: gui-export; plan §2.6)
A cancelled or failed export must leave nothing, and an existing file is replaced only after a confirmation. Choice: the
job creates `.<name>.calliope-<pid>-<n>.part` with `create_new` next to the target (same file system, so the final
`rename` is atomic, also on the RC-5's FAT), fsyncs it and renames it over the target; without a confirmed overwrite the
target's absence is checked right before the rename (FAT has no hard links, so `copy_no_clobber`'s hard-link trick is not
available; the window is accepted for a single user). The `WAVE` / `0NN_1` folders the job created are removed again (never
recursively) on failure or cancel. The flow is two commands: `prepare_export` opens the dialog in Rust, checks the folder and
returns a single-use token with the display path and `exists`; the frontend asks for the confirmation and calls
`start_export(token, overwrite)`, which re-checks (the drive may be gone). The export has its own slot (`ExportState`),
independent of the import job, with the usual snapshot/`watch_*`/cancel/exit-shutdown pattern. Remembered folders
(`rc5_dir`, `export_dir`) are kept when missing, unlike `last_import_dir`, because an unplugged RC-5 is normal.
Alternatives: writing in the OS temp dir and moving (a cross-device copy, not atomic on the drive), a save dialog per
export (the spec fixes the RC-5 names, and a folder dialog plus our own confirmation names the exact file).

### 2026-10-23: In the Export view a focused band or album row disables the export   (feature: gui-export; plan §2.9, open question 8)
Calliope's selection is always a track, shared by all views. The spec says nothing is enabled "when a band or an album is
selected", so the Export view takes the tree's focused row (`lib.treeFocus`, which keeps the last focused row) as the
target when it is a group row, else the selected track. The other views are unchanged.

### 2026-10-24: Export info lives in `track.json` `exports`, kept in `extra`, written at the JSON level   (feature: gui-export-info; plan §2.2; the owner chose `track.json`)
A successful export records its last destination per kind: `exports.rc5 {memory, at}`, `exports.mp3|ogg {path, at}`
(`at` = RFC 3339 UTC, shown in local time). The object is additive with no schema bump, as with `position`: schema-2
builds keep unknown top-level fields in `TrackMeta.extra` and write them back on save, so older builds load and keep it.
The model is deliberately **not** a typed `TrackMeta` field. Every existing write path (Library save, group patches, the
Editor's backing save) then keeps it verbatim, and nothing on the edit side can change it. `src/export_record.rs` reads
it leniently for `TrackRecord.exports`. The export job writes it by editing the parsed JSON value of the file (only
`exports.<kind>`, nothing else, `modified` included), not through a `TrackMeta` round trip. That round trip would drop
a hand-edited invalid `position`, fill missing `imported`/`composers`, and turn a v1 file into schema 2, and the spec
says nothing but the info may change. Consequence: serde_json has no `preserve_order` here, so the rewritten file's keys
are alphabetical until the next Library save restores the struct order (cosmetic). Alternatives: a typed field (lossy
writes and an edit path to guard), a separate `exports.json` (rejected by the owner).

### 2026-10-24: The `track.json` revision ignores `exports`   (feature: gui-export-info; plan §2.3; spec requirement 8)
An export can rewrite `track.json` of the exported track and of the track whose RC-5 entry it clears. Both may be open
in a Library edit whose save sends the old revision. With a byte hash, those saves would hit a spurious "changed on
disk" conflict. Choice: `track_meta::revision` = FNV-1a of the canonical JSON (`serde_json::to_vec` of the parsed value,
sorted keys) with the top-level `exports` removed, or of the raw bytes when it doesn't parse. `Repository::load` uses it,
so save, delete and both batch operations follow. A save re-reads the file and keeps the `exports` on disk, so the newest
info survives a stale draft. Consequences: any change other than `exports` still conflicts (unknown fields included);
whitespace or key-order-only hand edits no longer count as changes. Alternative: the frontend patching the draft's
revision after an export (rejected: it would also hide a real external change made in between).

### 2026-10-24: The export job records the info after the rename, under the repository mutex; one track per RC-5 memory   (feature: gui-export-info; plan §2.4-2.5; owner answer: clear the previous holder)
The `on_done` hook, which already ran after the rename and before `done`, now takes a `Finished {id, kind, memory, path}`
and returns `Recorded {root, records, info_error}`. It remembers the memory (settings), then, inside `RepoLock::run`, it
records the entry into the track of the plan's repository (as the tempo map, so a mid-export root switch doesn't
misdirect it). For the RC-5, it also scans every track folder (a small `track.json` read each, full parse only for
candidates, problem tracks never rewritten) and removes `exports.rc5` from each other track naming that memory. The
clearing runs even when the own write failed, because the memory holds the new audio either way. A metadata failure
never fails the export: the file stays, `done` carries `info_error` and the pane shows it; there is no rollback. Only
successful exports reach the hook, so a cancelled, refused or failed export changes nothing. `done` carries the re-read
records, and the frontend merges them into `lib.library` when the root matches. The Library then shows the info even
during an edit (the Library and Export views don't rescan in edit mode), without touching the draft. No new IPC command.

### 2026-10-24: The Export view's Memory box follows the selected track   (feature: gui-export-info; plan §2.7; spec requirement 5)
`export_info.memory` is the track's recorded RC-5 memory, else last used + 1 (`memory_for`). The box is refilled when the
target track changes (and after `done`, as before), not only when it is empty, so selecting a track shows its memory.
Typed text survives reloads of the same track's info. The MP3/OGG folder dialog starts in the recorded file's folder of
that kind when it exists, else the remembered `export_dir`, else home (`file_start_dir`, `from=recorded`). The file name
is unchanged, so a re-export meets the existing overwrite confirmation.

### 2026-10-25: Player count-ins use the export pattern (6 ticks over 5 beats, the 5th silent)   (fix: player count-in; owner)
Every Player count-in now sounds like the export's (2026-10-24): six ticks at `round(k·beat)` for k = 0, 1, 2, 2.5, 3, 3.5 of a
5-beat lead, the 5th beat silent, then the music's beat. `TICK_BEATS` and `LEAD_BEATS` live in `metronome.rs` and are re-exported
by `export_audio.rs`, so both use one source. Play and loop-wrap count-ins (`CountIn`: six `clicks`, `start = 5·beat`, plus the
beat length) keep the beat from `bpm × speed`; `lead_in` (2026-10-22) keeps its meaning: the audio starts `lead` frames before the
end of the 5th beat, so the track's next beat falls on the 6th beat position (5·beat), kept under one beat. Section count-ins inside
the song (`section_clicks`) put the ticks at `first − 5·beat + k·beat` (first −5, −4, −3, −2.5, −2, −1.5 beats), nothing at
`first − beat`, and replace any other clicks in (first − 5.5 beats, first); the loop-wrap skip uses the same 5.5-beat span; ticks
before 0 ms are dropped; with overlapping count-ins the later one still wins. The log line is `player count-in clicks=6 beat_ms=<ms>`.
This supersedes the three clicks and the 4-beat lead of 2026-10-11, 2026-10-17 (per-section count-ins) and 2026-10-22 (the grid
placement stands, with the 5-beat lead).

### 2026-10-25: The first beat is "set" by `found_ms` on the first segment; `player.json` schema 7   (feature: gui-first-beat; plan §2.1, §2.7; spec requirement 6)
The first segment's `start_ms` already is bar 1, beat 1. What was missing is whether it marks where the music starts (so the
audio before it can be left out) and the found position the readout counts from. Choice: one optional `found_ms` on the first
segment. Present = set: the Player plays and the export cuts from `start_ms`, the waveform dims the part before it, and the
first bar's moves count from `found_ms`. "Find start" (automatic or by the button) stores the placed position. The first hand
move of a never-found first beat stores the position it had. Files without the key (all files before this feature) play and
export exactly as before. A segment field travels through every existing edit and reaches the frontend in the snapshot's
segments, as `detected_ms` does. Schema 7, because a schema-6 build would drop the key on its next write and quietly bring the
intro back. Alternatives: a map-level flag plus a reference (two values to keep consistent), trimming whenever `start_ms > 0`
(would change every older track whose first beat the owner placed by typing a BPM, against requirement 6), a separate trim
setting (not asked for).

### 2026-10-25: "Find start" is Calliope's own level-onset detector on the backing PCM   (feature: gui-first-beat; plan §2.2; owner: relative to the loudest part)
The spec's rule is "the first point where the signal rises clearly above the leading silence or noise, judged relative to
the track's loudest part". Choice: `first_beat::find_start` on the 16-bit PCM the Player decodes anyway (claxon / external
ffmpeg, no symphonia, no new dependency). It uses a 10 ms power envelope and a threshold 30 dB below the loudest 50 ms. The
onset is the first window above it with at least 3 of the next 5 windows above too (an isolated click is not music), refined
to 1 ms at 6 dB lower. The result is not snapped. The analysed file is the track's backing (first backing variant, else
`audio`, else `original`, else the loaded source), whatever the source dropdown shows, because sources are sample-aligned and
a stem may start late. Alternatives: the edge-AI beat tracker's first beat (needs the server and a render, and its first beat
is a beat, not where the sound starts), a spectral-flux onset detector (aimed at onsets inside the music),
`calliope_lib::flac_level` (100 ms, an absolute level). The level is a constant. Fine-tuning is done by hand.

### 2026-10-25: The automatic search runs once, at the Player's open, off the lock; skipped unless the first beat is at 0.0   (feature: gui-first-beat; plan §2.3; spec requirement 1.1; owner answer 2026-10-25)
`player_ipc::do_open_player` runs the detector after the off-lock load (a second decode only when the loaded source is not the
backing) and then `place_first_beat(.., Auto)` under the lock. That call re-checks `needs_first_beat()`: a tempo, a first
segment at exactly 0.0, no `found_ms`, not read-only. Storing `found_ms`, even 0.0 when the music starts at 0:00, is the "once"
marker, so no separate flag exists. A first beat the owner placed elsewhere is never moved automatically, while the "Find
start" button (`player_tempo` `find-start`) always moves it. `PlayerManager::open` (the manager-level whole call used by
tests) does not search. A decode failure skips the search and logs it, and never fails the open. Autodetect BPM in the Editor
still replaces the whole map, `found_ms` included (open question 2 of the plan).

### 2026-10-25: Moving the first beat: 1/64 beat of its own tempo, 0 .. one beat before the next section; only the first section's grid moves   (feature: gui-first-beat; plan §2.1; spec requirements 2, 5; owner answers 2026-10-25)
The first bar uses the move gesture and keys of the other bars (Editor `editor_tempo move` and Player `move-change`, index 0).
The step is 1/64 beat of the first section's own tempo (it has no left section), and steps are absolute from `found_ms`. There
is no ±4-beat limit (owner: anywhere from 0:00 to the next section). The upper limit is one beat before the next section (or
the track end), the existing every-section-has-a-beat rule. The extreme steps land exactly on 0:00 and on that limit. Tick 0
follows the new start, so the first section's beats follow it. The other sections keep their `start_ms`, and the second
section is made a placed change (`on_beat`) if it was a typed one. So its base rounds to the nearest whole beat and the first
section's last beat stretches (1/2..3/2 beats, the existing rule). Sections after it shift by whole ticks only. Loops keep their
time (re-snapped).

### 2026-10-25: The Player's playback floor is a manager-side clamp; the Editor only dims   (feature: gui-first-beat; plan §2.3-2.4; spec requirement 3)
With a set first beat, every position the Player manager sets is clamped to the first beat: seek, nudge, Rew/FF, Home / Start
of section 1, loop Prev/Next/Stop/Play, the restored position, the restart after the end, and after any tempo edit. Loop starts
before it are clamped in the engine's `LoopSpec`, and the engine's own restart uses `Cmd::SetStart`. The UI needs no rule of
its own beyond the dimming. The floor is the nearest frame to the first beat, so Play there with Count In has a zero lead: six
ticks over 4 beats, then the first beat on the 5th beat position (2026-10-26 count-in entry). The Editor's stem-mix playback
is not restricted (plan open question 1). It shows the dimmed lead-in and the movable first bar.

### 2026-10-25: A set first beat makes the export drop the audio before it (lead + audio from the first beat)   (feature: gui-first-beat; plan §2.5; spec requirement 4)
This supersedes, for tracks with a set first beat, "the original + 5 beats" and "an intro is kept as is" of the 2026-10-23 and
2026-10-24 export count-in entries. `CountInPlan.skip_frames = round(start_ms·R/1000)` decoded frames are dropped in Rust (exact
at the output rate, also after the RC-5 resampling, no ffmpeg seek). The ticks and the first beat are then at `round(k·beat)` and
`5·beat` from the file start, and the file is `5·beat + frames − skip`. Tracks without a set first beat export byte for byte as
before. `export_info.count_in.skip_ms` lets the pane say what is left out.

### 2026-10-26: The start offset field and Prev / Next are frontend-only and reuse `move-change` / `jump-section`   (feature: gui-first-beat-tuning; plan §2.3-2.4; spec requirements 2, 4)
The field holds absolute 1/64-beat steps from the same reference as the drag readout (`moveRefMs` / `stepBpm`: the found
start for section 1, else the detected position, else the previous section's start). It sends the existing `move-change`
with the steps clamped in the frontend by `clampMoveSteps`, which is the drag clamp (`firstBeatSteps` / `dragSteps` with the
track end as the last bound). The clamp must happen there because `move_change` refuses, rather than clamps, a detected change
beyond its ±256 (widened) limit. The section is captured on focus with its `at`, like the name box, so playback crossing a
boundary can't redirect a typed value. Prev / Next send `jump-section` {index ± 1, edge: start} for the target section, so
they are |◀ of the neighbouring section by construction: the first section's start is the first beat when it is set, and
while playing the jump is gapless with no count-in, as |◀ (plan open question 1). Alternatives: a new `set-offset` action
that clamps in Rust (a second path for the same edit), and a backend `step-section` action (it would duplicate the target
section logic, which lives in the frontend).

### 2026-10-26: Sections pane: eight 2.75 rem buttons, a fourth "Start" row; the controls grow and the placeholder absorbs it   (feature: gui-first-beat-tuning; plan §2.5; spec requirement 5)
At 1280x800 (tree folded) Sections can't widen: it is as wide as its widest row (about 465 px inside) and Loops wraps below
once Sections grows by about 10 px. So the button row is `+ − ×2 ÷2 Prev |◀ ▶| Next`, all `w-11` (8 × 49.5 px + gaps = 459
px), and Find start moves to a new fourth row with the offset field (it acts on the first beat, the field's subject). The new
row makes the controls about 20 px taller. The tablature placeholder (`flex-1`) shrinks by that much, so `overflow` stays 0
and Loops stays beside Sections. The waveform and everything below it move up, which is why the GUI tests' coordinates
were measured again. Alternatives: Prev / Next in the new row (away from |◀ ▶|), a wrapping button row (taller still), and
sharing the message line with the new row (too little room for the messages).

### 2026-10-26: Count-in lead shortened from 5 to 4 beats, the silent 5th beat removed   (fix: count-in 4 beats; owner request)
The first beat is now detected well, so the silent 5th beat of the 2026-10-24 / 2026-10-25 count-ins is dropped. `LEAD_BEATS` is 4:
the same six ticks at 0, 1, 2, 2.5, 3, 3.5 beats, and the music's first beat lands at beat 4, half a beat after the last tick. This
holds for every use of the pattern: Play and loop-wrap count-ins (`CountIn.start = 4·beat`), section count-ins inside the song
(ticks at `first − (4−k)·beat`; the clicks in (first − 4.5 beats, first) are replaced and the loop-wrap skip uses the same
4.5-beat span, down from 5.5), and the export (the file is the 4-beat lead + the audio from the first beat; the pane says
"Count-in: 4 beats at <bpm> BPM before the first beat (adds <s> s...)"). Music always starts on a beat: `lead_in` and `CountIn.click_len` are gone. A count-in played from a position that is not on a beat
(Play from paused or stopped, loop Play, loop wrap with count-in) starts the music at the NEXT beat of the grid at or after that
position (the existing half-frame tolerance keeps a position on a beat), and the six ticks are placed with respect to that beat: they
are at 0, 1, 2, 2.5, 3, 3.5 beats and the beat is beat 4, half a beat after the last tick, with no audio before it. The session moves the
playhead there (`beat_lead`, song frames) before sending `Play` / `PlayLoop`, so the reported position jumps to that beat; a wrap
adds the loop's `count_in_lead` to the loop start (`wrap_start`). The next beat is never before the playback floor (the playhead
is at or after it). Section count-ins inside the song are unchanged. Supersedes the 5-beat values
in the 2026-10-24 export entry and the 2026-10-25 Player entry above (history is left as written).

### 2026-10-27: Section BPM detection runs in the Player session on the selected source's PCM, through the existing beats API   (feature: gui-section-bpm-detect; plan §2.1-2.6; owner answers 1, 2, 2026-10-27)
The piece is up to 3 bars from the playhead, cut at the section's end. It is taken from the PCM the Player already holds
for the source selected in the dropdown (owner answer 1). It is encoded to 16-bit FLAC with `flacenc` and sent to
`POST /v1/beats`. The server has no minimum duration and validates beats only against `duration + 1 s`, so no server
change is needed. A piece under 1 bar is refused before any thread or request (owner answer 2).

The job runs on its own thread, like the Editor's. The upload-and-wait part of `beat_detect` is shared, so both report
the same errors. The run belongs to the Player **session**. Closing it, opening another track, the Editor's `release`
and app exit drop the run, and its Drop sets the cancel flag. So a result can never reach another session. Cancel takes
the run out at once.

The manager's `tick` reaps the outcome. It applies the BPM through `edit_sections(SectionEdit::Bpm)`, the typed-BPM path:
live grid, loops kept, 500 ms write. It does so only when the section's start and BPM are those of the start; otherwise
the result is `dropped`. Two new commands, `player_detect_bpm` and `player_cancel_detect`, are used because they need the
settings' server URL, as `editor_detect` does. Progress and the result travel on the existing Player channel, and the
snapshot carries the running view, so a webview reload re-attaches.

Alternatives considered:
- re-decoding or ffmpeg-cutting the file: a second decode, and ffmpeg is not needed;
- rendering the stems as the Editor does: not the selected source, against owner answer 1;
- a blocking `player_tempo` action: no progress, no re-attach, and a held IPC thread;
- applying from the job thread under the host lock: it bypasses the manager's single place for guards and events;
- a server-side minimum or a new endpoint: not needed.

### 2026-10-27: One BPM from a short piece = least-squares period of steady beats; octave errors are shown, not corrected   (feature: gui-section-bpm-detect; plan §2.3; owner answer 3)
`tempo_detect::piece_bpm` cleans and repairs the beats. It needs at least one bar of beats, min(4, beats per bar) but not fewer than 3 ("too few beats" otherwise) and every
interval within 15 % of the median ("no steady beat" otherwise). It takes the least-squares period of all beats and
quantises it like Autodetect BPM (0.1, folded into 20..300). The result is applied as it is. When it is within 8 % of
twice or half the old BPM, the status points to ÷2 / ×2 (owner answer 3).

`tempo_detect::detect` was not reused: it needs 8 beats, segments the beats, and folds octaves against a neighbour, which
is a silent correction the owner did not want here.

### 2026-10-27: The Start row holds Detect BPM; its unit shrinks to "/64"; the button becomes Cancel while running   (feature: gui-section-bpm-detect; plan §2.8; owner answer 4; spec requirement 7)
Sections is as wide as its widest row, and Loops wraps once it grows by about 10 px. Find start's row was about 399 px
of the about 465 px available. Adding a fixed `w-[5.75rem]` button needs room, which comes from:
- the unit span `/64 beat` → `/64` (text-sm; the field's tooltip and label keep "1/64 beats");
- the time span → `text-sm`.

The expected width is about 456 px. While a detection runs, the same button reads Cancel. There is no room for a
greyed Detect BPM beside a Cancel, and the label change keeps the row from moving. No row is added, so no height
changes, and of the GUI tests' coordinates only `FIND_START` moves.

The button acts on the section the pane shows (it follows the playhead) and is never disabled because the playhead
is elsewhere: the piece starts at the playhead inside that section, else at the section's start.

Alternatives considered:
- a fifth row: the Player gets taller and every coordinate moves;
- Cancel in the message line: a taller line;
- a shorter "Detect" label: the spec names the button "Detect BPM".

### 2026-10-28: Loudness is measured with the `ebur128` crate (MIT), behind `loudness.rs`   (feature: gui-backing-normalize; plan §2.2)
Backing tracks are normalized by ITU-R BS.1770-4 integrated loudness and true peak. The meter is `ebur128` 0.1.10 (pinned `=0.1.10`; 0.1.11 was two days old when chosen), a
pure-Rust port of libebur128 by Sebastian Dröge. It covers:
- K-weighting computed for any sample rate;
- 400 ms blocks with 75 % overlap;
- the -70 LUFS absolute and -10 LU relative gates;
- the BS.1770 channel weights;
- true peak by 4x polyphase oversampling below 96 kHz, never below the sample peak.

Why this crate:
- **Licence and upkeep.** MIT; released 2026-10-26, maintained since 2020.
- **No new transitive crates.** Its dependencies (`bitflags` 1, `smallvec`, `dasp_frame`, `dasp_sample`) were already
  in the lock. No C code.
- **Tested.** It passes EBU Tech 3341/3342 in its own suite. Its K-weighting and interpolator were also checked
  numerically against our stricter 0.1 dB criterion (plan §2.2).

`loudness.rs` is the only module that names it, so it can be swapped.

Alternatives considered:
- our own implementation: about 300 lines to write and validate, for no gain;
- ffmpeg's filters: the Editor would depend on ffmpeg, with text parsing;
- `symphonia`: forbidden, and not a meter.

### 2026-10-28: Normalization = one constant gain to -14 LUFS, stopped at -1 dBTP; folded into the stem gains before the clip; two passes   (feature: gui-backing-normalize; plan §2.3-2.4; owner accepted the spec defaults 2026-10-28)
**The rule.** `gain = min(-14 - L, -1 - TP)`. There is no limiter or compression; the ceiling-limited case ends
quieter than the target. Target and ceiling are fixed constants, not settings.

**Normalize leaves a file alone** when `|gain| <= 0.1`. The outcome is "at the target" or "at the ceiling", whichever
limit binds. A file with no gated loudness (silence, below -70 LUFS, under 400 ms) is "too quiet" and is never scaled.
Save always applies the gain.

**Save makes two streaming passes over the stems.**
1. The unclipped mix (`mixer::sum`) is measured.
2. The file is rendered with every stem gain multiplied by the linear gain. The normalization therefore happens before
   `mixer::mix`'s hard clip and the quantisation.

With the true peak at or below -1 dBTP every sample stays at or below -1 dBFS, so a normalized Save never clips. This
supersedes "Save reports clipped samples" in practice: the count is still computed, but it is 0.

**Why not render to float and scale:** 15 minutes of stereo float at 48 kHz is about 690 MB, so that was rejected.
**Why not normalize Editor playback:** the Editor still plays at the lane gains, and its CLIP badge still shows a hot
mix.

**Normalize** uses the same two functions over the existing file as the single input, at the file's own rate and bit
depth, with no dither.

### 2026-10-28: Normalize swaps the file atomically: part file, hard link of the old file into the trash, rename; the record lives in `backings[].loudness`   (feature: gui-backing-normalize; plan §2.5-2.7; spec constraint "replaced atomically")
**The write.** Normalize writes `.calliope-backing-<uuid>.part` in the track folder. Then, under the Player gate and
the repository lock, it:
1. checks that the variant is unchanged and the file is unchanged (`FileStamp`: len, mtime, dev+ino);
2. hard-links the old file into `trash/<stamp>-<id>-backing/` (or copies it where links are not supported);
3. renames the part file over `backings/<id>.flac`;
4. writes `track.json`.

**Failure and cancel.** A failure after the rename is undone by renaming the trash link back. Cancel and every earlier
failure only remove the part file. The name therefore always holds either the whole old file or the whole new one, and
Calliope still never deletes a file. Save's own sequence (move to trash, then link) is unchanged.

**The record.** `backings[].loudness` holds `{lufs, true_peak, gain_db, target, ceiling, md5}` of the file as written.
It is additive, read leniently and has no schema bump; older builds read past it and may drop it. The STREAMINFO MD5
ties the record to the audio. A later Normalize with an equal MD5 and the same target and ceiling answers "already
there" without decoding. Otherwise it measures, and it never takes a gain from the record.

Alternatives considered:
- rewriting in place: not atomic;
- Save's move-then-link: the name is briefly missing;
- a sidecar file: one more file per variant, and `track.json` already lists the variants.

### 2026-10-28: Replacing a backing file releases the Player session of the track (Save too)   (feature: gui-backing-normalize; plan §2.8; spec requirement 7)
`PlayerGate::without_player(id, f)` runs the commit of Save and of Normalize. The app's gate does
`PlayerHost::with(|m| { m.release_for_audio(id)?; f() })`:
- an open session of the track is flushed (unless read-only) and closed, and a pending open is cancelled;
- the Player view reopens the track when it is shown, with a new decode and new waveform peaks;
- loops, tempo and position come from `player.json`, which is unchanged.

The swap runs inside the same lock, so the Player cannot reopen the old file in between. The lock order is PlayerHost,
then the repository lock, as for the Editor's tempo writes.

The Player is released only at the commit, so it plays on while the measuring and writing run. A failed flush refuses
the commit and leaves the old file. Save uses the gate too: before this, a re-save left the Player playing the old PCM.
Exports read the file when they start, so they use the new one. An export already running keeps the old inode, which
the trash link keeps alive.

### 2026-10-28: The Save row holds Save, Normalize and the target; the running job's button becomes Cancel   (feature: gui-backing-normalize; plan §2.10; spec requirement 4)
At 1024x640 the Editor pane is about 380 px wide. Save (7 rem) and Normalize (7.5 rem) leave about 124 px for the
"Save as" text or the progress bar with its percent.

There is no room for a third Cancel button, so the running job's own button reads Cancel and the other is disabled,
as Autodetect BPM and Detect BPM do. The separate Cancel button of the save progress was removed. No row is added and
the two-line message slot is unchanged, so the Mix lane's height and the GUI tests' coordinates stay. Only the new
`NORMALIZE` point was measured.

Normalize is disabled without a file (title "Save the backing first"), during a Save or Normalize, and during a beat
detection. The lane logs `editor layout mix=… overflow=…`, so tests check that it never grows.

### 2026-10-28: Quick RC-5 exports: Rust remembers the folder in memory, the frontend owns the visit and echoes it back   (feature: gui-export-rc5-quick; plan §2.2-2.4; spec defaults 1-4 accepted by the owner)
The owner exports batches of tracks to the mounted RC-5, and the folder dialog was the same every time. Choice:
- **Rust:** `ExportState` keeps `rc5_quick`. It is set by a successful RC-5 job (its base folder) or by Change...
  (`choose_rc5_folder`, after `check_rc5_base`). It lives in memory only, so it never survives a restart, and it is
  never written to `settings.json`.
- **Frontend:** `ex.rc5Quick` is the visit. It is set from the started plan's `base` on that job's `done` (or by
  Change...), and cleared on every arrival in the Export view (`beginExportVisit()` in `onMount`), when the RC-5 dialog
  is cancelled, and when an RC-5 job fails, is cancelled or fails to start.
- **The skip:** the frontend sends it as `reuse` in `prepare_export`. Rust skips the dialog only when `reuse` equals its
  own folder and that is still a folder with `ROLAND/`. Otherwise the dialog opens as before, at `rc5_dir`. All checks
  before and after the folder (`ExportState::plan`'s refusals) and the overwrite confirmation run on every export.

Why the echo:
- Rust can't see views.
- A frontend-supplied path would break the 2026-10-05 rule that folders come only from Rust-opened dialogs. With the
  echo, Rust writes only into a folder a dialog gave it in this process.
- The "To:" line always names the folder that will be used. If the two halves disagree, the result is a dialog, never a
  wrong folder.

Alternatives:
- A visit id in Rust (an extra `begin_export_visit` command). Rejected: more state for the same outcome.
- Persisting the folder. Rejected: out of scope (restarts must ask).
- Watching mounts. Rejected: out of scope.

### 2026-10-28: Change... picks the folder only; refusals and a declined overwrite keep the skip   (feature: gui-export-rc5-quick; plan §2.6, §2.8; team decisions the owner may overrule)
- **Change...:** it opens the RC-5 dialog (starting in the quick folder), checks the pick like an export would
  (not-folder, no-roland, inside-repo) and makes it the folder of the next exports and `rc5_dir`. It does not export.
- **What ends the skip:** only a cancelled dialog, a failed or cancelled job and a failed start. A refused prepare (a
  typo in the Memory box, no tempo, ...) and "No" to the overwrite question keep it. They say nothing about the folder,
  and the folder is checked again on the next click anyway.
- **Selection:** changing the track, band or album in the view keeps the skip.
- **MP3/OGG:** unchanged; they never send `reuse`.

### 2026-10-28: The RC-5 block gets a reserved "To:" row between the button row and its "Last:" line   (feature: gui-export-rc5-quick; plan §2.7; spec requirements 6, 8)
- **The row:** `min-h-8`, always present, empty until the first success of the visit. It holds "To: <folder>" (normal
  text, breaking anywhere) and an outline `sm` Change... button (`shrink-0`).
- **Fixed positions:** the MP3/OGG buttons move down a fixed 36 px at 1280x800 and never jump during a visit, the same
  reasoning as the reserved "Last:" lines.
- **Tab order:** Change... follows the Memory box.
- **Fit:** at 1280x800 the pane keeps `overflow <= 14` and no horizontal scroll. At 1024x640 there is no horizontal
  scroll, and the pane scrolls vertically as it did before. The layout log gains `hscroll=`.

### 2026-10-30: Export = lead silence as long as the count-in, then the count-in; the slow count-in doubles both   (feature: gui-export-slow-count-in; plan §2.3; owner answers 1, 2, 4, 2026-10-30)
On fast tracks the owner needs time after pressing play on the RC-5 and a slower count. Choice: every export (RC-5,
MP3, OGG) is `silence + count-in + the track from its first beat` (or the whole original when the first beat is not set).
- **Silence = the count-in's length:** 4 beats of the track's tempo normally, 8 with the slow count-in.
- **The slow count-in** keeps the six ticks and their pattern, with every spacing doubled: ticks at 0, 2, 4, 5, 6, 7
  beats of the track's tempo, and the first beat at beat 8 ("4 beats at half the BPM").
- **Where it is done:** `count_in_plan(map, rate, slow)` puts all of it into `lead_frames` (silence + count-in) and
  the tick frames, so the streaming `run` is unchanged.
- **The normal export** is the old one with `4·beat` zero frames in front, and the audio from the first beat is bit-exact.
- **The Player:** `LEAD_BEATS` / `TICK_BEATS` stay in `metronome.rs` with their values. The factor (`SLOW_SPACING`) and
  the silence exist only in the export.

Alternatives: silence only with the slow count-in, or a fixed or adjustable silence length (rejected by the owner's
answers; adjustable is out of scope); a slow pattern of its own (out of scope).

### 2026-10-30: The slow count-in switch lives in `track.json` `exports.slow_count_in`, read at the export's start   (feature: gui-export-slow-count-in; plan §2.2, §2.4; owner answer 3)
The owner wants the choice remembered per track, in the track's own data, so a batch re-export keeps it.
- **The key:** `exports.slow_count_in: true`, present only when on. Anything else, or no key, means normal, so every
  existing track is off.
- **Why inside `exports`:** the 2026-10-24 rules come for free. The revision ignores it, so toggling never conflicts
  with an open Library edit. Every save path and older builds keep it verbatim. It is written at the JSON level without
  touching `modified`. `TrackExports` and the "Last:" lines don't see it, and `TrackRecord.slow_count_in` carries it.
- **The command:** `set_slow_count_in(id, on) -> ExportInfo` writes it under the repository lock and returns the fresh
  info, so the count-in line changes at once.
- **When it is read:** `start_export` reads the flag from the plan's repository, the same way it re-reads the tempo
  map. The file matches what the pane shows when the overwrite question is answered. The pane disables the switch
  while a folder dialog, an overwrite question or an export is open.

Alternatives:
- a top-level `track.json` key (it would change the revision and conflict with Library drafts);
- `player.json` (it is the Player's file, and the Player doesn't use the switch);
- `settings.json` (not per track).

### 2026-10-30: The Export pane's switch row sits under the count-in line; the "Export..." group moves down 28 px   (feature: gui-export-slow-count-in; plan §2.5-2.6; spec requirements 6, 7)
- **The row:** a shadcn `Switch` (24 px) labelled "Slow count-in (half tempo)", always present (disabled when there is
  nothing to switch), right under the line it changes.
- **The text:** "Count-in: 4 beats at <bpm> BPM[ (half of <track bpm>)], after <s> s of silence (adds <silence +
  count-in> s[; the <s> s before the first beat are left out])".
- **Layout:** the count-in line gets no extra reserved height. A wrapped line (narrow windows, long BPMs, a skip)
  pushes the rows below, as at 1024x640 before.
- **Fit:** at 1280x800 `overflow <= 14` and no horizontal scroll; at 1024x640 no horizontal scroll, and the pane
  scrolls vertically as before.

### 2026-11-07: The RC-500 is a second "looper" export kind on the RC-5's path; track 2 = `0NN_2/0NN_2.WAV`   (feature: gui-export-rc500; plan §2.1-2.3; owner answers 1, 2, 2026-11-07)
The owner's RC-500 has two tracks per memory and is mounted like the RC-5. On the pedal, track 2 of memory N is
`ROLAND/WAVE/0NN_2/0NN_2.WAV`. Choice:
- **Kind:** `ExportKind::Rc500` (`"rc500"`) with `TargetReq::Rc500 {memory, track: 1|2, reuse}`.
- **Shared code:** `is_looper()` (RC-5 or RC-500) replaces every RC-5-only test in the job. The WAV writer (44.1 kHz
  float stereo), the ROLAND check, the folder creation and cleanup, the part file + rename, the overwrite confirmation
  and the quick folder are the same code for both.
- **Track in the plan:** the plan, `PlannedRef` and `Finished` carry `track: Option<u8>`. Only `0NN_<track>` and
  `WAVE` are ever created, so a track never touches the other track's file.
- **Device name in the refusal:** "No ROLAND folder in <base>: is the RC-500 mounted?". Same check, same sentence; a
  team decision the owner may overrule.

Alternatives: a separate RC-500 module or command set (duplicates the WAV/atomic-write rules the spec wants
identical); a `device` field on the RC-5 target (every RC-5 request and log would change).

### 2026-11-07: `exports.rc500 {memory, track, at}`; one track per memory + track slot   (feature: gui-export-rc500; plan §2.4; owner answers 4, 5)
- **The record:** `track.json` `exports.rc500` follows the 2026-10-24 rules: in `extra`, written at the JSON level,
  ignored by the revision, additive. An entry needs both a valid memory (1..99) and a valid track (1 or 2), else it
  is ignored.
- **Clearing:** after an RC-500 export, `clear_rc500_holders(memory, track, except)` removes the entry of every other
  track on the same slot. A record on the other track of that memory is kept, and so is every RC-5 record. RC-5
  exports clear only `rc5` entries.
- **The pane's suggestion:** the record also drives it (`rc500_memory` / `rc500_track`).

Alternatives: one track per memory (the owner chose per slot); the track in a separate key (two keys to keep
consistent).

### 2026-11-07: The RC-500 has its own folder, last memory, quick folder and Change... command   (feature: gui-export-rc500; plan §2.3, §2.5-2.6; owner answer 3)
The two pedals are separate drives, and the owner wants them independent.
- **Settings:** `rc500_dir` and `rc500_memory` in `settings.json`, read leniently like the RC-5's. The track is not
  remembered globally: without a record the suggestion is Track 1.
- **Rust:** an in-memory `rc500_quick` next to `rc5_quick` (`quick_dir(kind)`); the dialog kind `export-rc500`; a new
  command `choose_rc500_folder` that shares its body with `choose_rc5_folder`.
- **Frontend:** `ex.rc500Quick` with the same visit rules as `ex.rc5Quick`, keyed by kind.
- **Logs:** the RC-5 log lines are unchanged. The RC-500 lines carry `kind=rc500` / `target=rc500`.

Alternatives: one shared folder or quick line for both pedals (rejected by the owner); a `kind` parameter on
`choose_rc5_folder` (changes an existing command for no gain).

### 2026-11-07: The "Export..." group is a two-column grid; click positions come from an `export geometry` log line   (feature: gui-export-rc500; plan §2.7; spec requirement 10; owner answer 6)
The pane had zero margin at 1280x800, and a second device block stacked like the first would have added about
120 px.
- **The grid:** RC-5 | RC-500, then MP3 | OGG, in `@min-[576px]:grid-cols-2` on a `@container` fieldset. The
  breakpoint is in px because rem in container queries is ambiguous with the 112.5 % root. It is one column below
  576 px (1024x640), where the pane may scroll vertically but never horizontally.
- **Buttons:** `w-40`.
- **Device blocks:** button row (RC-500: stacked Track radios beside the button), a Memory row holding Change..., a
  2-line text-only "To:" row and a 1-line "Last:" line.
- **Accessible names:** the RC-500 memory box is named "RC-500 memory", so "Memory" stays unique for the RC-5's.
- **Geometry probe:** the pane logs the centres of its controls after each `export layout` line. The GUI test constants
  are taken from it, and `export_view_buttons` fails with the new numbers when they drift.

Alternatives:
- RC-500 controls on the RC-5 row: too wide at 1280 and taller overall;
- tabs or a device dropdown: hides the second pedal, and the spec wants its own button;
- truncating the "To:" path: the rc5-quick spec wants it shown in full.

### 2026-11-18: Imports normalize the converted mix before `ready`, with the backing rule   (feature: gui-import-normalize; plan §2.2, §2.6; owner answers 1-4, 2026-11-18)
The last step of every import's preparation (`run_url` and `prepare_file`, so URL, local audio, local video and every
file of a directory batch) measures the converted `audio.flac` and applies `loudness::decide(m, Purpose::Normalize)`:
-14 LUFS integrated, true peak at most -1 dBTP, no limiter, always on; within 0.1 LU/dB of the target or the ceiling, or
without a gated loudness (silence, under 0.4 s), the file is not changed. The mix the import goes on with (uploaded for
separation, moved in as `original.flac`) is the normalized one. It runs before `ready` because the result must be shown
before saving and the batch has no edit pane; being part of the preparation, it inherits its cancel and failure
behaviour: a failure is `stage: prepare` ("Cannot normalize the audio: ..."), no new stage. The result is shown (edit
pane, batch lists) and logged, never stored in `track.json` (the backing Save measures its own mix anyway). Reuses
`loudness.rs`, `measure_mix` and `render_flac`; no new crate.

### 2026-11-18: The normalized mix is a new 24-bit file next to the untouched conversion; `normalize.json` makes a resume reuse it   (feature: gui-import-normalize; plan §2.3-2.5)
`audio.flac` (the ffmpeg conversion) is never modified; a changed mix is written to `.normalized.flac.part`, renamed to
`normalized.flac`, then the marker `normalize.json` (schema 1: `source_md5`, `file`, `md5`, outcome, measured values,
gain, target, ceiling) is written atomically. The step only ever reads `audio.flac`, so a mix can never be normalized
twice; a resumed URL import reuses a marker whose target/ceiling, `source_md5` (STREAMINFO of `audio.flac`) and file MD5
match, and otherwise recomputes the same deterministic bytes. The copy is always 24-bit: ffmpeg already gives 24-bit for
lossy and float sources, and for 16-bit lossless sources this avoids re-rounding after the gain, at the cost of a larger
upload (worst case about 240 MB for 15 minutes, below the server's 300 MB limit). Unchanged outcomes write only the
marker and go on with `audio.flac` itself (byte-identical).

### 2026-11-18: The import's Normalizing step: phase, texts and logs   (feature: gui-import-normalize; plan §2.9-2.10; spec requirement 4)
Phase `normalizing` with a 0..1 progress (measuring 0..0.4, writing 0.4..1), shown as "Normalizing the audio..." with a
determinate bar and Cancel on the source page (single imports) and in the batch progress. Result texts (no final full
stop): "Normalized to -14.0 LUFS (gain +6.0 dB)", "Normalized to -16.2 LUFS (gain +3.1 dB, limited by the -1 dBTP peak
ceiling)", "Already at -14.0 LUFS; not changed", "Already at the -1 dBTP peak ceiling (-15.3 LUFS); not changed", "Too
quiet or too short to normalize; imported as is". The edit pane shows them in a "Loudness" row; the batch progress lists
`<name>: saved as <title>; <text>` and the summary `<title>: <text>` (failed files show only their failure). Rust logs
one `import job=<j> normalized ...` line per import (measured values, gain, values after, `via=measure|resume`); the
frontend logs `import loudness ...` and `import batch loudness ...`. A resume skips the phase and shows the stored result.

### 2026-11-21: New sections start with Click off; `player.json` unchanged, no schema bump   (feature: gui-player-transport; plan §2.1; owner decision 1, 2026-11-21)
The owner wants no clicks unless switched on, while saved sections keep their setting. Choice: the stored meaning stays
(missing `metronome` = on, `false` = off) and only newly created sections get `false`, through `SectionMeta::new_section()`
at every creation point (first BPM, BPM-box split, Add, detection, Autodetect's `with_play_settings_of`, which no longer
carries the old Click but still carries the old first Count In). `SectionMeta::default()` stays "on" because it is what a
missing key means. The previous build reads, plays and writes the new files identically. Alternatives: always writing the
key (compatible too, but rewrites every file and gains nothing), a schema bump (would make the previous build treat
touched files as read-only for no reason), changing `Default` (silently changes every test helper's map).

### 2026-11-21: To start and the waveform click are instant jumps through `player_jump`; the beat snap is computed in Rust   (feature: gui-player-transport; plan §2.2-2.4; owner decisions 2-4)
One command, `player_jump(id, position, beat)` → `PlayerManager::jump_to`, serves To start (`0, false`) and the Player
waveform click (`ms, true`). It sends `Cmd::Jump` (instant, keeps playing, like Rew/FF and the section jumps; not the
slider's 0.3 s scrub) and clamps through `set_pos` (0..end and the set first beat, so To start lands on the first beat
when one is set). The nearest beat is `TempoMap::nearest_beat_ms`, taken from `beats_in`, the grid the metronome clicks
on, so the snapped playhead is exactly on a click frame; the frontend only sends the clicked ms. A click while a BPM
detection locks the waveform does nothing, as before. The Editor's waveform does not seek. Alternatives: snapping in the
frontend from the segments (would repeat the tick and stretch rules), a separate to-start command (no behaviour of its own).

### 2026-12-28: The loop export is a kind of the export job; the Player's loop rules move to `loop_cut.rs`   (feature: gui-loop-export-tascam; plan §2.1-2.3)
The Player's "To Tascam" writes one loop as a WAV. Choice:
- **One job, one slot:** `ExportKind::Tascam` uses the export job's token, part file + rename, folder cleanup, events and
  cancel. Only the preparation differs (`prepare_loop_export(id)` instead of `prepare_export`). Nothing is recorded in
  `track.json`, and it is not a "looper" kind (no memory, no quick folder).
- **Shared loop rules:** the frame rounding, the first-beat floor and the next-beat rule are pure functions in
  `loop_cut.rs`, called by the Player's session and by the export (at 44.1 kHz), so a file holds what the loop Play plays
  at 100 %. With Count-In on, a loop starting between beats therefore starts at the next beat, after the Player's 4-beat
  count-in; the Export view's lead silence and slow count-in are not used.
- **Frozen at prepare:** range, source, count-in and loop number come from one read of the session and stay in the plan, so
  the name and the audio agree whatever is edited before the start. (The other exports re-read the tempo at start.)
- **Cutting:** ffmpeg decodes from the start of the file; Rust drops and counts frames, and stops the decoder. No `-ss`,
  which is not frame-exact for compressed sources.

Alternatives: writing the Player's in-memory PCM (16-bit, at the source's rate); a second job beside the export slot (two
writers, two sets of cleanup rules).

### 2026-12-28: The Tascam folder is remembered across restarts and used without a dialog; `MUSIC` is matched by listing   (feature: gui-loop-export-tascam; plan §2.4; spec requirements 5-7)
- **The skip:** while `settings.json` `tascam_dir` still passes the folder check, exports go straight to it; otherwise the
  dialog opens. This deliberately differs from the RC-5 / RC-500 quick folder (2026-10-28), which lasts one visit and is
  echoed by the frontend. Here Rust decides alone and no path comes from the frontend, so the rule that folders come only
  from Rust-opened dialogs still holds. `choose_tascam_folder` picks another folder.
- **Exact names on FAT:** a drive check that depends on case must list the folder and compare names. `join("MUSIC").is_dir()`
  is true for `music` on FAT. An existing `practice` in another case is used as it is.
- **What is created:** only `MUSIC/practice`, removed again on a failure or cancel if this job created it. Never `MUSIC`.
- **Names:** `<Title> - <Band> - loop <n>.wav` (owner, 2026-12-28), built in one function; long parts are cut before the
  ` - loop <n>` suffix. Loop numbers follow the order in the track, so they can shift; the overwrite question covers that.

Alternatives: the RC-5's per-visit skip (the spec wants no dialog after a restart); stable loop ids in the name (the owner
chose the number shown in the Loops box).

### 2026-12-28: Player: Sections and Loops are full-width groups of two rows, side by side only in wide windows; every pane message lives in the placeholder box   (feature: gui-loop-export-tascam; plan §2.7; spec requirement 12, owner decision 4)
Replaces the side-by-side row of 2026-10-26 and earlier. The owner wants "To Tascam" on the Play / Loop On / Count-In /
Train... row and Loops in two wide rows. Those need about 730 px, and Sections' buttons 465, of the 898 px there are at
1280x800, so Loops goes under Sections. That fits in height only because Sections drops from four rows to two at full width
(name and Start controls on the title row, Click / Count In beside the section buttons). Together they are about 53 px
taller; the placeholder absorbs it (110 to 57 px, minimum 40.5), and Playback does not move.
- **Little height is left (about 16 px):** a new line in the Player pane causes a scrollbar at 1280x800. Messages therefore go
  into the placeholder box (loading, errors, `player.json` notes, the export result) or an existing status slot, never into
  a line of their own. **Superseded for the messages** by gui-tablatures (2026-12-29): they go to the header row.
- **Wide windows** (owner, 2026-12-28): a container query on the control area (its own width, so the folded or shown tree
  counts) at 1760 px puts Sections and Loops side by side, with equal heights and no wrapped row: from a window of 2111 CSS
  px with the tree folded (about 2408 with it shown, computed). Display scaling counts: 2560x1600 at 200 % is 1280x800.
- **Checks:** at 1280x800 `overflow=0`, equal `sections_w`, `loops_w` and `playback_w`, and `loops_beside=0` in the `player
  layout` line; `loops_beside=1` in a window above the threshold.

Alternatives: Loops full width with Sections unchanged (scrolls by about 91 px); a narrower Sections beside Loops (its
buttons do not fit); Playback on one line (about 1250 px needed); smaller buttons (read and used from 1-2 m).

### 2026-12-28: Tascam: a whole track and a loop are two export kinds, `tascam` and `tascam-loop`   (feature: gui-export-tascam; plan §2.2, 2.7)
Amends "The loop export is a kind of the export job" (same day), where `ExportKind::Tascam` meant one loop.
- **Names:** the loop kind becomes `TascamLoop` (`"tascam-loop"`); `Tascam` (`"tascam"`) is the whole track, so that the kind, the
  record key `exports.tascam`, the Library row and the target request agree. `is_tascam()` covers what both share (drive check,
  WAV, created folders). What is special to a loop (mono at full level, the length check) hangs on the plan's `take`, not on the kind.
- **What each view shows:** the result only in the view that started the export. A running Tascam export of either kind shows
  progress and Cancel in both views; the other kinds only disable the Player's button.
- **Audio:** a track on the Tascam is byte-identical to its RC-5 export, count-in and slow switch included. A mono source therefore
  goes through `-ac 2`, 3 dB below the Player's loop export.

Alternatives: a new name for the track kind (needs a mapping to the record and the types everywhere); a flag beside the kind
(silently wrong where it is forgotten).

### 2026-12-28: Names and folders on a FAT drive: `fat_name`, reuse by case at each level, remove only what this job made   (feature: gui-export-tascam; plan §2.3-2.4)
- **Names:** a folder or file name on a device goes through `export_rules::fat_name`: `sanitize_component`, no dots or spaces at the
  ends, `_` after reserved device names, empty for `.` and `..` (the caller has a fallback). Existing names (MP3/OGG, loops,
  Library folder export) keep `sanitize_component`, so no file changes its name.
- **Reuse:** `child_dir(parent, name)` lists the folder: exact name, else a folder equal ignoring case, else a new one. Used at each
  level (`practice`; `backing`, band, album).
- **Clean-up:** a job remembers a folder only when its own `create_dir` succeeded, and removes those with `remove_dir`, deepest
  first, never recursively. A folder that existed or got other content stays.
- **Path:** `MUSIC/backing/<Band>/<Album>/<NN - Title>.wav`; the number only with an album. Two tracks at the same path are left to
  the overwrite question.

### 2026-12-28: `tascam_dir` is the one Tascam drive for both views; the export record keeps the path on the drive   (feature: gui-export-tascam; plan §2.5-2.6)
- **Drive:** the Player and the Export view use the same setting and the same Rust helper (remembered and passes the check: no
  dialog; else the dialog). `export_info` returns the drive in use, checked at that moment. The view reloads it at each visit and
  track, so there is no copy to keep in step.
- **Record:** `exports.tascam = {path, at}` with the path **relative** to the drive (`MUSIC/backing/...`), unlike the absolute MP3/OGG
  paths: a mount point does not identify a drive. An absolute path is read as "no entry". `revision` ignores it and older
  builds keep it. Other tracks' records are not cleared (that is for memories, RC-5 / RC-500).

Alternatives: a quick folder per visit as for the RC-5 (the spec wants no dialog after a restart); the absolute path.

### 2026-12-28: Export view: Tascam beside a shared MP3 / OGG column   (feature: gui-export-tascam; plan §2.8; spec requirement 11)
The second row of the "Export..." group is Tascam | MP3 and OGG, their "Last:" lines under the two buttons. It is about 50 px higher
than before; tighter gaps between the blocks pay for most of it. About 16 px are left at 1280x800 with every line shown and the
count-in text on two lines, so **a sixth destination needs another layout** (a list or tabs). Alternatives: a full-width Tascam
row (scrolls by about 42 px); three narrow columns ("Last:" on five lines); smaller buttons (used from 1-2 m).

### 2026-12-29: Tablature is drawn by alphaTab's low-level renderer in the webview; the CSP stays as it is   (feature: gui-tablatures; plan §2.1-2.3)
`@coderline/alphatab` (MPL-2.0, unmodified, npm), only its `/core` entry, imported on demand (1.63 MB chunk), with the Bravura font (OFL-1.1) bundled by
Vite. No worker, no synthesizer, no sound font, no network. The music font is 36 px (`app.css`, `tab-sheet.ts`): alphaTab
1.10 lays out for that size (the plan's trial had 34 px).
- **Tried in WebKitGTK 2.54 under our CSP:** `AlphaTabApi` needs `<style>` elements and `style` attributes (505 blocked). `rendering.ScoreRenderer` gives SVG text; with its
  `style` attributes applied through the CSSOM there is no violation. Parsing takes up to 64 ms, the layout of a lane up to 64 ms, a screen of rows
  up to 13 ms (18 real files), so the main thread is enough. The audio thread is in Rust and not touched.
- **For the sync feature:** the layout knows the place of every bar and beat before it is drawn (`boundsLookup`), which `tab-sheet.ts` offers as `barBox`. The cursor will be ours,
  driven by the Player's position.
- **Untrusted files:** size limit in Rust, format recognised by the first bytes, SVG elements and attributes checked against a list.
- **alphaTab's logo** at the end of the first row stays visible: its licence header asks for that, and removing or covering it needs the maintainers' permission.

Alternatives: `AlphaTabApi` with `'unsafe-inline'` styles (opens the policy of the whole app); the canvas engine (no style problem, but not testable without pixels).

### 2026-12-29: Whole rows, paged by row; only lanes that have tablature   (feature: gui-tablatures; plan §2.3-2.4)
A row is drawn whole or not at all. The top row is kept by its first bar through resize, zoom and hiding. Drums and other lanes without strings are not offered. The first
lane shown is the first guitar by its MIDI program (24 to 31), because voices are written on six strings too.

### 2026-12-29: The tablature view's choices live in `tablature.json`, the hide state in `settings.json`   (feature: gui-tablatures; plan §2.6)
Not in `player.json`: the Player's session owns that file and rewrites it while playing, a track without audio has no session, and the sync feature will add hundreds of points per
tab. No schema of an existing file changes. Adding a tab from the Player is one backend step (`add_tablature`), not a `save_track`, and is refused while the Library edits the track.
`player_hidden` is one value (`none`, `panels`, `all`).

### 2026-12-29: The Player can hide its panels; one header row carries status and messages   (feature: gui-tablatures; plan §2.7-2.8; covers `gui-player-hide-panels.md`)
Hide panels (Sections, Loops) and Hide all (also the waveform and Playback), for all tracks. The header row has a fixed height per state (59, 59, 45 px): source and title; or loop status and title; or
the full status and title. A message takes the title's place, so the tab never moves. Adding a tab hides the panels when no row fits.

### 2026-12-29: Player keys: one table, matched by character; a control keeps only the keys it uses   (feature: gui-tablatures; plan §2.9; keys confirmed by the owner)
Replaces the rule that any focused control keeps every plain key. Changed on purpose: Backspace on the waveform resets the speed (Delete removes a section), Space in the track
tree plays (Enter opens), a mouse click on a button gives the focus away. Stop is pause plus the existing "To start"; "To start" alone still keeps playing.

### 2026-12-30: A tab is matched with the stems in the app, by signal processing, in a crate of its own   (feature: gui-tablature-sync; plan §2.1-2.4)
Chroma, note onsets and drum onsets of the tab are matched with those of the stems by dynamic time warping, each lane with its own stem; tempo and key are searched; parts missing on either
side are skipped at bar lines. Rust on the laptop's CPU: 2 to 4 s per song for the eight trial songs on the server (laptop not measured).
Against the bar times of the Python trial, 99.3 to 100 % of the bars are within 20 ms in all eight, and 56 of 56 wrong tabs are refused. No bar of a real
song has been measured by hand. Much less exact: a tab with one guitar (the trial had 72 % of its bars within 50 ms of the full tab's). A short tab that
is a semitone off can be refused (generated audio: margin 0.105, limit 0.115).
- **Why not the server** (the owner allows it where heavy inference needs it): there is none. The upload of 55 to 102 MB would take about as long as the matching, the app deletes the stems there after an import, and it would need the
  network. MuScriptor's notes were tried for the red notes: 6 to 34 % of the right notes would be red.
- **Why a crate:** `opt-level = 3` for its tests, and a command-line example that proves it on real songs before any interface exists.
- **Events come from alphaTab's `MidiFileGenerator`** in the webview (repeats and endings played out), as untrusted input with limits. No second parser in Rust.
- **`realfft`** (MIT) is the FFT; no resampler (frames are placed by time).
- **A tab that does not fit is refused** by comparing its score with that of the same tab in eleven other keys: independent of how full the tab is. Plain score limits failed for tracks without stems.

Alternatives: the Player's tempo map (up to 28 beats off by the end of a song); a beat tracker (knows no bars of the tab); a transcription model.

### 2026-12-30: The sync is stored in the tab's entry of `tablature.json`, bound to content   (feature: gui-tablature-sync; plan §2.12)
Start of every played bar in ms, points set by hand, red notes; about 5 to 15 kB. It counts only while the tab's bytes and the audio files it was made from are the same (FNV-1a; the MD5 in the FLAC header). So Update in the Library
under the same name removes it without the Library knowing about it. The file's schema stays 1: older versions keep unknown keys.

### 2026-12-30: The transport also tells what is heard now (`heard_ms`)   (feature: gui-tablature-sync; plan §2.9)
`position_ms` is the end of the last block given to the sound card and stays the position for everything else. `heard_ms` takes off the output's delay, from cpal's time stamps, and handles speed, loop wraps and jumps. Backends without a clock
(tests) give the position. Anything that must agree with the ear uses `heard_ms`.
Time stamps are used after three good callbacks in a row; a delay over 500 ms counts as a wrong one (then `heard_ms` is the position). With the null sink the
cursor was 7 to 25 ms after the sound at 100 and 50 %; a real card's time stamps are unproven. The moving cursor costs about 26 points of one core with
software rendering.

### 2026-12-30: Red is for chords by pitch and for whole bars by time   (feature: gui-tablature-sync; plan §2.6)
Measured on eight songs: whether a note's pitch sounds can be judged (0.68 % of the right chords red, 3.8 % in the worst lane), whether a single note is in time cannot (AUC 0.48 to 0.77), a bar with its neighbours can (0.17 % of the right bars red). Set for few false alarms, so most of what is wrong is not
marked: in altered tabs 21 % of the bars that came out wrong were (measured in the Python trial). A match that is one repeat off sounds right and cannot be seen; that is what points set by hand are for.
A point holds its bar exactly and the bars up to the neighbouring points are matched again, with the same jumps as the whole tab: without jumps, one correct point in a tab
with 8 extra bars took away their "missing" marks and moved 8 to 20 other bars.

### 2026-12-30: Bookmarks are times in `player.json`, their beat is worked out on use; no schema bump   (feature: gui-player-bookmarks; plan §2.1-2.2; owner decision 2)
A bookmark marks a moment of the recording, so it is stored in ms (the time of the beat it was put on). Where it is shown and jumped to is the beat of the present map nearest to
that time; nothing is written back when the map changes, so a BPM that is changed and corrected again brings it back exactly, and the Editor's tempo writes need no code for it. After the end
of a shorter source it is kept but not shown. `bookmarks` is an additive top-level key: builds from before it keep it in `extra`, so the schema stays 7.
Alternatives: ticks (a corrected BPM would move them by seconds against the music); re-snapping like loops (creeps with every small edit).

### 2026-12-30: A bookmark jump is `player_jump`; setting one never reaches the engine   (feature: gui-player-bookmarks; plan §2.3-2.5)
The jump is the call a click on a synced bar makes, so loops, count-in and training need no rules of their own. `player_bookmark` only changes the session's state. A set by key takes the heard time in Rust when the command arrives.
On the shared waveform the triangles are DOM elements in an optional `overlay` snippet, so the canvas's drawing and hit-testing, and the Editor, stay as they are.
