# Plan: Tablature that follows the recording

Spec: `specs/gui-tablature-sync.md`. Base: `b49136f` on branch `spec/gui-tablature-sync`, which starts from the finished, unmerged
`spec/gui-tablatures`.

Paths without a folder are in `src/calliope-gui/src/`; frontend paths start with `ui/`. `npm` and `npx` run in `src/calliope-gui/`. 1 rem = 18 px.

## 1. Summary

**Sync tab** compares the notes of the tab with the track's stems and finds the time of every bar, in Rust, on the laptop's CPU. The tab then
follows the music with a cursor, the row being played on top. Notes that do not fit the recording are red. A click on a bar plays from there,
and the player can say "this bar starts here"; the bars around it are then matched again.

## 2. Design

### 2.1 What was tried (2026-12-30)

Python on the server (8 cores, one song on one core), the eight songs of the trial, tab events made by alphaTab. "Trial" is the bar times of
2026-12-29, which the owner found right by ear for four of the songs.

| Question | Result |
|---|---|
| The method below against the trial | 99.3 to 100 % of the bars within 20 ms, every song |
| 4, 8 or 16 bars cut from the tab, or written twice (18 cases per song, 7 songs) | 96.8 to 99.5 % of the bars within 50 ms of the result for the whole tab; the cut noticed in 55 of 63 cases |
| The first or the last 16 bars missing in the tab | 98.7 % and 100 % |
| File tempo 0.5, 0.67, 1.5 and 2 times the real one (5 songs) | Found in 20 of 20 cases, also for the tab of the solo alone (146 to 226 s) |
| Tab in another key | Among 12 keys the right one won in all 32 cases on real songs (tab and recording in the same key), and for generated audio a semitone lower in 6 of 6. No real recording in another key was there to try |
| Right tab or wrong tab | Separated by a margin (2.5), 32 right against 96 wrong pairs, no error |
| No drums in the tab | 88 % within 50 ms, 96 % within 100 ms; worst song 73 % within 50 ms |
| **One guitar only** | **59 %** within 50 ms, 80 % within 100 ms; with the step "drum stem" (2.4) 72 % and 81 % |
| Full tab, track without stems | 92 % within 50 ms, 96 % within 100 ms; worst song 66 % within 50 ms |
| Generated band, tempo swinging by about 10 % | 92 to 100 % within 20 ms, all within 50 ms, median 3 to 9 ms early |
| Is a single note's **pitch** in the recording? | Yes, can be judged (2.6) |
| Is a single note's **time** right? | **No**: right and shifted notes look nearly the same (AUC 0.48 to 0.77). Judged per bar instead |

### 2.2 Where it runs: in the app

No model is needed: it is signal processing and dynamic time warping. Measured on the server for songs of 4.5 to 6 minutes; **the laptop is not measured**.

| | In the app | On the server |
|---|---|---|
| Reading the stems | 1.4 to 1.6 s (Rust, one thread) | the same, to send them |
| Upload of 55 to 102 MB | none | assumed speeds: 5 to 8 s at 100 Mbit/s, 2 to 4 s at 200, 15 to 27 s at 30 |
| Matching | about 3 to 6 s (0.13 to 0.23 s per coarse run in Python with Numba, up to 25 runs; spectra not measured in Rust, expected under 1 s) | the same, no GPU use |
| 10-minute song (computed) | about 20 s on one core, less with two threads; twice that on a laptop half as fast | plus the upload |
| Memory | about 200 MB while it runs, 60 MB kept for corrections | nothing on the laptop |
| Without network | works | does not |

- **The server no longer has the stems:** the app deletes its job as soon as the track is saved (`import_job.rs`); what is left goes after 24 hours.
- **A model would not help the red notes.** MuScriptor's notes from the transcription trial, six lanes of two songs: 6 to 34 % of the *right* notes would be red.
  At equal false alarms it catches 96 to 98 % of replaced notes, the method here 90 to 96 %. So the server is not used, and no later step is planned for it.

### 2.3 Components

```
webview: tab-events.ts  -- events (JSON, 50 to 300 kB) -->  tab_sync_ipc.rs -> tab_sync_job.rs (thread) -> calliope-tabsync
         tab-sync.svelte.ts <-- progress (Channel), SyncView --            \-> tablature_state.rs (tablature.json)
         tab-follow.ts (pure) + TabRows.svelte (cursor, clicks, red)   <-- heard_ms -- player.rs
```

- **New crate `src/calliope-tabsync/`** (no Tauri, no file access): the matching. A crate of its own because Cargo sets optimisation per package:
  with `opt-level = 3` in the dev profile its tests take seconds instead of minutes, and it can be proven with a small program before any interface exists.
- **FFT:** `realfft` `3.5` (MIT) over `rustfft` `6.4` (MIT OR Apache-2.0). Neither is in the workspace yet. `ebur128` and `signalsmith-stretch` offer no usable FFT.
- **No resampler:** two samples are averaged into one when the rate is 32 kHz or more; frame k is centred on sample `round(k * rate / 50)`, so every rate works.
- **Reading audio** stays in the app: `stem_audio::StemReader` for FLAC, `player_source::decode` (ffmpeg) for the rest.
- **Events from alphaTab.** `midi.MidiFileGenerator` (exported by `/core`, needs no synthesizer) plays the tab out with repeats and endings. For all eight tabs its
  notes and bars are identical to the trial's; it takes 0 to 29 ms for the owner's 18 files. Rejected: a Rust reader for Guitar Pro (a second
  parser for five formats, which could disagree with what is drawn).

**Input, untrusted** (`TabEvents`, serde, 960 ticks per quarter):

```rust
pub struct TabEvents { pub bars: Vec<[u32; 3]>,    // start, end, index of the drawn bar; in played order
                       pub tempo: Vec<(u32, f64)>, // tick, BPM
                       pub lanes: Vec<Lane>,       // { index: u32, program: u8, drums: bool }
                       pub notes: Vec<[u32; 4]> }  // tick, length, MIDI key, lane index
pub fn check(e: &TabEvents) -> Result<(), String>  // the only way to a `Tab`, which all other functions take
```

Refused with a text: no bars or more than 5,000; more than 100,000 notes, 10,000 tempo changes or 64 lanes; bars that do not follow each other without gaps or have no length; tempo
outside 10 to 1000 or not finite; key or program over 127; an unknown lane; a note outside the bars; a duration over 30 minutes at the file's tempo.
Audio over 20 minutes is refused. In the webview the event handler throws after 5,000 bars or 100,000 notes, so a file with absurd
repeats cannot run for ever.

