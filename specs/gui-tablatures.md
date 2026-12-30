# Tablature view in the Player (draft)

Ready for `/build-spec`. Asked for by the owner on 2026-12-29.
Following the music is a feature of its own, `gui-tablature-sync.md`, built right after this one.

## Goal
<!-- One or two sentences: what problem does this solve, and for whom? -->

Show a track's tablature in the Player, in the space reserved for it, so that the player can
read the part while the track plays. The files come from the internet or from another
program; Calliope only displays them.

## Context
<!-- Background the team needs: existing system, users, why now. Link related specs. -->

- A track already has a list of tablature files (`tablatures` in `track.json`). The Library adds,
  updates, exports and removes them. The Player shows only a placeholder.
- That box is only about 57 px high at 1280x800, less than one row of tablature. This feature
  therefore includes the part of `gui-player-hide-panels.md` that it needs (requirement 8).
- The box also shows the Player's messages (loading, errors, export results). They need a new place.
- Transcribing the guitar stem ourselves is parked (`stems-tab-transcription.md`): the owner tried
  the drafts and prefers existing tabs.

## Findings (2026-12-29)

**alphaTab** (MPL-2.0, like Calliope) is the proposed renderer. Version 1.10.0 was used in the
transcription trial: it wrote and read `.gp` files with three guitars and drew them as tablature.
- It has points that tie a bar to a time in a recording, and a mode where an outside player keeps
  the time. `gui-tablature-sync.md` needs both.
- About 1.5 MB of script plus a 0.3 MB music font (Bravura, OFL). Its sound fonts are not needed.
- It adds its own `<style>` elements, which the app's content security policy (`style-src 'self'`)
  blocks. The architect has to solve this without opening the policy more than necessary.
- It has no reader for TuxGuitar (`.tg`) and Power Tab (`.ptb`) files, which the Library accepts.

## Requirements (proposed)
<!-- Numbered, specific, testable. "The CLI must …", "When X happens, …". -->

1. **No tablature:** the box shows a **Browse...** button. It opens the file dialog, copies the
   chosen file into the track as the Library does, and shows it.
2. **Several tabs:** a dropdown at the left of the box's top row lists the track's tabs and selects the
   active one. An **Add tablature** button beside it, always there when the track already has a tab, does the
   same as Browse and makes the new file the active one (owner, 2026-12-29). Removing stays in the Library.
3. **Lanes:** when the file has more than one lane, a second dropdown selects the one shown. The first
   time, it is the first guitar lane, else the first lane. With one lane, there is no second dropdown.
4. **Tablature only,** with rhythm marks; no standard notation (owner, 2026-12-29). **Full space:** the tab uses the whole width of the box, and as many rows as fit in its height. Bars are
   never cut at the right edge. It is laid out again when the box changes size.
5. **Zoom:** after the dropdowns, `-`, the percentage and `+`. Zooming out fits more bars and rows.
6. **Moving by hand:** the wheel and Page Up / Page Down move through the tab. The Player's other
   keys keep working.
7. **Remembered per track:** the active tab and the lane of each tab. The zoom is one for all tabs, remembered
   too (owner, 2026-12-30).
8. **Room for the tab** (owner, 2026-12-29). Two buttons on the top row, each remembered for all tracks:
   - **Hide panels** hides Sections and Loops; Playback and the waveform stay.
   - **Hide all** also hides Playback and the waveform. One thin line stays: playing or paused, position, speed, current loop and
     whether Loop On, Count-In and Train are on, so that a key press always has a visible effect.
   The top row of the tab stays in both, with the button that brings everything back.
9. **Files that cannot be shown** (damaged, or an unsupported format) stay in the list; the box says why and what to do,
   for example "Open it in TuxGuitar and save it as .gp5". The track still plays.
10. **Playback is not disturbed:** opening, zooming and changing lane cause no audio drop-out.
11. **Shortcuts.** Hidden or not, these work whenever no text field has the focus. `?` shows the list.

    | Key | Does | |
    |---|---|---|
    | Space | play / pause | exists |
    | S | stop: pause and go to the start | new |
    | , and . | Rew / FF 5 s | new |
    | [ and ] | slower / faster | exists |
    | Backspace | speed back to 100 % | new |
    | P | play / stop the current loop | new |
    | L | Loop On | exists |
    | C | Count-In of the loop | new |
    | T | Train on / off, with the loop's settings | new |
    | Left / Right | previous / next loop | exists |
    | N | new loop | new |
    | B / E | mark the loop's start / end | exists |
    | Home / End | start / end of the section | exists |
    | M | metronome of the section | new |
    | + and - | zoom of the tab | new |
    | Page Up / Page Down | move through the tab | new |
    | H | Hide all / show all | new |

    No key, because they need the numbers on the panel or are used while preparing a track: removing a loop, editing tempo
    sections, Find start, Detect, To Tascam. Show the panels for those.
12. **Messages** of the Player stay readable while a tab is shown, and do not move it.

## Out of scope
<!-- What NOT to build. This keeps the team from over-engineering. -->

- Editing tabs, playing the tab's own sound, searching or downloading tabs from the internet.
- Text tabs (`.txt`), PDF and pictures.
- Following the music: `gui-tablature-sync.md`.

## Open questions
<!-- Things you haven't decided yet. The architect will ask about anything else it finds. -->

None. The owner confirmed the keys on 2026-12-29.
