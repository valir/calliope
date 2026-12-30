import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import PlayerView from './PlayerView.svelte';
import SettingsView from './SettingsView.svelte';
import SourceSelect from '../components/player/SourceSelect.svelte';
import { lib, resetLibrary } from '$lib/library-state.svelte';
import { pl, resetPlayer } from '$lib/player-state.svelte';
import { ui } from '$lib/app-state.svelte';
import { BOOKMARK_KEYS, PLAYER_KEYS } from '$lib/player-keys';
import { resetTab, tab, tabRows } from '$lib/tab-state.svelte';
import { resetTabSync, tabSync } from '$lib/tab-sync.svelte';
import { FIXTURE_TRACKS, PLAYER_FIXTURE_TRACKS } from '$lib/fixture-tracks';
import type { Channel } from '@tauri-apps/api/core';
import type { PlayerEvent, PlayerLoop, PlayerSnapshot, PlayerTransport } from '$lib/ipc';

const [practice] = PLAYER_FIXTURE_TRACKS;

let commands: string[];
let logs: string[];
beforeEach(() => {
  resetLibrary();
  commands = [];
  logs = [];
  mockIPC((cmd, args) => {
    commands.push(cmd);
    if (cmd === 'frontend_log') logs.push(String((args as { message: string }).message));
    if (cmd === 'get_repository') return { root: '/tmp/repo', is_default: true, status: 'ok' };
    if (cmd === 'list_tracks') return { root: '/tmp/repo', tracks: structuredClone(FIXTURE_TRACKS), problems: [] };
    return undefined;
  });
});
afterEach(() => {
  cleanup();
  clearMocks();
});

