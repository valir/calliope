# Report: gui-export-tascam

Status: **DONE** (the checks on the real DR-05XP are left to the owner)

Branch `spec/gui-export-tascam`, base `b41c241`. Not pushed or merged.

## Acceptance criteria

Tests without a file name are `ac_tascam_track_*` in `src/calliope-gui/tests/acceptance_export.rs`; "GUI" is
`export_tascam_flow` in `tests/gui_export_e2e.rs`. All use temporary folders in place of the Tascam.

| Criterion | Test | Result |
|---|---|---|
| `MUSIC/backing/Band/Album/03 - Song.wav`, audio and count-in of the RC-5 | `file_is_the_rc5_file_at_its_path`, `slow_count_in_is_the_rc5_one`; GUI | PASS |
| No number, no album, no band | `without_number_album_or_band_and_names_valid_on_fat`, `hostile_names_and_numbers` | PASS |
| `/`, `:`, `?`: valid on FAT, nothing outside `MUSIC/backing/` | the same two | PASS |
| Drive chosen in the Player or here: no dialog, also after a restart | `drive_chosen_by_a_loop_is_used_after_a_restart`, `drive_chosen_here_is_used_by_a_loop_after_a_restart` | PASS |
| Remembered drive gone: dialog | the same two | PASS |
| `music` or no `MUSIC`: refused, nothing created | `folder_without_music_in_capitals_is_refused_and_untouched`, `music_as_a_file_and_the_repository_are_refused` | PASS |
| File exists: the question names it, No keeps it | `overwrite_needs_confirmation`, vitest; GUI | PASS |
| Cancelled or failed: no file, no created folder; others stay | `cancel_leaves_...`, `failing_ffmpeg_leaves_...`, `read_only_music_...`, `cancel_while_replacing_keeps_the_old_file`, `drive_removed_before_or_during_the_export` | PASS |
| Second track of the album: same folder, first file unchanged | `second_of_the_album_and_a_clash_of_names` | PASS |
| "Tascam" row and "Last:" line; a loop export changes neither | `is_recorded_and_a_loop_export_leaves_the_record_alone`, vitest; GUI | PASS |
| No tempo: disabled, same reason as the others | `ac_track_without_tempo_is_not_exportable`, `ExportView.test.ts` | PASS |
| 1280x800 no scrollbar; 1024x640 no horizontal scroll | GUI: `overflow=0 hscroll=0` at 1280x800, `hscroll=0` at 1024x640, every line shown | PASS |

## Test runs

- Headless suite with the tester's tests: 928 frontend and 1662 Rust tests pass; fmt, svelte-check, build and clippy clean.
- Whole GUI suite on `9abd1dd`: 88 of 88, three binaries at a time. After it only headless tests were added.

## Tasks

Twelve tasks, one commit each (`specs/gui-export-tascam.log.md`). Nine were done by Sonnet 5.6, three by the local qwen4:

| Task | What qwen4 got | Result |
|---|---|---|
| 2, `fat_name` | rules and a test, not the code | right first time, 45 s; the reviewer found it correct but too long, so it was replaced by the plan's shorter version |
| 3, record entry | exact edits in several files | right first time, 60 s |
| 8, types, Library row, "Last:" | exact edits in several files | right first time, 48 s |

## Review

APPROVED, no blockers or majors, seven minors. Six were fixed in `d48abd7`: the shorter `fat_name`, the "To:" line after an
unplug, very long names and emoji in the "Last:" lines, `/` in the recorded path on every platform, the kind in a log line.
The orchestrator read the fixes; the reviewer did not run again on them. Open:

- **A mounted drive that hangs** would block the Export view: the drive is checked on every load of the track's export info, and all five buttons wait
  for it. Unlikely with USB. The fix is to check the drive in a command of its own, or with a time limit.

## Deviations and things to know

- With a very long folder, the MP3 and OGG "Last:" lines made the pane scroll at 1280x800. The "Last:" lines of Tascam, MP3 and OGG
  now take two lines at most: a long folder, then a long name, is shortened; the tooltip has the whole text.
- Position 0 counts as no number (positions are 1 to 9999).
- An existing folder is found in any case, but "ö" as one character and as "o" plus an accent give two folders that look the same.
- A mono source comes out 3 dB quieter than its loop exported from the Player: the track export is the RC-5's audio.
- Two older flaky tests were fixed, without weakening them: `ac6_url_video_and_directory_are_normalized_first` and the downloads
  read from the server log in `acceptance_server_levels.rs`.

## Follow-ups

- Library: the Tascam, MP3 and OGG rows are cut at the right edge, so the date of a long path is hidden.
- `scripts/test-gui.sh`: run at most three binaries at a time, and unset `I3SOCK` so that tests cannot reach the user's i3.
- `specs/gui-player-hide-panels.md` (draft), before or together with `gui-tablatures`.

## Try it

In `src/calliope-gui`: `npm run build:app`, then install or start the result as usual.

Manual checks on the DR-05XP (details in section 6 of the plan):

- [ ] "to Tascam" on a track with a number: the file lands in `MUSIC/backing/<Band>/<Album>/`.
- [ ] After ejecting, the Tascam lists and plays it, and the names are readable on its screen (also with accents).
- [ ] Two or three more tracks of the album: listed in album order.
- [ ] The count-in sounds as on the RC-5, also with "Slow count-in" and on repeat.
- [ ] "Change..." here, then "To Tascam" in the Player: the new drive, no dialog. With the Tascam unplugged: the dialog opens.
- [ ] The same track again: the question; No changes nothing.
- [ ] At your usual window size: no scrollbar, and MP3 and OGG are easy to find.

Then add the feature to the roadmap in `specs/overview.md` (it is not listed there yet):

    - [x] `gui-export-tascam.md`: export whole tracks to the Tascam from the Export view
