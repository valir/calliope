// The tablature box (gui-tablatures plan 2.4 to 2.7, 2.10), with the real alphaTab on our own fixtures.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import PlayerPane from './PlayerPane.svelte';
import { ui } from '$lib/app-state.svelte';
import { resetPlayer } from '$lib/player-state.svelte';
import { resetExport } from '$lib/export-state.svelte';
import { resetLoopExport } from '$lib/loop-export.svelte';
import { lib, resetLibrary, selectTrack } from '$lib/library-state.svelte';
import { chooseLane, failTab, pageTab, resetTab, tab, tabRows, zoomTab } from '$lib/tab-state.svelte';
import { PLAYER_FIXTURE_TRACKS } from '$lib/fixture-tracks';
import type { SyncEvent, SyncState, SyncView, TabView, TrackRecord } from '$lib/ipc';
import { resetTabSync, stopFollowing, syncRed, tabSync } from '$lib/tab-sync.svelte';

const fixture = (name: string): ArrayBuffer =>
  new Uint8Array(readFileSync(resolve(import.meta.dirname, '../../../../tests/fixtures/tablature', name))).buffer;

// The size of the area below the top row; jsdom has no layout.
let size = { width: 911, height: 620 };
const observers = new Set<Observer>();
class Observer {
  target: Element | null = null;
  constructor(private callback: ResizeObserverCallback) {}
  observe(el: Element) {
    if (el.getAttribute('data-testid') !== 'tab-area') return;
    this.target = el;
    observers.add(this);
    this.report();
  }
  report() {
    this.callback([{ target: this.target!, contentRect: size } as unknown as ResizeObserverEntry], this as never);
  }
  unobserve() {}
  disconnect() {
    observers.delete(this);
  }
}
function resize(width: number, height: number) {
  size = { width, height };
  observers.forEach((o) => o.report());
}

beforeAll(() => {
  globalThis.ResizeObserver = Observer as unknown as typeof ResizeObserver;
  HTMLCanvasElement.prototype.getContext = () => null;
});

const [base] = PLAYER_FIXTURE_TRACKS;
const track = (n: number, tablatures: string[]): TrackRecord => ({
  ...base, id: `0199c0a0-0000-7000-8000-00000000090${n}`, title: `Song ${n}`, tablatures, revision: 'r1',
});

let calls: [string, Record<string, unknown>][];
let stored: Record<string, TabView>;
let records: TrackRecord[];
/** What the next `add_tablature` does. */
let add: () => unknown;
let read: (id: string, name: string) => unknown;
let note: string | null;
/** What `get_tab_sync` answers, by `<track>/<file>`. */
let syncs: Record<string, Partial<SyncState>>;
/** The channel of the last sync or point, and what the call does. */
let job: (e: SyncEvent) => void;
let start: () => unknown;

const of = (cmd: string) => calls.filter((c) => c[0] === cmd).map((c) => c[1]);
const logs = () => of('frontend_log').map((c) => String(c.message));
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const rowElements = () => screen.getByTestId('tab-rows').querySelectorAll('.tab-row');
const views = () => logs().filter((m) => m.startsWith('tab view '));
const zoomText = () => screen.getByTestId('tab-zoom').textContent;
const testid = (id: string) => screen.queryByTestId(id);

const added = (id: string, name: string) => () => {
  const found = records.find((t) => t.id === id)!;
  return { root: '/r', name, track: { ...found, tablatures: [...found.tablatures, name], revision: 'r2' } };
};

function mock(tracks: TrackRecord[]) {
  records = tracks;
  lib.library = { root: '/r', tracks: structuredClone(tracks), problems: [] };
}

async function show(tracks: TrackRecord[]) {
  mock(tracks);
  selectTrack(tracks[0].id);
  render(PlayerPane);
  await sleep(0);
}

/** Waits until a row of `name` is drawn or counted. */
async function opened(name: string) {
  await waitFor(() => expect(tab.sheet?.file.name).toBe(name), { timeout: 5000 });
  await sleep(0);
}

async function pick(trigger: string, option: string) {
  await fireEvent.keyDown(screen.getByRole('button', { name: trigger }), { key: 'ArrowDown' });
  const found = (await screen.findAllByRole('option')).find((o) => o.textContent?.trim() === option)!;
  await fireEvent.pointerUp(found);
  await fireEvent.click(found);
  await sleep(0);
}

const press = async (id: string) => {
  await fireEvent.click(screen.getByTestId(id));
  await sleep(0);
};

