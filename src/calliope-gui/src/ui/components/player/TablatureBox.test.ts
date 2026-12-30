// The tablature box (gui-tablatures plan 2.4 to 2.7, 2.10), with the real alphaTab on our own fixtures.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import PlayerPane from './PlayerPane.svelte';
import { ui } from '$lib/app-state.svelte';
import { pl, resetPlayer, syncSelection } from '$lib/player-state.svelte';
import { resetExport } from '$lib/export-state.svelte';
import { resetLoopExport } from '$lib/loop-export.svelte';
import { lib, resetLibrary, selectTrack } from '$lib/library-state.svelte';
import { chooseLane, failTab, pageTab, resetTab, tab, tabRows, zoomTab } from '$lib/tab-state.svelte';
import { PLAYER_FIXTURE_TRACKS } from '$lib/fixture-tracks';
import type { PlayerEvent, PlayerSnapshot, PlayerTransport, SyncEvent, SyncState, SyncView, TabView, TrackRecord } from '$lib/ipc';
import { placeAt } from '$lib/tab-follow';
import { follow, resetTabSync, stopFollowing, syncRed, tabSync } from '$lib/tab-sync.svelte';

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
  ui.tabZoom = 100;
  add = () => null;
  read = (_id, name) => fixture(name);
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    calls.push([cmd, a]);
    const id = a.id as string;
    const files = records?.find((t) => t.id === id)?.tablatures ?? [];
    const view = (): TabView => stored[id] ?? { active: files[0] ?? null, lanes: {}, note: null };
    if (cmd === 'get_tablature_view') return view();
    if (cmd === 'set_tablature_view') {
      const change = a.change as { active?: string; lane?: { name: string; lane: number } };
      const v = structuredClone(view());
      if (change.active !== undefined) v.active = change.active;
      if (change.lane) v.lanes[change.lane.name] = change.lane.lane;
      // With a file of a newer version nothing is kept.
      if (note) return { active: files[0] ?? null, lanes: {}, note };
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
    stored[t.id] = { active: 'band.gp', lanes: { 'band.gp': 9 }, note: null };
    await show([t]);
    await opened('band.gp');
    expect(screen.getByTestId('tab-lane').textContent).toContain('Guitar one');
  });
});

