# Report: gui-loop-export-tascam

Status: **DONE** (the checks on the real DR-05XP are left to the owner)

Branch `spec/gui-loop-export-tascam`, base `e5a0f28`. Not pushed or merged.

## Acceptance criteria

`ac_tascam_*` tests are in `src/calliope-gui/tests/acceptance_export.rs`; "GUI" is `loop_export_tascam` in
`tests/gui_player_e2e.rs`, with temporary folders in place of the Tascam.

| Criterion | Test | Result |
|---|---|---|
| No loop or no end: disabled | `ControlBar.test.ts`, `player_tests::loop_take_is_the_current_loop_of_the_selected_source` | PASS |
| Bars 17 to 25, Count-In off: one float stereo 44.1 kHz WAV, exact length and audio | `ac_tascam_loop_without_count_in_is_exactly_the_sources_audio`, `ac_tascam_export_is_what_the_player_plays`; GUI | PASS |
| Count-In on: the Player's count-in, then the same audio | `ac_tascam_count_in_is_the_players_and_the_audio_after_it_is_unchanged`, `ac_tascam_export_is_what_the_player_plays`; GUI | PASS |
| 70 % speed or Training: same file | `ac_tascam_speed_and_training_do_not_change_the_file` | PASS |
| `music` or no `MUSIC`: refused, nothing created | `ac_tascam_folder_without_music_in_capitals_is_refused_and_untouched` | PASS |
| Next export, also after a restart: no dialog | `ac_tascam_two_loops_give_two_files_without_another_dialog`, `loop_prepare_asks_once_and_remembers_the_drive`; GUI | PASS |
| Remembered folder gone: dialog | the same; GUI | PASS |
| File exists: the question names it, No keeps it byte-identical | `ac_tascam_overwrite_needs_confirmation`, vitest; GUI | PASS |
| Two loops: two files with the title | `ac_tascam_two_loops_give_two_files_without_another_dialog` | PASS |
| `/`, `:`, `?` in the title: valid FAT name | `ac_tascam_title_with_forbidden_characters_gives_a_fat_name`, `ac_tascam_names_are_valid_on_fat` | PASS |
| Cancelled: no file, no new folder | `ac_tascam_cancel_leaves_the_drive_as_it_was`; GUI | PASS |
| 1280x800 no scrollbar; 1024x640 no horizontal scroll | GUI: `overflow=0 hscroll=0` at 1280x800, `hscroll=0` at 1024x640, with a result shown | PASS |

The tester also checked loops that end at or just before the end of the track (48 kHz, 22.05 kHz, MP3), the export
against what the Player plays (stereo and mono FLAC, MP3), read-only drives, and `MUSIC` or `practice` being a file.
RC-5, RC-500, MP3 and OGG exports are unchanged.

## Test runs

- Headless suite with the tester's tests: 915 frontend and 1635 Rust tests pass; fmt, svelte-check, build and clippy clean.
- Whole GUI suite on `029b442`: 87 of 87, three binaries at a time. An earlier run on `4fff91d`, with all nine binaries at
  once (what `npm run test:gui` does), failed 10 of 87: nine timeouts, most likely from the load, and a race in the test
  `loops`, now fixed. After `029b442` only headless tests were added.

## Tasks

Twelve tasks, one commit each (`specs/gui-loop-export-tascam.log.md`). Eleven were done by Sonnet 5.6; task 6 (registering
two commands, six lines) by the local qwen4, exactly and without corrections. That is too small to judge it on.

## Review

APPROVED, no blockers or majors. All four minor findings were fixed in `029b442`, each with a test that failed before:
- a mono FLAC was exported 3 dB quieter than the Player plays it;
- a refused edit of a loop box still exported the old loop;
- a double click on a very short loop could open the overwrite question;
- a file up to 100 ms short was accepted for any loop; now only when the loop ends with the track.

The orchestrator read the fixes; the reviewer did not run again on them.

## Deviations and things to know

- To Tascam is on the playback row and Sections and Loops have two rows each (the first plan had a fourth Loops row).
  They sit side by side from a window of 2111 CSS px with the track tree folded (about 2408 with it shown, computed).
- With Count-In on, a loop that starts between two beats starts at the next beat in the file, as in the Player's first pass.
- At 1280x800 the tablature box is only about 57 px high; at 1024x640 with the tree shown the loop slider is about 20 px wide.

## Follow-ups

- `specs/gui-player-hide-panels.md` (draft): hide the panels, before or together with `gui-tablatures`.
- `scripts/test-gui.sh`: run at most three binaries at a time, and unset `I3SOCK` so that tests cannot reach the user's i3.
- The unused constant `SPEED_PLUS` fails clippy with `--features e2e-hooks` (older than this feature).

## Try it

In `src/calliope-gui`: `npm run build:app`, then install or start the result as usual.

Manual checks on the DR-05XP (details in section 6 of the plan):

- [ ] First export with Count-In off: choose the drive, the file lands in `MUSIC/practice`.
- [ ] After ejecting, the Tascam lists and plays it, and the name is readable on its screen (also with accents).
- [ ] On repeat, the loop comes round in time, without a gap.
- [ ] With Count-In on, the count is heard at every repeat.
- [ ] A second export, also after a restart: no dialog. With the Tascam unplugged: the dialog opens.
- [ ] The same loop again: the question; No changes nothing.
- [ ] At your usual window size: no scrollbar, and every control is easy to find.

Then add the feature to the roadmap in `specs/overview.md` (it is not listed there yet) and tick it:

    - [x] `gui-loop-export-tascam.md`: export a loop to the Tascam for practice
    - [ ] `gui-player-hide-panels.md`: hide the Player's panels to make room for the tablature
