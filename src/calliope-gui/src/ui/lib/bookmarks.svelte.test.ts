// The bookmarks' queue and texts (gui-player-bookmarks plan 2.5).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { waitFor } from '@testing-library/svelte';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { ui } from './app-state.svelte';
import { bm, deleteBookmark, jumpBookmark, setBookmark } from './bookmarks.svelte';
import { PLAYER_FIXTURE_TRACKS } from './fixture-tracks';
import type { BookmarkAction, PlayerSnapshot, PlayerTransport } from './ipc';
import { resetLibrary } from './library-state.svelte';
import { playerMessages } from './player-messages.svelte';
import { pl, resetPlayer, syncSelection } from './player-state.svelte';

const [practice, other] = PLAYER_FIXTURE_TRACKS;
const idle: PlayerTransport = {
  playing: false, counting_in: false, resume_pending: false, position_ms: 0, heard_ms: 0, loop_playing: false,
  bpm: 0, played_bpm: 0, speed_pct: 100, tempo_index: null, training: null,
};

let calls: [string, Record<string, unknown>][];
let marks: PlayerSnapshot['bookmarks'];
/** The place a set gets. */
let heard: number;
let refusal: string;
/** Held back answers of `player_bookmark`, while not null. */
let held: (() => void)[] | null;

const of = (cmd: string) => calls.filter((c) => c[0] === cmd).map((c) => c[1]);
const sent = () => calls.map((c) => c[0]).filter((c) => c.startsWith('player_'));
const logs = () => of('frontend_log').map((c) => String(c.message));
const shown = () => playerMessages().filter((m) => m.testid === 'bookmark-note').map((m) => [m.text, m.error]);
const flush = () => new Promise((r) => setTimeout(r, 0));

function snapshot(id: string): PlayerSnapshot {
  return {
    id, title: 'T', sources: [], source: 'backing:backing', duration_ms: 200000, sample_rate: 44100, peaks: [], mode: 'time',
    tempo: { beats_per_bar: 4, segments: [], multi: false }, speed_pct: 100, loops: [], current_loop: null,
    loop_message: null, transport: { ...idle }, note: null, read_only: false, bpm_detect: null,
    bookmarks: marks.map((b) => ({ ...b })),
  };
}

async function open(track = practice) {
  syncSelection(track);
  await waitFor(() => expect(pl.status).toBe('active'));
  await flush();
  calls = [];
}

beforeEach(async () => {
  calls = [];
  marks = [];
  heard = 61500;
  refusal = '';
  held = null;
  ui.playerHidden = 'all';
  resetLibrary();
  resetPlayer();
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    calls.push([cmd, a]);
    if (cmd === 'open_player') return snapshot(a.id as string);
    if (cmd === 'player_bookmark') {
      const answer = (): PlayerSnapshot => {
        if (refusal) throw new Error(refusal);
        const action = a.action as BookmarkAction;
        marks = marks.filter((b) => b.n !== action.n);
        if (action.kind === 'set') marks.push({ n: action.n, ms: action.ms ?? heard });
        return snapshot(a.id as string);
      };
      return held ? new Promise((done) => held!.push(() => done(answer()))) : answer();
    }
    if (cmd.startsWith('player_')) return { ...idle };
    return null;
  });
  await open();
});
afterEach(() => {
  vi.useRealTimers();
  clearMocks();
  resetPlayer();
  ui.playerHidden = 'none';
});

describe('bookmarks', () => {
  it('a jump directly after a set waits and goes to the new place', async () => {
    marks = [{ n: 3, ms: 1000 }];
    pl.snap!.bookmarks = [...marks];
    held = [];
    void setBookmark(3, null, 'key');
    const jump = jumpBookmark(3, 'key');
    await flush();
    expect(sent()).toEqual(['player_bookmark']);
    held[0]();
    await jump;
    expect(sent()).toEqual(['player_bookmark', 'player_jump']);
    expect(of('player_bookmark')).toEqual([{ id: practice.id, action: { kind: 'set', n: 3, ms: null } }]);
    expect(of('player_jump')).toEqual([{ id: practice.id, position: 61500, beat: false }]);
    expect(logs()).toContain('player bookmark set n=3 ms=61500 via=key');
    expect(logs()).toContain('player bookmark jump n=3 ms=61500 via=key');
  });

  it('what waits when another track is opened sends nothing', async () => {
    held = [];
    void setBookmark(1, null, 'key');
    const waiting = [setBookmark(2, null, 'key'), jumpBookmark(1, 'key')];
    await flush();
    await open(other);
    held[0]();
    await Promise.all(waiting);
    expect(sent()).toEqual([]);
    expect(bm.note).toBeNull();
  });

  it('a digit without a bookmark sends and says nothing', async () => {
    await jumpBookmark(4, 'key');
    await deleteBookmark(4, 'key');
    expect(sent()).toEqual([]);
    expect(bm.note).toBeNull();
  });

  it('a jump past the end only tells, also with the waveform on the screen', async () => {
    pl.snap!.bookmarks = [{ n: 3, ms: null }];
    ui.playerHidden = 'none';
    await jumpBookmark(3, 'key');
    expect(sent()).toEqual([]);
    expect(shown()).toEqual([['Bookmark 3 is after the end of this recording.', false]]);
  });

  it('tells what was done for 3 s, only while the waveform is hidden', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const says = async (done: Promise<void>, text: string) => {
      await done;
      expect(shown()).toEqual([[text, false]]);
      for (const hidden of ['none', 'panels'] as const) {
        ui.playerHidden = hidden;
        expect(shown()).toEqual([]);
      }
      ui.playerHidden = 'all';
    };
    await says(setBookmark(3, null, 'key'), 'Bookmark 3 set at 1:01.5.');
    await says(setBookmark(3, null, 'key'), 'Bookmark 3 is already at 1:01.5.');
    await says(setBookmark(3, 62000, 'mouse'), 'Bookmark 3 moved to 1:02.0.');
    await vi.advanceTimersByTimeAsync(2000);
    // A new text has its own 3 s.
    await says(deleteBookmark(3, 'mouse'), 'Bookmark 3 deleted.');
    expect(logs()).toContain('player bookmark delete n=3 via=mouse');
    await vi.advanceTimersByTimeAsync(2999);
    expect(shown()).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(shown()).toEqual([]);
  });

  it('shows a refusal as an error, also with the waveform on the screen', async () => {
    ui.playerHidden = 'none';
    refusal = 'bad position';
    await setBookmark(3, null, 'key');
    expect(shown()).toEqual([['bad position', true]]);
    expect(pl.actionError).toBe('');
  });

  it('a note goes with its track', async () => {
    await setBookmark(3, null, 'key');
    await open(other);
    expect(shown()).toEqual([]);
  });

  it('resetPlayer clears the note and the queue', async () => {
    await setBookmark(3, null, 'key');
    held = [];
    void setBookmark(4, null, 'key');
    await flush();
    resetPlayer();
    expect(bm.note).toBeNull();
    held = null;
    await open();
    await setBookmark(5, null, 'key');
    expect(sent()).toEqual(['player_bookmark']);
  });
});
