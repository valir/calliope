# Export backing tracks to the Tascam

## Goal
<!-- One or two sentences: what problem does this solve, and for whom? -->

The owner practises with a Tascam DR-05XP, away from the laptop. The Player
already writes single loops to it; let the Export view write whole backing
tracks to it too, in folders by band and album.

## Context
<!-- Background the team needs: existing system, users, why now. Link related specs. -->

- `gui-loop-export-tascam.md`: "To Tascam" in the Player writes the current
  loop to `<root>/MUSIC/practice/`. The drive is recognised by a folder named
  exactly `MUSIC`; it is remembered (`tascam_dir`) and used without a dialog
  while it is mounted. The format is 32-bit float WAV, stereo, 44.1 kHz. The
  owner tested it on the DR-05XP on 2026-12-28: it works.
- `gui-export.md`, `gui-export-rc500.md`: the Export view has "to BOSS RC-5",
  "to BOSS RC-500", "MP3 file" and "OGG file". Exports are cancellable, ask
  before they replace a file, and run one at a time.
- `gui-export-slow-count-in.md`: each of these exports starts with a short
  silence and a count-in (normal or slow, per track), so the track needs a tempo.
- `gui-export-info.md`: the last export of each kind is recorded in
  `track.json`, and shown in the Library and in the Export view ("Last: ...").
- The Export pane is full: at 1280x800 it has no scrollbar, and it must stay
  that way.

## Requirements
<!-- Numbered and testable. Say WHAT, not HOW. -->
1. **The button:** the "Export..." group gets a "to Tascam" button, enabled and
   disabled under the same conditions as the other four.
2. **What is written:** the whole backing track, the same source as the other
   exports, with the same lead silence and count-in (the slow switch applies).
3. **Format:** the same WAV format as the loop export and the RC-5: IEEE float
   32-bit, stereo, 44.1 kHz.
4. **Where:** `<root>/MUSIC/backing/<Band>/<Album>/<Track>.wav`. The missing
   folders below `MUSIC` are created; `MUSIC` never is. Nothing else on the
   drive changes.
5. **Names:** `<Track>` is the title, after its number in the album when it has
   one: `03 - <Title>.wav`, so that the Tascam lists an album in order. A track
   without an album goes straight into the band's folder. A track without a band
   goes into `Unknown band`. Characters that are not allowed on the drive (FAT)
   are replaced, as in the other exports. An existing folder whose name differs
   only in case is reused.
6. **The folder:** the drive is the one remembered by the Player's "To Tascam",
   and the other way round: choosing it in one place is enough. It is used
   without a dialog while it is there and still holds `MUSIC`; else the dialog
   opens. A folder without `MUSIC` is refused with the loop export's message.
   The view shows the drive in use and has a way to change it.
7. **Overwrite:** an existing file is only replaced after a confirmation that
   names it; "No" writes nothing.
8. **Feedback:** progress, Cancel and the result as for the other exports, with
   "Eject the Tascam before you unplug it." after a success. A cancelled or
   failed export leaves no file behind, and no folder that it created.
9. **Remembered:** the export is recorded per track (path on the drive and
   time). The Library shows a "Tascam" row and the Export view a "Last:" line.
   Loop exports are not recorded, as before.
10. The other exports, the Player's loop export and its files in
    `MUSIC/practice` are unchanged.
11. **Layout:** at 1280x800 the whole Export pane is visible without a
    scrollbar, with every line shown; at 1024x640 it may scroll vertically but
    never horizontally.

## Constraints
<!-- Language/framework, libraries allowed or forbidden, performance, platforms,
     where it runs, data it must not touch. Leave empty to let the architect choose. -->

- Tests use temporary directories only: never a real Tascam, a real drive or
  the user's real repository, and never the real system dialogs (the scripted
  picker).
- No `symphonia`.

## Out of scope
<!-- What NOT to build. This prevents gold-plating. -->

Exporting a whole album or band at once. MP3 to the Tascam. Playlists on the
Tascam. Listing, renaming or deleting files on it; a file exported under an
older title, album or number stays there. Exporting at another speed.

## Acceptance criteria
<!-- Concrete checks that prove it works. The tester turns each one into a test.
     Given <situation>, when <action>, then <observable result>. -->
- [ ] Given a folder `T` with `MUSIC` and track 3 "Song" of the album "Album" by
  "Band", when "to Tascam" is used, then `T/MUSIC/backing/Band/Album/03 - Song.wav`
  is written with the same audio and count-in as the RC-5 export
- [ ] Given a track without a number, then the file is `Song.wav`; without an
  album, then it is in `T/MUSIC/backing/Band/`; without a band, then it is
  under `T/MUSIC/backing/Unknown band/`
- [ ] Given a band, album or title with `/`, `:` or `?`, then every folder and
  file name is valid on FAT, and nothing is written outside `T/MUSIC/backing/`
- [ ] Given the drive was chosen in the Player, when a track is exported in the
  Export view, also after a restart, then no dialog opens; and the other way round
- [ ] Given the remembered drive is gone, then the dialog opens
- [ ] Given a folder with `music` or without `MUSIC`, then the export is refused
  and nothing is created
- [ ] Given the file exists, then the confirmation names it, and "No" leaves it
  byte-identical
- [ ] Given an export is cancelled or fails, then no file and none of the folders
  it created are left; folders that were there before stay
- [ ] Given a second track of the same album, then it is in the same folder and
  the first file is byte-identical
- [ ] Given a track exported to the Tascam, when it is selected, then the Library
  shows a "Tascam" row and the Export view a "Last:" line; a loop export
  changes neither
- [ ] Given a track without a tempo, then the button is disabled for the same
  reason as the other exports
- [ ] Given the Export view at 1280x800 with every line shown, then there is no
  scrollbar; at 1024x640 there is no horizontal scroll

## Open questions
<!-- Things you haven't decided yet. The architect will ask about anything else it finds. -->

None. Decided by the owner on 2026-12-28:
1. **Count-in:** the same as the other exports (requirement 2). It is heard at
   every repeat on the Tascam, and the track needs a tempo.
2. **File name:** the track's number in the album comes first (`03 - Song.wav`);
   a track without a number is just `Song.wav` (requirement 5).
