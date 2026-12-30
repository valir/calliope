// The sync state alone: points with undo, and answers that come late.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import type { SyncEvent, SyncState, SyncView } from './ipc';
import { lib, resetLibrary } from './library-state.svelte';
import { PLAYER_FIXTURE_TRACKS } from './fixture-tracks';
import { openTab, type TabFile } from './tab-sheet';
import { resetTab, tab } from './tab-state.svelte';
import {
  loadSync, resetTabSync, setPoint, startSync, syncMessage, syncView, tabSync, undoPoint,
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
