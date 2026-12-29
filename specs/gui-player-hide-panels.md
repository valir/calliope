**Built as part of `gui-tablatures` (2026-12-30): "Hide panels", "Hide all" and the `H` key. Nothing is left to build; hiding single panels is not planned, so this draft can be closed.**

# Hide the Player's panels (draft)

Draft for later, not ready for `/build-spec`. Asked for by the owner on 2026-12-28,
while approving the two-row Sections and Loops layout of
`gui-loop-export-tascam.md`.

## Goal
<!-- One or two sentences: what problem does this solve, and for whom? -->

Sections, Loops and Playback, one above the other, leave about 57 px for the
tablature at 1280x800. Let the player hide the panels they are not using, so that
the tablature gets the space.

## Context
<!-- Background the team needs: existing system, users, why now. Link related specs. -->

- To be built before or together with `gui-tablatures.md`, which needs the space.
- The box reserved for the tablature also shows the Player's messages (load and
  audio errors, export results).

## Open questions
<!-- Things you haven't decided yet. The architect will ask about anything else it finds. -->

1. Which panels can be hidden: Sections and Loops only, or Playback too?
2. How: a button on each panel, one "practice view" button, a key, or a mix?
3. Does a hidden panel leave a thin title bar, or disappear completely?
4. Is the choice remembered for all tracks, per track, or not at all?
5. Which keys must keep working while their panel is hidden (for example `L`)?
