// The Player's bookmarks (gui-player-bookmarks plan 2.5): set, delete and jump, and what the header row
// tells about them.
import { frontendLog, type PlayerSnapshot } from './ipc';
import { bookmarkCall, jumpToBar, pl, resetHooks } from './player-state.svelte';
import { follow, syncView } from './tab-sync.svelte';
import { formatPosition } from './time-format';

const NOTE_MS = 3000;

export type Via = 'key' | 'mouse';

export const bm = $state({
  /** `always`: shown also while the waveform is on the screen. */
  note: null as { trackId: string; text: string; error: boolean; always: boolean } | null,
});

/** One after the other, so that a jump directly after a set finds the new bookmark. */
let queue: Promise<void> = Promise.resolve();
let noteTimer: ReturnType<typeof setTimeout> | undefined;
/** Counts up on a reset: what still waits is dropped. */
let era = 0;

resetHooks.push(() => {
  era++;
  queue = Promise.resolve();
  clearTimeout(noteTimer);
  bm.note = null;
});

/** Runs `run` in its turn, unless another track is open by then. */
function enqueue(run: (trackId: string) => Promise<void>): Promise<void> {
  const id = pl.trackId;
  const at = era;
  queue = queue
    .then(() => (at === era && id !== null && pl.trackId === id ? run(id) : undefined))
    .catch((e) => void frontendLog(`error player bookmark: ${String(e)}`));
  return queue;
}

function tell(trackId: string, text: string, always = false, error = false): void {
  clearTimeout(noteTimer);
  bm.note = { trackId, text, error, always };
  noteTimer = setTimeout(() => (bm.note = null), NOTE_MS);
}

const find = (n: number, s: Pick<PlayerSnapshot, 'bookmarks'> | null = pl.snap) => s?.bookmarks.find((b) => b.n === n);

/** `ms` null = what is heard now. */
export const setBookmark = (n: number, ms: number | null, via: Via): Promise<void> =>
  enqueue(async (trackId) => {
    const before = find(n);
    await bookmarkCall(
      { kind: 'set', n, ms },
      (s) => {
        // Rust never puts one after the end.
        const place = find(n, s)!.ms!;
        const done = !before ? 'set at' : before.ms === place ? 'is already at' : 'moved to';
        tell(trackId, `Bookmark ${n} ${done} ${formatPosition(place)}.`);
        return `player bookmark set n=${n} ms=${place} via=${via}`;
      },
      (message) => tell(trackId, message, true, true),
    );
  });

export const deleteBookmark = (n: number, via: Via): Promise<void> =>
  enqueue(async (trackId) => {
    if (!find(n)) return;
    await bookmarkCall(
      { kind: 'delete', n },
      () => {
        tell(trackId, `Bookmark ${n} deleted.`);
        return `player bookmark delete n=${n} via=${via}`;
      },
      (message) => tell(trackId, message, true, true),
    );
  });

/** As a click on a bar: playing stays playing, paused stays paused. */
export const jumpBookmark = (n: number, via: Via): Promise<void> =>
  enqueue(async (trackId) => {
    const found = find(n);
    if (!found) return;
    if (found.ms === null) return tell(trackId, `Bookmark ${n} is after the end of this recording.`, true);
    if ((await jumpToBar(found.ms, `player bookmark jump n=${n} ms=${found.ms} via=${via}`)) && syncView()) follow('bookmark');
  });