### 2.4 The matching

Everything at 50 frames per second ("fine") or the mean/maximum of 10 of them ("coarse", 5 per second). Percentiles as numpy (linear).

**Groups.** Lane to group: `drums`; `bass` (MIDI program 32 to 39); `guitar` (24 to 31); `rest`. Group to stem: `guitar`, `bass`, `drums` each their own; `rest` = `vocals` + `other` + `piano`
added up (as in the trial). Weights: guitar 1, bass 0.8, rest 0.5. A group counts only when the tab has at least 8 notes in it **and** the stem exists and is not silent (95th
percentile of the energy above 0). No common pitched group: "Nothing in this tab can be compared with the recording." Without stems every group is compared with the
full audio (`audio`, else `original`).

**Audio features** per pitched group, Hann window, centred frames, zeros outside; pitch class = `round(12 log2(f/440) + 69) mod 12`; range 60 to 1000 Hz for bass, else 75 to 2500 Hz:
1. *Chroma* (window 4096): energy per pitch class `C`; feature = `sqrt(C)` with length 1. `e` = sum of `C`; *active* when `e > 0.001 * P95(e)`.
2. *Onsets* (window 2048): energy per pitch class `E`; `D = ln(1 + 1000 E / P95(e))`; rise `O = max(D[t] - D[t-1], 0)`; values below `P70(O)` become 0; divide by `P95` of
   the largest value per frame; then *decay*: `out[t] = max over i = 0..5 of O[t-i] * exp(-i/2.5)`; limit to 0..1.
3. *Drums* (window 1024), bands 30-120, 150-3000, 5000-11000 Hz: `v = ln(1 + 100 |Z| / P99(|Z| in the band))`; sum over the bins of `max(v[t] - v[t-1], 0)`; divide by its `P97`; limit to 1; below 0.25 becomes 0.

**Tab features** on the tab's own time (file tempo times a factor):
1. *Chroma:* a note adds `exp(-t/1.5 s)` to its pitch class from its start to its end (at least one frame), and 0.2 of that a fifth higher; length 1. *Active* when the sum is over 0.05.
2. *Onsets:* 1 at each start, same decay. *Drums:* 1 in band 0 (keys 35, 36), band 1 (37-41, 43, 45, 47, 48, 50) or band 2 (others), same decay.

**Coarse frames:** chroma = mean of (chroma x active), length 1 again; active = mean; onsets and drums = maximum.

**Cost** of tab frame i against audio frame j, `s / max(t, 1e-6)`, summed over the groups with weight w:

| | adds to s | adds to t |
|---|---|---|
| both active (> 0.3) | w (1 - dot product of the chromas) | w |
| only the tab | 0.9 w | w |
| only the audio (the instrument is not in the tab) | 0.35 w | 0.5 w |
| neither | 0.05 w | 0.5 w |
| onsets, if the tab's sum p > 0.1 | wo w sum(abs(x - y) x) / p, x = tab | wo w |
| drums, if p = sum max(x, y) > 0.2 | wd sum abs(x - y) / p | wd |

Coarse: wo = wd = 0.5. Fine: wo = wd = 2. wd = 0 without drums on either side.

**Coarse pass** over all of tab x audio. `pen` 0.15, `e` 0.3 (per frame left out), `J` 6 (per jump). `isb[i]`: a bar starts in row i.

```
for each row i:
  if i > 0 and isb[i]: for each j: T[j] = min(T[j], D[i-1][j] - e (i-1)), remembering the row          # a bar ended there
  R = inf                                                                                             # best end of the bar above
  for each j:
    c = cost(i, j)
    b = min of:  e (i + j)                          if i = 0 or isb[i]        START
                 D[i-1][j-1]                                                  DIAGONAL
                 D[i-1][j] + pen                                              TAB ONLY
                 D[i][j-1] + pen, and c counts half                           AUDIO ONLY
                 T[j-1] + e (i-1) + J               if isb[i], not from i-1   SKIP TAB: bars that are not in the recording
                 R + e j + J                        if isb[i]                 SKIP AUDIO: a part that is not in the tab
    if i > 0 and isb[i]: R = min(R, D[i-1][j] - e (j+1)), remembering j       # after b
    D[i][j] = b + c
end: the smallest D[i][j] + e (rows left + frames left) over rows i that end a bar
```

Equal costs: the first in this list wins. Results: `v` = end cost / tab rows; `q` = (end cost - all e and J parts) / matched rows; `coverage` = matched rows / rows.
Only step codes (1 byte) and, in rows that start a bar, the origin (4 bytes) are kept: 9 MB + about 10 MB for 10 minutes. Runs that only need a score keep two rows.

**Tempo.** Factors 1, 1.3, 0.77; also 1.7 and 0.6 when the best q is over 0.42. After each run the pace is the median of (audio length / tab length) per bar; when it is off by more than
3 %, divide the factor by it (limits 0.4 to 2.5) and run again, twice at most. Runs with coverage under 0.5 do not count. The first one is kept unless another one's q is lower by 0.02.

**Key.** With that tempo, scores for -6 to +5 semitones. The lowest **v** wins (not q: a path that leaves out most of the tab can have a very low q). `margin` = median v of the other
eleven - v of the winner. The path is then taken for the winning key. `key` in results and storage = semitones the tab is written above the recording.

**Fine pass** at 50 per second, for each piece between two jumps, in a band of 1 s on both sides of the coarse path (made monotonic, at least 2 frames wide). Steps DIAGONAL, TAB ONLY,
AUDIO ONLY; `pen` 0.25; free ends at 0.3 per audio frame, not beyond the neighbouring piece.

**Bar times.** For each bar line: a straight line through the fine path within two beats before and after, least squares, then three times with weights `1 / max(abs(residual), 0.02 s)`; its value at the bar line.
Fewer than 5 points: linear interpolation. Bars in a tab skip have no time (`null`).
- **Long bars:** a bar that lasts 3.5 times its normal length or more (tab length x median pace) keeps its start and gets its normal length; the rest is a *hole*, a part of
  the recording that is not in the tab. In tabs with bars cut out, bars came out up to 17 times too long. The longest one in an unaltered tab is bar 167 of "Only The Good Die Young" (3.25, passed by ear), so the
  limit cannot be lower; shorter extra parts of the recording are not noticed.
