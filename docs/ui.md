# Calliope UI guide

<!-- Owned by Valentin. This is direction, not design work: describe how Calliope should look
     and feel, and the agents turn it into a consistent UI. Lines marked (draft) are
     suggestions to keep, change or delete. Sketches (ASCII, or photos of paper drawings)
     go in docs/ui/ and are linked from here; the agents can read images. -->

## Feel
<!-- A few words or sentences: the mood, and what matters most. -->
- Calm and focused: a tool you glance at while holding a guitar, not a dashboard.
- Readable from a distance: the laptop may be on a stand 1-2 m away.

## Usage situation
<!-- Where and how the app is used. This drives sizes, contrast and controls. -->
- Practice at home and possibly on stage; often a dim room.
- Hands are on the guitar while playing: during playback, the important actions must
  work from the keyboard, never only with small mouse targets.
- The Roland FC-300 controls only the gear, never Calliope. Calliope will later send MIDI to
  the FC-300 and the gear, not the other way round.

## Theme
- Dark by default, with a light theme available in Settings.
- Accent colour: amber
- Fonts: component default font

## Layout and navigation
<!-- Main structure. The views come from specs/overview.md; adjust freely. -->
- Navigation on the left (collapsible), with the content area on the right and a
  slim footer (status, edge-AI server state, version).
- Views: Library · Import · Editor · Playlists · Player · Export · Settings
- In the Player, the tablature takes most of the screen, with transport controls
  (play/pause, position, loop, tempo) in a bar that stays visible beneath the
  tablature

```
(draft sketch)
┌──────────┬──────────────────────────────────────────────┐
│ Library  │                                              │
│ Import   │              current view                    │
│ Editor   │                                              │
│ Player   │                                              │
│ Playlists│                                              │
│ Settings │                                              │
├──────────┴──────────────────────────────────────────────┤
│ status · edge-AI: connected · v26.10.0042               │
└─────────────────────────────────────────────────────────┘
```

## Keyboard
<!-- Shortcuts that matter to you. Defaults below can be changed. -->
- `Alt+1` … `Alt+7`: switch views in navigation order
- `Space`: play/pause in the Player
- `b`: mark section start
- `e`: mark section end
- `←` / `→`: previous/next section · `L`: loop the current section
- `[` / `]`: tempo −/+ 5%

## Window
- Minimum size: 1024×640. It should also look right maximised on a 1920×1200 screen.

## References
<!-- Apps or screenshots whose look you like (or dislike), and what about them. -->
-

