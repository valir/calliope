# Transcribe the guitar stem to tablature (draft)

**Parked by the owner on 2026-12-29**, after the trial: promising, but the note models are not good enough
yet. Tabs from the internet are used instead (`gui-tablatures.md`, `gui-tablature-sync.md`).

## Goal
<!-- One or two sentences: what problem does this solve, and for whom? -->

To study a song, the player needs its tablature. Make a first draft of it from the
extracted guitar stem: one file, with a separate track (lane) for each guitar that can be
told apart, that Guitar Pro and TuxGuitar can open and edit.

## Context
<!-- Background the team needs: existing system, users, why now. Link related specs. -->

- This step only makes the file. Showing it in the Player is `gui-tablatures.md`, later
  (it also needs the space from `gui-player-hide-panels.md`).
- Stem tracks have one `guitar` stem (`htdemucs_6s`) with all the guitars in it, in stereo.
- A track already has a list of tablature files (`tablatures` in `track.json`; add, update,
  export and remove in the Library). The new file goes there.
- The tempo map in `player.json` (sections, first beat, 4/4) gives the bars. The Player,
  the loops and later the tablature view all use it.
- `calliope-stems` runs AI jobs on the server through replaceable commands (separator, beat
  tracker), one at a time. A transcriber is a third one. The rule stays: the server
  measures, the app decides.
- Tablatures are edited in other programs (`overview.md`); Calliope does not become an editor.

## Findings (2026-12-29)

**File format: `.gp` (Guitar Pro 7 and 8).**

| | `.gp` | `.gp5` | MusicXML |
|---|---|---|---|
| Guitar Pro 8 | native | imports | imports |
| TuxGuitar 2 | opens | opens and saves | **writes only, cannot open** |
| alphaTab (candidate for the tablature view) | reads and writes | reads | reads |
| Several guitars, strings, frets, tempo changes | yes | yes | yes |

`.gp` is the current format: a ZIP with an XML score. It has no official documentation, but
alphaTab (MPL-2.0, like Calliope) has a writer for it. `.gp5` is the fallback.

**Notes from audio: MuScriptor** (Kyutai and Mirelo, July 2026).
- Trained on 170,000 real songs, metal included; the paper reports about twice the note accuracy
  of the previous best open model on its own test set (60 against 33, onset F1, all instruments).
- Labels guitar notes as **acoustic, clean electric or distorted electric**, and can be
  limited to those.
- Sizes: 103 M, 307 M and 1.4 B parameters. Gives notes with times as JSON or MIDI.
- Code MIT; **weights CC BY-NC 4.0** (non-commercial), after accepting the licence with a
  Hugging Face account. Calliope would not ship them.
- Does not give: string and fret, bends, slides, palm mutes, how hard a note is played.

**Strings and frets** have to be chosen from the notes. Models that hear them directly exist
(Audio2Tab, trained on electric guitar, writes `.gp5`), but take up to 30 seconds of one
guitar, and report 62 % correct strings and frets on their own test set. The repository has
no licence.

**Separate guitars.** No open model was found that reliably splits any number of guitars.
What we can use:
- the tone label (acoustic, clean, distorted);
- the place in the stereo image: rhythm guitars are often recorded twice, left and right,
  with the solo in the middle.

Two guitars with the same tone and the same place stay in one lane.

**What to expect:** a draft to correct by ear, not a finished tablature. Riffs and single-note
lines should come out best; dense distorted chords, fast solos and effects worst.

## Trial first

Before the plan, on the server and outside the repository, with 3 or 4 of the owner's songs
(a riff, a solo over rhythm, two guitars panned apart, a clean or acoustic part):
1. Transcribe the guitar stem and, for comparison, the original mix, with the medium and the large model.
2. Transcribe left, right and middle on their own, and see whether that separates the guitars.
3. Write a simple `.gp` for each, for the owner to open in TuxGuitar or Guitar Pro and judge.
4. Measure time and GPU memory; the card has 16 GB, shared with Qwen4 and Demucs.