- **Drum stem,** only when the tab has no drums, fewer than two pitched groups match and the track has a `drums` stem: for each bar, the strength of the stem's drum onsets on the eighths of the five bars
  around it (off-beats count half) is added up for shifts of -120 to +120 ms. The bar moves to the best shift (parabola through three points) when that is over 1.25 times the value at 0.

### 2.5 Does the tab fit at all?

| | margin at least | q at most | measured: right tabs | wrong tabs |
|---|---|---|---|---|
| Stems | 0.115 | 0.45 | margin 0.132 to 0.216, q 0.342 to 0.409 | margin up to 0.096, q from 0.442 |
| Full audio | 0.075 | 0.49 | margin 0.082 to 0.132, q 0.401 to 0.484 | margin up to 0.073, q from 0.457 |

Both must hold, and coverage must be at least 0.5; else nothing is saved: "This tab does not fit the recording. Nothing was saved." The limits for full audio are
close together: a right tab may be refused there. Another version of the song that shares most of its bars is accepted, and what differs is red or missing.

### 2.6 Red notes

The owner asked for notes that look out of sync to be red. Two things can be judged, with different units:

| Rule | What becomes red | Right notes made red | Wrong ones caught |
|---|---|---|---|
| **Not heard:** the pitch does not sound at that time in the lane's stem | the chord, in its lane | 0.67 % of the chords; guitars 0 to 1.4 %, bass up to 3.9 % | 37 % of the chords in stretches of four altered ones |
| **Out of time:** the bar fits better when moved by 60 ms or more | all notes of the bar, all lanes | 0.5 % of the bars (9 of 1,780, eight of them in the last three bars of a song) | all bars of a song shifted: 82 % of them at 80 ms, 87 to 92 % at 200 ms |
| **Hole or missing:** a long bar (2.4), or a bar without a time | all notes of the bar, all lanes | none in the eight songs | see 2.4 |

- **Bars 158 to 181 of "Only The Good Die Young"** passed by ear, and the rules agree: no bar out of time, no hole. 16 of 529 chords are "not heard", 14 of them in the bass.
- **Not caught:** a riff matched one repeat too early or late. It sounds the same, so nothing in the recording tells them apart; that is what a point set by hand is for.
  In the altered tabs 1 % of the bars were wrong after matching (314 of 31,596, more than 150 ms), and **only 21 % of those were marked** (48 as a hole, 20 as out of time). A single wrong note among right ones is usually missed too.
  So red means "look here"; no red does not mean "right".
- **One red for both.** The title of the bar says which: "Not heard in the recording" or "May be out of time". Two colours would ask the player to learn a code.

**Not heard, exactly.** Per frame and semitone 24 to 107: `L = log10(1e-4 + band energy / (P95(frame energy) / 200))`, window 4096. For a note at time t (frame `round(50 t)`), over the frames 1 to 7 after it:
`near` = largest L at the note, `side` = largest L a semitone above or below. Evidence = sum of (near - side) at 0, 12, 19 and 24 semitones above the note, weights 1, 0.8, 0.6, 0.4, divided by 2.8.
What is normal for the lane: `m` = median evidence of its notes; `n` = median evidence of the same notes moved by -6, -4, -3, -2, -1, 1, 2, 3, 4, 6 semitones (note k takes entry k mod 10). A chord (same lane, same tick)
has the mean of `(evidence - n) / (m - n)`; then the median with the chord before and after it, so that one masked chord in a fast run stays white. Red below 0.
- Judged only for guitar and bass lanes with at least 100 notes and `m - n >= 0.5` (measured 0.71 to 1.42). Voices and keyboards share stems and are not judged this way.
- Without stems the full audio is used: 0.52 % of right chords red, 33 % of altered ones caught.
- Two guitars share a stem: a wrong note that the other guitar plays is not found. Dead notes (`x`) have no pitch and are never red by this rule.

**Out of time, exactly.** The fine cost along the bar times, moved by -25 to +25 frames, averaged over the bar and its two neighbours. Out of time when the best move is 3 frames or more and better by 0.02 than the best within 2 frames
(0.04 when fewer than two pitched groups match and there are no drums).

**How it is drawn.** alphaTab's model has a style per note (`NoteStyle`, `NoteSubElement.GuitarTabFretNumber`), used when a row is painted, not when it is laid out. Tried: setting it after the layout and calling `renderResult(id)`
again gives the row in 0.5 ms with the number in the new colour. The note's own style is kept and put back. Rejected: colouring the SVG through alphaTab's group names (`_mh34`), which it does not export.
- Red: `#ff5c5c` in the dark theme (contrast 6.5), `#dc2626` in the light one (4.8). Bar numbers stay amber, the cursor is blue.
- A bar with several passes shows the colours of the pass being played, else of the one a click would go to.

### 2.7 The 50 ms requirement: what can be proven

- **Provable:** the Rust version finds the same bars as the trial (go / no-go, task 5); on generated audio with known times all bars are within 50 ms.
- **Not provable:** "90 % within 50 ms" on real songs. No bar has been measured by hand. The owner's "sound right" for four songs is a judgement by ear: a click 50 ms late is noticeable, 20 ms is not. The separate checks of
  the trial (drum hits, Beat This) agree, but count within 40 ms of *some* beat.
- **To measure it:** the owner sets 10 to 20 points in one song, paused and with the mouse wheel over the time, with Shift for 0.01 s (manual check 5). The log prints how far each one was from the matched bar.
- **Not met:** tabs with one guitar (72 % agree with the trial) and some tracks without stems. For these the result line adds "Few instruments to compare: check it by ear."

### 2.8 Points set by hand

- A point is (bar in played order, ms). It is exact: the bar starts there.
- **Matching again** covers the bars between the points before and after it, or up to the ends of the tab: coarse pass on that piece with jumps, as for the whole tab, held ends cost 20 per frame, then fine pass, bar times and the red rules. Measured: 0.1 to 0.25 s per point.
  (Changed on 2026-12-30, after task 6: without jumps, one correct point in a tab with 8 extra bars took away their "missing" marks and moved 8 to 20 other bars. With jumps, on the trial's 8 songs, the marks stay and
  no other bar moves; the unchanged tabs are not harmed.)
  The features stay in memory for the last synced tab (one entry); after a restart they are made again (a few seconds, with progress).
- A point must lie after the point before it and before the next one, with at least a quarter of the normal length of the bars between them: "Bar 17 cannot start here: bar 12 is set to 0:42.3."
- **What it brings** (measured without jumps): in tabs with one guitar, three points in the worst places lowered the bars over 100 ms off by 2 to 5 points of percentage in six of eight songs and raised them by 1 to 2 in two. So a point
  repairs its neighbourhood; it does not improve the whole song.