beforeEach(() => {
  calls = [];
  stored = {};
  note = null;
  size = { width: 911, height: 620 };
  ui.playerHidden = 'none';
  add = () => null;
  read = (_id, name) => fixture(name);
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    calls.push([cmd, a]);
    const id = a.id as string;
    const files = records?.find((t) => t.id === id)?.tablatures ?? [];
    const view = (): TabView => stored[id] ?? { active: files[0] ?? null, zoom: 100, lanes: {}, note: null };
    if (cmd === 'get_tablature_view') return view();
    if (cmd === 'set_tablature_view') {
      const change = a.change as { active?: string; zoom?: number; lane?: { name: string; lane: number } };
      const v = structuredClone(view());
      if (change.active !== undefined) v.active = change.active;
      if (change.zoom !== undefined) v.zoom = change.zoom;
      if (change.lane) v.lanes[change.lane.name] = change.lane.lane;
      // With a file of a newer version nothing is kept.
      if (note) return { active: files[0] ?? null, zoom: 100, lanes: {}, note };
      stored[id] = v;
      return v;
    }
    if (cmd === 'read_tablature') return read(id, a.name as string);
    if (cmd === 'add_tablature') return add();
    if (cmd === 'get_tab_sync') return { view: null, note: null, running: null, ...syncs[`${id}/${a.name}`] };
    if (cmd === 'start_tab_sync' || cmd === 'set_tab_point') {
      job = (e) => (a.progress as { onmessage: (e: SyncEvent) => void }).onmessage(e);
      return start();
    }
    return null;
  });
  resetPlayer();
  resetLibrary();
  resetExport();
  resetLoopExport();
  resetTab();
  resetTabSync();
  syncs = {};
  start = () => null;
});
afterEach(() => {
  cleanup();
  clearMocks();
  ui.playerHidden = 'none';
});

describe('no tablature', () => {
  it('offers Browse; a cancelled dialog changes nothing; a picked file is shown and made the active one', async () => {
    const t = track(1, []);
    await show([t]);
    expect(screen.getByText('No tablature for this track.')).toBeTruthy();
    expect(testid('tab-select')).toBeNull();
    expect(testid('tab-add')).toBeNull();
    expect(logs()).toContain('tab none');
    expect(screen.getByRole('button', { name: 'Hide all' })).toBeTruthy();

    await waitFor(() => expect((screen.getByTestId('browse') as HTMLButtonElement).disabled).toBe(false));
    await press('browse');
    expect(of('add_tablature')).toEqual([{ id: t.id }]);
    expect(testid('browse')).not.toBeNull();
    expect(screen.queryAllByRole('alert')).toEqual([]);

    add = added(t.id, 'band.gp');
    await press('browse');
    await opened('band.gp');
    expect(screen.getByTestId('tab-select').textContent).toContain('band.gp');
    expect(rowElements().length).toBeGreaterThan(0);
    expect(testid('browse')).toBeNull();
    expect(testid('tab-add')).not.toBeNull();
    expect(lib.library!.tracks[0].tablatures).toEqual(['band.gp']);
    expect(of('read_tablature')).toEqual([{ id: t.id, name: 'band.gp' }]);
    expect(logs().some((m) => /^tab open name=band\.gp bars=40 lanes=4 lane=1 parse_ms=\d+$/.test(m))).toBe(true);
    await waitFor(() => expect(stored[t.id]?.active).toBe('band.gp'));
    expect(ui.playerHidden).toBe('none');
  });

  it('shows a refusal in the header', async () => {
    await show([track(1, [])]);
    add = () => {
      throw '"band.gp" is already in this track. Update it in the Library.';
    };
    await waitFor(() => expect((screen.getByTestId('browse') as HTMLButtonElement).disabled).toBe(false));
    await press('browse');
    const error = await screen.findByTestId('tab-add-error');
    expect(error.textContent).toBe('"band.gp" is already in this track. Update it in the Library.');
    expect(error.closest('[data-testid="player-header"]')).not.toBeNull();
  });

  it('drops the refusal at the next choice of zoom, lane or file', async () => {
    await show([track(1, ['band.gp', 'solo.gp'])]);
    await opened('band.gp');
    add = () => {
      throw 'refused';
    };
    for (const choose of [() => press('zoom-in'), () => pick('Lane', 'Bass'), () => pick('Tablature file', 'solo.gp')]) {
      await press('tab-add');
      expect(await screen.findByTestId('tab-add-error')).toBeTruthy();
      await choose();
      expect(testid('tab-add-error')).toBeNull();
    }
  });

  it.each([
    ['browse', []],
    ['tab-add', ['solo.gp']],
  ])('%s is disabled while the Library edits the track', async (id, files) => {
    await show([track(1, files)]);
    const button = () => screen.getByTestId(id) as HTMLButtonElement;
    await waitFor(() => expect(button().disabled).toBe(false));
    lib.mode = 'edit';
    await sleep(0);
    expect(button().disabled).toBe(true);
    expect(button().title).toBe('Finish editing the track in the Library first');
    expect(button().parentElement!.title).toBe('Finish editing the track in the Library first');
  });
});

