base: 6a8bc6b
architect | plan, approved by the owner 2026-12-30 | architect | done
task 1 | crate, input checks, generated band | implementer (sonnet) | done; a note that rings past the last bar is cut, not refused; two lanes with one number are refused
task 2 | features | implementer (sonnet) | done; equal to the reference within 1e-5; edge cases (silence, odd samples, short audio) have rules of their own
task 4 | events from alphaTab | implementer (sonnet) | done, beside task 2; keys MIDI does not have are left out, notes are cut to the bars; Node 22.18 for the script
task 3 | matching | implementer (sonnet) | done; same key and verdict as the reference in 76 generated cases; all five tempo starts always run
task 5 | go / no-go | implementer (sonnet), run by the orchestrator | GO (2026-12-30): against the reference 99.3 to 100 % of the bars within 20 ms in all 8 songs, key 0, 56 of 56 wrong pairs refused, 8 of 8 right ones accepted with stems and with full audio, solo tab at 146.0 to 228.1 s, 2 to 4 s per song
task 6 | red notes and points | implementer (sonnet) | done; on the trial's 8 songs 0.68 % of 36,200 right chords red (worst lane 3.8 %), 0.17 % of 1,780 bars out of time, bars 158-181 of Only The Good Die Young: none doubtful, 3.0 % red; go/no-go numbers unchanged
task 7 | storage of the sync | implementer (sonnet) | done
task 9 | heard_ms | implementer (sonnet) | done; the sound card's own timestamps unproven here (no sound card)
task 10 | which bar is played | local (qwen4) | done, right first time, 80 s, equal to the reference on 400,000 cases
task 11 | geometry and red in tab-sheet | implementer (sonnet) | done
task 6b | points keep the marks of missing bars | implementer (sonnet) | done; jumps allowed beside a point, plan 2.8 changed; on the trial's 8 songs with 8 bars written twice the marks stay and no other bar moves (before: 8 to 20 bars off), unchanged tabs not harmed. Known: bars 158-168 of Only The Good Die Young have two nearly equal matches 0.7 s apart
task 8 | the job and the commands | implementer (sonnet), bar numbers in point messages by the orchestrator | done; a short tab a semitone off can be refused (margin 0.105, limit 0.115)
task 12 | sync state, button, panel | implementer (sonnet) | done; layout not seen on a real screen yet (task 14)
task 13 | cursor, rows, clicks, keys | implementer (sonnet) | done; a flaky test of the stems server fixed beside it
task 14 | on the real screen | implementer (sonnet) | done, gui_player_e2e 21 of 21; cursor 7 to 25 ms after the sound at 100 and 50 %, sync while playing without a gap, exit while syncing 0.1 s; fixed: the top row wrapped at 1280x800, Space after the Sync panel; Shift + click also places a bar without a time; the moving cursor costs 26 points of one core with software rendering
task 15 | documentation | implementer (sonnet) | done; the panel's hint corrected (there are no nudge buttons, it is the wheel over the time)
GUI suite | all tasks | orchestrator | 91 of 91 (before the hint's text was changed); headless suite: 1231 UI, 1782 Rust tests
tester | round 1 | tester | requirements 1 to 9 PASS, 10 only by hand; 2 low defects; 6 tests added
reviewer | round 1 | reviewer | CHANGES REQUIRED: 1 major (points lost after a change of the recording), 3 minor, 2 nits
fix round 1 | points kept or counted after a change of the recording, Shift + click and red notes of a missing pass, 10 ms steps with Shift + wheel, a message that stayed, D without a cursor | implementer (sonnet) | done; `stretch::tests::tone_keeps_pitch` (not of this feature) failed once in the full run, 443.5 Hz with a limit of 443, and passed 40 times alone and in the repeated run
reviewer | round 2 | reviewer | APPROVED, 4 minor findings: a missing test and two documents done; 10 ms steps do not show in the time box (tenths), left to the owner
GUI suite | on 569b8db | orchestrator | 91 of 91; after it only a unit test and documents changed
tester | round 2 | tester | 4 of 5 fixes PASS; 1 major regression of fix round 1: beside a missing repeat, Shift + click set the point on the wrong pass; 1 test added
fix round 2 | within half a bar of its start the pass with a time is taken | orchestrator | done, with the tester's cases, which fail without the fix
report | specs/gui-tablature-sync.report.md | orchestrator | done; player_tab_sync passes on 4f59051
owner's trial | notes to play light up, a click before the sync says what to do, one zoom for all tabs, file dropdown as wide as the name | orchestrator | done; 1262 UI, 1794 Rust, GUI suite 91 of 91; not seen by the reviewer