### 2.9 Playback

**Where the sound is.** Today `position_ms` is the end of the last block given to the sound card, so it is ahead of what is heard, and events come every 100 ms.
- `PlayerTransport` gets **`heard_ms: f64`**. `position_ms` and everything that uses it stay as they are.
- The cpal callback has the time at which its block will be heard. `audio_out.rs` stores, per callback, its time and `ahead` = (playback time - callback time) + block length. `OutputHandle::clock()` returns them;
  `None` for the null and manual backends, where `heard_ms` = position.
- `heard = position - (ahead - time since the callback) * speed`, limited to `ahead <= 500 ms`. In a loop, a value before the loop's start is moved to the loop's end. After a jump it never lies before the target. Paused or counting in: the position.
- The webview moves the cursor in `requestAnimationFrame`: `heard_ms + time since the event x speed`, at most 300 ms beyond the last event. Steps back under 60 ms are not shown (no trembling); larger ones are jumps.
- **Speed, loops, training, jumps** need nothing else: all of them are already in the position and in `speed_pct`. **Count-in:** the cursor waits at the start position.

**Cursor.** A blue line (`#38bdf8` dark, `#0284c7` light) over the height of the staff, and a light tint on the bar. Within a bar it moves evenly in time from beat to beat (`boundsLookup` gives the place of each beat).
In a hole it waits at the end of the bar. Before the first and after the last bar there is no cursor.
**alphaTab's logo** (end of the first row) must stay visible and complete: cursor, tint and markers lie *under* the drawing, which is transparent, and rows stay whole. Clicks are handled on the
row itself; no element is laid over it. The logo leaves only with its row, as before.

**Rows.** The row being played is on top; when the music enters another row, that one goes to the top. This also holds at the end of the tab, where empty room below is accepted.
- **Wheel, Page Up / Down while it plays:** the tab stops following, and the button shows "Follow". `F`, that button, a click on a bar, or the next Play follows again. Paused, one can always look around.
- **Zoom, resize, hiding, another lane:** the row of the cursor goes to the top; when not following, the first bar is kept as today.

**Click a bar:** `player_jump(ms, beat = false)` to its start. With repeats: **the pass nearest in time** to the present position. A bar that is not in the recording does nothing and says so in its title. Not synced: clicks do nothing.

**Say "this bar starts here":**
- **`D`**: the bar line nearest to the cursor starts at the heard position. Without a cursor (before the first bar, after the end, no place) it does nothing.
- **Shift + click** on a bar: that bar (nearest pass) starts at the heard position. For when the cursor is in the wrong bar, or there is none. The pointer's title explains it.
- **`U`**: undoes the last point, back to the state the tab had when it was opened. The Sync panel lists all points, each with a remove button.
- A small blue triangle under the bar line marks a point.
- No snapping to the nearest beat: pressing along with the music is easily 30 to 50 ms off, so the panel advises: "For an exact point, pause and turn the mouse wheel over the time, with Shift for 0.01 s." (0.1 s a notch without Shift).

Free keys used: `D`, `U`, `F` (left: a g i j k o q r v w x y z). They follow the rule of `player-keys.ts`: a control keeps its own keys.

### 2.10 The screen

```
Wide (from 50 rem), after a sync                                              red numbers = r
+------------------------------------------------------------------------------------------------+
|[song.gp v][+ Add tablature][Rhythm guitar v][-] 100 % [+] [Sync v]     [Show panels][Hide all] |
| 17                       18                        19                             alphaTab logo|
| ---5--7--5---------------|-----r8--r8--r10---------|----|---------------|                      |
| -----------7-------------|-------------------------|----|---------------|   | = cursor (blue)   |
|                          ^ point set by hand                                                    |
| 20 ...                                                                                          |
+------------------------------------------------------------------------------------------------+
The button: [Sync tab]   running: [Cancel 45 %]   synced: [Sync v]   not following: [Follow]
Panel of [Sync v]:
  Synced: 203 bars. In this lane 4 have red notes.
  The tab is written 1 semitone higher than the recording.
  Set by hand:  bar 17  0:42.310  [x]     bar 96 (2nd time)  2:51.020  [x]
  D: the bar at the cursor starts here. Shift + click: that bar.   U: undo
  [Follow the music  on]                                         [Sync again]
```

- **Before a sync** there is no cursor, only the button (amber outline). The result also appears once in the header row (`player-messages`), errors too. Neither moves the tab.
- **Room.** From 50 rem the button has its text. Below, an icon button (49.5 px) and the two dropdowns shrink from 7 to 6 rem at least: at 632 px (1280x800 with the tree) the row needs 615 px. Under
  26 rem (1024x640 with the tree, 376 px) the row wraps as today and the button is in the second row (322 px). So no state loses a row of the tab: A 0; B 2, 2, 1, 1; C 4, 4, 3, 2 (table of the last report). Progress uses a fixed width (only "45 %" on the icon button, whose title is "Cancel").
- **Sync again** with points set by hand asks: "Keep the 2 points", "Remove them", "Cancel".
- **Disabled:** no audio, tab cannot be shown, the Library edits the track, or another sync is running (each with its title).

### 2.11 The job

One at a time, a std thread as for the other jobs, progress over a `Channel`. Two worker threads read stems. Never holds the repository lock while computing.
- **Phases:** reading 0 to 45 %, matching 45 to 95 %, checking 95 to 100 %. **Cancel** is looked at per block read, per STFT of 1,000 frames, per 64 rows of a pass: under 0.2 s.
- **Another track, tab or view:** the job goes on and saves to its own track; its message shows only when that tab is on the screen. **Exit:** cancelled, waits at most `SHUTDOWN_WAIT`.
- **Before saving,** under the lock: the track exists, the tab has the same content, the audio files have the same identity. Else nothing is saved: "The track was changed meanwhile. Sync again."
- **Playback** is not touched: the sound has its own thread and the job reads files itself.

### 2.12 Storage

In `tablature.json`, in the tab's entry (its schema stays 1: older versions keep unknown keys):

```json
"tabs": {"song.gp": {"lane": 2, "sync": {
  "version": 1, "method": 1,
  "tab": {"size": 57344, "fnv": "af63dc4c8601ec8c"},
  "audio": [{"file": "stems/guitar.flac", "id": "<STREAMINFO MD5>", "frames": 15034123}],
  "bars": [360, 1645, null], "end": 363800, "holes": {"41": 71200},
  "points": {"17": 42310},
  "key": 1, "tempo": 1.0, "margin": 0.197, "q": 0.388, "weak": false,
  "doubtful": {"41": "hole", "2": "missing", "88": "time"}, "unheard": [[2, 46080]]}}}
```