describe('after Browse or Add', () => {
  it('hides the panels when no row fits, and merely opening a track does not', async () => {
    size = { width: 911, height: 5 };
    const t = track(1, ['solo.gp']);
    await show([t]);
    await opened('solo.gp');
    expect(rowElements()).toHaveLength(0);
    expect(ui.playerHidden).toBe('none');
    expect(testid('tab-message')).toBeNull();
    expect(screen.getByTestId('hide-panels').getAttribute('data-amber')).toBe('true');
    expect(screen.getByTestId('hide-panels').className).toContain('bg-amber-500');

    add = added(t.id, 'band.gp');
    await press('tab-add');
    await opened('band.gp');
    await waitFor(() => expect(ui.playerHidden).toBe('panels'));
    expect(logs()).toContain('player hidden=panels via=add');
    expect(of('set_player_hidden')).toEqual([{ hidden: 'panels' }]);
    expect(screen.getByTestId('hide-panels').getAttribute('data-amber')).toBe('false');
  });

  it('does not hide them when a row fits', async () => {
    const t = track(1, ['solo.gp']);
    await show([t]);
    await opened('solo.gp');
    expect(screen.getByTestId('hide-panels').getAttribute('data-amber')).toBe('false');
    add = added(t.id, 'band.gp');
    await press('tab-add');
    await opened('band.gp');
    expect(ui.playerHidden).toBe('none');
    expect(of('set_player_hidden')).toEqual([]);
  });

  it('says that there is no room, where there is room for that text', async () => {
    size = { width: 911, height: 40 };
    ui.playerHidden = 'panels';
    await show([track(1, ['solo.gp'])]);
    await opened('solo.gp');
    const text = () => screen.getByTestId('tab-message').textContent?.trim();
    expect(text()).toBe('No room for a row of the tab. Hide all (H) or zoom out.');
    ui.playerHidden = 'all';
    await waitFor(() => expect(text()).toBe('No room for a row of the tab. Zoom out.'));
    ui.playerHidden = 'none';
    await waitFor(() => expect(text()).toBe('No room for a row of the tab. Hide the panels (H) or zoom out.'));
  });
});

describe('files and lanes', () => {
  it('lists the files and switches between them; Add makes the new one active', async () => {
    const t = track(1, ['solo.gp', 'band.gp']);
    await show([t]);
    await opened('solo.gp');
    expect(testid('tab-lane')).toBeNull();
    await pick('Tablature file', 'band.gp');
    await opened('band.gp');
    expect(screen.getByTestId('tab-select').getAttribute('title')).toBe('band.gp');
    expect(screen.getByTestId('tab-lane').textContent).toContain('Guitar one');
    await waitFor(() => expect(stored[t.id]?.active).toBe('band.gp'));

    records = [t];
    add = () => {
      const result = added(t.id, 'drums.gp')();
      records = [result.track];
      return result;
    };
    await press('tab-add');
    await waitFor(() => expect(testid('tab-message')?.textContent).toContain('drums.gp has no tablature'));
    expect(screen.getByTestId('tab-select').textContent).toContain('drums.gp');
    await waitFor(() => expect(stored[t.id].active).toBe('drums.gp'));
  });

  it('has a lane dropdown only with more than one lane', async () => {
    const t = track(1, ['band.gp']);
    await show([t]);
    await opened('band.gp');
    await fireEvent.keyDown(screen.getByRole('button', { name: 'Lane' }), { key: 'ArrowDown' });
    const options = await screen.findAllByRole('option');
    expect(options.map((o) => o.textContent?.trim())).toEqual(['Voice', 'Guitar one', 'Guitar two', 'Bass']);
    await fireEvent.pointerUp(options[3]);
    await fireEvent.click(options[3]);
    await waitFor(() => expect(screen.getByTestId('tab-lane').textContent).toContain('Bass'));
    await waitFor(() => expect(stored[t.id].lanes).toEqual({ 'band.gp': 3 }));
    expect(of('read_tablature')).toHaveLength(1);
  });

  it('shows the default lane for a stored one that the file does not have', async () => {
    const t = track(1, ['band.gp']);
    stored[t.id] = { active: 'band.gp', zoom: 100, lanes: { 'band.gp': 9 }, note: null };
    await show([t]);
    await opened('band.gp');
    expect(screen.getByTestId('tab-lane').textContent).toContain('Guitar one');
  });
});

