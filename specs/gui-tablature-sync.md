# Tablature that follows the recording

Asked for by the owner on 2026-12-29, trial done the same day, planning asked for on 2026-12-30. Builds on
`gui-tablatures.md` (branch `spec/gui-tablatures`, not merged yet; the owner has still to try it).

## Goal
<!-- One or two sentences: what problem does this solve, and for whom? -->

While a track plays, the tablature shows where the music is, even though the band does not keep
a constant tempo. **Sync tab** works this out from the recording; the player can correct it.

## Context
<!-- Background the team needs: existing system, users, why now. Link related specs. -->

- `overview.md`: "Player audio and tablature view should always stay in sync."
- The Player's tempo map is not good enough: it holds one fixed tempo per section. Measured on
  2026-12-29, "Sea Of Madness" slips by about 28 beats by the end, "2 Minutes To Midnight" by up to
  about 6, "Wasted Years" by about 1 (`stems-tab-transcription.md`).
- A tab makes this easier than transcription: the notes and their order are known, only their times are not.

- **The stems keep the recording's time** (measured 2026-12-29, a 4 s window every 20 s). Stems against the backing track, three
  songs: same length, shift 0 samples. A full mix separated again with `htdemucs_6s`, one song: same length, the sum of the
  stems shifted by 0 samples in all 17 windows. The stems sound slightly different from the mix, but are not displaced.
- The original mix is kept only when the setting is on (off by default), so the stems are what every stem track has.

## How it could work

1. **From the tab:** play it out in order, with repeats and endings, into a list of notes and drum hits with
   the tab's own times.
2. **From the recording:** measure which pitches sound and where notes start, every few hundredths of a
   second, in **every stem** (owner, 2026-12-29). Each lane of the tab is compared with its own stem: guitars
   with `guitar`, bass with `bass`, drums with `drums`, a vocal line with `vocals`, the rest with `other` and `piano`.
   At each moment the stems that sound carry the match: songs may start with the guitar or the bass alone, and drums
   are the best guide once they play. An instrument that is missing from the tab is no evidence against a match.
   Tracks without stems use the full audio.
3. **Match them** with dynamic time warping: the path through both that fits best, stretching or
   squeezing the tab's time as needed. This is a known method for matching a score to a recording.
4. **Keep one point per bar:** "bar 17, first time through, is at 0:42.310". Between points the cursor moves evenly.
   alphaTab uses the same kind of point.

It should run in the app on the laptop, with no server and no GPU (to be confirmed by the trial).

**What can go wrong**
- The tab is of another version: a missing verse, a shorter solo, a live arrangement.
- The tab is in another key, for example written in E for a recording half a step lower.
- Repeated riffs look alike, so the match can be one repeat off.
- Tabs with one guitar and no drums give it less to work with. Then the beat of the drum stem can still place
  the bar lines between the notes that match.

## Trial results (2026-12-29)

Eight of the owner's tabs (full band, `.gp`) against the stems of the same songs. Scripts and click tracks:
`~/edge-ai/tabs/trial/sync` on the server (`sync.py` is the method, `listen/` has a click on every bar line).

| Song | Bars | Drum hits of the tab within 40 ms of a real hit (at a wrong place) |
|---|---|---|
| 2 Minutes To Midnight | 283 | 90 % (62 %) |
| Aces High | 277 | 92 % (64 %) |
| Back In The Village | 330 | 86 % (67 %) |
| Losfer Words | 164 | 83 % (49 %) |
| Wasted Years | 189 | 76 % (50 %) |
| Sea Of Madness | 203 | 73 % (40 %) |
| Stranger In A Strange Land | 145 | 70 % (23 %) |
| Only The Good Die Young | 189 | 73 % (71 %): **says nothing about this song** |

- **Without the drums** the bars land in nearly the same place (median difference 17 to 27 ms), so the notes alone carry it, and the
  drums are then an independent check. Beat This, which had no part in it, puts a beat within 40 ms of 84 to 88 % of the bars (3 songs).
- **Wrong tabs are recognisable:** right tab 0.34 to 0.44, every wrong tab 0.50 or more (8 x 8 songs, lower is better).
- **Fast:** 1 to 2 s per song, plus reading the stems, on the server's CPU. The laptop is not measured.
- **Doubtful places** show up as a sudden change of pace, or as a difference between the two runs: "Only The Good Die Young" bars 158 to
  181 (irregular time signatures; two bars came out 2 and 3 times too long), and the last bars of some songs (free endings).
- **A tab of the solo alone** found its place (146 to 228 s; the owner's loop is 145 to 230 s), but only after trying other tempos: its file says
  120 BPM. The method must try a range of tempos.
- Not tested: a tab of another version, in another key, or with a missing section.
- **By ear** (owner, 2026-12-30): the click tracks in `listen/` (Sea Of Madness, 2 Minutes To Midnight, Wasted Years, Only The Good Die
  Young) "sound right".

## Requirements (proposed)
<!-- Numbered, specific, testable. "The CLI must …", "When X happens, …". -->

1. **Sync tab** is a button on the top row of the tablature view, after the zoom. It shows progress and can be
   cancelled. Playback goes on meanwhile.
2. **Before syncing** the tab has no cursor and is moved by hand. It never pretends to follow. A click on it says to
   press Sync tab (owner's trial, 2026-12-30).
3. **After syncing** a cursor follows the playback position, at every speed, in loops, and after a jump. The notes to
   play now light up in the shown lane, also when the source being played leaves them out (owner, 2026-12-30).
4. **Rows move ahead of the player:** the row being played is at the top, the next ones below it. When it ends,
   the next row moves up.
5. **Click a bar** to move the playback there.
6. **Correct by hand:** the player can say "this bar starts here" at the playback position. Such a point is kept, and the
   bars around it are matched again up to the neighbouring points.
7. **Doubtful parts are shown:** notes that look out of sync are drawn in another colour, red for instance (owner,
   2026-12-30), and the result says how many bars have them. When
   nothing fits, it says so and saves nothing.
8. **Repeats** are followed as they are played.
9. **Saved with the track,** one sync per tab file, for all its lanes. Replacing the file removes its sync.
   Syncing again asks first when there are points corrected by hand.
10. **Accuracy (proposed):** on the trial's songs, 90 % of the bars within 50 ms, judged on bars checked by hand.

## Out of scope
<!-- What NOT to build. This keeps the team from over-engineering. -->

- Changing the Player's tempo map, metronome or loops from the synced tab. It is a natural next step: the tab would
  give real bars and time signatures.
- Changing the tab file itself.

## Open questions
<!-- Things you haven't decided yet. The architect will ask about anything else it finds. -->

None. Answered by the owner on 2026-12-30:

1. No automatic sync when a tab is added: button only, until it has been used on more songs.
2. Tabs with one guitar are synced too, with a note to check them by ear.