- Bars in played order, whole ms. `unheard` = lane, tick. About 5 to 15 kB.
- **Bound to content:** when the tab's bytes differ, the sync does not count and goes at the next write. That covers Update in the Library under the same name; the same bytes keep it. Renamed or removed files lose their entry (`retain_listed`).
- **Bound to the audio:** `id` is the MD5 in the FLAC header; without one, or for other formats, size and FNV-1a of the file. Changed or missing file: the sync does not count, "The recording has changed. Sync again." The next sync takes over the points set by hand when all stored files are still FLAC with the same number of frames, and not from the full audio to stems or back; else it says how many were not kept. Saving or normalizing a
  *backing* changes nothing, since only stems (or `audio`) are used.
- Lenient read: a sync that breaks a rule (order of times, lengths, numbers of bars against the events, unknown version) counts as none; the file's other content stays. A newer `version` is not overwritten: "This sync was made by a newer version."
- Written by `write_atomic` under the repository lock, like the rest of the file. Lane and zoom changes must carry `sync` through unchanged.

### 2.13 Commands (`tab_sync_ipc.rs`; each also in `gui.rs`, `build.rs`, `capabilities/main.json`)

```rust
get_tab_sync(id, name) -> SyncState { view: Option<SyncView>, note: Option<String>, running: Option<Running{ id, name, progress }> }
start_tab_sync(id, name, events: TabEvents, keep: bool, progress: Channel<SyncEvent>) -> ()    // keep: points set by hand stay
cancel_tab_sync() -> ()
set_tab_point(id, name, events: TabEvents, bar: u32, ms: Option<u32>, progress: Channel<SyncEvent>) -> ()   // None removes it; runs as the same job
enum SyncEvent { Progress{fraction}, Done{view: SyncView, dropped: u32}, Failed{message}, Cancelled }
```

`SyncView` = the stored `sync` without `version`, `method`, `tab`, `audio`. Errors are `Result<_, String>` as everywhere.

**Log lines:** Rust `calliope: tabsync start id= name= notes= bars= stems=`, `... done id= ms= key= tempo= margin= q= bars= missing= holes= out_of_time= unheard=`, `... refused margin= q=`, `... cancelled`,
`... point bar= ms= moved_ms=<old - new>`. Frontend: `tab sync view bars= red= points=`, `tab cursor bar= row=` (when the bar changes), `tab follow=<on|off> via=`, `tab click bar= pass= ms=`. `player layout` gets `tab_sync=<x>,<y>`.

## 3. Tasks

Implementers run only the tests named; the orchestrator runs the full `npm test` once per task. `cargo fmt --all`; clippy with `-D warnings` is clean after each Rust task. GUI tests: at most three apps at a time, never beside a
cargo build. **Nothing of the owner's songs or tabs enters the repository:** no events, notes, audio, bar times. Titles and measured numbers may.

**Order.** 1, 2, 3, 4, 5 (go / no-go), 6 (second check), then 7, 8, 9 (each free of the others except 8 after 7), 10 (any time), 11, 12, 13, 14, 15.

### Task 1: The crate, its input and a generated band
- files: root `Cargo.toml`, new `src/calliope-tabsync/{Cargo.toml, src/lib.rs, src/events.rs, src/synth.rs}`, `src/calliope-gui/Cargo.toml`, `src/calliope-gui/tests/frontend.rs`, `docs/licences.md`
- does: member of the workspace; dev profile `opt-level = 3` for `calliope-tabsync`, `realfft`, `rustfft`. `TabEvents`, `check`, `Tab` with tick-to-seconds (2.3). `synth.rs` behind the feature `synth` (used by dev-dependencies only):
  `song(seed, bars)` gives events (guitar riff in eighths, bass in quarters, hi-hat, kick, snare; four riffs over eight bars each, so parts repeat), `clock(seed, bars)` gives bar times with a tempo that wanders by about 10 %, `render(events, times, semitones)` gives mono
  samples per group at 22,050 Hz: six decaying harmonics for notes, noise bursts and a 60 Hz thump for drums. Own small random generator (xorshift), no new crate. The static test about Tauri also covers this crate. Licence rows for `realfft` and `rustfft`, read from the package metadata.
- done when: `cargo test -p calliope-tabsync --features synth` and `cargo test -p calliope-gui --test frontend` pass; every refusal of 2.3 has a test (also NaN, u32 overflow, 0 bars), and `clock` differs from a constant tempo by more than one beat over 48 bars.
- routine: no

### Task 2: Features
- files: new `src/calliope-tabsync/src/{stft.rs, features.rs}`, `lib.rs`
- does: 2.4 "Audio features", "Tab features", "Coarse frames". `AudioFeatures::add(group, samples, rate, cancel)`, `finish()`.
- done when: tests pass: a 440 Hz tone gives pitch class 9 and active frames only where it sounds; a click at 1.000 s has its drum maximum in frame 50 +- 1 at 44.1, 48 and 22.05 kHz; silence, 0 samples and one sample give an absent group and no NaN; percentiles equal four numpy values written in the test; cancel ends within 0.2 s.
- routine: no

### Task 3: Matching
- files: new `src/calliope-tabsync/src/{coarse.rs, fine.rs, bars.rs, align.rs}`, `lib.rs`
- does: 2.4 from "Cost" to "Bar times" and 2.5. `align(&Tab, &AudioFeatures, &Progress) -> Result<Alignment, Refusal>`; two threads for the tempo and key runs.
- done when: tests on `synth` pass, seeds 0 to 3, 48 bars: all bars within 50 ms, 90 % within 20 ms, with stems, full audio, and guitar only; recorded a semitone lower: `key` = 1 and the same accuracy; file tempo x 0.6 and x 1.7: the same; bars 17 to 24 cut from the tab: one hole of
  the right length +- 1 s, others within 50 ms; bars 9 to 16 written twice: eight bars without a time, others within 50 ms (either copy); the tab of seed 0 with the audio of seed 1 is refused. A 10-minute song takes under 60 s in a test build and the kept memory is as in 2.4 (computed from the buffer sizes).
- routine: no