Go on only if the owner finds the drafts a better start than an empty file.

## Trial results (2026-12-29)

Songs: "Wasted Years", "2 Minutes To Midnight", and the solo loop of "Sea Of Madness" (2:25 to 3:50). Files,
scripts and notes are in `~/edge-ai/tabs/trial` on the server (`gp/*.gp`).

- **It works end to end:** large model, three lanes, `.gp` written with alphaTab, read back identically. Not opened
  in TuxGuitar or Guitar Pro yet. Medium model and original mix: not tried.
- **Lanes come from the stereo image, not the tone.** Left and right are transcribed on their own, plus a centre
  extract. A note is centred when both sides have the same waveform at its partials; in the solo clip that measure
  has two groups with a gap between them. The clean / distorted label changes with the section, on both sides at
  once, so it does not tell guitars apart in this song.
- **Cost:** about 0.35 to 0.5 of the audio's length per lane in half precision, 11 GB of GPU memory. Qwen4 has to be
  unloaded first.
- **The tempo map is not good enough for this.** It holds one fixed tempo per section and the bands drift. In "Sea Of
  Madness" the drums run at 142 to 149 BPM against 150.5 in the map (drum onsets alone, Beat This and a new tracker
  agree within about 1 BPM almost everywhere): about 28 beats by the end. "2 Minutes To Midnight": up to about 6 beats;
  "Wasted Years": about 1. The trial follows the real beats instead, so its bar numbers are not the Player's.
- **Correction, later the same day: the beat grid of these files was wrong.** Tabs matched to the recordings showed that the "new
  tracker" did not follow the beat. On the right grid the notes fit clearly better (8ths: 0.40 to 0.56 against 0.07 to 0.19; 1 is
  perfect), so much of the messy rhythm came from our grid, not from the note model. The pitches are not affected. Measured again
  from the matched bars, the tempo map slips by about 27, 4 and 1 beats.
- **Weak spots:** rhythm (odd triplets and ties), and where bar 1 falls ("2 Minutes To Midnight" is a close call).

Proposed: a feature of its own before this one, a tempo map that follows the recording. Requirement 4 depends on it,
and so does a tablature view that stays in sync.

## Requirements (proposed)
<!-- Numbered and testable. Say WHAT, not HOW. -->

1. **Start:** a button in the Player's tablature area, shown only while the track has no tablature
   (owner, 2026-12-29). It needs a guitar stem and a tempo; otherwise it is disabled and says why.
2. **Job:** progress and Cancel, like the other AI jobs. A cancelled or failed job changes nothing.
3. **Guitars:** one track per guitar told apart, at most 4, named after what was found
   ("Distorted guitar, left"). Very short or nearly empty lanes join the closest one.
4. **Bars:** bar lines, tempo changes and the first beat are those of the Player's tempo map,
   so bar 17 is the same bar in both. Notes snap to sixteenths or triplets, whichever fits.
5. **Playable:** every note has a string and a fret that exist in the tuning, never two notes
   on one string at once, and hand positions that move as little as possible.
6. **Tuning:** standard (owner, 2026-12-29). Notes below the tuning are
   counted and reported, not dropped silently.
7. **File:** one `.gp` in the track's tablature list, `<Title> (transcribed).gp`. An existing
   file is never replaced without asking: the owner may have corrected it.
8. **Opens** in TuxGuitar 2 and Guitar Pro 8 with the same notes, tracks, tuning and tempo.

## Out of scope
- The tablature view, editing in Calliope, bass and drums, lyrics, chord names.
- Bends, slides, palm mutes and other techniques; time signatures other than 4/4.

## Open questions
<!-- Things you haven't decided yet. The architect will ask about anything else it finds. -->

1. Are the trial's tabs a better start than an empty file? Not yet (owner, 2026-12-29).
2. Is the tempo map that follows the recording built first?
3. Bass: as a later step? The same model can do it.

Answered by the owner on 2026-12-29: the non-commercial weights are fine; standard tuning; the button's place.