## Sketches
<!-- Links to docs/ui/*.png|jpg, or ASCII sketches per view. -->
-

## Don'ts
<!-- Things you never want to see. -->
- No pop-ups interrupting playback.
- No tiny controls for anything used during playing.

## Decided by the team
<!-- The agents record here UI choices they made where this guide was silent, so the next
     feature reuses them. Edit or overrule anything. -->
- (gui-frontend-foundation, **owner decision**; amended by gui-export) Navigation order and `Alt+1`...`Alt+7`:
  Library, Import, Editor, Playlists, Player, Export, Settings (Alt+4 = Playlists, Alt+5 = Player,
  Alt+6 = Export, Alt+7 = Settings).
  Note: the ASCII sketch under "Layout and navigation" still shows the old order (Player
  before Playlists); the owner will update it.
- Font: Inter Variable, bundled with the app (shadcn-svelte itself sets no font; the system
  default differs per machine). Root font size 18 px, so everything scales up for reading
  at 1-2 m; nav items and buttons are at least ~50 px tall.
- Colours: shadcn "neutral" palette for both themes; accent/primary and focus ring are
  amber-500, with dark text on amber (white on amber is too low-contrast).
- (gui-tracks-repository, task 16) Disabled buttons: muted fill and muted text (primary and
  outline), plus 50% opacity. Selected tree/tablature rows: amber tint with an amber left
  edge. View-mode fields are borderless, edit-mode fields are boxed. Edit mode dims the
  toolbar and tree to 50% and shows "Finish or cancel editing to browse".
- Focus: a 3 px amber focus ring on every focusable element when using the keyboard.
- Navigation: buttons with an icon, label and shortcut hint; the active view has an amber
  bar and a highlighted background. `Ctrl+B` collapses the nav to icons only (not
  remembered between runs).
- Shortcuts switch the view and move the focus to the view's heading; mouse clicks leave
  the focus on the nav.
- Footer: "Ready" · "Edge-AI: not configured" (placeholders for now) on the left, and on the
  right a `v<version>` button that opens the About dialog (name, version, copyright).
- Settings: "Appearance" (theme: Dark / Light) comes first, then MIDI interface, Audio output
  and Edge-AI server.
- Placeholder views show the title, a one-line summary and "This view will be filled by:
  <feature>". Editor shows tabs (Stems, Tablature, MIDI cues).
- Window: 1280x800 centred on first start; afterwards the last size and position.
- Components: shadcn-svelte button, input, label, dialog, tabs, radio-group, separator, card.
  No toast library (sonner), which also fits "no pop-ups interrupting playback".
- (gui-tracks-repository) Library: two columns. On the left (20 rem) are a toolbar (Collapse
  all, Expand all, search box, Clear search) and a band > album > track tree, all collapsed
  at first and sorted case-insensitively, with "(no band)"/"(no album)" last. On the right is
  the track pane: labelled fields (this area scrolls), and below it, pinned, the "Tablature
  Files" panel (a list 4 rows high, plus Add · Update · Export · Remove) and the action bar
  Edit · Save · Cancel · Export · Delete, so every button is visible without scrolling at
  1280x800. A save conflict keeps edit mode and the draft, shows "The track changed on disk.
  Cancel to reload it; your edits will be discarded."; Cancel/Escape then reloads at once. Read-only fields look like plain text in disabled inputs;
  edit mode enables the inputs and locks the tree.
- Confirmations use a centred Yes/No dialog with the focus on "No". Results and errors are shown
  inline in the pane (status/alert line), never as toasts.
- Library keys: Ctrl+F search, ↓ from search into the tree, arrows in the tree, Ctrl+E edit,
  Ctrl+S save, Escape cancels editing.
- (gui-library-album-order) Tracks sort by album position, then title; albums by position, then
  name, with "(no album)" last. The position is shown as "3. " before the title, and albums show no
  number. Reordering uses pointer drag and drop in the Library tree only (the dragged row at 50 %,
  a 2 px primary line marks the drop gap, Escape cancels, the column scrolls near its edges), or
  Alt+Up / Alt+Down. The toolbar's Delete is an icon button after Expand all (tooltip "Delete the
  focused track or album (Delete)"). Renames are confirmed with old name, new name and track count.
  The track pane shows Position read-only after Type.
- Settings order: Appearance, Track repository, MIDI interface, Audio output, Edge-AI server.
- (gui-stem-extraction, task 22) Message text in the accent colour (import errors, edge-AI/tool
  problems, the "Change in Settings" link) uses `text-amber-700` in the light theme and
  `text-primary` (amber-500) in the dark theme, because amber-500 on white is only about 2:1.
  Buttons and badges keep amber-500 fill with dark text in both themes. A failed extraction
  scrolls its message into view (it sits below the fold at 1024x640). The switch's off state has a
  muted border so it stays visible on dark cards.
- (gui-import-local-batch) Import source page: four radios (URL, Local Audio File, Local
  Video File, Local Directory; the new one last so the keyboard order stays). A directory
  import shows `File N of M: name`, the current file's progress, a scrolling list of the files
  done and one Cancel (the only focusable control); the summary lists the saved tracks (with
  dropped stems) and the failed files (accent colour), then Show in Library (the first saved
  track) and Import another track. A cancelled batch returns to the source page with a status
  line.
- (gui-backing-track-editor, task 19) Editor layout. Each stem lane is one row (name, Play,
  Unmute, volume slider that takes the remaining width, dB value) when the pane is wide enough
  (1280x800) and two rows (slider and dB value below) at 1024x640, where the pane is only about
  380 px wide. The Mix lane is always three rows: Mix cell, Play/Pause, Stop; position slider
  and time field; Save and the target file. Lanes scroll; the Mix lane and Save never leave the
  window. Nothing moves when state changes: the solo name and the CLIP badge live in a fixed
  cell beside "Mix", the save progress replaces the "Save as" text instead of adding a row, and
  errors and the save result share one reserved two-line slot. Solo is shown by the amber
  "Solo" button, dimmed other lanes and the "Solo: X" text. The accent text in the Mix lane uses
  `text-amber-700` in the light theme (contrast). The 0 dB tick is a 2 px line on the volume
  slider. Control sizes: buttons 3.25 rem high, Play 4.5 rem wide.
- Known limit: at 1024x640 only about 1.5 stem lanes are visible above the Mix lane, so six
  stems need scrolling. Collapsing the navigation (Ctrl+B) gives the lanes more width.
- (stems-beat-autodetect, task 20) Editor Mix lane. The Mix lane starts with the shared waveform
  (3.5 rem high, same component as the Player), then Mix cell, Play/Pause, Stop and "Autodetect BPM"
  (becomes Cancel while detecting; disabled with its reason in the message slot when there is no
  edge-AI server, the server has no beat tracker or nothing is unmuted); position slider and time;
  Save and its target; the two-line slot (phase text such as "Detecting beats", the result
  or the error). The lane was made tighter (padding, gaps, 3.5 rem waveform) so that four stem lanes
  and the whole Mix lane fit at 1280x800. When the window is too small (1024x640), the Mix lane wraps
  (Autodetect below Play) and the whole Editor pane scrolls; the lane list keeps at least 14 rem.
- (gui-backing-normalize) Editor Save row. The row is now Save, Normalize, then the target or the
  progress: `Save` keeps its place (112 px, centre x 704 at 1280x800), `Normalize` (outline, 3.25 rem
  high) follows it (centre x 848, y 640 at 1280x800), and the "Save as: ..." text (or the progress
  bar and percent) takes the rest, so no row is added and the Mix lane keeps its height (330 px at
  1280x800, logged as `editor layout mix=<px> overflow=<px> width=<px>`). While a job runs, its own
  button reads Cancel (Save while saving, Normalize while normalizing) and the other one is
  disabled; there is no separate Cancel button. Normalize is disabled without a backing file (title
  "Save the backing first"), during a job and during a beat detection. The two-line slot shows the
  result: "Saved, normalized to -14.0 LUFS (gain +3.2 dB).", "Saved at -15.6 LUFS (gain -1.0 dB,
  limited by the -1 dBTP peak ceiling).", "Saved. Too quiet or too short to normalize.",
  "Normalized to -14.0 LUFS (gain +3.2 dB).", "Normalized to -15.6 LUFS (gain -1.0 dB, limited by the
  -1 dBTP peak ceiling).", "Already at the target (-14.0 LUFS); the file was not changed.",
  "Already at the -1 dBTP peak ceiling (-15.6 LUFS); the file was not changed.", "Too quiet or too short to
  normalize; the file was not changed.", "Normalize cancelled; the file was not
  changed.". A save no longer clips, so the clipped warning does not appear (the mix is summed without clipping and
  the gain keeps the true peak at or below -1 dBTP). At 1024x640 the pane scrolls as before (about
  143 px) and the result line does not change that.
- Tempo sections in a waveform (Editor and Player): an amber 2 px bar at each section start and a label
  "<bpm> BPM" (bold 15 px, readable at 1-2 m) right of it, or just the number when the next bar is close.
  In the Editor, changes typed in the Player are dimmed (read-only) and detected ones can be moved: drag the bar (8 px
  grab zone, the pointer shows a resize cursor, a readout at the top left gives "+N/64 beat (time) · limit 4 beats") or focus the waveform and use Left/Right (1/64 beat), Shift+Left/Right (1 beat),
  Up/Down (select the change; the selected one is a 4 px bar). The waveform is locked during a
  detection. A detected change sits beside the
  loop marks without colliding (loops have a cap on the bar, sections do not).
- (gui-player-tempo-sections) Player sections are editable. Every change can be dragged (no read-only
  dimming in the Player); the waveform in the Player selects a section by a click (4 px bar, and the label
  underlined), and the selected section, else the one at the playhead, is the target of the Sections group.
  A click outside markers and labels selects the section and moves the playhead to the nearest beat (no tempo: the
  clicked position); while playing, playback goes on from there. A selection holds only until the playhead enters another section (playback crossing a boundary, a seek or a
  jump there); from then on the section under the playhead is the target.
  A change moves in 1/64-beat steps, at most 4 beats from where it was detected or added; edits made
  while playing never stop the audio, and the clicks follow from the next beat. Keys with the waveform
  focused: Up/Down select a section, Left/Right move the change by 1/64 beat, Shift+Left/Right by a beat,
  Enter edits the BPM, Delete removes the change, `a` adds one at the playhead; Space and the other
  Player keys, the letters except `a` among them, keep their meaning there (gui-tablatures: Backspace
  is the Player's speed reset). Clicking a label opens the BPM overlay: a
  small field over the label (for Add: at the playhead), prefilled and selected. Enter commits (20 to
  300; otherwise "Enter a BPM between 20 and 300" shows in the group's message line and the field stays),
  Escape or clicking away cancels, so nothing is added by accident.
- The Player's control bar (gui-player-tempo-sections, phase 3; rearranged by gui-loop-export-tascam) has three
  full-width groups, one below the other: Sections, Loops, and Playback (To start, Rew, Play/Pause, FF, the time box and
  the position slider) at the bottom where Play is easy to find. In a wide window Sections and Loops sit side by side
  above Playback (see the gui-loop-export-tascam bullet). There is no master metronome and no global Count In; the
  disabled -/+/Reset BPM placeholders are hidden until that feature exists. The Player has a section Detect BPM
  with the Start controls (the whole-track detection stays in the Editor).
- Sections group (two rows and the message line). Title row: "Sections", the BPM input with its V box (the section's
  BPM; the target section is the one selected on the waveform, else the one at the playhead), the name box (6 to 10 rem
  wide, "Name this section"), then the Start controls: "Start" [offset field] "/64" (`text-sm`, muted, tooltip "1/64
  beat"), the offset's time (`text-sm`), the "Find start" button and the "Detect BPM" button (`w-[5.75rem]`, `text-sm`;
  it reads "Cancel" while a detection runs). Second row: eight 2.75 rem buttons, Add (+), Remove (-), x2, /2, Prev, "|<"
  (jump to the section start), ">|" (jump to its end: the last frame before the next section) and Next (each disabled
  one has a title that says why), then Click ("Metronome in this section"), Count In ("Count-in into this section") and
  the status ("Section 2 of 3 · 93 BPM", or "No tempo"). The message line is an ordinary `min-h-5` span below (single
  line, `w-0 min-w-full truncate` so that a long text never widens the group, with the full text as tooltip; the priority
  is "Finding the start...", then the detecting text, then the error, then the note). An invalid BPM's note takes the
  message's place (destructive colour), so the title row keeps its height.
- Section toggles: Click and Count In are filled amber when on. A new section starts with Click off (the first BPM, Autodetect, the BPM box, Add) and Count In off;
  sections saved before keep their setting. Count In is enabled for every section, the first included (a count-in before the
  first section is the six count-in ticks at its tempo before the song starts); both are disabled when there is no BPM ("Type a
  BPM first"). Which beats click is decided by the section flags alone.
- Play count-in: Play from paused or stopped counts in (six ticks over 4 beats at the tempo of the section under the
  playhead, then the audio half a beat after the last tick; the same pattern as the export count-in) when that section has Count In on. The music always starts on a beat:
  from a start between two beats the playhead moves to the next beat and the count-in is placed before it, so that beat is
  beat 4, half a beat after the last tick (the same for a loop starting between beats); elsewhere Play starts at once. A loop's Play counts in only
  with the loop's own Count-In. Older files are migrated: a track whose old Metronome was Off is silent (all section
  Click and Count In off), one whose old Count In was on gets Count In on its first section.
- Loops group (two rows). Row 1: the "Loops" title, Prev, `+`, the loop box, `-`, Next (4 px gaps), then `>`, bar1,
  the progress slider, bar2, `<`. Row 2: Play/Stop, Loop On, Count-In, the training button (below), "To Tascam" and its
  folder button, then a status of up to two lines. `+` at the playhead makes a complete loop at once: it ends at the next
  section change, or at the track end in the last section (or when nothing follows), so Play works straight away; `<` at
  or before the loop start is refused with a message. During a speed-training run the status shows "Training 70 % · 2/4"
  (speed and repeat of the pass, "· 3" without a total at the end speed).
- Speed group (gui-player-speed), the Playback pane's second line: the label "Speed", `-` ("Slower") and `+`
  ("Faster") buttons (3.5 rem wide, 5 % steps through 25, 30 ... 200), the percent box ("Speed in percent",
  4 rem), "%", Reset (back to 100 %, disabled at 100 %) and the readout of the BPM being played ("120 BPM"; the
  tempo of the section under the playhead times the speed; empty without a tempo). The box takes a whole number from 25
  to 200: Enter commits, Escape or leaving with a bad value drops the edit; a bad value (20, 250, text) is refused,
  the box gets a red border and the readout place shows "25-200 %" (nothing moves). The keys `[` and `]` step
  slower and faster (who keeps which key: see the gui-tablatures bullet). All of it is disabled
  with a title that says why while a speed-training run is active (stop the loop first); `[` and `]` are refused then too. The pitch stays the same.
  Narrow panes (1024x640 with the tree shown, 412 px) wrap the group onto a second line inside the pane rather than
  clip it.
- Training button and popover (gui-player-speed): in the second Loops row, after Count-In, a button whose visible label is
  "Train..." (the plan's "Training..." wrapped at the button's width; its accessible name is "Speed training
  settings"). It is disabled until the current loop is complete (title: "Set the loop end first") and filled amber
  while the loop's Training is on. It opens a non-modal popover (role "dialog", "Speed training": the Training on
  switch, Start %, End %, Step %, Repeats, a summary line, a message line and Close), 20 rem wide, to the left of
  the button (it was planned above the button, but at 1024x640 with the tree folded the 418 px popover fits neither
  above nor below the button; to the left, floating-ui only has to shift it up or down). The focus goes to the switch
  on opening; Tab order: switch, Start, End, Step, Repeats, Close, and Tab from Close closes it. A box commits on
  Enter, Tab or leaving it (a bad value shows its message and keeps the text); Escape closes the whole popover and
  drops an uncommitted edit, so does a click outside; closing by Escape, Close or Tab puts the focus back on the button.
  The frontend logs `player training-popover open ... rect=... viewport=...` (after it is placed) and
  `close via=<escape|outside|button|tab>`.
- Name box: text up to 40 characters, trimmed. Enter or leaving the box saves, Escape drops the edit. While it
  has the focus it keeps the section it was focused for (the playhead moving does not change it). An empty
  name removes the name. The Player's letter keys and Space type normally in it.
- Start / End (and the Home / End keys, which also work with the focus on the waveform, a button or the page): jump to
  the section's first beat or to its last frame (still inside the section, so pressing End again
  stays); while playing, playback continues without a gap.
- Layout, measured by the `player layout` log (overflow = scrollHeight - clientHeight of the pane): at 1280x800 with
  the tree folded the pane is 965 px wide, Sections, Loops and Playback (two lines since the Speed group) are each 929 px
  wide, one below the other, and nothing scrolls (overflow 0; log `overflow=0 width=965 loops_beside=0 sections_w=929
  loops_w=929 hscroll=0 playback_w=929 tascam=797,530 tascam_folder=887,530`; `hscroll` is the pane's `scrollWidth -
  clientWidth`, `playback_w` the Playback pane's width, `tascam` / `tascam_folder` the centres of the two export
  buttons). Measured positions there (window coordinates):
  Sections title row y 287 (BPM x 534, name box 708, Start field 881, Find start 1092, Detect BPM 1195), Sections button
  row y 341 (`+ - x2 /2 Prev |< >| Next` at x 373 / 429 / 485 / 542 / 598 / 654 / 710 / 767, Click 836, Count In 933),
  Loops rows y 467 (`+` x 504, `>` 770, `<` 1219) and 530 (Play/Stop x 384, Loop On 476, Count-In 585, Train... 689,
  To Tascam 797, folder 887),
  To start/Rew/Play/FF row y 629 (To start x 398, Rew 489, Play 585, FF 672), time box x 777 (y 628), position slider x 860 to 1247,
  Speed row y 695 (`-` x 451, box 528, `+` 633, Reset 713, readout from 763).
  With the tree shown (pane 668 px, groups 632 px) the pane scrolls by 234 px; at 1024x640 it scrolls by about 331 px
  (tree folded, groups 673 px) and 891 px (tree shown, groups 376 px), where the rows wrap. `hscroll` is 0 in all four
  cases. The training popover at 1280x800 tree folded is at about x 280-637, y 136-560; at 1024x640 (the pane scrolled to
  its end) at about x 284-636, y 15-433: inside the window.
- (gui-play-backing-track, task 17) Player layout. Left the shared track tree (20 rem, Ctrl+L folds it to
  a rail), right the pane: the header row ("Play:" dropdown 15 rem wide, then the title), the tablature box
  (it gives way first), the waveform (5 rem), then the control bar described above. Nothing moves when
  state changes: the pane's messages are in the header row, and the groups have their own status and
  message lines (the box, the header and hiding the panels: see the gui-tablatures bullets).
- Toggle buttons that are on (section Click and Count In, Loop On, loop Count-In) are filled amber
  with dark text in both themes. The `bg-amber-500!` form is needed because the outline button variant
  sets its own dark-theme fill. Waveform marks use `--primary` (amber); the current loop is solid, the
  others 55% opacity, a loop without an end is a start line only; the playhead is a 1 px foreground line.
- Player keys: the table and who keeps which key are in the gui-tablatures bullets; besides them Ctrl+L folds
  the tree and Ctrl+F searches. With the waveform focused, Left and Right move the selected change, not the
  loop.
- Known limits: at 1024x640 the controls need scrolling (the pane scrolls by 891 px with the tree
  shown), and the unfilled part of the position slider is faint in the light theme (the slider is
  shared with the Editor).
- (gui-export) Export view. Left the shared track tree (read-only, the same selection as the other views),
  right the pane: Band, Album and Title as read-only rows, the source line and the count-in line, a
  bordered group "Export..." with three 3.25 rem buttons ("to BOSS RC-5" with its "Memory" box beside it,
  "MP3 file", "OGG file") and a muted reason line for a disabled state, then the job area (reserved
  height): while running a progress bar with Cancel (the focus moves to Cancel) and "Exporting <title> to
  <path> - 42 %"; afterwards "Written to <path>." (RC-5: plus the eject sentence), or, in the accent
  colour, "Export failed: <message>"; "Export cancelled; nothing was written." Buttons are disabled for a
  band or album row, a track without a usable backing or tempo map, and while an export runs. Overwriting
  asks first (Replace the existing file ...? focus on No). Measured: no vertical overflow at 1280x800; at
  1024x640 (tree shown) the Memory box wraps below its button and the count-in line takes two lines.
- (gui-export-info) Export info. The Library track pane (read-only, never editable) gets one extra
  row after Modified for each kind that was exported, and none for a kind that was not: "RC-5"
  (`memory 7 (2026-10-24 18:30)`), "MP3" and "OGG" (`<path> (2026-10-24 18:30)`); the time is local
  time, `YYYY-MM-DD HH:MM`. The Export view shows a muted "Last: memory 7, 2026-10-24" line (RC-5: under its button;
  MP3 and OGG: one under the other below their two buttons) only for a kind that was exported, with the path breaking
  anywhere so a long one wraps inside the pane (shortened since gui-export-tascam, below). When the export succeeded
  but the record could not be saved, an accent-colour line under the result tells why (the file is written anyway).
  The Memory box follows the selected track (its recorded RC-5 memory, else the last one used plus one); a refill
  after an export shows the memory just used. Measured: at 1280x800 the Export view has no overflow with all three
  "Last:" lines. The "Last:" lines have reserved heights (one line for RC-5, four for MP3 and OGG together), so the
  buttons sit at fixed y positions whatever the text; at 1024x640 the Memory box sits under its button and the pane
  scrolls. In the Library the rows are at the end of the scrolling field list.
- (gui-export-rc5-quick) Quicker RC-5 exports. The RC-5 block has a reserved "To:" row (min height 2 rem)
  between the button row and its "Last:" line, so the MP3 and OGG buttons sit 36 px lower than before and never jump.
  It is empty until an RC-5 export has succeeded in the current visit of the Export view; then it reads
  "To: <folder>" (breaking anywhere, wrapping inside the pane) with a small "Change..." button after it
  (disabled while an export runs or a dialog is open; it comes right after the Memory box in tab order).
  From then on "to BOSS RC-5" skips the folder dialog and writes to that folder, as long as it still exists
  and holds `ROLAND/`; otherwise the dialog opens. The overwrite question is still asked. "Change..." only
  picks the folder for the next exports (a refused folder shows "Folder not changed: ..."). The skip ends
  when the view is left, on a failed or cancelled export, or when the dialog is cancelled; MP3 and OGG
  always ask. Measured (pane `overflow` / `hscroll`, with the "To:" row filled and a result line shown):
  1280x800 overflow 0, hscroll 0; 1024x640 overflow 0, hscroll 0 (the Memory box wraps below its button and
  the long path takes two lines there).
- (gui-export-slow-count-in) Slow count-in switch. Under the count-in line sits a row with a switch and the label
  "Slow count-in (half tempo)" (min height 1.5 rem); it adds 28 px, and the "Export..." group and everything below it move
  down by that much. The switch is per track and saved at once (key `exports.slow_count_in` in `track.json`, removed
  again when it is off). It is disabled when the track has no count-in (no tempo, no mix) or is not available, while an
  export runs or is being prepared, while the overwrite question is open, and while a save is in flight. The count-in line
  reads "Count-in: 4 beats at 120 BPM, after 2.0 s of silence (adds 4.0 s)", and with the switch on "Count-in: 4 beats at
  60 BPM (half of 120), after 4.0 s of silence (adds 8.0 s)"; it fits one line at 1280x800 and wraps to two at 1024x640.
  To pay for the row, the pane gap went from 1 rem to 0.75 rem, the group gap from 0.75 rem to 0.5 rem and the three export
  buttons from 3.25 rem to 2.75 rem tall. The `export layout` probe now measures the scrolling section around the pane
  (before, it measured the pane itself and always read 0, so the earlier "overflow 0" values were not real; the real value
  before this change was about 7 px with a result line). Button centres at 1280x800 (window coordinates, "To:" row and
  result line included): to BOSS RC-5 (748, 308), Memory box (971, 308), MP3 (748, 434), OGG (748, 542), switch (655, 216).
  The bottom padding of the "Export..." group went from 1 rem to 0.75 rem so that the section fits at 1280x800 (the
  button positions above do not change). Measured (scrolling section `overflow` / `hscroll`): 1280x800 overflow 0,
  hscroll 0. At 1024x640 (the minimum window size) the Export pane scrolls vertically, by 230 to 244 px, with no
  horizontal scroll (hscroll 0); other views scroll there too.
- (gui-export-rc500) BOSS RC-500 export. The "Export..." group is a grid of four blocks, inside a container query: one
  column below 576 px of group width, two columns above (order RC-5, RC-500, Tascam, then MP3 and OGG sharing the
  fourth block; at 1280x800 RC-5 and RC-500 side by side, the Tascam and the two file buttons under them). The "to
  BOSS RC-500" button (11 rem wide like the others) has a "Track 1 / Track 2" radio group beside it (Track 1 default),
  then the Memory box with Change... and a text-only "To:" row, as for the RC-5; the "Last:" line reads "Last: memory
  7, track 2, 2026-11-08". The RC-500 has its own quick folder, memory and track, remembered in settings apart from
  the RC-5's; both follow the track's recorded export (else the last used plus one). The Library track pane lists an
  "RC-500" row ("memory 7, track 2"). Measured centres at 1280x800 (window coordinates, from the `export geometry` log
  line; guarded in `export_view_buttons`; as they are since gui-export-tascam, with the count-in text on two lines; on
  one line, everything below it sits about 22 px higher): RC-5 (739, 313), RC-5 Memory (761, 362), RC-500 (1045, 313),
  RC-500 Memory (1067, 362), Track 1 (1158, 299), Track 2 (1158, 326), Tascam (739, 493), its "Change..." (884, 493),
  MP3 (1025, 493), OGG (1173, 493), slow switch (655, 225). Measured overflow / hscroll (every "To:", "Last:" and
  result line shown): 1280x800 overflow 0 (pane width 668), hscroll 0; 1024x640 overflow 487 (width 412), hscroll 0
  (single column, the pane scrolls vertically, allowed). Leaving the Export view ends the quick folders of both
  devices, as before. No overflow lever was needed.
- (gui-first-beat) Player waveform: the part before the first beat is dimmed (the background colour at 60 % over
  it). The first bar is drawn like the other bars, also at 0:00, with its BPM label to its right; it is dragged
  and moved by keys like the others, and its readout reads "+N/64 beat (time) from the found start". The "Find
  start" button is with the Start controls on the Sections group's title row (a smaller text) and is disabled outside
  the first section ("Find start works in the first section"); its message line
  says "Finding the start..." while it runs and then "First beat at 0:01.200" (the time found); errors use the
  destructive text colour.
- (gui-first-beat-tuning) Keyboard readout: a key on the focused waveform (Left / Right, with Shift) shows the same
  readout as a drag ("+N/64 beat (time) from the found start", top left of the waveform; in the Editor's Mix waveform
  too) and keeps it 1.5 s after the last key; it is gone at once on blur. The "Start" field (Sections title row) takes the
  offset of the section under the playhead in 1/64 beats, "+10", "-8" or "10": Enter applies it, clamped like a drag (the
  field then shows the value really applied), Escape drops the edit, and leaving the field applies it; text that is not
  a whole number is refused with "Type a whole number of 1/64 beats, like +10 or -8" in the message line (destructive
  colour) and nothing moves. Prev / Next go to the start of the previous / next section and behave like "|<" while
  playing (playback goes on, no count-in); Prev is disabled in the first section ("This is the first section") and Next
  in the last ("This is the last section").
- (gui-section-bpm-detect) The "Detect BPM" button ends the Start controls, after Find start, with the unit as "/64"
  and the time in `text-sm` (at 1280x800 tree folded: title row y 287, Find start x 1092, Detect BPM x 1195). It acts on
  the section the pane shows (the one under the playhead, or the one selected on the
  waveform, from its start) and is never disabled because the playhead is elsewhere. Disabled titles, first that
  applies: "Type a BPM first", "This track's Player settings are read-only", "Finding the start...". While it runs the
  same button reads "Cancel" (title "Detecting the BPM...", enabled; the Detect action is unavailable meanwhile) and
  the message line says "Detecting the BPM from 0:10.5 - 0:17.8..." (with "(waiting for the edge-AI server)" while the
  server works). The status after a run has three forms: "BPM 100.0 -> 93.4, detected from 0:10.5 - 0:17.7", "BPM 93.4
  -> 186.8 from 0:10.5 - 0:17.8, about twice: try /2" and "..., about half: try x2" (the real text uses the arrow and
  the multiplication and division signs). A piece under 1 bar, a server that cannot be reached and "No steady beat" are
  errors in the message line (destructive colour). Cancel is immediate: the section keeps its BPM and nothing is applied
  later. A section moved, removed or retyped during the run, or another track opened, drops the result; for an edited
  section the note says "The section changed during the detection; its BPM was left as it was".
- (gui-import-normalize) Every import first has a Normalizing step. On the source page (single file or URL) it is the
  text "Normalizing the audio..." with a determinate progress bar (`aria-label` "Normalizing the audio") and Cancel
  below it, in the place of the Preparing step; in a directory import the same text, bar and the batch's own Cancel
  are in the batch progress (the footer says "File 2 of 3: Normalizing the audio..."). The edit pane shows the result
  as a read-only "Loudness" row after Source and Length, in the same grid, before Extract. The five texts, with no
  final full stop: "Normalized to -14.0 LUFS (gain +6.0 dB)", "Normalized to -16.2 LUFS (gain +3.1 dB, limited by the
  -1 dBTP peak ceiling)", "Already at -14.0 LUFS; not changed", "Already at the -1 dBTP peak ceiling (-15.3 LUFS); not
  changed" and "Too quiet or too short to normalize; imported as is". The batch list line of
  a saved file is "<name>: saved as <title>; <loudness text>" (followed by the dropped-stems note, if any). At
  1024x640 the edit pane scrolls, as before; the Loudness row sits above Extract and is reached by scrolling.
- (gui-loop-export-tascam) Export a loop to the Tascam.
  - **Groups:** Sections and Loops are each the full width, one above the other, two rows each (above). "To Tascam"
    (outline, 6.5 rem wide, so nothing moves when it reads "Cancel") is in the second Loops row after Train..., followed
    by a folder button (2.75 rem, `folder` icon, label and title "Choose another Tascam folder", disabled while an export
    runs). Both rows of buttons keep their sizes.
  - **Button states:** disabled titles, first that applies: "Open a track first", "Set the loop end first", "An export is
    running". While a Tascam export runs it reads "Cancel"; the second click of a double click does not cancel.
  - **Status beside the button** (up to two lines): the loop error, else "Exporting... 42 %" ("Exporting track... 42 %"
    for a whole track started in the Export view), else the Training progress,
    else "Export done", "Export failed" (destructive colour) or "Export cancelled". The end of a track export is not told
    in the Player.
  - **Full text** in the header row (`role="status"`, or `alert` and destructive colour for errors; up to two lines alone
    with the panels shown,
    else one line, full text as tooltip): "Written to <path>. Eject the Tascam before you unplug it.",
    "Export failed: <message>", "Export cancelled; nothing was written.", "Tascam folder: <path>", "Folder not changed:
    <message>". Selecting another track clears it.
  - **Folder and question:** the first export opens "Choose the Tascam drive (the folder that holds MUSIC)"; afterwards
    the remembered drive is used without a dialog while it still holds `MUSIC`. An existing file is only replaced after
    the Yes/No question, which names the path; leaving the view answers No.
  - **Export view:** a running loop export shows its progress and Cancel there and disables its buttons, but its result
    is told in the Player only.
  - **Wide windows:** a container query on the Player's control area (1760 px) puts Sections and Loops side by side, with
    equal heights: from a window of 2111 CSS px with the tree folded (about 2408 with it shown, computed). At 2560x1600
    tree folded: Sections 1145, Loops 1055, Playback 2209 px, `loops_beside=1`, To Tascam at (1951, 1388), the folder
    button at (2041, 1388). Display scaling counts: 2560x1600 at 200 % is 1280x800 CSS px, so the groups are stacked.
- (gui-export-tascam) Export a whole track to the Tascam from the Export view.
  - **Layout:** the second row of the "Export..." group is Tascam | MP3 and OGG. "to Tascam" (the size of the two looper
    buttons) has "Change..." (small, outline) beside it, then "To: <drive>" and its "Last:" line. "MP3 file" and "OGG
    file" share the other column's width, with their two "Last:" lines under them. To pay for the taller row, the gaps
    between the pane's blocks, the Band / Album / Title rows and inside the group are smaller; no text or button is. A
    sixth destination needs another layout.
  - **Drive:** the one the Player's "To Tascam" uses. "To:" and "Change..." show only while there is a drive in use;
    without one "to Tascam" opens the folder dialog. A refused "Change..." shows "Folder not changed: ...".
  - **Result:** as for the other exports, "Written to <path>. Eject the Tascam before you unplug it."; an existing file
    is only replaced after the Yes/No question.
  - **"Last:" lines** of Tascam, MP3 and OGG take two lines at most. The Tascam's path is shown without
    `MUSIC/backing/`. A path over 50 characters loses the end of its folder part and, when that is gone and it is still
    too long, the end of the file's name before the extension; the whole text is the tooltip.
  - **Library:** a "Tascam" row after "RC-500", with the path on the drive (`MUSIC/backing/...`) and the time. The
    Tascam, MP3 and OGG rows are single-line read-only fields; a long value is cut at the right edge.
  - **Measured:** the button centres and overflow are in the gui-export-rc500 bullet.
- (gui-tablatures, task 10) Measured heights of the Player's tab box at 100 %, window pixels (rows of the test file
  `band.gp`; `player_tablature` writes them to `target/gui-shots/tab-layout.txt`). States: A panels shown, B Sections
  and Loops hidden, C all hidden. Header 59 px in A and B, 45 px in C.

  | Box height, rows shown | 1280x800, tree folded | 1280x800, tree shown | 1024x640, tree folded | 1024x640, tree shown |
  |---|---|---|---|---|
  | A | 58, none | 56, none; scrolls 250 | 56, none; scrolls 379 | 119, none; scrolls 934 |
  | B | 390, 2 rows | 345, 2 rows | 250, 1 row; scrolls 65 | 313, 1 row; scrolls 263 |
  | C | 669, 4 rows | 669, 4 rows | 509, 3 rows | 509, 2 rows |

  A wheel notch is one row in every window size.
- (gui-tablatures) **Tablature box.** It takes the space between the header row and the waveform, with a solid
  border (test id `tab-box`). Its top row (controls 2.75 rem high): the file dropdown (as wide as the name while the row has room, else cut with the full name as title), "Add tablature", the lane
  dropdown (only with more than one lane), `-`, the zoom in percent and `+` (50 to 200 % in steps of 10, one zoom for all tabs, kept after a restart), the sync
  button (see the gui-tablature-sync bullets), and at
  the right "Hide panels" / "Show panels" and "Hide all" / "Show all". Without a tab the row reads "No tablature
  for this track." with "Browse...". By box width, buttons become icons with the same label and title: "Add
  tablature" below 56 rem, the sync button and the hide buttons below 50 rem; below 26 rem the row wraps into two. "Browse..." and "Add tablature" are disabled while
  the Library edits the track (title "Finish editing the track in the Library first").
  - Under the top row are whole rows of the tab only, tablature with rhythm marks. The wheel moves one row per
    notch, Page Down / Page Up by what fits; zoom, resizing and hiding keep the first bar of the top row in the top
    row (a synced tab that follows the music shows the cursor's row there instead). With no room for one row the box says "No room for a row of the tab." and what helps (if there is room for
    that line): "Hide the panels (H) or zoom out.", with panels hidden "Hide all (H) or zoom out.", with all hidden
    "Zoom out."; with the panels shown, "Hide panels" is amber.
  - A file that cannot be shown stays in the dropdown; the box says why in the destructive colour (in the header
    row when the box has no room for text).
  - After Browse or Add, when no row fits, the panels are hidden, so that the new file is seen.
  - alphaTab draws its logo in the first row of longer songs. It stays complete and uncovered.
- (gui-tablatures) **Hiding panels**, remembered for all tracks. A: all panels shown. B "Hide panels": Sections and
  Loops are gone. C "Hide all": also the waveform and Playback. With panels hidden the rows area is at least
  10.75 rem high, so the pane may scroll in small windows (see the measured heights above).
- (gui-tablatures) **Header row**, a fixed height per state, so a message never moves the tab. A (59 px): "Play:",
  the source dropdown, then the title. B (59 px): the dropdown and the loop status ("Loop 2/5", its times, the chips
  Loop On, Count-In, Train with the running speed, Click); the title on the second line. C (45 px): playing or
  paused, position and duration, speed, then the loop status; the title on the second line. Chips are always there,
  amber when on. Below 50 rem the loop's times and the duration are left out.
  - All messages of the Player are here, in place of the title: loading, load and audio errors, `player.json` and
    `tablature.json` notes, the export result, Browse / Add errors, the tab sync's result, errors and notes and,
    while their panel is hidden, what Sections,
    Loops or Playback would say. One message in A takes up to two lines; otherwise one line, joined with " · ".
    The tooltip has the whole text.
- (gui-tablatures) **Player keys** (the same list opens with `?`). They work with panels shown or hidden.

  | Key | Does |
  |---|---|
  | Space | play / pause |
  | S | stop: pause and go to the start |
  | `,` / `.` | Rew / FF 5 s |
  | `[` / `]` | slower / faster |
  | Backspace | speed back to 100 % |
  | P | play / stop the current loop |
  | L, Shift+L | Loop On |
  | C | Count-In of the loop |
  | T | Train on / off, with the loop's settings (else 70 to 100 %, step 5, 2 repeats) |
  | Left / Right | previous / next loop |
  | N | new loop |
  | B / E | mark the loop's start / end |
  | Home / End | start / end of the section |
  | M | metronome of the section |
  | `+` (or `=`) / `-` | zoom the tab (only while a tab is shown) |
  | Page Up / Page Down | move through the tab (only while a tab is shown) |
  | D | synced tab: the bar at the cursor starts here |
  | U | synced tab: undo the last point |
  | F | synced tab: follow the music |
  | 1 ... 9, 0 | go to the bookmark |
  | Ctrl + digit | set or move the bookmark to what is heard |
  | Ctrl + Shift + digit | delete the bookmark |
  | H | hide all / show all |
  | `?` | the list of keys |

  Matched by the character, not the key's position: AltGr works for `[` and `]`, and Shift is ignored for
  punctuation. Letters work with Caps Lock. Only zoom and paging repeat while held. Apart from the bookmarks nothing acts with Ctrl, Alt or
  Meta. A key does nothing where its button is disabled.
  - **Who keeps which key.** A focused control keeps only the keys it uses; the rest go to the Player.

    | Focus on | Keeps |
    |---|---|
    | text field, dialog, popover, open list | everything |
    | button, link, checkbox, switch | Space, Enter |
    | radio button | Space, Enter, arrows |
    | closed dropdown | Space, Enter, arrows, Home, End |
    | slider | arrows, Home, End, Page Up / Down |
    | waveform | arrows, Enter, Delete, `a` |
    | track tree | arrows, Home, End, Enter, Page Up / Down |

  - A mouse click on a button gives the focus away (not one that opens a popover or list), and so does closing a
    dropdown, so that Space plays again. A button reached with Tab keeps Space.
- (gui-tablature-sync) **Sync button**, after the zoom. One button of fixed width (8 rem; an icon button below
  50 rem of box width), so that the progress moves nothing:

  | State | Text | Title | A click |
  |---|---|---|---|
  | not synced | "Sync tab", amber outline | "Sync tab", or why the stored sync is not used | starts the sync |
  | running for this tab | "Cancel 45 %" (icon button: "45 %") | "Cancel" | cancels |
  | synced | "Sync" with a chevron | "Synced with the recording" | opens the panel |
  | synced, not following | "Follow" | "Follow the music" | follows again |

  "Sync tab" and "Sync" are disabled, with the reason as title: "Finish editing the track in the Library first",
  "Another sync is running.", "The tab cannot be shown.", "This track has no audio.", or why the tab's notes cannot
  be compared (over 30 minutes, too many bars or notes, a tempo outside 10 to 1000 BPM). Playback goes on during a
  sync. Another track or view does not stop it: it saves to its own track, and its message shows when that tab is
  on the screen.
- (gui-tablature-sync) **Messages** of the sync are in the header row. After a sync: "Synced: 203 bars. In this lane
  4 have red notes." ("1 has", "no bar has"), then, where they apply, "The tab is written 1 semitone higher than the
  recording." and "Few instruments to compare: check it by ear." (the panel repeats all three; the message goes
  when the panel is opened). Errors there include "This tab does not fit the recording. Nothing was saved.",
  "Nothing in this tab can be compared with the recording.", "The track was changed meanwhile. Sync again.", "The
  recording is longer than 20 minutes." and "Bar 17 cannot start here: bar 12 is set to 0:42.3."; a stored sync
  that is not used says "The recording has changed. Sync again." or "This sync was made by a newer version." A sync
  after a change of the recording keeps the points set by hand when the files are still FLAC of the same length and the sync does not go from the
  full audio to stems or back;
  else, or for a point that no longer fits, the result line adds "2 points set by hand were not kept: the recording
  has changed." ("1 point set by hand was not kept: ...").
- (gui-tablature-sync) **Panel** (26 rem popover under "Sync"): the result lines; "Set by hand:" with one line per
  point ("bar 96 (2nd time)  2:51.020") and a remove button (title "Remove this point"); "D: the bar at the cursor
  starts here. Shift + click: that bar. U: undo."; "For an exact point, pause and turn the mouse wheel over the time, with Shift for 0.01 s."; a switch
  "Follow the music"; and "Sync again". With points set by hand, "Sync again" asks ("2 points were set by hand."):
  Cancel (focused), "Remove them", "Keep the 2 points" ("Remove it", "Keep the point" for one).
- (gui-tablature-sync) **Colours.** Red fret numbers (`#ff5c5c` dark, `#dc2626` light) mean "look here". One red for
  two things, told apart by the pointer's title over the bar: single chords of the shown lane whose pitch is not
  heard ("Not heard in the recording", guitar and bass lanes only), and all notes of a bar that may be at the wrong
  time, is followed by a part that is not in the tab, or is not in the recording ("May be out of time"; the last:
  "This bar is not in the recording. Shift + click: it starts here."; for a repeated bar with one pass not in the
  recording, its notes are red too and the title says "One of its repeats is not in the recording."). **No red does not mean right**: a riff matched
  one repeat early or late sounds the same, a single wrong note among right ones is usually missed, and in tests with
  altered tabs only a fifth of the bars that came out wrong were marked. In a repeat a bar shows the colours of the
  pass being played, else of the pass a click would go to. Dead notes are red only with their whole bar. Bar numbers
  stay amber.
- (gui-tablature-sync) **Cursor** (only after a sync): a 3 px blue line over the staff and a light tint on the bar
  (`#38bdf8` dark, `#0284c7` light). It shows what is heard, moves evenly in time from beat to beat, waits at the
  start position during a count-in, stands while paused, waits at the end of a bar that is followed by a part
  not in the tab, and is absent before the first and after the last bar. A point set by hand is a small blue triangle
  under the bar line. The notes to play now have a blue box behind them, one for a chord, for as long as they sound (a tied
  note keeps the number it is held from lit, if that is in the same row; of a chord that is only partly held, the held and the new notes get a box each), whatever the
  Player's source is (also when the backing track leaves that guitar out). Cursor, tint, boxes and triangles lie **under** the row's drawing, so alphaTab's logo stays complete.
- (gui-tablature-sync) **Following.** The row being played is on top, also at the end of the tab. The wheel or Page
  Up / Down while it plays stops the following (the button reads "Follow"); `F`, that button, the panel's switch, a
  click on a bar, a new sync or the next Play follows again. Paused, one can always look around.
- (gui-tablature-sync) **Clicks** on a synced tab (before the sync a click only says to press "Sync tab"): a bar plays from its start, in a repeat the pass
  nearest to the present position; a bar that is not in the recording does nothing. **Shift + click** sets "this bar
  starts here" at what is heard, and `D` does it for the bar line nearest to the cursor; without a cursor (before the
  first bar, after the end) `D` does nothing, Shift + click still works. In a repeat with a time for one pass only,
  Shift + click takes the other when what is heard is nearer to where that one belongs and more
  than half a bar from the start of the one with a time. `U` takes back the last
  change of a point made since the tab was opened or last synced. A point is exact; the bars between its
  neighbouring points are matched again. For an exact one, pause, move the position (mouse wheel over the time box,
  100 ms a notch, 10 ms with Shift; the panels must be shown, "Hide all" takes the box off the screen) and press `D`
  or Shift + click.
- (gui-player-bookmarks) **Bookmarks**, ten per track. Digits are matched by the key's position, so they work in every layout; the numeric
  keypad has none. On a French keyboard 6 needs Shift, because `-` zooms the tab. On the waveform: violet triangles (`#a78bfa` dark,
  `#7c3aed` light) at the top, 24 px, the tip at the exact place; close ones lean so that every number can be read and clicked. Click
  jumps, drag moves, the right button offers "Delete bookmark N". The triangle wins over a section bar under it; below it the bar can be
  dragged as before. On the synced tab: the number in a violet box above the bar, under the drawing. With everything hidden the header
  row says for 3 s what was set, moved or deleted. A bookmark is a moment of the recording and goes to the nearest beat; when the tempo
  is changed it takes the nearest new beat. A bookmark after the end of a shorter source is not drawn, and its key says so.