### Task 4: Events from alphaTab
- files: new `ui/lib/tab-events.ts`, `ui/lib/tab-events.test.ts`, new `src/calliope-gui/scripts/tab-events.mjs`, `tests/fixtures/tablature/make-fixtures.mjs` with new `sync.gp` and `sync-events.json`
- does: `tabEvents(core, score): TabEvents` with an own handler for `MidiFileGenerator` (only `addNote`, `addTempo`, `addTimeSignature`, `addMetronome` do something; the limits of 2.3 throw). Bars from `tickLookup.masterBars` (`start`, `end`, `masterBar.index`). Lanes from `score.tracks`: index, program,
  percussion. Imports of alphaTab are types only, so that `node` can run the file. The script writes the events of a file given as argument to standard output. `sync.gp`: our own music, 24 written bars with a repeat and two endings (32 played), two guitars, bass, drums; `sync-events.json` is its output, for the Rust tests.
- done when: `npx vitest run src/ui/lib/tab-events.test.ts` passes: order of played bars for `sync.gp` with its endings, notes of both passes, limits (a score with 200 repeats of 100 bars throws in under 1 s), `drums.gp` and `solo.gp`; the committed JSON equals a fresh run.
- routine: no

### Task 5: Go / no-go on the trial's songs
- files: new `src/calliope-tabsync/examples/align.rs` (`claxon` as dev-dependency)
- does: `align <events.json> <folder with guitar.flac, bass.flac, ...> [--full-audio] [--reference bars.json]`: prints key, tempo, margin, q, coverage, holes, time taken, peak memory (`VmHWM`); with a reference the share of bars within 20, 50 and 100 ms and the worst five. Writes nothing.
- done when: it runs on a folder made from `synth` in its own test. **Then the orchestrator runs it, outside the repository,** in the scratchpad: events with `node scripts/tab-events.mjs <tab>` from `~/edge-ai/tabs/trial/tabs`, audio from `~/edge-ai/tabs/trial/sync/audio/<song>`,
  reference `~/edge-ai/tabs/trial/sync/<song>-all.json` (`bars`; the last value is the end). Read only.

  **Go,** if all hold: 
  1. each of the eight songs: at least 98 % of the bars within 50 ms of the reference and 95 % within 20 ms (Python: 99.3 to 100 % within 20 ms);
  2. key 0 for all; no hole and no missing bar in the four songs the owner heard;
  3. all 56 wrong pairs refused, with stems; all eight right ones accepted, with stems and with `--full-audio`;
  4. "Sea Of Madness - solo" (events of that tab): first bar 145 to 148 s, last one 224 to 230 s;
  5. at most 10 s per song on the server.

  **No-go:** one round of fixes against 2.4; if a point still fails, stop and go back to the architect. No interface is built on a method that fails here.
- routine: no

### Task 6: Red notes and points
- files: new `src/calliope-tabsync/src/{judge.rs, points.rs}`, `lib.rs`, `examples/align.rs`
- does: 2.6 (rules, exact definitions) and 2.8 (`rematch(&Tab, &AudioFeatures, &mut Alignment, bar, Option<ms>)`), the refusals included. The example prints the red shares per lane and the doubtful bars.
- done when: tests on `synth` pass: the untouched band has at most 1 % red chords and no doubtful bar except in the last two; 12 successive chords moved by 3 semitones: at least 8 red, none of the other lane; bar times moved by 200 ms for eight bars: at least six out of time; a point is exact to the ms, changes nothing beyond the neighbouring points,
  and removing it gives the earlier result; points in the wrong order are refused. **Second check by the orchestrator** as in task 5: right chords red at most 1 % over all songs and 5 % in any lane; out of time at most 1 % of all bars; "Only The Good Die Young" 158 to 181: no doubtful bar, at most 5 % of the chords red.
- routine: no

### Task 7: Storage
- files: `tablature_state.rs`, new `tab_sync_store.rs`, `lib.rs`
- does: 2.12: types, lenient read, identity of tab and audio, `sync`/`set_sync` on `TabState`.
- done when: `cargo test -p calliope-gui --lib tab_sync_store:: tablature_state::` (two runs) pass: round trip; each broken field gives "none" and keeps lane and zoom; changed tab bytes, changed stem, missing stem, changed backing (still valid); newer `version` not overwritten; setting lane and zoom keeps `sync` byte for byte; unlisted file dropped.
- routine: no

### Task 8: The job and the commands
- files: new `tab_sync_job.rs`, new `tab_sync_ipc.rs`, `gui.rs`, `build.rs`, `capabilities/main.json`, `lib.rs`, new `tests/acceptance_tab_sync.rs`
- does: 2.11, 2.13; which files are read (2.4 "Groups"; stems listed as missing are left out); one cached feature set.
- done when: `cargo test -p calliope-gui --test acceptance_tab_sync` passes, with FLAC stems written at test time from `sync-events.json` and `synth`: start, done, saved, read again by new state objects; refused tab saves nothing; cancel in each phase leaves the file unchanged and frees the slot; second start refused; tab replaced and track deleted while it runs; track with only
  `audio`; bad events; point set, moved, removed, also with an empty cache; `keep` true and false; shutdown within 2 s. The command lists agree (`--test frontend`).
- routine: no

### Task 9: `heard_ms`
- files: `audio_out.rs`, `player.rs`, `player_tests.rs`, `ui/lib/ipc.ts` (type)
- does: 2.9 "Where the sound is", Rust part. No lock and no allocation in the callback (atomics).
- done when: `cargo test -p calliope-gui --lib player:: audio_out::` and `--test player_realtime` pass: with a fake clock 80 ms ahead `heard_ms` is 80 ms behind at 100 % and 40 ms at 50 %; over a loop's wrap it is near the loop's end; after a jump not before the target; paused, counting in and without a clock equal to the position. Existing tests unchanged except for the new field.
- routine: no

