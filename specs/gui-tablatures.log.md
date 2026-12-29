base: e2781f0
architect | plan, approved by the owner 2026-12-30 | architect | done
task 1 | alphaTab, its font and licences, the fixtures | implementer (sonnet) | done (36px, not 34px: alphaTab 1.10 lays out for it)
task 2 | the setting player_hidden | local (qwen4) | done, right first time
task 3 | tabFormat | local (qwen4) | done, right first time; orchestrator: decode 16 bytes only, comment
task 4 | tab-paging | local (qwen4) | done, right first time, equal to the reference on 600,000 random cases; orchestrator: comments
task 6 | tab-sheet and tab-svg | implementer (sonnet) | done; the owner's 18 files open and lay out, every bar inside the width (temporary test, removed)
task 5 | tablature.json and the commands | implementer (sonnet) | done
task 7 | header, messages and the hide states | implementer (sonnet) | done; orchestrator: acceptance_frontend no longer expects the Player placeholder text
task 8 | the tablature box | implementer (sonnet) | done; orchestrator: 4 px above the rows, the stem of the first tempo mark was cut
task 9 | keys | implementer (sonnet) | done; changed tests, to plan 2.9: PlayerView (Space on slider and tree), acceptance_player (Home/End on a button), WaveformView (Backspace); orchestrator: the Train popover closed with the mouse gives the focus away too
task 10 | on the real screen | implementer (sonnet) | done; faults fixed: one row per wheel notch, a row in state B at 1024x640 with the tree; changed tests: PlayerHeader (min-h on tab-area), player_speed (wheel position); orchestrator: test-gui.sh unsets I3SOCK (a run had sent i3 commands to the user's i3)
task 11 | documentation | implementer (sonnet) | done; orchestrator: the "no room" advice fits what is hidden
GUI suite | whole suite after task 11, 3 apps at a time | orchestrator | passed (a first run was spoiled by a cargo test running beside it, which rebuilt the app without its test hooks)
reviewer | base..task 11 | reviewer | APPROVED, 5 minor findings
fix round 1 | the 5 minor findings | implementer (sonnet) | done; choices are written after 50 ms instead of 500 ms
tester | all 12 requirements | tester | PASS; formats .gp3-5, .gpx and MusicXML proven with files we made; 2 low findings, no fix needed
GUI suite | whole suite on the final code | orchestrator | 90 of 90
report | specs/gui-tablatures.report.md | orchestrator | done
