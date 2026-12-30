// The sync state alone: points with undo, and answers that come late.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import type { SyncEvent, SyncState, SyncView } from './ipc';
import { lib, resetLibrary } from './library-state.svelte';
import { PLAYER_FIXTURE_TRACKS } from './fixture-tracks';
import { openTab, type TabFile } from './tab-sheet';
import { resetTab, tab } from './tab-state.svelte';
import { pl, resetPlayer, transportClock } from './player-state.svelte';
import {
  heardMs, loadSync, resetTabSync, setPoint, startSync, syncMessage, syncView, tabSync, undoPoint,
} from './tab-sync.svelte';

const [base] = PLAYER_FIXTURE_TRACKS;
let file: TabFile;
let calls: [string, Record<string, unknown>][];
let answer: () => SyncState | Promise<SyncState>;
let job: (e: SyncEvent) => void;

const sleep = () => new Promise((r) => setTimeout(r, 0));
const points = () => calls.filter((c) => c[0] === 'set_tab_point').map((c) => [c[1].bar, c[1].ms]);
const view = (more: Partial<SyncView> = {}): SyncView => ({
  bars: file.events!.bars.map((_, i) => 2000 * i), end: 2000 * file.events!.bars.length, holes: {}, points: {}, key: 0,
  tempo: 1, margin: 0.2, q: 0.3, weak: false, doubtful: {}, unheard: [], ...more,
});
const stored = (v: SyncView | null): SyncState => ({ view: v, note: null, running: null });

beforeAll(async () => {
  HTMLCanvasElement.prototype.getContext = () => null;
  const bytes = readFileSync(resolve(import.meta.dirname, '../../../tests/fixtures/tablature/sync.gp'));
  file = await openTab('sync.gp', new Uint8Array(bytes));
});

beforeEach(() => {
  calls = [];
  answer = () => stored(view({ points: { '3': 7000 } }));
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    calls.push([cmd, a]);
    if (cmd === 'get_tab_sync') return answer();
    if (cmd === 'start_tab_sync' || cmd === 'set_tab_point') job = (a.progress as { onmessage: (e: SyncEvent) => void }).onmessage;
    return null;
  });
  resetLibrary();
  resetTab();
  resetTabSync();
  lib.library = { root: '/r', tracks: [structuredClone(base)], problems: [] };
  tab.trackId = base.id;
  tab.file = file;
});
afterEach(() => clearMocks());

describe('points', () => {
  it('are undone one by one, back to what the tab had when it was opened', async () => {
    await loadSync();
    const done = async (p: Record<string, number>) => {
      job({ phase: 'done', view: view({ points: p }) });
      await sleep();
    };
    await setPoint(3, 7100.6);
    await done({ '3': 7101 });
    await setPoint(5, 11000);
    await done({ '3': 7101, '5': 11000 });
    expect(syncMessage()).toBeNull();

    await undoPoint();
    await done({ '3': 7101 });
    await undoPoint();
    await done({ '3': 7000 });
    await undoPoint();
    expect(points()).toEqual([[3, 7101], [5, 11000], [5, null], [3, 7000]]);
  });

  it('keeps nothing to undo of a refused one, and says why', async () => {
    await loadSync();
    await setPoint(5, 100);
    job({ phase: 'failed', message: 'Bar 6 cannot start here: bar 4 is set to 0:07.0.' });
    await sleep();
    expect(tabSync.history).toEqual([]);
    expect(syncMessage()).toEqual({ text: 'Bar 6 cannot start here: bar 4 is set to 0:07.0.', error: true });
  });

  it('need a synced tab and a free job', async () => {
    answer = () => stored(null);
    await loadSync();
    await setPoint(1, 100);
    expect(points()).toEqual([]);
    await startSync();
    await startSync();
    expect(calls.filter((c) => c[0] === 'start_tab_sync')).toHaveLength(1);
  });
});

describe('late answers', () => {
  it('asks again when a job ended while the answer was on its way', async () => {
    answer = () => stored(null);
    await loadSync();
    await startSync();
    let release!: (s: SyncState) => void;
    answer = () => new Promise<SyncState>((r) => (release = r));
    const loading = loadSync();
    await sleep();
    job({ phase: 'done', view: view() });
    answer = () => stored(view());
    release({ view: null, note: null, running: { id: base.id, name: 'sync.gp', progress: 0.9 } });
    await loading;
    expect(syncView()).not.toBeNull();
    expect(tabSync.job).toBeNull();
  });

  it('does not put a result on another tab, and ignores what comes after the end', async () => {
    answer = () => stored(null);
    await loadSync();
    await startSync();
    tab.file = { ...file, name: 'other.gp' };
    await loadSync();
    job({ phase: 'done', view: view() });
    await sleep();
    expect(syncView()).toBeNull();
    expect(syncMessage()).toBeNull();
    job({ phase: 'progress', fraction: 0.5 });
    expect(tabSync.job).toBeNull();
  });
});

describe('where the sound is', () => {
  let now = 0;
  beforeEach(() => {
    now = 10000;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    resetPlayer();
    pl.status = 'active';
    pl.trackId = base.id;
    pl.transport.playing = true;
  });
  afterEach(() => {
    vi.restoreAllMocks();
    resetPlayer();
  });

  /** A transport with this `heard_ms`, arriving now. */
  const event = (heard: number, more: Partial<typeof pl.transport> = {}) => {
    transportClock.before = pl.transport.heard_ms;
    transportClock.at = now;
    pl.transport = { ...pl.transport, heard_ms: heard, ...more };
  };
  const later = (ms: number) => ((now += ms), heardMs());

  it('runs on from the last transport at the speed, 300 ms at most', () => {
    event(1000);
    event(1100.5);
    expect(later(0)).toBe(1100.5);
    expect(later(40)).toBe(1140.5);
    expect(later(1000)).toBe(1400.5);
    event(2000, { speed_pct: 50 });
    event(2050);
    expect(later(80)).toBe(2090);
  });

  it('waits on the target of a jump, in a count-in, in a pause and without the track', () => {
    event(1000);
    // A jump, forwards or back: not run on until the next value.
    for (const target of [9000, 500]) {
      event(target);
      expect(later(80)).toBe(target);
      event(target);
      expect(later(80)).toBe(target);
    }
    event(560);
    expect(later(80)).toBe(640);
    for (const held of [{ playing: false }, { counting_in: true }, { resume_pending: true }]) {
      event(700, { playing: true, counting_in: false, resume_pending: false, ...held });
      expect(later(200)).toBe(700);
    }
    pl.trackId = 'other';
    expect(heardMs()).toBeNull();
    pl.trackId = base.id;
    pl.status = 'loading';
    expect(heardMs()).toBeNull();
  });

  it('does not show small steps back, and shows larger ones and any while paused', () => {
    event(1000);
    event(1100);
    expect(later(100)).toBe(1200);
    event(1150);
    expect(later(0)).toBe(1200);
    event(1260);
    expect(later(0)).toBe(1260);
    event(1200);
    expect(later(0)).toBe(1200);
    event(1190, { playing: false });
    expect(later(0)).toBe(1190);
  });

  it('stays in a loop that goes round', () => {
    const loop = { start_ms: 2000, end_ms: 4000, repeat: true };
    pl.snap = { current_loop: 0, loops: [loop] } as unknown as typeof pl.snap;
    event(3800);
    event(3900);
    expect(later(250)).toBe(3999);
    pl.snap!.loops[0].repeat = false;
    expect(later(0)).toBe(4150);
    pl.transport.loop_playing = true;
    event(3910);
    expect(later(250)).toBe(3999);
  });
});