### Task 10: `tab-follow`
- files: new `ui/lib/tab-follow.ts`, new `ui/lib/tab-follow.test.ts`
- does: write the test file exactly as given; write the functions by their comments; it must make the test pass.
  - **Test:**

    ```ts
    import { describe, expect, it } from 'vitest';
    import { nearestBar, passOf, placeAt } from './tab-follow';

    // Drawn bars 0 1 2, then 1 2 again, then 3; the second pass of bar 2 is not in the recording.
    const bars = [1000, 3000, 5000, 7000, null, 9000];
    const drawn = [0, 1, 2, 1, 2, 3];

    describe('placeAt', () => {
      it.each([
        [999, null],
        [1000, { bar: 0, part: 0 }],
        [2000, { bar: 0, part: 0.5 }],
        [3000, { bar: 1, part: 0 }],
        [8000, { bar: 3, part: 0.5 }],
        [9500, { bar: 5, part: 0.25 }],
        [11000, null],
      ])('%i ms', (ms, want) => expect(placeAt(bars, 11000, {}, ms)).toEqual(want));

      it('waits at the end of a bar before a hole', () => {
        expect(placeAt(bars, 11000, { 1: 4000 }, 3500)).toEqual({ bar: 1, part: 0.5 });
        expect(placeAt(bars, 11000, { 1: 4000 }, 4500)).toEqual({ bar: 1, part: 1 });
      });

      it('has no place without bars, and survives a bar without length', () => {
        expect(placeAt([], 100, {}, 50)).toBeNull();
        expect(placeAt([null, null], 100, {}, 50)).toBeNull();
        expect(placeAt([50], 60, { 0: 50 }, 55)).toEqual({ bar: 0, part: 1 });
      });
    });

    describe('passOf', () => {
      it.each([
        [1, 0, 1],
        [1, 6000, 3],
        [1, 5000, 1],
        [2, 9000, 2],
        [3, 0, 5],
        [7, 0, -1],
      ])('drawn bar %i at %i ms is %i', (bar, ms, want) => expect(passOf(bars, drawn, bar, ms)).toBe(want));
    });

    describe('nearestBar', () => {
      it.each([
        [0, 0],
        [2000, 0],
        [2001, 1],
        [8100, 5],
        [99999, 5],
      ])('%i ms is bar %i', (ms, want) => expect(nearestBar(bars, ms)).toBe(want));
      it('has none', () => expect(nearestBar([null], 5)).toBe(-1));
    });
    ```
  - **Reference solution** (use it if your own does not pass at the first run):

    ```ts
    /** Where the music is in a synced tab. `bars` holds the start of every bar in played order, in ms; null = not in the recording. */

    export interface Place {
      /** Index into `bars`. */
      bar: number;
      /** 0 at the start of the bar, 1 at its end. */
      part: number;
    }

    /** The first bar from `from` on that is in the recording, or -1. */
    function nextKnown(bars: (number | null)[], from: number): number {
      for (let i = from; i < bars.length; i++) if (bars[i] !== null) return i;
      return -1;
    }

    /**
     * The bar being played at `ms`. `end` is the end of the last bar. `holes` gives the bars that end before the next one starts
     * (the recording has something there that the tab has not): the place then waits at the end of the bar.
     * null before the first bar and from `end` on.
     */
    export function placeAt(bars: (number | null)[], end: number, holes: Record<number, number>, ms: number): Place | null {
      if (ms >= end) return null;
      let bar = -1;
      for (let i = 0; i < bars.length; i++) {
        const start = bars[i];
        if (start === null) continue;
        if (start > ms) break;
        bar = i;
      }
      if (bar < 0) return null;
      const next = nextKnown(bars, bar + 1);
      const start = bars[bar] as number;
      const stop = holes[bar] ?? (next < 0 ? end : (bars[next] as number));
      return { bar, part: stop <= start ? 1 : Math.min(1, (ms - start) / (stop - start)) };
    }

    /** The pass of a drawn bar nearest in time to `ms`, as an index into `bars`; the earlier one when two are equally near. -1 = never played. */
    export function passOf(bars: (number | null)[], drawn: number[], drawnBar: number, ms: number): number {
      let best = -1;
      let distance = Infinity;
      bars.forEach((start, i) => {
        if (start === null || drawn[i] !== drawnBar) return;
        const d = Math.abs(start - ms);
        if (d < distance) {
          best = i;
          distance = d;
        }
      });
      return best;
    }

    /** The bar whose start is nearest to `ms`; the earlier one when two are equally near. -1 without any. */
    export function nearestBar(bars: (number | null)[], ms: number): number {
      let best = -1;
      bars.forEach((start, i) => {
        if (start !== null && (best < 0 || Math.abs(start - ms) < Math.abs((bars[best] as number) - ms))) best = i;
      });
      return best;
    }
    ```
  Run the check once, then stop. Do not commit.
- done when: `npx vitest run src/ui/lib/tab-follow.test.ts` reports 21 passed and `npm run check` is clean; `git status --short` shows only the two new files.
- routine: yes (test and reference were run while planning)