describe('what is remembered', () => {
  it('restores tab, lane and zoom of each track, and does not parse again after leaving the view', async () => {
    const one = track(1, ['solo.gp', 'band.gp']);
    const two = track(2, ['band.gp']);
    stored[one.id] = { active: 'band.gp', zoom: 70, lanes: { 'band.gp': 2 }, note: null };
    stored[two.id] = { active: 'band.gp', zoom: 130, lanes: { 'band.gp': 3 }, note: null };
    await show([one, two]);
    for (const [t, zoom, lane] of [[one, '70 %', 'Guitar two'], [two, '130 %', 'Bass'], [one, '70 %', 'Guitar two']] as const) {
      selectTrack(t.id);
      await waitFor(() => expect(tab.trackId).toBe(t.id));
      await opened('band.gp');
      expect(zoomText()).toBe(zoom);
      expect(screen.getByTestId('tab-lane').textContent).toContain(lane);
    }
    const reads = of('read_tablature').length;
    cleanup();
    expect(tab.sheet).toBeNull();
    render(PlayerPane);
    await opened('band.gp');
    expect(of('read_tablature')).toHaveLength(reads);
    expect(rowElements().length).toBeGreaterThan(0);
  });

  it('stops zooming at 50 % and 200 %', async () => {
    const t = track(1, ['solo.gp']);
    stored[t.id] = { active: 'solo.gp', zoom: 60, lanes: {}, note: null };
    await show([t]);
    await opened('solo.gp');
    const button = (id: string) => screen.getByTestId(id) as HTMLButtonElement;
    await press('zoom-out');
    expect(zoomText()).toBe('50 %');
    expect(button('zoom-out').disabled).toBe(true);
    for (let i = 0; i < 20; i++) zoomTab(1);
    await sleep(0);
    expect(zoomText()).toBe('200 %');
    expect(button('zoom-in').disabled).toBe(true);
    await waitFor(() => expect(stored[t.id].zoom).toBe(200));
  });

  it('joins the writes that follow at once, writes them soon, and at once when the track changes or the view is left', async () => {
    const one = track(1, ['band.gp']);
    const two = track(2, ['solo.gp']);
    await show([one, two]);
    await opened('band.gp');
    zoomTab(1);
    zoomTab(1);
    chooseLane(3);
    expect(of('set_tablature_view')).toEqual([]);
    // Soon: nothing flushes when the window is closed.
    await sleep(150);
    expect(of('set_tablature_view')).toEqual([{ id: one.id, change: { zoom: 120, lane: { name: 'band.gp', lane: 3 } } }]);

    await press('zoom-out');
    selectTrack(two.id);
    await sleep(20);
    expect(of('set_tablature_view')[1]).toEqual({ id: one.id, change: { zoom: 110 } });

    await opened('solo.gp');
    await press('zoom-in');
    cleanup();
    await sleep(20);
    expect(of('set_tablature_view')[2]).toEqual({ id: two.id, change: { zoom: 110 } });
  });

  it('keeps its own choices when tablature.json is newer, and says so', async () => {
    note = 'tablature.json was written by a newer version; the tablature choices will not be saved';
    await show([track(1, ['band.gp'])]);
    await opened('band.gp');
    await press('zoom-in');
    await pick('Lane', 'Bass');
    await waitFor(() => expect(testid('tab-note')?.textContent).toBe(note), { timeout: 2000 });
    expect(zoomText()).toBe('110 %');
    expect(screen.getByTestId('tab-lane').textContent).toContain('Bass');
  });
});