describe('Player view', () => {
  it('shows the shared tree, rescans on mount, and selecting sets lib.selectedId', async () => {
    render(PlayerView);
    await waitFor(() => expect(screen.queryAllByRole('treeitem').length).toBeGreaterThan(0));
    expect(commands).toContain('list_tracks');
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Player');
    expect(screen.getByTestId('tab-box')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Expand all' }));
    await tick();
    await fireEvent.click(screen.getByRole('treeitem', { name: /Glass Harbour$/ }));
    await tick();
    expect(lib.selectedId).toBe(FIXTURE_TRACKS[6].id);
    // Read-only tree: no Delete button, and Alt+ArrowUp reorders nothing.
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
    const row = screen.getByRole('treeitem', { name: /Glass Harbour$/ });
    row.focus();
    await fireEvent.keyDown(row, { key: 'ArrowUp', altKey: true });
    await tick();
    expect(commands).not.toContain('update_tracks');
  });

  it('Ctrl+L collapses the tree to a rail and the button or Ctrl+L restores it', async () => {
    render(PlayerView);
    await waitFor(() => expect(screen.queryAllByRole('treeitem').length).toBeGreaterThan(0));
    expect(document.getElementById('view-heading')).toBeTruthy();

    await fireEvent.keyDown(window, { code: 'KeyL', ctrlKey: true });
    await tick();
    expect(screen.queryAllByRole('treeitem')).toHaveLength(0);
    expect(screen.getByTestId('tree-rail')).toBeTruthy();
    expect(document.getElementById('view-heading')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Library' }).getAttribute('title')).toBe('Show the library (Ctrl+L)');
    expect(logs).toContain('player tree collapsed=true');

    await fireEvent.click(screen.getByRole('button', { name: 'Library' }));
    await tick();
    expect(screen.queryByTestId('tree-rail')).toBeNull();
    expect(screen.queryAllByRole('treeitem').length).toBeGreaterThan(0);
    expect(document.getElementById('view-heading')).toBeTruthy();
    expect(logs).toContain('player tree collapsed=false');

    await fireEvent.keyDown(window, { code: 'KeyL', ctrlKey: true });
    await tick();
    expect(screen.getByTestId('tree-rail')).toBeTruthy();
    await fireEvent.keyDown(window, { code: 'KeyL', ctrlKey: true });
    await tick();
    expect(screen.queryByTestId('tree-rail')).toBeNull();
  });
});

describe('SourceSelect', () => {
  it('lists the given options and reports a change', async () => {
    const changes: string[] = [];
    render(SourceSelect, {
      sources: [
        { key: 'backing:backing', label: 'Backing' },
        { key: 'stem:drums', label: 'Drums' },
      ],
      value: 'backing:backing',
      onchange: (k: string) => changes.push(k),
    });
    const trigger = screen.getByRole('button', { name: 'Audio source' });
    expect(trigger.textContent).toContain('Backing');
    await fireEvent.keyDown(trigger, { key: 'ArrowDown' });
    await tick();
    const options = await screen.findAllByRole('option');
    expect(options.map((o) => o.textContent?.trim())).toEqual(['Backing', 'Drums']);
    await fireEvent.pointerUp(options[1]);
    await fireEvent.click(options[1]);
    await waitFor(() => expect(changes).toEqual(['stem:drums']));
  });
});

describe('Settings placeholders', () => {
  it('both name gui-audio-midi-settings', () => {
    render(SettingsView);
    const text = document.body.textContent!;
    expect(text.match(/This section will be filled by: gui-audio-midi-settings\./g)).toHaveLength(2);
    expect(text).not.toContain('gui-play-backing-track');
  });
});

describe('Player keyboard shortcuts', () => {
  const idle: PlayerTransport = {
    playing: false, counting_in: false, resume_pending: false, position_ms: 0, heard_ms: 0, loop_playing: false, bpm: 0, played_bpm: 0, speed_pct: 100, tempo_index: null, training: null,
  };
  const complete: PlayerLoop = {
    id: 'l1', start: { tick: 64 }, end: { tick: 192 }, start_ms: 2000, end_ms: 10000, repeat: false, count_in: false, training: { on: false, start: 70, end: 100, step: 5, repeats: 2 },
  };
  const incomplete: PlayerLoop = { ...complete, id: 'l2', end: null, end_ms: null };
  let snap: PlayerSnapshot;
  let events: Channel<PlayerEvent> | undefined;
  let calls: [string, Record<string, unknown>][];
  const of = (cmd: string) => calls.filter((c) => c[0] === cmd).map((c) => c[1]);
  const flush = () => new Promise((r) => setTimeout(r, 0));

  async function open(loops: PlayerLoop[]) {
    snap = {
      id: practice.id, title: 'T', sources: [{ key: 'backing:backing', label: 'Backing' }], source: 'backing:backing',
      duration_ms: 20000, sample_rate: 44100, peaks: [], mode: 'bpm',
      tempo: { beats_per_bar: 4, segments: [{ start_ms: 0, bpm: 120 }], multi: false }, speed_pct: 100,
      loops, current_loop: 0, loop_message: null,
      transport: { ...idle }, note: null, read_only: false, bpm_detect: null, bookmarks: [],
    };
    lib.selectedId = practice.id;
    render(PlayerView);
    await waitFor(() => expect(pl.status).toBe('active'));
    await flush();
  }

  beforeEach(() => {
    calls = [];
    resetPlayer();
    mockIPC((cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      calls.push([cmd, a]);
      if (cmd === 'open_player') {
        events = a.events as Channel<PlayerEvent>;
        return snap;
      }
      if (cmd === 'player_loop' || cmd === 'player_tempo' || cmd === 'player_bookmark') return snap;
      if (cmd.startsWith('player_')) return { ...idle };
      if (cmd === 'get_repository') return { root: '/r', is_default: false, status: 'ok' };
      if (cmd === 'list_tracks') return { root: '/r', tracks: [practice], problems: [] };
      return null;
    });
  });

  const key = async (init: KeyboardEventInit, target: Element | Window = window) => {
    await fireEvent.keyDown(target, init);
    await flush();
  };

  it('digits act on the bookmarks wherever the focus does not keep them', async () => {
    await open([complete]);
    snap.bookmarks = pl.snap!.bookmarks = [{ n: 3, ms: 5000 }];
    /** True when the Player left the key to the page. */
    const press = async (target: Element | Window, init: KeyboardEventInit = {}) => {
      const left = await fireEvent.keyDown(target, { key: '3', code: 'Digit3', ...init });
      await flush();
      return left;
    };
    const targets = [
      window, screen.getAllByRole('treeitem')[0], screen.getByTestId('player-waveform'),
      screen.getByRole('button', { name: 'Prev' }), screen.getByTestId('source-select'), screen.getByRole('slider', { name: 'Position' }),
    ];
    for (const target of targets) expect(await press(target)).toBe(false);
    expect(of('player_jump')).toEqual(targets.map(() => ({ id: practice.id, position: 5000, beat: false })));
    expect(of('player_play')).toHaveLength(0);
    expect(of('player_pause')).toHaveLength(0);

    await press(window, { ctrlKey: true });
    await press(window, { ctrlKey: true, shiftKey: true });
    expect(of('player_bookmark').map((c) => c.action)).toEqual([{ kind: 'set', n: 3, ms: null }, { kind: 'delete', n: 3 }]);
    expect(of('frontend_log').map((c) => c.message).filter((m) => String(m).startsWith('player key='))).toEqual([
      ...targets.map(() => 'player key=3'), 'player key=Ctrl+3', 'player key=Ctrl+Shift+3',
    ]);

    calls = [];
    // Auto-repeat acts once: the repeats are taken from the page and do nothing.
    await press(window);
    expect(await press(window, { repeat: true })).toBe(false);
    expect(of('player_jump')).toHaveLength(1);

    calls = [];
    expect(await press(window, { altKey: true })).toBe(true);
    expect(await press(screen.getByLabelText('Search tracks'))).toBe(true);
    await press(window, { key: '?', code: 'Minus', shiftKey: true });
    const dialog = await screen.findByRole('dialog', { name: 'Keyboard shortcuts' });
    expect(await press(dialog)).toBe(true);
    expect(await press(window)).toBe(true);
    await press(dialog, { key: 'Escape', code: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await fireEvent.keyDown(screen.getByTestId('source-select'), { key: 'ArrowDown' });
    const [option] = await screen.findAllByRole('option');
    expect(await press(option)).toBe(true);
    expect(await press(window, { ctrlKey: true })).toBe(true);
    expect(of('player_jump')).toHaveLength(0);
    expect(of('player_bookmark')).toHaveLength(0);
  });

  it('a closed event reopens the track at once while the view is shown', async () => {
    await open([complete]);
    expect(of('open_player')).toHaveLength(1);
    events!.onmessage({ kind: 'closed', id: practice.id });
    await waitFor(() => expect(of('open_player')).toHaveLength(2));
    await waitFor(() => expect(pl.status).toBe('active'));
  });

  it('Space toggles play outside fields, buttons and the select, also on a slider and the tree', async () => {
    await open([complete]);
    await key({ code: 'Space', key: ' ' });
    expect(of('player_play')).toHaveLength(1);
    await key({ code: 'Space', key: ' ' }, screen.getByRole('textbox', { name: 'BPM' }));
    await key({ code: 'Space', key: ' ' }, screen.getByRole('button', { name: 'Prev' }));
    await key({ code: 'Space', key: ' ' }, screen.getByTestId('loop-slider'));
    await key({ code: 'Space', key: ' ' }, screen.getAllByRole('treeitem')[0]);
    expect(of('player_play')).toHaveLength(3);
    // Last: Space opens the list, which then keeps every key.
    await key({ code: 'Space', key: ' ' }, screen.getByTestId('source-select'));
    expect(of('player_play')).toHaveLength(3);
    expect(of('player_pause')).toHaveLength(0);
  });

  it('auto-repeat of Space, b, e and l does nothing', async () => {
    await open([complete]);
    await key({ code: 'Space', key: ' ', repeat: true });
    await key({ key: 'b', code: 'KeyB', repeat: true });
    await key({ key: 'e', code: 'KeyE', repeat: true });
    await key({ key: 'l', code: 'KeyL', repeat: true });
    await key({ key: 'L', code: 'KeyL', shiftKey: true, repeat: true });
    expect(of('player_play')).toHaveLength(0);
    expect(of('player_loop')).toHaveLength(0);
  });

  it('[ and ] step the speed, also from the waveform; auto-repeat and other fields do nothing', async () => {
    await open([complete]);
    const speed = () => of('player_tempo').map((c) => c.action);
    await key({ key: '[', code: 'BracketLeft' });
    await key({ key: ']', code: 'BracketRight' });
    expect(speed()).toEqual([{ kind: 'speed-step', steps: -1 }, { kind: 'speed-step', steps: 1 }]);
    await key({ key: '[', code: 'BracketLeft', repeat: true });
    await key({ key: ']', code: 'BracketRight', repeat: true });
    await key({ key: '[', code: 'BracketLeft' }, screen.getByRole('textbox', { name: 'BPM' }));
    expect(speed()).toHaveLength(2);
    const wf = document.createElement('canvas');
    wf.setAttribute('role', 'slider');
    wf.setAttribute('data-player-keys', '');
    document.body.append(wf);
    await key({ key: ']', code: 'BracketRight' }, wf);
    wf.remove();
    expect(speed()).toHaveLength(3);
  });

  it('b and e mark start and end', async () => {
    await open([complete]);
    await key({ key: 'b', code: 'KeyB' });
    await key({ key: 'e', code: 'KeyE' });
    expect(of('player_loop')).toMatchObject([
      { action: { kind: 'mark', edge: 'start' } },
      { action: { kind: 'mark', edge: 'end' } },
    ]);
    await key({ key: 'b', code: 'KeyB' }, screen.getByRole('textbox', { name: 'BPM' }));
    expect(of('player_loop')).toHaveLength(2);
  });

  it('arrows select the previous or next loop outside the tree', async () => {
    await open([complete]);
    await key({ key: 'ArrowLeft', code: 'ArrowLeft' });
    await key({ key: 'ArrowRight', code: 'ArrowRight' });
    expect(of('player_loop')).toMatchObject([
      { action: { kind: 'select', delta: -1 } },
      { action: { kind: 'select', delta: 1 } },
    ]);
    await key({ key: 'ArrowRight', code: 'ArrowRight' }, screen.getAllByRole('treeitem')[0]);
    await key({ key: 'ArrowLeft', code: 'ArrowLeft' }, screen.getByRole('tree'));
    expect(of('player_loop')).toHaveLength(2);
  });

  it('L toggles repeat on a complete loop and does nothing on an incomplete one', async () => {
    await open([complete]);
    await key({ key: 'L', code: 'KeyL', shiftKey: true });
    await key({ key: 'l', code: 'KeyL' });
    expect(of('player_loop')).toMatchObject([{ action: { kind: 'flags', repeat: true, count_in: false } }, { action: { kind: 'flags', repeat: true } }]);
    cleanup();
    calls = [];
    resetPlayer();
    await open([incomplete]);
    await key({ key: 'L', code: 'KeyL', shiftKey: true });
    expect(of('player_loop')).toHaveLength(0);
  });

  it('Ctrl+L works with the focus on a field in the view', async () => {
    await open([complete]);
    await key({ code: 'KeyL', key: 'l', ctrlKey: true }, screen.getByRole('textbox', { name: 'BPM' }));
    expect(screen.getByTestId('tree-rail')).toBeTruthy();
    expect(of('player_loop')).toHaveLength(0);
  });
});

describe('Player keys (gui-tablatures plan 2.9), with a tab shown', () => {
  const idle: PlayerTransport = {
    playing: false, counting_in: false, resume_pending: false, position_ms: 0, heard_ms: 0, loop_playing: false, bpm: 0, played_bpm: 0, speed_pct: 80, tempo_index: 0, training: null,
  };
  const loop: PlayerLoop = {
    id: 'l1', start: { tick: 64 }, end: { tick: 192 }, start_ms: 2000, end_ms: 10000, repeat: false, count_in: false, training: { on: false, start: 70, end: 100, step: 5, repeats: 2 },
  };
  const track = { ...practice, tablatures: ['band.gp'] };
  const bytes = () =>
    new Uint8Array(readFileSync(resolve(import.meta.dirname, '../../../tests/fixtures/tablature/band.gp'))).buffer;
  const flush = () => new Promise((r) => setTimeout(r, 0));
  const realObserver = globalThis.ResizeObserver;
  const realContext = HTMLCanvasElement.prototype.getContext;

  let calls: [string, Record<string, unknown>][];
  let synced: boolean;
  let bookmarks: PlayerSnapshot['bookmarks'];
  const names = () => calls.map((c) => c[0]).filter((c) => /^player_(play|pause|jump|skip|tempo|loop)$/.test(c));
  const actions = (cmd: string) => calls.filter((c) => c[0] === cmd).map((c) => c[1].action);

  beforeAll(() => {
    // jsdom has no layout: the box's area gets a size.
    globalThis.ResizeObserver = class {
      constructor(private callback: ResizeObserverCallback) {}
      observe(el: Element) {
        if (el.getAttribute('data-testid') !== 'tab-area') return;
        this.callback([{ target: el, contentRect: { width: 911, height: 300 } } as unknown as ResizeObserverEntry], this as never);
      }
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver;
    HTMLCanvasElement.prototype.getContext = () => null;
  });
  afterAll(() => {
    globalThis.ResizeObserver = realObserver;
    HTMLCanvasElement.prototype.getContext = realContext;
  });

  beforeEach(() => {
    calls = [];
    synced = false;
    bookmarks = [];
    resetPlayer();
    resetTab();
    resetTabSync();
    ui.playerHidden = 'none';
    ui.tabZoom = 100;
    mockIPC((cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      calls.push([cmd, a]);
      const snap: PlayerSnapshot = {
        id: practice.id, title: 'T', sources: [{ key: 'backing:backing', label: 'Backing' }, { key: 'stem:guitar', label: 'Guitar' }],
        source: 'backing:backing', duration_ms: 20000, sample_rate: 44100, peaks: new Array(64).fill(0.5), mode: 'bpm',
        tempo: { beats_per_bar: 4, segments: [{ start_ms: 0, bpm: 120 }], multi: false }, speed_pct: 80,
        loops: [loop], current_loop: 0, loop_message: null, transport: { ...idle }, note: null, read_only: false, bpm_detect: null, bookmarks,
      };
      if (cmd === 'open_player' || cmd === 'player_loop' || cmd === 'player_tempo') return snap;
      if (cmd.startsWith('player_')) return { ...idle };
      if (cmd === 'get_tablature_view' || cmd === 'set_tablature_view') return { active: 'band.gp', lanes: {}, note: null };
      if (cmd === 'read_tablature') return bytes();
      if (cmd === 'get_tab_sync' && synced) {
        const starts = tab.file!.events!.bars.map((_, i) => 2000 * i);
        const view = { bars: starts, end: 2000 * starts.length, holes: {}, points: {}, key: 0, tempo: 1, margin: 0.2, q: 0.3, weak: false, doubtful: {}, unheard: [] };
        return { view, note: null, running: null };
      }
      if (cmd === 'get_repository') return { root: '/r', is_default: false, status: 'ok' };
      if (cmd === 'list_tracks') return { root: '/r', tracks: [structuredClone(track)], problems: [] };
      return null;
    });
  });
  afterEach(() => {
    ui.playerHidden = 'none';
    resetTab();
  });

  async function show() {
    lib.library = { root: '/r', tracks: [structuredClone(track)], problems: [] };
    lib.selectedId = practice.id;
    const view = render(PlayerView);
    await waitFor(() => expect(pl.status).toBe('active'));
    await waitFor(() => expect(tabRows().shown).toBeGreaterThan(0), { timeout: 5000 });
    await flush();
    calls = [];
    return view;
  }
  /** True when the Player left the key to the page. */
  const press = async (key: string, target: Element | Window = document.body, init: KeyboardEventInit = {}) => {
    const left = await fireEvent.keyDown(target, { key, ...init });
    await flush();
    return left;
  };

  it('logs where the Sync button is, for the GUI tests', async () => {
    const real = Element.prototype.getBoundingClientRect;
    Element.prototype.getBoundingClientRect = function () {
      return this.getAttribute('data-testid') === 'tab-sync' ? new DOMRect(500, 40, 100, 40) : real.call(this);
    };
    try {
      await show();
      // Another hide state logs the layout again.
      ui.playerHidden = 'all';
      await waitFor(() => {
        const lines = calls.filter((c) => c[0] === 'frontend_log').map((c) => String(c[1].message));
        expect(lines.findLast((l) => l.startsWith('player layout '))).toContain(' tab_sync=550,60 ');
      });
    } finally {
      Element.prototype.getBoundingClientRect = real;
    }
  });

  it.each(['none', 'all'] as const)('every key of the spec acts from the page (hidden: %s)', async (hidden) => {
    ui.playerHidden = hidden;
    await show();
    const sent = async (key: string, cmd: string, want: unknown) => {
      calls = [];
      expect(await press(key), key).toBe(false);
      expect(actions(cmd), key).toEqual([want]);
    };
    calls = [];
    await press(' ');
    expect(names()).toEqual(['player_play']);
    calls = [];
    await press('s');
    expect(names()).toEqual(['player_pause', 'player_jump']);
    expect(calls.find((c) => c[0] === 'player_jump')![1]).toMatchObject({ position: 0, beat: false });
    for (const [key, delta] of [[',', -5000], ['.', 5000]] as const) {
      calls = [];
      await press(key);
      expect(calls.find((c) => c[0] === 'player_skip')![1]).toMatchObject({ delta });
    }
    await sent('[', 'player_tempo', { kind: 'speed-step', steps: -1 });
    await sent(']', 'player_tempo', { kind: 'speed-step', steps: 1 });
    await sent('Backspace', 'player_tempo', { kind: 'speed-reset' });
    await sent('p', 'player_loop', { kind: 'play' });
    await sent('l', 'player_loop', { kind: 'flags', repeat: true, count_in: false });
    await sent('c', 'player_loop', { kind: 'flags', repeat: false, count_in: true });
    await sent('t', 'player_loop', { kind: 'training', on: true, start: 70, end: 100, step: 5, repeats: 2 });
    await sent('ArrowLeft', 'player_loop', { kind: 'select', delta: -1 });
    await sent('ArrowRight', 'player_loop', { kind: 'select', delta: 1 });
    await sent('n', 'player_loop', { kind: 'add' });
    await sent('b', 'player_loop', { kind: 'mark', edge: 'start' });
    await sent('e', 'player_loop', { kind: 'mark', edge: 'end' });
    await sent('Home', 'player_tempo', expect.objectContaining({ kind: 'jump-section', edge: 'start' }));
    await sent('End', 'player_tempo', expect.objectContaining({ kind: 'jump-section', edge: 'end' }));
    await sent('m', 'player_tempo', expect.objectContaining({ kind: 'section-flags', metronome: false }));

    expect(await press('+')).toBe(false);
    const zoomed = ui.tabZoom;
    expect(zoomed).toBeGreaterThan(100);
    await press('-');
    expect(ui.tabZoom).toBe(100);
    expect(await press('PageDown')).toBe(false);
    expect(tabRows().top).toBeGreaterThan(0);
    await press('PageUp');
    expect(tabRows().top).toBe(0);
    await press('h');
    expect(ui.playerHidden).toBe(hidden === 'all' ? 'none' : 'all');

    await press('?', document.body, { shiftKey: true });
    const dialog = await screen.findByRole('dialog', { name: 'Keyboard shortcuts' });
    expect(dialog.querySelectorAll('kbd')).toHaveLength(PLAYER_KEYS.length + BOOKMARK_KEYS.length);
  });

  const points = () => calls.filter((c) => c[0] === 'set_tab_point');

  it('D, U and F do nothing without a synced tab', async () => {
    await show();
    for (const key of ['d', 'u', 'f']) expect(await press(key), key).toBe(true);
    expect(points()).toEqual([]);
  });

  it('D sets the bar line at the cursor, F follows again, and Page Down stops following while it plays', async () => {
    synced = true;
    await show();
    await waitFor(() => expect(tabSync.loaded?.view).toBeTruthy());
    pl.transport = { ...idle, heard_ms: 4100.4, position_ms: 4100 };
    for (const [key, init] of [['d', { repeat: true }], ['d', { ctrlKey: true }], ['d', { altKey: true }], ['d', { metaKey: true }]] as const) {
      await press(key, document.body, init);
    }
    await press('d', screen.getByRole('textbox', { name: 'BPM' }));
    expect(points()).toEqual([]);

    pl.transport = { ...pl.transport, playing: true };
    await flush();
    const top = tabRows().top;
    await press('PageDown');
    expect(tabRows().top).toBeGreaterThan(top);
    expect(tabSync.following).toBe(false);
    // Buttons and the tree do not use the key.
    expect(await press('f', screen.getByRole('button', { name: 'Prev' }))).toBe(false);
    expect(tabSync.following).toBe(true);
    await waitFor(() => expect(tabRows().top).toBe(top));

    pl.transport = { ...pl.transport, playing: false };
    await flush();
    await press('PageDown');
    expect(tabSync.following).toBe(true);

    await press('d', screen.getByRole('tree'));
    expect(points().map((c) => [c[1].bar, c[1].ms])).toEqual([[2, 4100]]);
    const done = { bars: tabSync.loaded!.view!.bars, end: tabSync.loaded!.view!.end, holes: {}, points: { '2': 4100 }, key: 0, tempo: 1, margin: 0.2, q: 0.3, weak: false, doubtful: {}, unheard: [] };
    (points()[0][1].progress as { onmessage: (e: unknown) => void }).onmessage({ phase: 'done', view: done });
    await flush();
    await press('u', screen.getByRole('button', { name: 'Prev' }));
    expect(points().map((c) => [c[1].bar, c[1].ms])).toEqual([[2, 4100], [2, null]]);
  });

  it('auto-repeat acts only for Page Up / Down, + and -', async () => {
    await show();
    for (const key of [' ', 's', ',', '[', 'Backspace', 'p', 'n', 'ArrowLeft', 'Home']) {
      expect(await press(key, document.body, { repeat: true }), key).toBe(false);
    }
    await press('h', document.body, { repeat: true });
    expect(ui.playerHidden).toBe('none');
    expect(names()).toEqual([]);
    await press('+', document.body, { repeat: true });
    expect(ui.tabZoom).toBeGreaterThan(100);
    await press('-', document.body, { repeat: true });
    await press('PageDown', document.body, { repeat: true });
    expect(tabRows().top).toBeGreaterThan(0);
    await press('PageUp', document.body, { repeat: true });
    expect(tabRows().top).toBe(0);
  });

  it('AltGr brackets act; Ctrl, Alt and Meta combinations do nothing', async () => {
    await show();
    for (const init of [{ ctrlKey: true }, { altKey: true }, { metaKey: true }]) {
      for (const key of [' ', 's', '[', 'h', '+', 'PageDown']) await press(key, document.body, init);
    }
    expect(names()).toEqual([]);
    expect(ui.playerHidden).toBe('none');
    expect(ui.tabZoom).toBe(100);
    await press('[', document.body, { modifierAltGraph: true });
    await press('[', document.body, { modifierAltGraph: true, ctrlKey: true, altKey: true });
    expect(names()).toEqual(['player_tempo', 'player_tempo']);
  });

  it('a jump to a bookmark follows the synced tab again', async () => {
    synced = true;
    bookmarks = [{ n: 1, ms: 8000 }];
    await show();
    await waitFor(() => expect(tabSync.loaded?.view).toBeTruthy());
    tabSync.following = false;
    await press('1', document.body, { code: 'Digit1' });
    await waitFor(() => expect(tabSync.following).toBe(true));
    expect(names()).toEqual(['player_jump']);
  });

  it.each([
    ['playing', { playing: true }],
    ['looping', { playing: true, loop_playing: true }],
    ['counting in', { counting_in: true }],
    ['paused', {}],
  ])('Stop while %s sends pause before jump', async (_, transport) => {
    await show();
    pl.transport = { ...idle, ...transport };
    await press('s');
    expect(names()).toEqual(['player_pause', 'player_jump']);
  });

  it('each owner keeps its keys and passes the others', async () => {
    await show();
    const passes = async (target: Element, key: string, want: string) => {
      calls = [];
      await press(key, target);
      expect(names(), `${key} on ${target.outerHTML.slice(0, 80)}`).toEqual([want]);
    };
    const keeps = async (target: Element, key: string) => {
      calls = [];
      await press(key, target);
      expect(names(), `${key} on ${target.outerHTML.slice(0, 80)}`).toEqual([]);
    };
    const field = screen.getByRole('textbox', { name: 'BPM' });
    await keeps(field, ' ');
    await keeps(field, 'n');
    const button = screen.getByRole('button', { name: 'Prev' });
    await keeps(button, ' ');
    await passes(button, 'n', 'player_loop');
    const dropdown = screen.getByTestId('source-select');
    await passes(dropdown, 'n', 'player_loop');
    await keeps(dropdown, 'ArrowLeft');
    await keeps(dropdown, 'g'); // no typeahead
    expect(calls.map((c) => c[0])).not.toContain('player_select_source');
    const slider = screen.getByRole('slider', { name: 'Position' });
    await keeps(slider, 'ArrowLeft');
    await passes(slider, ' ', 'player_play');
    const waveform = screen.getByTestId('player-waveform');
    await keeps(waveform, 'ArrowLeft');
    await passes(waveform, 'Backspace', 'player_tempo');
    const row = screen.getByRole('tree').querySelector('[role="treeitem"]')!;
    await keeps(row, 'Home');
    await passes(row, ' ', 'player_play');
  });

  it('every text field of the Player keeps every key, also with the training popover open', async () => {
    await show();
    const fields = () => [...document.querySelectorAll<HTMLElement>('input:not([type="checkbox"], [type="radio"], [type="range"]), textarea')];
    const typeInAll = async (): Promise<number> => {
      const found = fields();
      for (const field of found) {
        for (const k of PLAYER_KEYS) {
          // Home, End and the Enter-like keys belong to the field too.
          expect(await press(k.key, field), `${k.key} in ${field.getAttribute('aria-label') ?? field.outerHTML.slice(0, 80)}`).toBe(true);
        }
      }
      return found.length;
    };
    const untouched = () => {
      expect(names()).toEqual([]);
      expect([ui.tabZoom, tabRows().top, ui.playerHidden]).toEqual([100, 0, 'none']);
      expect(screen.queryByRole('dialog', { name: 'Keyboard shortcuts' })).toBeNull();
    };
    const panels = await typeInAll();
    // The search box, the section's name and tempo, the loop's name and times.
    expect(panels).toBeGreaterThanOrEqual(3);
    untouched();
    await fireEvent.click(screen.getByRole('button', { name: 'Speed training settings' }), { detail: 1 });
    await screen.findByRole('dialog', { name: 'Speed training' });
    expect(await typeInAll()).toBeGreaterThan(panels);
    untouched();
    // Nothing acts from the page either while it is open.
    for (const k of PLAYER_KEYS) await press(k.key);
    untouched();
    // Some 200 key presses: more than 5 s on a busy machine.
  }, 20_000);

  it('no key acts under the dialog; ? and Escape close it', async () => {
    await show();
    for (const close of ['?', 'Escape']) {
      await press('?');
      const dialog = await screen.findByRole('dialog', { name: 'Keyboard shortcuts' });
      for (const key of [' ', 's', 'h', '+', '[']) {
        await press(key, dialog);
        await press(key);
      }
      expect(names()).toEqual([]);
      expect(ui.playerHidden).toBe('none');
      expect(ui.tabZoom).toBe(100);
      await press(close, dialog);
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    }
  });

  it('after a mouse click on a button Space plays; reached with Tab it presses the button', async () => {
    await show();
    const button = screen.getByRole('button', { name: 'Prev' });
    button.focus();
    await fireEvent.click(button, { detail: 0 });
    expect(document.activeElement).toBe(button);
    expect(await press(' ', button)).toBe(true);
    await fireEvent.click(button, { detail: 1 });
    expect(document.activeElement).toBe(document.body);
    calls = [];
    await press(' ', document.activeElement!);
    expect(names()).toEqual(['player_play']);
    // One that opens a popover keeps the focus.
    const train = screen.getByRole('button', { name: 'Speed training settings' });
    train.focus();
    await fireEvent.click(train, { detail: 1 });
    expect(document.activeElement).not.toBe(document.body);
  });

  it('closing a dropdown gives the focus away', async () => {
    await show();
    const trigger = screen.getByTestId('source-select');
    trigger.focus();
    await fireEvent.keyDown(trigger, { key: 'ArrowDown' });
    await screen.findAllByRole('option');
    calls = [];
    await press(' ');
    expect(names()).toEqual([]);
    await press('Escape', trigger);
    await waitFor(() => expect(document.activeElement).toBe(document.body));
  });
});