describe('what is remembered', () => {
  it('restores tab and lane of each track, keeps one zoom for all, and does not parse again after leaving the view', async () => {
    const one = track(1, ['solo.gp', 'band.gp']);
    const two = track(2, ['band.gp']);
    stored[one.id] = { active: 'band.gp', lanes: { 'band.gp': 2 }, note: null };
    stored[two.id] = { active: 'band.gp', lanes: { 'band.gp': 3 }, note: null };
    await show([one, two]);
    zoomTab(1);
    for (const [t, lane] of [[one, 'Guitar two'], [two, 'Bass'], [one, 'Guitar two']] as const) {
      selectTrack(t.id);
      await waitFor(() => expect(tab.trackId).toBe(t.id));
      await opened('band.gp');
      expect(zoomText()).toBe('110 %');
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
    ui.tabZoom = 60;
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
    await waitFor(() => expect(of('set_tab_zoom').at(-1)).toEqual({ zoom: 200 }));
  });

  it('joins the writes that follow at once, writes them soon, and at once when the track changes or the view is left', async () => {
    const one = track(1, ['band.gp']);
    const two = track(2, ['solo.gp']);
    await show([one, two]);
    await opened('band.gp');
    zoomTab(1);
    zoomTab(1);
    chooseLane(3);
    expect([...of('set_tablature_view'), ...of('set_tab_zoom')]).toEqual([]);
    // Soon: nothing flushes when the window is closed.
    await sleep(150);
    expect(of('set_tablature_view')).toEqual([{ id: one.id, change: { lane: { name: 'band.gp', lane: 3 } } }]);
    expect(of('set_tab_zoom')).toEqual([{ zoom: 120 }]);

    await press('zoom-out');
    selectTrack(two.id);
    await sleep(20);
    expect(of('set_tab_zoom')[1]).toEqual({ zoom: 110 });

    await opened('solo.gp');
    await press('zoom-in');
    cleanup();
    await sleep(20);
    expect(of('set_tab_zoom')[2]).toEqual({ zoom: 120 });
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
    await send({ phase: 'done', dropped: 0, view: viewOf(more) });
    return t;
  }

  it('says what to do when a bar is clicked before the sync', async () => {
    await ready();
    const row = () => document.querySelector('.tab-row')!;
    await fireEvent.click(row());
    await waitFor(() => expect(message()).toContain('Press "Sync tab" first.'));
    expect(screen.getByTestId('sync-message').getAttribute('role')).not.toBe('alert');
    await press('tab-sync');
    await waitFor(() => expect(message()).toBeUndefined());
    await fireEvent.click(row());
    expect(message()).toBeUndefined();
  });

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
    await send({ phase: 'done', dropped: 0, view: viewOf({ key: -2, weak: true, doubtful: { '5': 'time', '6': 'hole' }, unheard: [[lane, tick]] }) });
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
    await send({ phase: 'done', dropped: 0, view });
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
    await send({ phase: 'done', dropped: 0, view: viewOf({ points: { '0': 42310, [repeated]: 171020 }, key: 1 }) });
    await press('tab-sync');
    const panel = await screen.findByTestId('sync-panel');
    expect(testid('sync-message')).toBeNull();
    const drawn = tab.file!.events!.bars[repeated][2] + 1;
    expect(panel.textContent).toContain('Synced: 32 bars. In this lane no bar has red notes.');
    expect(panel.textContent).toContain('The tab is written 1 semitone higher than the recording.');
    expect(panel.textContent).toContain('bar 1 \u00a00:42.310');
    expect(panel.textContent).toContain(`bar ${drawn} (2nd time) \u00a02:51.020`);
    expect(panel.textContent).toContain('D: the bar at the cursor starts here. Shift + click: that bar. U: undo.');
    expect(panel.textContent).toContain('For an exact point, pause and turn the mouse wheel over the time, with Shift for 0.01 s.');

    await click(`Remove the point at bar ${drawn} (2nd time)`);
    expect(of('set_tab_point').at(-1)).toMatchObject({ bar: repeated, ms: null, name: 'sync.gp' });
    await send({ phase: 'done', dropped: 0, view: viewOf({ points: { '0': 42310 } }) });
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
      await send({ phase: 'done', dropped: 0, view: viewOf({ points: { '0': 42310 } }) });
    }
  });

  it.each([
    ['the mouse', 1, false],
    ['the keyboard', 0, true],
  ])('closing the panel opened with %s leaves the focus on the button: %s', async (_, detail, kept) => {
    await synced();
    button().focus();
    await fireEvent.click(button(), { detail });
    const panel = await screen.findByTestId('sync-panel');
    await waitFor(() => expect(panel.closest('[role="dialog"]')!.contains(document.activeElement)).toBe(true));
    await fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    await waitFor(() => expect(testid('sync-panel')).toBeNull());
    await sleep(50);
    expect(document.activeElement === button()).toBe(kept);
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

describe('the synced tab', () => {
  let now = 0;
  let frames: Map<number, FrameRequestCallback>;
  let channel: (e: PlayerEvent) => void;
  let t: TrackRecord;

  const idle: PlayerTransport = {
    playing: false, counting_in: false, resume_pending: false, position_ms: 0, heard_ms: 0, loop_playing: false, bpm: 0,
    played_bpm: 0, speed_pct: 100, tempo_index: null, training: null,
  };
  let transport: PlayerTransport;

  beforeEach(() => {
    now = 1000;
    frames = new Map();
    let n = 0;
    vi.spyOn(performance, 'now').mockImplementation(() => now);
    vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => (frames.set(++n, f), n));
    vi.stubGlobal('cancelAnimationFrame', (id: number) => void frames.delete(id));
  });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  /** The next frame, `ms` later. */
  const frame = async (ms = 16) => {
    now += ms;
    const due = [...frames.values()];
    frames.clear();
    for (const f of due) f(now);
    await sleep(0);
  };
  /** A transport event of the Player, `ms` after the last thing. */
  const at = async (heard: number, more: Partial<PlayerTransport> = {}, ms = 100) => {
    now += ms;
    transport = { ...transport, position_ms: Math.round(heard), heard_ms: heard, ...more };
    channel({ kind: 'transport', id: t.id, ...transport });
    await sleep(0);
  };

  const bars = () => tab.file!.events!.bars;
  const drawnOf = (pass: number) => bars()[pass][2];
  const start = (pass: number) => 1000 + 2000 * pass;
  const viewOf = (more: Partial<SyncView> = {}): SyncView => ({
    bars: bars().map((_, i) => start(i)), end: start(bars().length), holes: {}, points: {}, key: 0, tempo: 1, margin: 0.2,
    q: 0.3, weak: false, doubtful: {}, unheard: [], ...more,
  });
  /** The first pass that repeats an earlier drawn bar, and that earlier one. */
  const repeat = () => {
    const second = bars().findIndex((b, i, all) => all.findIndex((o) => o[2] === b[2]) < i);
    return { first: bars().findIndex((b) => b[2] === bars()[second][2]), second };
  };

  /** `sync.gp` shown in small rows, with a Player session; synced when `view` is given. */
  async function open(view?: () => Partial<SyncView>, width = 376, height = 200) {
    size = { width, height };
    t = track(1, ['sync.gp']);
    mock([t]);
    transport = { ...idle };
    mockIPC((cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      calls.push([cmd, a]);
      if (cmd === 'open_player') {
        channel = (e) => (a.events as { onmessage: (e: PlayerEvent) => void }).onmessage(e);
        return {
          id: t.id, title: 'T', sources: [{ key: 'backing:backing', label: 'Backing' }], source: 'backing:backing',
          duration_ms: 100000, sample_rate: 44100, peaks: [], mode: 'bpm',
          tempo: { beats_per_bar: 4, segments: [{ start_ms: 0, bpm: 120 }], multi: false }, speed_pct: 100,
          loops: [], current_loop: null, loop_message: null, transport: { ...idle }, note: null, read_only: false, bpm_detect: null, bookmarks: [],
        } satisfies PlayerSnapshot;
      }
      if (cmd === 'player_jump') {
        transport = { ...transport, position_ms: a.position as number, heard_ms: a.position as number };
        return transport;
      }
      if (cmd === 'get_tablature_view' || cmd === 'set_tablature_view') return { active: 'sync.gp', lanes: {}, note: null };
      if (cmd === 'read_tablature') return read(t.id, a.name as string);
      if (cmd === 'get_tab_sync') return { view: null, note: null, running: null, ...syncs[`${t.id}/${a.name}`] };
      return null;
    });
    selectTrack(t.id);
    syncSelection(lib.library!.tracks[0]);
    render(PlayerPane);
    await opened('sync.gp');
    await waitFor(() => expect(pl.status).toBe('active'));
    if (view) await sync(view());
    else await sleep(0);
  }
  async function sync(more: Partial<SyncView>) {
    syncs[`${t.id}/sync.gp`] = { view: viewOf(more) };
    cleanup();
    resetTabSync();
    render(PlayerPane);
    await opened('sync.gp');
    await waitFor(() => expect(tabSync.loaded?.view).toBeTruthy());
    await sleep(0);
  }

  const layout = () => tab.sheet!.layout;
  const cursor = () => document.querySelector<HTMLElement>('.tab-cursor');
  const rowOfPass = (pass: number) => layout().rowOfBar(drawnOf(pass));
  const rowElement = (row: number) => rowElements()[row - tabRows().top] as HTMLElement;
  const move = (element: HTMLElement) => /^translate\((.+)px, (.+)px\)$/.exec(element.style.transform)!.slice(1).map(Number);
  /** Where the cursor has to be at `ms`. */
  const expectCursor = (ms: number) => {
    const view = viewOf();
    const place = placeAt(view.bars, view.end, view.holes, ms)!;
    const row = rowOfPass(place.bar);
    expect(cursor()!.closest('.tab-row')).toBe(rowElement(row));
    const [x, y] = move(cursor()!);
    expect(x).toBeCloseTo(layout().xAt(drawnOf(place.bar), place.part)! - 1.5, 6);
    expect(y).toBeCloseTo(layout().staff(row)!.y, 6);
    expect(parseFloat(cursor()!.style.height)).toBeCloseTo(layout().staff(row)!.height, 6);
  };
  /** A click, or a pointer move, in the middle of the drawn bar of a pass, whose row is brought into view. */
  const onBar = async (pass: number, init: MouseEventInit = {}, type: 'click' | 'mouseMove' = 'click') => {
    tab.topBar = drawnOf(pass);
    await sleep(0);
    const box = layout().barBox(drawnOf(pass))!;
    const row = rowElement(box.row);
    await fireEvent[type](row, { clientX: box.x + box.width / 2, ...init });
    await sleep(0);
    return row;
  };
  const cursorLogs = () => logs().filter((m) => m.startsWith('tab cursor '));

  it('has nothing without a sync, and clicks do nothing', async () => {
    await open();
    await at(start(3), { playing: true });
    await at(start(3) + 100);
    expect(document.querySelector('.tab-under')).toBeNull();
    expect(frames.size).toBe(0);
    const row = await onBar(3);
    await onBar(3, { shiftKey: true });
    await onBar(3, {}, 'mouseMove');
    expect(row.title).toBe('');
    expect(of('player_jump')).toEqual([]);
    expect(of('set_tab_point')).toEqual([]);
  });

  it('moves the cursor between the events, in a layer under the picture', async () => {
    await open(() => ({}));
    expect(cursor()).toBeNull();
    await at(start(0) + 500);
    expectCursor(start(0) + 500);
    for (const row of rowElements()) {
      expect([...row.children].map((c) => c.tagName)).toEqual(row.querySelector('.tab-under') ? ['DIV', 'svg'] : ['svg']);
      expect(row.lastElementChild!.nextElementSibling).toBeNull();
    }
    expect(rowElement(rowOfPass(0)).firstElementChild!.className).toBe('tab-under');
    expect(frames.size).toBe(0);

    await at(start(0) + 600, { playing: true });
    expect(frames.size).toBe(1);
    await frame(60);
    expectCursor(start(0) + 660);
    await frame(40);
    expectCursor(start(0) + 700);
    // Only the cursor's transform is written.
    const picture = rowElement(rowOfPass(0)).lastElementChild;
    const writes: MutationRecord[] = [];
    const observer = new MutationObserver((list) => writes.push(...list));
    observer.observe(screen.getByTestId('tab-rows'), { subtree: true, childList: true, attributes: true });
    await frame(30);
    await frame(30);
    writes.push(...observer.takeRecords());
    observer.disconnect();
    expect(writes.map((w) => [w.target, w.attributeName])).toEqual([[cursor(), 'style'], [cursor(), 'style']]);
    expect(rowElement(rowOfPass(0)).lastElementChild).toBe(picture);

    await at(start(0) + 700, { speed_pct: 50 }, 0);
    await at(start(0) + 750);
    await frame(100);
    expectCursor(start(0) + 800);
    for (const held of [{ counting_in: true }, { playing: false }]) {
      await at(start(0) + 900, { playing: true, counting_in: false, ...held });
      expect(frames.size).toBe(0);
      await frame(200);
      expectCursor(start(0) + 900);
    }
    await at(0, { playing: false });
    expect(cursor()).toBeNull();
    expect(cursorLogs()).toEqual([`tab cursor bar=0 row=${rowOfPass(0)}`]);
  });

  it('stops the frames when the view is left', async () => {
    await open(() => ({}));
    await at(start(0), { playing: true });
    expect(frames.size).toBe(1);
    cleanup();
    expect(frames.size).toBe(0);
  });

  it('puts the row being played on top, also back at a repeat, and logs each bar once', async () => {
    await open(() => ({}));
    const { first, second } = repeat();
    const last = bars().length - 1;
    for (const pass of [first, second, last, first]) {
      await at(start(pass) + 10, { playing: true });
      expect(tabRows().top, `pass ${pass}`).toBe(rowOfPass(pass));
      expectCursor(start(pass) + 10);
    }
    calls = [];
    await at(start(second), { playing: true });
    await at(start(second) + 100);
    await frame();
    expect(cursorLogs()).toEqual([`tab cursor bar=${second} row=${rowOfPass(second)}`]);
    // Paused, one can look around; the next event at the same place brings nothing back.
    await at(start(last), { playing: false });
    await fireEvent.wheel(screen.getByTestId('tab-area'), { deltaY: -10000 });
    await at(start(last));
    expect(tabRows().top).toBe(0);
    expect(tabSync.following).toBe(true);
    expect(cursor()).toBeNull();
    // Play goes back to the cursor.
    await at(start(last), { playing: true });
    expect(tabRows().top).toBe(rowOfPass(last));
  });

  it('lights the notes to play in the shown lane, for as long as they last', async () => {
    await open(() => ({}));
    const boxes = () => [...document.querySelectorAll<HTMLElement>('.tab-note')];
    let lit = 0;
    for (const pass of [0, 1, 2]) {
      for (const part of [0.05, 0.3, 0.55, 0.8]) {
        await at(start(pass) + 2000 * part, { playing: false });
        const want = layout().notesAt(drawnOf(pass), part);
        expect(boxes()).toHaveLength(want.length);
        const row = rowOfPass(pass);
        const staff = layout().staff(row)!;
        boxes().forEach((box, i) => {
          const { x, y, width, height } = want[i];
          const [left, top] = move(box);
          const size = [parseFloat(box.style.width), parseFloat(box.style.height)];
          [left, top, ...size].forEach((n, j) => expect(n).toBeCloseTo([x - 3, y - 3, width + 6, height + 6][j]));
          // On the strings of its row.
          expect(box.closest('.tab-row')).toBe(rowElement(row));
          expect(top + size[1] / 2).toBeGreaterThan(staff.y - 1);
          expect(top + size[1] / 2).toBeLessThan(staff.y + staff.height + 1);
        });
        lit += want.length;
      }
    }
    expect(lit).toBeGreaterThan(0);
    // Ahead of the first bar nothing is to be played.
    await at(0, { playing: false });
    expect(boxes()).toHaveLength(0);
  });

  it('stops following at the wheel while it plays; the button, a click and Play follow again', async () => {
    await open(() => ({}));
    const last = bars().length - 1;
    const away = async () => {
      await at(start(last), { playing: true });
      await fireEvent.wheel(screen.getByTestId('tab-area'), { deltaY: -10000 });
      await at(start(last) + 100);
      expect(tabSync.following).toBe(false);
      expect(tabRows().top).toBe(0);
      expect(screen.getByTestId('tab-sync').getAttribute('data-state-sync')).toBe('follow');
    };
    const back = async () => {
      expect(tabSync.following).toBe(true);
      expect(tabRows().top).toBe(rowOfPass(last));
    };
    await away();
    expect(logs()).toContain('tab follow=off via=wheel');
    await press('tab-sync');
    await back();
    await away();
    follow('key');
    await sleep(0);
    await back();
    await away();
    await at(start(last), { playing: false });
    await at(start(last), { playing: true });
    await back();
    expect(logs()).toContain('tab follow=on via=play');
    await away();
    // A click on a bar of another row jumps there.
    await fireEvent.click(rowElement(0), { clientX: layout().barBox(0)!.x + 2 });
    await sleep(0);
    expect(of('player_jump').at(-1)).toMatchObject({ position: start(0), beat: false });
    expect(tabSync.following).toBe(true);
    expect(tabRows().top).toBe(0);
    expect(logs()).toContain('tab follow=on via=click');
  });

  it('plays from the pass nearest in time of a clicked bar, and says when there is none', async () => {
    await open(() => ({}));
    const { first, second } = repeat();
    for (const [near, pass, time] of [[start(first), first, 1], [start(second) + 10, second, 2]]) {
      await at(near);
      const row = await onBar(first, {}, 'mouseMove');
      expect(row.title).toBe('Click: play from here. Shift + click: this bar starts here.');
      await onBar(first);
      expect(of('player_jump').at(-1)).toEqual({ id: t.id, position: start(pass), beat: false });
      expect(logs()).toContain(`tab click bar=${pass} pass=${time} ms=${start(pass)}`);
    }
    const jumps = of('player_jump').length;
    const missing = bars().length - 1;
    await sync({ bars: viewOf().bars.map((ms, i) => (drawnOf(i) === drawnOf(missing) ? null : ms)), doubtful: { [first]: 'time' } });
    await at(start(first));
    expect((await onBar(missing, {}, 'mouseMove')).title).toBe('This bar is not in the recording. Shift + click: it starts here.');
    await onBar(missing);
    expect(of('player_jump')).toHaveLength(jumps);
    expect((await onBar(first, {}, 'mouseMove')).title).toBe('May be out of time. Click: play from here. Shift + click: this bar starts here.');
  });

  it('sets the point of a Shift + clicked bar where the sound is, and marks the points', async () => {
    await open(() => ({}));
    const { first, second } = repeat();
    await at(start(second) + 40, { playing: true });
    await at(start(second) + 100.4);
    now += 30;
    await onBar(first, { shiftKey: true });
    expect(of('set_tab_point').at(-1)).toMatchObject({ bar: second, ms: start(second) + 130 });
    expect(of('player_jump')).toEqual([]);

    job({ phase: 'cancelled' });
    await sync({ points: { '0': start(0), [second]: start(second) } });
    tab.topBar = 0;
    await at(0, { playing: false });
    const marks = () => [...document.querySelectorAll<HTMLElement>('.tab-point')];
    const shown = () => [0, second].filter((pass) => rowOfPass(pass) >= tabRows().top && rowOfPass(pass) < tabRows().top + tabRows().shown);
    expect(marks().map((m) => Number(m.dataset.bar)).sort((a, b) => a - b)).toEqual(shown().map(drawnOf).sort((a, b) => a - b));
    expect(shown().length).toBeGreaterThan(0);
    const staff = layout().staff(rowOfPass(0))!;
    expect(move(marks()[0])).toEqual([layout().barBox(drawnOf(0))!.x - 6, staff.y + staff.height]);
    expect(marks()[0].closest('.tab-under')!.nextElementSibling!.tagName).toBe('svg');
  });

  it('sets a point on a bar without a time with Shift + click: the pass between the nearest times', async () => {
    await open(() => ({}));
    const { first, second } = repeat();
    for (const pass of [first, second]) {
      // A new sync each time: this mock never ends the job of a point.
      await sync({ bars: viewOf().bars.map((ms, i) => (drawnOf(i) === drawnOf(first) ? null : ms)) });
      await at(start(pass) + 30);
      await onBar(first, { shiftKey: true });
      expect(of('set_tab_point').at(-1)).toMatchObject({ bar: pass, ms: start(pass) + 30 });
    }
    expect(of('player_jump')).toEqual([]);
  });

  it('sets a point on the pass without a time with Shift + click where that one belongs', async () => {
    await open(() => ({}));
    const { first, second } = repeat();
    for (const pass of [first, second]) {
      await sync({ bars: viewOf().bars.map((ms, i) => (i === second ? null : ms)) });
      await at(start(pass) + 30);
      await onBar(first, { shiftKey: true });
      expect(of('set_tab_point').at(-1)).toMatchObject({ bar: pass, ms: start(pass) + 30 });
    }
  });

  it('shows the red of a pass without a time beside the pass with one, and says so', async () => {
    await open();
    const { first, second } = repeat();
    await sync({ bars: viewOf().bars.map((ms, i) => (i === second ? null : ms)), doubtful: { [second]: 'missing' } });
    ui.theme = 'dark';
    await sleep(0);
    tab.topBar = drawnOf(first);
    await sleep(0);
    await at(start(first));
    expect(rowElement(rowOfPass(first)).querySelectorAll('text[fill="#FF5C5C" i]').length).toBeGreaterThan(0);
    expect((await onBar(first, {}, 'mouseMove')).title).toBe(
      'One of its repeats is not in the recording. Click: play from here. Shift + click: this bar starts here.',
    );
  });

  it('shows the red of the pass being played, else of the one a click would go to', async () => {
    await open();
    const { first, second } = repeat();
    await sync({ doubtful: { [second]: 'time' } });
    const red = () => rowElement(rowOfPass(first)).querySelectorAll('text[fill="#FF5C5C" i]').length;
    const show = async (ms: number) => {
      tab.topBar = drawnOf(first);
      await sleep(0);
      await at(ms);
      tab.topBar = drawnOf(first);
      await sleep(0);
    };
    ui.theme = 'dark';
    await sleep(0);
    await show(start(first));
    expect(red()).toBe(0);
    await show(start(second));
    expect(red()).toBeGreaterThan(0);
    expect(rowElement(rowOfPass(first)).lastElementChild!.tagName).toBe('svg');
  });

  it('keeps the row of the cursor on top through zoom and another lane; not following, the first bar', async () => {
    await open(() => ({}), 376, 300);
    const pass = 20;
    const onTop = () => {
      expect(tabRows().top).toBe(rowOfPass(pass));
      expectCursor(start(pass));
    };
    await at(start(pass));
    onTop();
    zoomTab(1);
    await sleep(0);
    onTop();
    chooseLane(tab.file!.lanes[1].index);
    await sleep(0);
    onTop();
    ui.playerHidden = 'all';
    resize(376, 500);
    await sleep(0);
    onTop();

    stopFollowing('panel');
    tab.topBar = 0;
    await sleep(0);
    zoomTab(1);
    await sleep(0);
    expect(tabRows().top).toBe(0);
  });

  const numbers = () => [...document.querySelectorAll<HTMLElement>('.tab-bookmark')];
  const numberOf = (n: number) => numbers().find((e) => e.textContent === String(n))!;
  const bookmark = async (...list: [number, number | null][]) => {
    pl.snap!.bookmarks = list.map(([n, ms]) => ({ n, ms })).sort((a, b) => a.n - b.n);
    await sleep(0);
  };
  /** The boxes of a row from the left, as [left, right]. */
  const spans = (row: Element) =>
    [...row.querySelectorAll<HTMLElement>('.tab-bookmark')]
      .map((e) => [move(e)[0], move(e)[0] + parseFloat(e.style.width)])
      .sort((a, b) => a[0] - b[0]);
  const expectApart = () => {
    for (const row of rowElements()) {
      spans(row).slice(1).forEach(([left], i) => expect(left).toBeGreaterThanOrEqual(spans(row)[i][1]));
    }
  };

  it('puts the number of a bookmark over its bar, under the picture', async () => {
    await open(() => ({}), 911, 620);
    // Just before a bar line, two in one bar in the order of time, after the recording, before the first bar.
    await bookmark([3, start(1) - 20], [7, start(2) + 100], [1, start(2) + 900], [4, null], [5, 0]);
    expect(numbers().map((e) => e.textContent).sort()).toEqual(['1', '3', '7']);
    expect(numberOf(3).dataset.bar).toBe(String(drawnOf(1)));
    for (const [n, pass] of [[3, 1], [7, 2]]) {
      const mark = numberOf(n);
      const box = layout().barBox(drawnOf(pass))!;
      const layer = mark.parentElement!;
      expect(layer.className).toBe('tab-under');
      expect(layer.nextElementSibling!.tagName).toBe('svg');
      expect(layer.parentElement).toBe(rowElement(box.row));
      const [x, y] = move(mark);
      expect(x).toBeCloseTo(box.x + 14, 6);
      expect(y).toBeCloseTo(Math.max(0, layout().staff(box.row)!.y - 17), 6);
      expect(mark.style.width).toBe('16px');
    }
    expect(move(numberOf(1))[0]).toBeGreaterThanOrEqual(move(numberOf(7))[0] + 16);
    expectApart();
  });

  it('puts numbers on one place in the order of the keys, 1 to 9, 0, as on the waveform', async () => {
    await open(() => ({}), 911, 620);
    const ms = start(1) + 100;
    await bookmark([0, ms], [1, ms], [9, ms]);
    const fromLeft = numbers().sort((a, b) => move(a)[0] - move(b)[0]);
    expect(fromLeft.map((e) => e.textContent)).toEqual(['1', '9', '0']);
  });

  it('shows a repeat on the drawn bar, and the tooltip tells the pass', async () => {
    await open(() => ({}));
    const { first, second } = repeat();
    for (const [pass, name] of [[first, 'Bookmark 3.'], [second, 'Bookmark 3 (2nd time).']] as const) {
      await bookmark([3, start(pass) + 100]);
      const row = await onBar(first, {}, 'mouseMove');
      expect(numbers().map((e) => e.dataset.bar)).toEqual([String(drawnOf(first))]);
      expect(row.title).toContain(`this bar starts here. ${name}`);
    }
  });

  it('keeps the numbers of the first row clear of the logo', async () => {
    await open(() => ({}), 911, 620);
    for (const zoom of [100, 200, 50]) {
      while (ui.tabZoom !== zoom) zoomTab(ui.tabZoom < zoom ? 1 : -1);
      await sleep(0);
      tab.topBar = 0;
      const last = bars().findIndex((b) => b[2] === layout().rows[0].lastBar);
      await bookmark(...Array.from({ length: 10 }, (_, n): [number, number] => [n, start(last) + 100 + n]));
      const inFirst = spans(rowElement(0));
      expect(inFirst, `zoom ${zoom}`).toHaveLength(
        numbers().filter((e) => layout().rowOfBar(Number(e.dataset.bar)) === 0).length,
      );
      expect(inFirst.length).toBeGreaterThan(0);
      expect(inFirst.at(-1)![1]).toBeLessThanOrEqual(tab.sheet!.width - (64 * zoom) / 100);
      expectApart();
    }
    ui.tabZoom = 100;
  });

  it('changes no row, and follows zoom, paging, the lane and delete', async () => {
    await open(() => ({}));
    const shape = () => [tabRows().heights, tabRows().shown, rowElements().length, views().at(-1)!.replace(/ layout_ms=.*/, '')];
    const before = shape();
    const marked = bars().map((_, pass) => pass).slice(0, 10);
    await bookmark(...marked.map((pass, n): [number, number] => [n, start(pass) + 100]));
    expect(shape()).toEqual(before);

    /** One number for every bookmarked bar that is in a shown row, over that row. */
    const expectNumbers = (list = marked) => {
      const { top, shown } = tabRows();
      const want = list.map((pass) => drawnOf(pass)).filter((bar) => {
        const row = layout().rowOfBar(bar);
        return row >= top && row < top + shown;
      });
      expect(numbers().map((e) => Number(e.dataset.bar)).sort((a, b) => a - b)).toEqual([...want].sort((a, b) => a - b));
      for (const e of numbers()) {
        expect(e.closest('.tab-row')).toBe(rowElement(layout().rowOfBar(Number(e.dataset.bar))));
      }
    };
    expectNumbers();
    expect(numbers().length).toBeGreaterThan(0);
    zoomTab(1);
    await sleep(0);
    expectNumbers();
    pageTab(1);
    await sleep(0);
    expectNumbers();
    chooseLane(tab.file!.lanes[1].index);
    await sleep(0);
    tab.topBar = 0;
    await sleep(0);
    expectNumbers();

    // A snapshot with the same bookmarks redraws nothing.
    const same = numbers();
    pl.snap!.bookmarks = pl.snap!.bookmarks.map((b) => ({ ...b }));
    await sleep(0);
    expect(numbers()).toEqual(same);
    expect(numbers()[0]).toBe(same[0]);

    await bookmark(...marked.slice(1).map((pass, n): [number, number] => [n + 1, start(pass) + 100]));
    expectNumbers(marked.slice(1));
    ui.tabZoom = 100;
  });

  it('has no numbers without a sync', async () => {
    await open();
    await bookmark([1, start(1)]);
    expect(document.querySelector('.tab-under')).toBeNull();
    expect(numbers()).toEqual([]);
  });
});