describe('rows', () => {
  const firstBarShown = () => tab.sheet!.layout.rows[tabRows().top].firstBar;

  async function long() {
    size = { width: 376, height: 300 };
    await show([track(1, ['band.gp'])]);
    await opened('band.gp');
  }

  it('shows whole rows only and logs the view', async () => {
    await long();
    const { heights, shown } = tabRows();
    expect(shown).toBeGreaterThan(0);
    expect(heights.slice(0, shown).reduce((a, b) => a + b, 0)).toBeLessThanOrEqual(300);
    expect(heights.slice(0, shown + 1).reduce((a, b) => a + b, 0)).toBeGreaterThan(300);
    expect(rowElements()).toHaveLength(shown);
    const last = tab.sheet!.layout.rows[shown - 1].lastBar + 1;
    expect(views().at(-1)).toMatch(
      new RegExp(`^tab view rows=${heights.length} top=0 shown=${shown} bars=1-${last} zoom=100 width=376 layout_ms=\\d+$`),
    );
  });

  it('moves a row per 100 px or line step of the wheel and stops at both ends', async () => {
    await long();
    const area = screen.getByTestId('tab-area');
    const wheel = async (deltaY: number, deltaMode = 0) => {
      const taken = !(await fireEvent.wheel(area, { deltaY, deltaMode }));
      return { taken, top: tabRows().top };
    };
    expect(await wheel(60)).toEqual({ taken: true, top: 0 });
    expect(await wheel(60)).toEqual({ taken: true, top: 1 });
    expect(await wheel(200)).toEqual({ taken: true, top: 3 });
    expect(await wheel(-1, 1)).toEqual({ taken: true, top: 2 });
    expect((await wheel(-10000)).top).toBe(0);
    const end = (await wheel(100000)).top;
    expect(end).toBeGreaterThan(3);
    expect(tabRows().top + tabRows().shown).toBe(tabRows().heights.length);
    expect((await wheel(100)).top).toBe(end);
    expect(rowElements()).toHaveLength(tabRows().shown);
    // Without a row that fits the wheel is left to the pane.
    resize(376, 5);
    await sleep(0);
    expect((await wheel(-100)).taken).toBe(false);
    // With all rows in view from the first there is nothing to move through either.
    resize(376, 100000);
    await sleep(0);
    tab.topBar = 0;
    await sleep(0);
    expect(tabRows().shown).toBe(tabRows().heights.length);
    expect((await wheel(100)).taken).toBe(false);
  });

  it('moves a row per wheel notch, whatever its pixel delta is', async () => {
    await long();
    const area = screen.getByTestId('tab-area');
    // As WebKitGTK sends a notch: `deltaY` grows with the window's height, `wheelDeltaY` does not.
    const notch = async (deltaY: number, wheelDeltaY: number) => {
      const event = new WheelEvent('wheel', { deltaY, bubbles: true, cancelable: true });
      Object.defineProperty(event, 'wheelDeltaY', { value: wheelDeltaY });
      await fireEvent(area, event);
      return tabRows().top;
    };
    expect(await notch(86, -120)).toBe(1);
    expect(await notch(137, -120)).toBe(2);
    expect(await notch(74, -120)).toBe(3);
    expect(await notch(-86, 120)).toBe(2);
    // Half notches (a touchpad) add up.
    expect(await notch(43, -60)).toBe(2);
    expect(await notch(43, -60)).toBe(3);
  });

  it('pages without skipping or repeating a row', async () => {
    await long();
    const first = tabRows().shown;
    pageTab(1);
    await sleep(0);
    expect(tabRows().top).toBe(first);
    expect(views().at(-1)).toContain(`top=${first} `);
    pageTab(-1);
    await sleep(0);
    expect(tabRows().top).toBe(0);
  });

  it('keeps the first bar of the top row in the top row through zoom, resize, hiding and leaving', async () => {
    await long();
    pageTab(1);
    pageTab(1);
    const bar = firstBarShown();
    expect(bar).toBeGreaterThan(0);
    const expectBarOnTop = () => {
      const row = tab.sheet!.layout.rows[tabRows().top];
      expect(row.firstBar).toBeLessThanOrEqual(bar);
      expect(row.lastBar).toBeGreaterThanOrEqual(bar);
    };
    const made = () => tab.sheet!;

    for (const dir of [1, 1, -1, -1, -1] as const) {
      zoomTab(dir);
      await sleep(0);
      expectBarOnTop();
    }
    // A new width makes one new layout, 100 ms after the last change; a new height none.
    const before = made();
    resize(600, 300);
    resize(911, 300);
    await sleep(20);
    expect(made()).toBe(before);
    await waitFor(() => expect(made().width).toBe(911));
    expectBarOnTop();
    const wide = made();
    resize(911, 700);
    await sleep(150);
    expect(made()).toBe(wide);
    expectBarOnTop();
    ui.playerHidden = 'all';
    await sleep(0);
    expectBarOnTop();
    cleanup();
    render(PlayerPane);
    await opened('band.gp');
    expectBarOnTop();
  });
});

describe('files that cannot be shown', () => {
  const convert = 'Open it in TuxGuitar and save it as .gp5, then add that file.';
  const cases: [string, string, string, (() => unknown)?][] = [
    ['song.tg', 'unsupported', `Calliope cannot show TuxGuitar files (.tg). ${convert}`],
    ['song.ptb', 'unsupported', `Calliope cannot show Power Tab files (.ptb). ${convert}`, () => new ArrayBuffer(10)],
    ['damaged.gp', 'damaged', `damaged.gp is damaged or not a tablature Calliope can read. ${convert}`],
    ['drums.gp', 'no-lane', 'drums.gp has no tablature, only standard notation or drums.'],
    ...(
      [
        ['gone.gp', 'missing', "gone.gp is missing from the track's folder. Update or remove it in the Library."],
        ['huge.gp', 'too-large', 'huge.gp is larger than 8 MB.'],
      ] as const
    ).map(([name, reason, text]): [string, string, string, () => unknown] => [name, reason, text, () => { throw text; }]),
  ];

  it.each(cases)('%s', async (name, reason, text, bytes) => {
    if (bytes) read = bytes;
    await show([track(1, [name])]);
    const message = await screen.findByTestId('tab-message');
    expect(message.textContent?.trim()).toBe(text);
    expect(message.getAttribute('role')).toBe('alert');
    expect(rowElements()).toHaveLength(0);
    expect(logs().some((m) => m.startsWith(`tab failed name=${name} reason=${reason} detail=`))).toBe(true);
    expect(testid('tab-error')).toBeNull();

    // With no room for the text in the box it is in the header.
    resize(911, 5);
    await sleep(0);
    expect(testid('tab-message')).toBeNull();
    expect(screen.getByTestId('tab-error').textContent).toBe(text);
    expect(screen.getByTestId('tab-error').closest('[data-testid="player-header"]')).not.toBeNull();
    expect(screen.getByTestId('hide-panels').getAttribute('data-amber')).toBe('false');
  });
});