### Task 11: Geometry and red in `tab-sheet`
- files: `ui/lib/tab-sheet.ts`, `ui/lib/tab-sheet.test.ts`
- does: `TabLayout` gets `barAt(row, x)`, `xAt(bar, part)` (evenly in time between the beats of the shown lane, by `beat.playbackStart` and `onNotesX`), `staff(row): {y, height}`, and `paint(row, red: ReadonlySet<string>)` (keys `<bar>:<tick in the bar>`; returns the row's SVG, cached while the set for the row is the same). Dead notes
  stay white for "not heard". A tick belongs to the beat that is sounding there; grace notes to their own beat. `TabFile` gets `events` (task 4).
- done when: `npx vitest run src/ui/lib/tab-sheet.test.ts` passes, with real alphaTab: red number in the given beat only, also in a chord, own colours restored after an empty set, no new layout (`partialLayoutFinished` count), both palettes; `xAt` rises through a bar and stays inside `barBox`; **the logo's path is unchanged in the first row's SVG with and without red**.
- routine: no

### Task 12: Sync state, button, panel
- files: new `ui/lib/tab-sync.svelte.ts` with test, `ui/lib/ipc.ts`, `ui/lib/player-messages.svelte.ts`, new `ui/components/player/SyncButton.svelte`, `ui/components/player/TabTopRow.svelte`, `ui/components/player/TablatureBox.test.ts`
- does: 2.10 and the frontend half of 2.11: load with the tab, start, cancel, results, points with undo, question before syncing again. Answers for another track or tab are dropped. The number of red bars is that of the shown lane.
- done when: the two test files pass: each state of the button; progress; cancel; failure text in the header; track change while it runs, and coming back; question with points; disabled cases with their titles; stale sync shows the note and no cursor.
- routine: no

### Task 13: Cursor, rows, clicks, keys
- files: `ui/components/player/TabRows.svelte`, `ui/lib/tab-state.svelte.ts`, `ui/lib/tab-sync.svelte.ts`, `ui/lib/player-state.svelte.ts` (a time stamp per transport event), `ui/lib/player-keys.ts`, `ui/views/PlayerView.svelte`, `ui/app.css`, their tests
- does: 2.9. Cursor, tint and markers in a layer under the SVG. One click handler per row. Keys `D`, `U`, `F` in `PLAYER_KEYS`, active only with a synced tab.
- done when: `npx vitest run` for `TablatureBox`, `player-keys`, `PlayerView`, `tab-sync` passes: cursor place at given times and speeds with a fake clock; no movement in a count-in or a pause; row change moves the top row, also back to a repeat; wheel stops following, each of the four ways resumes; click with two passes; Shift + click; `D` and `U`; keys with the focus on a
  button, a text field, the tree; zoom and lane change keep the row of the cursor; without a sync nothing is drawn and clicks do nothing; the layer comes before the SVG in the document and no element follows it.
- routine: no

### Task 14: On the real screen
- files: `tests/gui_player_e2e.rs`, `tests/common/`, fixes in the files of 12 and 13
- does: test `player_tab_sync` with `sync.gp` and stems written at test time (`synth`), and a `visual_review` step.
- done when: it passes, with no `csp-violation`: sync by button; at 100 % and 50 % the `tab cursor bar=` lines come within 150 ms of the bar's time in the capture; loop, count-in, jump; click a bar; `D`, `U`; wheel, `F`; cancel; close the window while syncing (exit under 3 s); restart: synced and points there; no silent window of 10 ms while syncing. Rows shown and `overflow` at 1280x800 and 1024x640, tree folded and shown, in the three hide states, equal
  the table of the last report. Screenshots looked at: cursor, red, marker, logo complete, both themes.
- routine: no

### Task 15: Documentation
- files: `docs/ui.md`, `docs/architecture.md`, `src/calliope-gui/README.md`, `CLAUDE.md` (the crate in the list)
- does: keys, colours, panel, the crate; what was measured in tasks 5, 6 and 14 where it differs from this plan.
- done when: `npm test` passes; every key of `PLAYER_KEYS` is in `docs/ui.md`.
- routine: no (it has to be checked against the code)

## 4. Test strategy

- **Whole suite:** `npm test` in `src/calliope-gui/` (headless, all crates). GUI: `npm run test:gui`, three binaries at a time.
- **Accuracy in the repository:** only generated audio, whose times are known (tasks 1, 3, 6). It is cleaner than a real recording, so it proves the arithmetic, not the 50 ms on real songs.
- **Accuracy on real songs:** the orchestrator's two checks (tasks 5, 6) outside the repository, and the owner's ear.
- **alphaTab** is the real one in vitest, on our own small tabs. **Sound card:** `ManualBackend`, `NullBackend`, the capture file; the real delay of the laptop's output is a manual check.

## 5. Deployment

Only calliope-gui on the laptop: `npm run build:app`. The server does not change.

## 6. Manual checks (owner)

1. Open "2 Minutes To Midnight" with its tab and press **Sync tab** while it plays. The sound must not stutter. Note how long it takes.
2. Watch the cursor against the drums at 100 %, 70 % and in a loop with count-in. If it is always early or late by the same amount, say by how much: that is the sound card, not the tab.
3. Scroll away, press `F`; click a bar; click a bar inside a repeat.
4. "Only The Good Die Young", bars 158 to 181: is any red there wrong? Are there red notes elsewhere that sound right to you?
5. For the 50 ms: in one song pause at 10 bar lines, set each with the mouse wheel over the time (0.1 s a notch, 0.01 s with Shift) or by typing the time, press `D`. The log shows `moved_ms` for each. Undo them with `U`.
6. Sync a tab to the wrong song: it is refused and nothing changes.
7. The tab of the solo alone, and a tab with one guitar: good enough to use?
8. Read red, blue and amber from where you play, in both themes.

## 7. Acceptance mapping

| Requirement | Tasks | Checked by |
|---|---|---|
| 1 Button, progress, cancel, playback goes on | 8, 12, 14 | `acceptance_tab_sync`, `TablatureBox.test`, `player_tab_sync` |
| 2 No cursor before syncing | 12, 13 | `TablatureBox.test` |
| 3 Cursor at every speed, in loops, after jumps | 9, 10, 13 | `player_tests`, `tab-follow.test`, `player_tab_sync`, manual 2 |
| 4 Rows move up | 13 | `TablatureBox.test`, `player_tab_sync` |
| 5 Click a bar | 10, 11, 13 | `tab-follow.test`, `TablatureBox.test`, `player_tab_sync` |
| 6 Correct by hand | 6, 8, 12, 13 | `points` tests, `acceptance_tab_sync`, `player_tab_sync` |
| 7 Red notes, number of bars, nothing fits | 3, 6, 11, 12 | crate tests, second check, `tab-sheet.test`, manual 4, 6 |
| 8 Repeats | 4, 10 | `tab-events.test`, `tab-follow.test` |
| 9 Saved, one per file, replaced file, question | 7, 8, 12 | `tab_sync_store`, `acceptance_tab_sync` |
| 10 Accuracy | 3, 5 | crate tests, go / no-go, manual 5; limits in 2.7 |

## 8. Choices the owner may overrule

- Red for the whole bar when its time is doubtful, for single chords when their pitch is not heard; one red for both.
- Rather too few red notes than too many: about one right chord in 150 is red, over half of the wrong chords and most bars that are a repeat off are missed.
- A click goes to the pass nearest in time. Scrolling while it plays stops the following until `F`, a click or Play.
- `D`, `U`, `F` and Shift + click. No snapping to the beat.
- The sync goes on when another track is opened, and saves to its own track.
- A tab in another key is synced and only mentioned. The tab is not transposed.

## 9. Risks

- **One guitar, no drums:** much less exact (2.1). It will be used for exactly such tabs from the internet.
- **Limits from few songs:** eight, all by one band. Other music may need other limits; margin and q are in the log for that reason.
- **Repeats one off** are not seen by any rule (2.6).
- **Full audio:** right and wrong tabs are close together (2.5).
- **alphaTab updates** can change the generator, the note styles or the logo; the vitest files with the real library would show it.
- **Laptop speed** is not known. If a sync takes over 30 s there, the key search can use half the frames.

## 10. Open questions: answered by the owner on 2026-12-30, both as proposed

1. **Tabs with one guitar:** in the tests only 72 % of their bars are within 50 ms of the full tab's result. Sync them all the same? *Proposed: yes, with "Few instruments to compare: check it by ear."*
2. **Automatic sync** when a tab is added (question 1 of the spec). *Proposed: button only, until the owner has used it on more songs.*
