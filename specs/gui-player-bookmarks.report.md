# Report: gui-player-bookmarks

Status: **DONE** (the checks by hand below are left to the owner)

Branch `spec/gui-player-bookmarks`, base `4365102` (it contains `spec/gui-tablature-sync`). Not pushed or merged.

## Acceptance criteria

| Criterion | Test | Result |
|---|---|---|
| `Ctrl`+3 while playing, 3 later: the nearest beat; without a tempo within 50 ms | GUI `player_bookmarks`, `acceptance_player_backend.rs` | PASS (without a tempo 8 to 26 ms early) |
| `Ctrl`+3 elsewhere moves, `Ctrl`+`Shift`+3 removes from waveform, tab and file | GUI `player_bookmarks`, `TablatureBox.test.ts`, `acceptance_player.test.ts` | PASS |
| Same places after a restart | GUI `player_bookmarks` | PASS |
| An old `player.json` opens without a message and without bookmarks | `acceptance_player_backend.rs` | PASS |
| Two close bookmarks can be read and clicked | GUI `player_bookmarks`, `BookmarkMarks.test.ts` | PASS |

Setting, moving and deleting 21 times while playing left no gap in the captured sound. A held key acts once.

## Test runs

On the final code (`6ac8c92`): 1357 frontend and 1811 Rust tests pass, and the whole GUI suite, 92 of 92.

## Tasks

Ten tasks (`specs/gui-player-bookmarks.log.md`): six by Sonnet 5.6, four by the local qwen4 (3, 4, 5, 10), all four right the first time;
its two functions equal references on 100,000 and 200,000 random inputs.

## Verification

- Tester: every criterion passes; 11 tests added.
- Reviewer: nothing major in the bookmarks. In the lit notes of `4365102` (the owner's trial, reviewed here too) one major: a tied note lost its light and
  a small empty square lit up. Fixed; second pass **APPROVED**, with one more rare case (a note held over the bar line while another string
  is struck first). That fix came after the review; its test fails without it.

## Deviations from the plan

- A triangle pushed far to the side keeps straight sides below its number, else the number would lie outside of it.
- While dragging, the readout stands below the triangles instead of over them.
- A dropped triangle stays where it was dropped until the place on the beat is known.
- 2 px between two numbers on the tab, so that 1 and 4 do not read as 14.

## Known limits

- A note held from the row above has no lit number in the new row, unless alphaTab draws it in parentheses.
- A bookmark before the first or after the last bar of the tab has no number there.
- On a French keyboard 6 needs Shift, because `-` zooms the tab.
- In the `?` list at 1024x640 the last key box is cut by a few px; the list scrolls.
- The old zoom of each track is not taken over: set it once, then it holds for all tabs.

## Checks by hand (owner)

1. A track with a tempo: `Ctrl`+1 on a strong beat, go elsewhere, 1: it goes on from that beat, without a pause.
2. A track without a tempo, on a clear hit: 1 starts at the hit. Always early or late by the same amount would be the sound card's delay: tell us.
3. Everything hidden (`H`), synced tab, 200 %: set, move and delete by keys; read the numbers and the header text from where you play.
4. Two bookmarks on neighbouring beats: read and click both.
5. Correct the BPM of a section with bookmarks: they are still at the right places in the music.
6. Close Calliope, start it again: the bookmarks and the zoom are there.
7. A note tied over two beats in a real tab: its number stays lit until it ends.

Then tick the feature in `specs/overview.md`.