describe('a lane that cannot be laid out or drawn', () => {
  it('keeps the file and its dropdowns, and the next lane, zoom or file is shown', async () => {
    await show([track(1, ['band.gp', 'solo.gp'])]);
    await opened('band.gp');
    for (const choose of [() => pick('Lane', 'Bass'), () => press('zoom-in'), () => pick('Tablature file', 'solo.gp')]) {
      failTab('band.gp', new Error('no layout'));
      await sleep(0);
      expect(screen.getByTestId('tab-message').textContent).toContain('band.gp is damaged');
      expect(rowElements()).toHaveLength(0);
      expect(screen.getByRole('button', { name: 'Lane' })).toBeTruthy();
      await choose();
      await waitFor(() => expect(rowElements().length).toBeGreaterThan(0));
      expect(testid('tab-message')).toBeNull();
    }
  });
});

describe('late answers', () => {
  it('are dropped after a change of track or file', async () => {
    const one = track(1, ['band.gp', 'drums.gp']);
    const two = track(2, ['solo.gp']);
    const waiting: (() => void)[] = [];
    read = (id, name) => (id === one.id ? new Promise((done) => waiting.push(() => done(fixture(name)))) : fixture(name));
    await show([one, two]);
    await waitFor(() => expect(waiting).toHaveLength(1));
    selectTrack(two.id);
    await opened('solo.gp');
    waiting[0]();
    await sleep(50);
    expect(tab.file?.name).toBe('solo.gp');
    expect(logs().filter((m) => m.startsWith('tab open'))).toHaveLength(1);

    selectTrack(one.id);
    await waitFor(() => expect(waiting).toHaveLength(2));
    await pick('Tablature file', 'drums.gp');
    await waitFor(() => expect(waiting).toHaveLength(3));
    waiting[2]();
    await waitFor(() => expect(tab.error).toContain('drums.gp has no tablature'));
    waiting[1]();
    await sleep(50);
    expect(tab.file).toBeNull();
    expect(tab.error).toContain('drums.gp has no tablature');
  });
});

