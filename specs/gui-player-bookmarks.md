# Bookmarks in the Player

Asked for by the owner on 2026-12-30, while trying the synced tablature: a click on a bar already moves the
playback, and bookmarks would give the places one comes back to a key of their own.

## Goal

While practising, jump to a few chosen places of a track with one key, also with every panel hidden.

## Context

- The Player has loops and tempo sections. A bookmark is neither: it is one position, without length or tempo.
- `player.json` next to `track.json` holds the Player's data of a track (loops, sections, speed).
- On the waveform the BPM labels of the sections are at the bottom; the readout of a drag is at the top left.
- `Alt`+digit opens a view of the app. `Ctrl`+digit, `Ctrl`+`Shift`+digit and the plain digits are free in the
  Player. With Shift a digit key gives another character, which depends on the keyboard layout.

## Requirements

1. **Ten bookmarks per track,** numbered 1 to 9 and 0, as the keys.
2. **Set:** `Ctrl`+digit puts that bookmark at what is heard now, while playing or paused. When it exists already it
   moves there; at the same place nothing changes.
3. **Jump:** the plain digit moves the playback there and leaves it playing or paused, as a click on a bar does.
   A digit without a bookmark does nothing. In text fields digits stay digits.
4. **On the waveform** each bookmark is a small triangle at the top, pointing down, with its number. It has its own
   colour, apart from the amber of the sections, the loops and the cursor.
5. **Delete:** `Ctrl`+`Shift`+digit, so that the mouse is not needed. **With the mouse:** a click on the triangle jumps,
   dragging moves it, the right button offers "Delete".
6. **On the synced tab** the bookmark's number is shown over its bar, so that it can be seen with everything hidden.
7. **Saved with the track,** in `player.json`, and there again after a restart.
8. **Playback is not disturbed** by setting, moving or deleting a bookmark.
9. **On the beat:** set or dragged, a bookmark goes to the nearest beat where the track has a tempo. Without beats it
   stays exactly where it was put.
10. The list of keys (`?`) names the three kinds of keys.

## Acceptance criteria

- `Ctrl`+3 during playback, then 3 later: the playback is on the beat nearest to where the key was pressed; in a track
  without a tempo, within 50 ms of it.
- `Ctrl`+3 somewhere else moves bookmark 3, `Ctrl`+`Shift`+3 removes it from the waveform, the tab and the file.
- After a restart the bookmarks are at the same places.
- A `player.json` from before this feature opens without a message and without bookmarks.
- Two bookmarks close to each other can both be read and clicked.

## Out of scope

- More than ten bookmarks, names for them, and a panel that lists them.
- Bookmarks in the Editor and in exports.
- An option to switch the snapping off: only if it turns out to be in the way.

## Decisions (owner, 2026-12-30)

1. Plain digit jumps, `Ctrl`+digit sets or moves, `Ctrl`+`Shift`+digit deletes.
2. Bookmarks always go to a beat when there are beats.
3. The numbers on the synced tab are part of the first version.
