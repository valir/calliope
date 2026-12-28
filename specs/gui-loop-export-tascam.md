# Export a loop to the Tascam

## Goal
<!-- One or two sentences: what problem does this solve, and for whom? -->

The owner practises with a Tascam player, away from the laptop. Let the Player
write just the current loop of a backing track to the Tascam, with one click,
so that short passages can be practised there.

## Context
<!-- Background the team needs: existing system, users, why now. Link related specs. -->

- `gui-play-backing-track.md`, `gui-player-tempo-sections.md`: the Player's
  Loops group makes loops (start and end, in bars or in time). Its third line
  holds Play/Stop, Loop On, Count-In and Train... Loops have no names.
- `gui-export.md`, `gui-export-rc5-quick.md`, `gui-export-rc500.md`: exports
  are written by a cancellable job (part file, then rename), ask before they
  replace a file, and remember their folder. The RC-5 is recognised by its
  `ROLAND` folder.
- The Tascam is mounted as a USB drive. It is recognised by a folder named
  `MUSIC` (all capitals) at its root.
- The owner's Tascam is a DR-05XP. It plays WAV files, 32-bit float included
  (owner, 2026-12-28), so the RC-5's WAV format fits.
- The Loops group is full: at 1280x800 the Player has no scrollbar, and it
  must stay that way.

## Requirements
<!-- Numbered and testable. Say WHAT, not HOW. -->
1. **The button:** the Loops group gets a "To Tascam" button, on the same row
   as Play, Loop On, Count-In and Train... It is enabled only when the current loop has a start and an end, and no export is running.
2. **What is written:** the current loop only, from its start to its end, of
   the audio the Player is playing (the selected source), at the original
   speed: the Player's speed, Speed training and the metronome clicks are not
   applied. The length is exactly the loop's, with no fade and no added silence.
3. **Count-in:** when the loop's Count-In is on, the Player's count-in for that
   loop comes before the audio in the file. When it is off, the file is only
   the loop, so it repeats cleanly on the Tascam.
4. **Format:** the RC-5's WAV format: IEEE float 32-bit, stereo, 44.1 kHz.
5. **Where:** `<root>/MUSIC/practice/`. `practice` is created if it is missing;
   `MUSIC` never is. Nothing else on the drive changes.
6. **The folder:** the first export opens the folder dialog; the picked folder
   must hold a `MUSIC` folder, else the export is refused with a message that
   says so. The folder is remembered, also after a restart, separately from the
   other exports' folders.
7. **No dialog afterwards:** while the remembered folder is there and still
   holds `MUSIC`, the next exports go straight to it. If it is not (the Tascam
   is unplugged), the dialog opens again. There is a way to pick another folder.
8. **File name:** `<Title> - <Band> - loop <n>.wav`, where n is the loop's
   number as the Loops box shows it ("2/5" is loop 2), with or without a tempo.
   Characters that are not allowed on the drive (FAT) are replaced, as in the
   MP3 and OGG exports. The title is first because the Tascam's screen is small.
9. **Overwrite:** an existing file is only replaced after a confirmation that
   names it; "No" writes nothing.
10. **Feedback:** the Player shows the progress, a way to cancel, then "Written
    to <path>. Eject the Tascam before you unplug it." or the error. A
    cancelled or failed export leaves no file behind, and no `practice` folder
    that it created.
11. Playback goes on during an export. The Export view, its exports and the
    stored loops are unchanged.
12. **Layout:** the Loops group is reorganised from three rows into two wider
    rows, the second being the playback row with "To Tascam". At 1280x800 the
    Player has no scrollbar; at 1024x640 it never scrolls horizontally (the rows
    may wrap there). In a window wide enough for both, Sections and Loops sit
    side by side again, each still on two rows.

## Constraints
<!-- Language/framework, libraries allowed or forbidden, performance, platforms,
     where it runs, data it must not touch. Leave empty to let the architect choose. -->

- Tests use temporary directories only: never a real Tascam, a real drive or
  the user's real repository, and never the real system dialogs (the scripted
  picker).
- No `symphonia`.

## Out of scope
<!-- What NOT to build. This prevents gold-plating. -->

Exporting all the loops at once. Exporting at another speed. MP3 to the Tascam.
Setting the Tascam's own loop points. Loop names. Recording the export in the
Library. Listing or deleting files on the Tascam. Hiding the Player's panels
(later: `gui-player-hide-panels.md`).

## Acceptance criteria
<!-- Concrete checks that prove it works. The tester turns each one into a test.
     Given <situation>, when <action>, then <observable result>. -->
- [ ] Given a loop without an end, or no loop, then "To Tascam" is disabled
- [ ] Given a folder `T` with `MUSIC` and a loop from bar 17 to bar 25 with
  Count-In off, when "To Tascam" is used, then one WAV (32-bit float,
  stereo, 44.1 kHz) is in `T/MUSIC/practice/`, exactly as long as the loop and with the
  source's audio of that range
- [ ] Given the same loop with Count-In on, then the Player's count-in comes
  first and the loop's audio after it is unchanged
- [ ] Given the Player at 70 % speed or with Training on, then the file is the
  same as at 100 %
- [ ] Given a folder with `music` or without `MUSIC`, then the export is refused
  and nothing is created
- [ ] Given a successful export, when another loop is exported, also after a
  restart, then no folder dialog opens
- [ ] Given the remembered folder is gone, then the dialog opens
- [ ] Given the file exists, then the confirmation names it, and "No" leaves it
  byte-identical
- [ ] Given two different loops of one track, then there are two files, both
  with the track's title in their names
- [ ] Given a title with `/`, `:` or `?`, then the file is written with a valid
  FAT name
- [ ] Given an export is cancelled, then no file and no new folder are left
- [ ] Given the Player at 1280x800, then there is no scrollbar; at 1024x640
  there is no horizontal scroll

## Open questions
<!-- Things you haven't decided yet. The architect will ask about anything else it finds. -->

None. Decided by the owner on 2026-12-28:
1. **Format:** the Tascam is a DR-05XP and takes 32-bit float WAV; the exports
   use the RC-5's format.
2. **Count-in:** it follows the loop's Count-In button, so it can be turned on
   for the tricky loops only. On a Tascam that repeats the file, the count-in is
   heard at every repeat.
3. **File name:** it uses the loop's number, as in the interface. The number
   can change when loops are added or removed; the overwrite confirmation
   covers a file of an older loop with the same number.
4. **Layout:** "To Tascam" sits with Play / Loop On / Count-In / Train..., and
   the Loops group becomes two rows (requirements 1 and 12).
5. **Sketch approved:** Sections also becomes two rows; below each other at
   1280x800, side by side when the window is wide enough. The smaller tablature
   box is accepted, because the panels can be hidden later
   (`gui-player-hide-panels.md`).