describe('sync', () => {
  const button = () => screen.getByTestId('tab-sync') as HTMLButtonElement;
  const state = () => button().getAttribute('data-state-sync');
  const message = () => testid('sync-message')?.textContent;
  const send = async (e: SyncEvent) => {
    job(e);
    await sleep(0);
  };
  // By its label or text: the popover is never placed in jsdom, and an invisible button has no name by role.
  const click = async (name: string) => {
    const found = () =>
      [...document.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim()) === name);
    await waitFor(() => expect(found()).toBeTruthy());
    await fireEvent.click(found()!);
    await sleep(0);
  };
  const viewOf = (more: Partial<SyncView> = {}): SyncView => ({
    bars: tab.file!.events!.bars.map((_, i) => 1000 + 2000 * i), end: 1000 + 2000 * tab.file!.events!.bars.length,
    holes: {}, points: {}, key: 0, tempo: 1, margin: 0.2, q: 0.3, weak: false, doubtful: {}, unheard: [], ...more,
  });

  /** A track with `sync.gp`, ready to be synced. */
  async function ready(t = track(1, ['sync.gp'])) {
    await show([t]);
    await opened('sync.gp');
    await waitFor(() => expect(button().disabled).toBe(false));
    return t;
  }
  /** As `ready`, then synced with what `more` says. */
  async function synced(more: Partial<SyncView> = {}) {
    const t = await ready();
    await press('tab-sync');
    await send({ phase: 'done', view: viewOf(more) });
    return t;
  }

  it('starts, shows the progress, and tells the result in the header', async () => {
    const t = await ready();
    expect(state()).toBe('sync');
    expect(button().textContent?.trim()).toBe('Sync tab');
    expect(button().className).toContain('border-amber-500');
    await press('tab-sync');
    expect(of('start_tab_sync')).toHaveLength(1);
    expect(of('start_tab_sync')[0]).toMatchObject({ id: t.id, name: 'sync.gp', keep: true, events: tab.file!.events });
    expect(state()).toBe('cancel');
    expect(button().title).toBe('Cancel');
    await send({ phase: 'progress', fraction: 0.45 });
    expect(button().getAttribute('aria-label')).toBe('Cancel 45 %');
    await send({ phase: 'progress', fraction: 0.97 });
    expect(button().getAttribute('aria-label')).toBe('Cancel 97 %');

    const lane = tab.file!.defaultLane;
    const tick = tab.file!.events!.notes.find((n) => n[3] === lane)![0];
    await send({ phase: 'done', view: viewOf({ key: -2, weak: true, doubtful: { '5': 'time', '6': 'hole' }, unheard: [[lane, tick]] }) });
    expect(state()).toBe('synced');
    expect(button().textContent?.trim()).toBe('Sync');
    expect(message()).toBe(
      'Synced: 32 bars. In this lane 3 have red notes. The tab is written 2 semitones lower than the recording. Few instruments to compare: check it by ear.',
    );
    expect(testid('sync-message')!.closest('[data-testid="player-header"]')).not.toBeNull();
    expect(logs()).toContain('tab sync view bars=32 red=3 points=0');
    // Once per result and lane.
    expect(syncRed()).toBe(syncRed());
    const before = syncRed();
    chooseLane(tab.file!.lanes[1].index);
    await sleep(0);
    expect(syncRed()).not.toBe(before);
    // The unheard chord belongs to the other lane.
    expect(message()).toContain('In this lane 2 have red notes.');
  });

  it('cancels, and waits for the job to say so', async () => {
    await ready();
    await press('tab-sync');
    await press('tab-sync');
    expect(of('cancel_tab_sync')).toHaveLength(1);
    expect(state()).toBe('cancel');
    await send({ phase: 'cancelled' });
    expect(state()).toBe('sync');
    expect(testid('sync-message')).toBeNull();
  });

  it('shows a failure and a refusal in the header', async () => {
    await ready();
    await press('tab-sync');
    await send({ phase: 'failed', message: 'This tab does not fit the recording. Nothing was saved.' });
    expect(message()).toBe('This tab does not fit the recording. Nothing was saved.');
    expect(screen.getByTestId('sync-message').getAttribute('role')).toBe('alert');
    expect(state()).toBe('sync');
    start = () => {
      throw 'This track has no audio.';
    };
    await press('tab-sync');
    await waitFor(() => expect(message()).toBe('This track has no audio.'));
    expect(state()).toBe('sync');
  });

  it('goes on while another track is shown, and lands on its own', async () => {
    const one = track(1, ['sync.gp']);
    const two = track(2, ['solo.gp']);
    await show([one, two]);
    await opened('sync.gp');
    await waitFor(() => expect(button().disabled).toBe(false));
    await press('tab-sync');
    selectTrack(two.id);
    await opened('solo.gp');
    await waitFor(() => expect(button().title).toBe('Another sync is running.'));
    expect(state()).toBe('sync');
    expect(button().disabled).toBe(true);
    await send({ phase: 'progress', fraction: 0.6 });
    selectTrack(one.id);
    await opened('sync.gp');
    expect(button().getAttribute('aria-label')).toBe('Cancel 60 %');

    selectTrack(two.id);
    await opened('solo.gp');
    const view: SyncView = { ...viewOf(), bars: Array.from({ length: 32 }, (_, i) => i * 1000) };
    syncs[`${one.id}/sync.gp`] = { view };
    await send({ phase: 'done', view });
    await waitFor(() => expect(button().disabled).toBe(false));
    expect(state()).toBe('sync');
    expect(testid('sync-message')).toBeNull();
    selectTrack(one.id);
    await opened('sync.gp');
    await waitFor(() => expect(state()).toBe('synced'));
    expect(message()).toBe('Synced: 32 bars. In this lane no bar has red notes.');
    // Once: it is gone after the tab was left.
    selectTrack(two.id);
    await opened('solo.gp');
    selectTrack(one.id);
    await opened('sync.gp');
    await waitFor(() => expect(state()).toBe('synced'));
    expect(testid('sync-message')).toBeNull();
  });

  it('lists the points, removes one, and asks before syncing again', async () => {
    await ready();
    const repeated = tab.file!.events!.bars.findIndex((b, i, all) => all.findIndex((o) => o[2] === b[2]) < i);
    await press('tab-sync');
    await send({ phase: 'done', view: viewOf({ points: { '0': 42310, [repeated]: 171020 }, key: 1 }) });
    await press('tab-sync');
    const panel = await screen.findByTestId('sync-panel');
    expect(testid('sync-message')).toBeNull();
    const drawn = tab.file!.events!.bars[repeated][2] + 1;
    expect(panel.textContent).toContain('Synced: 32 bars. In this lane no bar has red notes.');
    expect(panel.textContent).toContain('The tab is written 1 semitone higher than the recording.');
    expect(panel.textContent).toContain('bar 1 \u00a00:42.310');
    expect(panel.textContent).toContain(`bar ${drawn} (2nd time) \u00a02:51.020`);
    expect(panel.textContent).toContain('D: the bar at the cursor starts here. Shift + click: that bar. U: undo.');

    await click(`Remove the point at bar ${drawn} (2nd time)`);
    expect(of('set_tab_point').at(-1)).toMatchObject({ bar: repeated, ms: null, name: 'sync.gp' });
    await send({ phase: 'done', view: viewOf({ points: { '0': 42310 } }) });
    expect(testid('sync-message')).toBeNull();
    expect(tabSync.history).toEqual([{ bar: repeated, ms: 171020 }]);

    const again = async () => {
      if (!testid('sync-panel')) await press('tab-sync');
      await click('Sync again');
      await screen.findByRole('alertdialog');
    };
    await again();
    expect(screen.getByRole('alertdialog').textContent).toContain('1 point was set by hand.');
    await click('Cancel');
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    expect(of('start_tab_sync')).toHaveLength(1);
    for (const [answer, keep] of [['Keep the point', true], ['Remove it', false]] as const) {
      await again();
      await click(answer);
      expect(of('start_tab_sync').at(-1)!.keep).toBe(keep);
      await send({ phase: 'done', view: viewOf({ points: { '0': 42310 } }) });
    }
  });

  it('syncs again at once without points', async () => {
    await synced();
    await press('tab-sync');
    await click('Sync again');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(of('start_tab_sync')).toHaveLength(2);
  });

  it('offers Follow when the tab does not follow', async () => {
    await synced();
    stopFollowing('wheel');
    await sleep(0);
    expect(state()).toBe('follow');
    expect(button().textContent?.trim()).toBe('Follow');
    await press('tab-sync');
    expect(state()).toBe('synced');
    expect(logs()).toContain('tab follow=off via=wheel');
    expect(logs()).toContain('tab follow=on via=button');
  });

  it('shows the note of a stale sync and nothing of one with other bars', async () => {
    const t = track(1, ['sync.gp']);
    syncs[`${t.id}/sync.gp`] = { note: 'The recording has changed. Sync again.' };
    await ready(t);
    expect(testid('sync-note')?.textContent).toBe('The recording has changed. Sync again.');
    expect(button().title).toBe('The recording has changed. Sync again.');
    expect(state()).toBe('sync');
    expect(syncRed()).toBeNull();
    cleanup();
    syncs[`${t.id}/sync.gp`] = { view: { ...viewOf(), bars: [0, 1] } };
    render(PlayerPane);
    await opened('sync.gp');
    await waitFor(() => expect(button().disabled).toBe(false));
    expect(state()).toBe('sync');
    expect(testid('sync-note')).toBeNull();
  });

  it('shows a job that was running before the page was loaded, until it ends', async () => {
    const t = track(1, ['sync.gp']);
    const key = `${t.id}/sync.gp`;
    syncs[key] = { running: { id: t.id, name: 'sync.gp', progress: 0.3 } };
    await show([t]);
    await opened('sync.gp');
    await waitFor(() => expect(button().getAttribute('aria-label')).toBe('Cancel 30 %'));
    syncs[key] = { running: { id: t.id, name: 'sync.gp', progress: 0.8 } };
    await waitFor(() => expect(button().getAttribute('aria-label')).toBe('Cancel 80 %'), { timeout: 2000 });
    syncs[key] = { view: viewOf() };
    await waitFor(() => expect(state()).toBe('synced'), { timeout: 2000 });
  });

  it('is disabled while the Library edits the track, without audio, without events and without a tab to show', async () => {
    const t = await ready();
    const off = async (title: string) => {
      await waitFor(() => expect(button().title).toBe(title));
      expect(button().parentElement!.title).toBe(title);
      expect(button().disabled).toBe(true);
    };
    lib.mode = 'edit';
    await off('Finish editing the track in the Library first');
    lib.mode = 'view';
    const file = tab.file!;
    tab.file = { ...file, events: null, eventsError: 'The tab is longer than 30 minutes.' };
    await off('The tab is longer than 30 minutes.');
    tab.file = file;
    // The new file is laid out first, which clears an older error.
    await sleep(0);
    failTab('sync.gp', new Error('no layout'));
    await off('The tab cannot be shown.');
    tab.error = '';
    lib.library!.tracks = [{ ...t, audio: null, original: null, stems: [] }];
    await off('This track has no audio.');
  });
});
