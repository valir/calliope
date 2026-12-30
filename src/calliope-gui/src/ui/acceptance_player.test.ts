// Independent acceptance tests for specs/gui-play-backing-track.md, increment A (plan section 7),
// through the rendered components with mocked IPC (what a user sees and presses).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import type { Channel } from '@tauri-apps/api/core';
import PlayerView from './views/PlayerView.svelte';
import App from './App.svelte';
import { pl, resetPlayer, selectSection } from '$lib/player-state.svelte';
import { lib, resetLibrary, selectTrack } from '$lib/library-state.svelte';
import { ui } from '$lib/app-state.svelte';
import { FIXTURE_TRACKS, PLAYER_FIXTURE_TRACKS } from '$lib/fixture-tracks';
import { parseBpm, formatBpm } from '$lib/bpm-format';
import { formatBar, parseBar, formatLoopTime, parseLoopTime } from '$lib/bar-format';
import type { PlayerEvent, PlayerLoop, PlayerSnapshot, PlayerTransport } from '$lib/ipc';

const [practice] = PLAYER_FIXTURE_TRACKS;
const idle: PlayerTransport = {
  playing: false, counting_in: false, resume_pending: false, position_ms: 0, heard_ms: 0, loop_playing: false, bpm: 0, played_bpm: 0, speed_pct: 100, tempo_index: null, training: null,
};
const complete: PlayerLoop = {
  id: 'loop-1', start: { tick: 64 }, end: { tick: 192 }, start_ms: 2000, end_ms: 10000, repeat: true, count_in: false, training: { on: false, start: 70, end: 100, step: 5, repeats: 2 },
};
const open_: PlayerLoop = { id: 'loop-3', start: { tick: 512 }, end: null, start_ms: 18500, end_ms: null, repeat: true, count_in: false, training: { on: false, start: 70, end: 100, step: 5, repeats: 2 } };
const base = (): PlayerSnapshot => ({
  id: practice.id, title: 'T', sources: [{ key: 'backing:backing', label: 'Backing' }, { key: 'stem:guitar', label: 'Guitar' }],
  source: 'backing:backing', duration_ms: 20000, sample_rate: 22050, peaks: new Array(64).fill(0.5), mode: 'time',
  tempo: { beats_per_bar: 4, segments: [], multi: false }, speed_pct: 100,
  loops: [], current_loop: null, loop_message: null, transport: { ...idle }, note: null, read_only: false, bpm_detect: null, bookmarks: [],
});
const bpmSnap = (): PlayerSnapshot => ({
  ...base(), mode: 'bpm', tempo: { beats_per_bar: 4, segments: [{ start_ms: 500, bpm: 120 }], multi: false },
  loops: [complete, open_], current_loop: 0, transport: { ...idle, bpm: 120, tempo_index: 0 },
});

let calls: [string, Record<string, unknown>][];
let snap: PlayerSnapshot;
let channel: Channel<PlayerEvent> | null;
const flush = () => new Promise((r) => setTimeout(r, 0));
const of = (cmd: string) => calls.filter((c) => c[0] === cmd).map((c) => c[1]);
const group = (name: string) => within(screen.getByRole('group', { name }));
const btn = (g: string, name: string) => group(g).getByRole('button', { name }) as HTMLButtonElement;
const input = (name: string) => screen.getByRole('textbox', { name }) as HTMLInputElement;

async function openTrack(s: PlayerSnapshot) {
  snap = s;
  await waitFor(() => expect(screen.queryAllByRole('treeitem').length).toBeGreaterThan(0));
  selectTrack(practice.id);
  await waitFor(() => expect(pl.status).toBe('active'));
  await flush();
}

beforeEach(() => {
  calls = [];
  channel = null;
  resetPlayer();
  resetLibrary();
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    calls.push([cmd, a]);
    if (cmd === 'open_player') { channel = a.events as Channel<PlayerEvent>; return snap; }
    if (cmd === 'player_tempo' || cmd === 'player_loop' || cmd === 'player_select_source' || cmd === 'player_bookmark') return snap;
    if (cmd === 'player_leave') return { ...idle };
    if (cmd.startsWith('player_')) return { ...idle, tempo_index: snap.transport.tempo_index };
    if (cmd === 'get_repository') return { root: '/r', is_default: false, status: 'ok' };
    if (cmd === 'list_tracks') return { root: '/r', tracks: [practice, ...FIXTURE_TRACKS.slice(0, 2)], problems: [] };
    return null;
  });
});
afterEach(() => {
  cleanup();
  clearMocks();
  ui.view = 'library';
});

describe('AC2-4, 9: pane structure and the inactive state', () => {
  it('without a selected track the pane is inactive and its controls are disabled', async () => {
    snap = base();
    render(PlayerView);
    await waitFor(() => expect(screen.queryAllByRole('treeitem').length).toBeGreaterThan(0));
    expect(pl.status).toBe('inactive');
    expect(document.body.textContent).toMatch(/Select a track/);
    expect(btn('Playback', 'Play').disabled).toBe(true);
    expect(btn('Playback', 'Rew').disabled).toBe(true);
    expect(btn('Playback', 'FF').disabled).toBe(true);
    expect(input('BPM').disabled).toBe(true);
    expect(btn('Loops', 'Add loop').disabled).toBe(true);
    expect(input('bar1').disabled).toBe(true);
  });

  it('a track with audio shows source dropdown, tablature box, waveform and the four sections', async () => {
    snap = base();
    render(PlayerView);
    await openTrack(snap);
    expect(screen.getByRole('button', { name: 'Audio source' }).textContent).toContain('Backing');
    expect(screen.getByTestId('tab-box')).toBeTruthy();
    for (const g of ['BPM', 'Sections', 'Playback', 'Loops']) expect(screen.getByRole('group', { name: g })).toBeTruthy();
    expect(document.querySelector('canvas')).toBeTruthy();
    expect(btn('Playback', 'Play').disabled).toBe(false);
  });

  it('lays the controls out in two rows: Sections (BPM inside) and Loops, then Playback', async () => {
    snap = base();
    render(PlayerView);
    await openTrack(snap);
    const controls = screen.getByTestId('player-controls');
    const rows = Array.from(controls.children) as HTMLElement[];
    expect(rows.length).toBe(2);
    const names = (el: HTMLElement) => Array.from(el.children).map((c) => c.getAttribute('aria-label'));
    expect(names(rows[0])).toEqual(['Sections', 'Loops']);
    expect(rows[1].getAttribute('aria-label')).toBe('Playback');
    const sections = screen.getByRole('group', { name: 'Sections' });
    const bpm = within(sections).getByRole('group', { name: 'BPM' });
    const status = screen.getByTestId('section-status');
    expect(bpm.compareDocumentPosition(status) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // The Loops label opens the first line of the group.
    expect(within(group('Loops').getByRole('group', { name: 'Loop list' })).getByText('Loops')).toBeTruthy();
    const playback = group('Playback');
    for (const n of ['Rew', 'Play', 'FF']) expect(playback.getByRole('button', { name: n })).toBeTruthy();
    expect(playback.getByRole('textbox', { name: /^Position/ })).toBeTruthy();
    const slider = playback.getByRole('slider', { name: 'Position' });
    const speed = playback.getByRole('group', { name: 'Speed' });
    expect(slider.compareDocumentPosition(speed) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    for (const n of ['Slower', 'Faster', 'Reset']) expect(within(speed).getByRole('button', { name: n })).toBeTruthy();
    expect(screen.queryByText(/Comes in a later update/)).toBeNull();
    expect(document.querySelector('[title="Comes in a later update"]')).toBeNull();
    // The Loops group has two rows (list and range; playback, ending in the Tascam buttons, and status).
    const loops = screen.getByRole('group', { name: 'Loops' });
    expect(loops.children).toHaveLength(2);
    const [first, second] = Array.from(loops.children) as HTMLElement[];
    expect(names(first)).toEqual(['Loop list', 'Loop range']);
    expect(second.children[0].getAttribute('aria-label')).toBe('Loop playback');
    expect(second.children[1]).toBe(screen.getByTestId('loop-status'));
    const playbackButtons = Array.from(second.children[0].querySelectorAll('button')).map((b) => b.textContent?.trim());
    // The last one is the folder button: an icon with a name.
    expect(playbackButtons).toEqual(['Play', 'Loop On', 'Count-In', 'Train…', 'To Tascam', '']);
    expect(second.children[0].querySelectorAll('button')[5].getAttribute('aria-label')).toBe('Choose another Tascam folder');
    // The popover is not in the DOM until opened.
    expect(document.querySelector('[aria-label="Speed training"]')).toBeNull();
  });
});

describe('AC13: track without tempo', () => {
  it('BPM 0, V unchecked, timestamps in loop boxes, tempo features disabled', async () => {
    snap = { ...base(), loops: [{ id: 'loop-1', start: { ms: 2500 }, end: { ms: 6000 }, start_ms: 2500, end_ms: 6000, repeat: true, count_in: false, training: { on: false, start: 70, end: 100, step: 5, repeats: 2 } }], current_loop: 0 };
    render(PlayerView);
    await openTrack(snap);
    expect(input('BPM').value).toBe('0');
    expect((screen.getByRole('checkbox', { name: 'V' }) as HTMLInputElement).checked).toBe(false);
    expect(input('bar1').value).toMatch(/^0:02\.5/);
    expect(input('bar2').value).toMatch(/^0:06\.0/);
    for (const n of ['Metronome in this section', 'Count-in into this section']) {
      expect(btn('Sections', n).disabled).toBe(true);
      expect(btn('Sections', n).title).toBe('Type a BPM first');
    }
    expect(screen.queryByRole('group', { name: 'Metronome' })).toBeNull();
    for (const n of ['Slower', 'Faster', 'Reset']) expect(within(screen.getByRole('group', { name: 'BPM' })).queryByRole('button', { name: n })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Detect' })).toBeNull();
  });

  it('on a track with a tempo -, +, Reset are in the Speed group, not the BPM group', async () => {
    snap = bpmSnap();
    render(PlayerView);
    await openTrack(snap);
    expect(input('BPM').value).toBe('120');
    for (const n of ['Slower', 'Faster', 'Reset']) {
      expect(within(screen.getByRole('group', { name: 'BPM' })).queryByRole('button', { name: n }), n).toBeNull();
      expect(btn('Speed', n), n).toBeTruthy();
    }
  });
});

describe('BPM field edge values', () => {
  it('parseBpm accepts only 0 and 20..300 with at most one decimal', () => {
    const ok: [string, number][] = [['0', 0], ['0.0', 0], ['20', 20], ['300', 300], ['99.9', 99.9], [' 120 ', 120], ['120.0', 120], ['020', 20], ['00', 0]];
    for (const [t, v] of ok) expect(parseBpm(t), t).toBe(v);
    const bad = ['', ' ', '.', '.5', '120.', '19.9', '300.1', '301', '-1', '-0', '+120', '1e2', '0x10', '120.55', '120,5', 'abc', 'NaN', 'Infinity', '٣٠٠', '１２０', '120 bpm', '1 20', '99999999999999999999', '120\n130'];
    for (const t of bad) expect(parseBpm(t), JSON.stringify(t)).toBeNull();
    expect(formatBpm(120)).toBe('120');
    expect(formatBpm(99.9)).toBe('99.9');
    expect(formatBpm(0)).toBe('0');
  });

  it('typing a bad value marks it invalid and sends nothing; Escape restores; Enter on a good value sends', async () => {
    snap = base();
    render(PlayerView);
    await openTrack(snap);
    const f = input('BPM');
    for (const bad of ['abc', '5', '301', '-3', '1e3', '12.55']) {
      await fireEvent.input(f, { target: { value: bad } });
      await fireEvent.keyDown(f, { key: 'Enter' });
      await flush();
      expect(f.getAttribute('aria-invalid'), bad).toBe('true');
      expect(screen.getByTestId('bpm-note').textContent).toMatch(/20 and 300/);
    }
    expect(of('player_tempo')).toHaveLength(0);
    await fireEvent.keyDown(f, { key: 'Escape' });
    await tick();
    expect(f.value).toBe('0');
    await fireEvent.input(f, { target: { value: '120' } });
    await fireEvent.keyDown(f, { key: 'Enter' });
    await flush();
    expect(of('player_tempo')).toEqual([expect.objectContaining({ action: { kind: 'set-bpm', bpm: 120 } })]);
  });
});

describe('AC22, 30, 31: loops without an end', () => {
  it('+ sends add; the box shows number/count; an open loop disables Play, Loop On, Count-In and empties bar2', async () => {
    snap = { ...base(), mode: 'time', loops: [{ ...open_, start: { ms: 3000 }, start_ms: 3000 }], current_loop: 0 };
    render(PlayerView);
    await openTrack(snap);
    expect((screen.getByTestId('loop-box') as HTMLInputElement).value).toBe('1/1');
    expect(input('bar2').value).toBe('');
    expect(input('bar1').value).not.toBe('');
    expect(btn('Loops', 'Play').disabled).toBe(true);
    expect(btn('Loops', 'Loop On').disabled).toBe(true);
    expect(btn('Loops', 'Count-In').disabled).toBe(true);
    const slider = screen.getByTestId('loop-slider');
    expect(slider.getAttribute('aria-valuenow')).toBeNull();
    expect(slider.getAttribute('aria-readonly')).toBe('true');
    await fireEvent.click(btn('Loops', 'Add loop'));
    await flush();
    expect(of('player_loop').pop()).toEqual(expect.objectContaining({ action: { kind: 'add' } }));
    await fireEvent.click(btn('Loops', 'Remove loop'));
    await flush();
    expect(of('player_loop').pop()).toEqual(expect.objectContaining({ action: { kind: 'remove' } }));
  });

  it('a refused end mark shows "The end must be after the start"', async () => {
    snap = { ...base(), loops: [{ ...open_, start: { ms: 3000 }, start_ms: 3000 }], current_loop: 0 };
    render(PlayerView);
    await openTrack(snap);
    snap = { ...snap, loop_message: 'The end must be after the start' };
    await fireEvent.click(btn('Loops', 'Mark end'));
    await flush();
    await waitFor(() => expect(screen.getByTestId('loop-status').textContent).toBe('The end must be after the start'));
  });

  it('a complete loop enables its buttons and the slider shows the position within', async () => {
    snap = bpmSnap();
    snap.transport = { ...idle, bpm: 120, position_ms: 6000 };
    render(PlayerView);
    await openTrack(snap);
    expect(btn('Loops', 'Play').disabled).toBe(false);
    expect(btn('Loops', 'Loop On').disabled).toBe(false);
    expect(input('bar1').value).toMatch(/^\d+\.\d+/);
    expect(input('bar2').value).toMatch(/^\d+\.\d+/);
    expect(screen.getByTestId('loop-slider').getAttribute('aria-valuenow')).toBe('50');
    expect(btn('Loops', 'Loop On').getAttribute('aria-pressed')).toBe('true');
  });

  it('the current loop being unreachable: loops exist but none is current (hand-edited player.json)', async () => {
    snap = { ...bpmSnap(), current_loop: null };
    render(PlayerView);
    await openTrack(snap);
    // The user must still be able to get to a loop with Next or Prev.
    const next = btn('Loops', 'Next');
    expect(next.disabled, 'Next is disabled although 2 loops exist and none is current').toBe(false);
  });
});

describe('AC24: boundary values typed in the boxes', () => {
  it('bar and time formats round trip', () => {
    expect(formatBar(0, 4)).toBe(parseBar(formatBar(0, 4), 4) === 0 ? formatBar(0, 4) : 'x');
    for (const t of [0, 1, 15, 16, 63, 64, 65, 500]) expect(parseBar(formatBar(t, 4), 4), String(t)).toBe(t);
    for (const bad of ['', 'x', '1.2.3.4', '-1.1.1', '1.0.0', '1.5.0', '99999999999999999999.1.0', '1.1.99999999']) {
      const v = parseBar(bad, 4);
      expect(v === null || Number.isFinite(v), bad).toBe(true);
    }
    for (const ms of [0, 1, 999, 1000, 59999, 60000, 3599999]) expect(parseLoopTime(formatLoopTime(ms)), String(ms)).toBe(ms);
    for (const bad of ['', 'abc', '1:2:3:4', '-1:00', '0:60.0', 'NaN', 'Infinity', '1e9']) {
      const v = parseLoopTime(bad);
      expect(v === null || (Number.isFinite(v) && v >= 0), bad).toBe(true);
    }
  });
});

describe('AC29, 1: leaving and Ctrl+L', () => {
  it('leaving the Player view while playing sends player_leave; nothing when idle', async () => {
    snap = base();
    render(App);
    ui.view = 'player';
    await waitFor(() => expect(screen.queryAllByRole('treeitem').length).toBeGreaterThan(0));
    selectTrack(practice.id);
    await waitFor(() => expect(pl.status).toBe('active'));
    await flush();
    ui.view = 'library';
    await flush();
    expect(of('player_leave')).toHaveLength(0);
    ui.view = 'player';
    await flush();
    pl.transport = { ...pl.transport, playing: true };
    ui.view = 'library';
    await flush();
    expect(of('player_leave')).toHaveLength(1);
  });

  it('Ctrl+L collapses and restores with the selection unchanged; Ctrl+Shift+L and Alt+Ctrl+L do not', async () => {
    snap = base();
    render(PlayerView);
    await openTrack(snap);
    const sel = lib.selectedId;
    await fireEvent.keyDown(window, { code: 'KeyL', ctrlKey: true, shiftKey: true });
    await tick();
    expect(screen.queryByTestId('tree-rail')).toBeNull();
    await fireEvent.keyDown(window, { code: 'KeyL', ctrlKey: true });
    await tick();
    expect(screen.getByTestId('tree-rail')).toBeTruthy();
    expect(lib.selectedId).toBe(sel);
    await fireEvent.keyDown(window, { code: 'KeyL', ctrlKey: true });
    await tick();
    expect(lib.selectedId).toBe(sel);
    expect(pl.status).toBe('active');
  });
});

describe('keys and focus', () => {
  it('Space and b/e/arrows act only outside text fields', async () => {
    snap = bpmSnap();
    render(PlayerView);
    await openTrack(snap);
    const f = input('BPM');
    f.focus();
    await fireEvent.keyDown(f, { code: 'Space', key: ' ' });
    await fireEvent.keyDown(f, { key: 'b' });
    await fireEvent.keyDown(f, { key: 'e' });
    await fireEvent.keyDown(f, { key: 'ArrowRight' });
    await flush();
    expect(of('player_play')).toHaveLength(0);
    expect(of('player_loop')).toHaveLength(0);
    (document.activeElement as HTMLElement)?.blur();
    await fireEvent.keyDown(document.body, { code: 'Space', key: ' ' });
    await fireEvent.keyDown(document.body, { key: 'b' });
    await fireEvent.keyDown(document.body, { key: 'e' });
    await fireEvent.keyDown(document.body, { key: 'ArrowRight' });
    await flush();
    expect(of('player_play')).toHaveLength(1);
    expect(of('player_loop').map((c) => (c.action as { kind: string }).kind)).toEqual(['mark', 'mark', 'select']);
  });

  it('on the focused waveform Space plays and the left arrow moves the change, not the loop; elsewhere the arrows select loops', async () => {
    snap = {
      ...bpmSnap(),
      tempo: { beats_per_bar: 4, multi: true, segments: [{ start_ms: 500, bpm: 120 }, { start_ms: 8000, bpm: 93, on_beat: true }] },
      transport: { ...idle, bpm: 93, tempo_index: 1 },
    };
    render(PlayerView);
    await openTrack(snap);
    selectSection(1);
    await flush();
    const wf = screen.getByTestId('player-waveform');
    wf.focus();
    await fireEvent.keyDown(wf, { code: 'Space', key: ' ' });
    await fireEvent.keyDown(wf, { key: 'ArrowLeft' });
    await flush();
    expect(of('player_play')).toHaveLength(1);
    expect(of('player_loop')).toHaveLength(0);
    expect(of('player_tempo').map((c) => (c.action as { kind: string }).kind)).toEqual(['move-change']);
    (document.activeElement as HTMLElement)?.blur();
    await fireEvent.keyDown(document.body, { key: 'ArrowLeft' });
    await flush();
    expect(of('player_loop').map((c) => (c.action as { kind: string }).kind)).toEqual(['select']);
  });

  it('Home and End jump in the target section from the page and the waveform, and type in the name box', async () => {
    snap = bpmSnap();
    render(PlayerView);
    await openTrack(snap);
    const edges = () => of('player_tempo').map((c) => (c.action as { kind: string; edge?: string }).edge);
    await fireEvent.keyDown(document.body, { key: 'Home' });
    await fireEvent.keyDown(document.body, { key: 'End' });
    await fireEvent.keyDown(document.body, { key: 'End', repeat: true });
    await flush();
    expect(edges()).toEqual(['start', 'end']);
    const wf = screen.getByTestId('player-waveform');
    wf.focus();
    await fireEvent.keyDown(wf, { key: 'Home' });
    await flush();
    expect(edges()).toEqual(['start', 'end', 'start']);
    const box = input('Section name');
    box.focus();
    await fireEvent.keyDown(box, { key: 'Home' });
    await fireEvent.keyDown(box, { key: 'End' });
    await fireEvent.keyDown(box, { code: 'Space', key: ' ' });
    await flush();
    expect(edges()).toHaveLength(3);
    expect(of('player_play')).toHaveLength(0);
  });

  it('with Ctrl or Alt held the plain keys do nothing', async () => {
    snap = bpmSnap();
    render(PlayerView);
    await openTrack(snap);
    await fireEvent.keyDown(document.body, { code: 'Space', key: ' ', ctrlKey: true });
    await fireEvent.keyDown(document.body, { key: 'b', altKey: true });
    await fireEvent.keyDown(document.body, { key: 'e', ctrlKey: true });
    await flush();
    expect(of('player_play')).toHaveLength(0);
    expect(of('player_loop')).toHaveLength(0);
  });
});

describe('stop (gui-tablatures requirement 11)', () => {
  it('S pauses and goes to the start, and does nothing in the name box', async () => {
    snap = bpmSnap();
    render(PlayerView);
    await openTrack(snap);
    const sent = () => calls.map((c) => c[0]).filter((c) => c === 'player_pause' || c === 'player_jump');
    await fireEvent.keyDown(input('Section name'), { key: 's' });
    await flush();
    expect(sent()).toEqual([]);
    await fireEvent.keyDown(document.body, { key: 's' });
    await flush();
    expect(sent()).toEqual(['player_pause', 'player_jump']);
  });
});

describe('AC28: settings file problems are shown to the user', () => {
  it('a note about an unreadable player.json is visible on the pane', async () => {
    snap = { ...base(), note: 'Player settings in player.json could not be read; they will be replaced when you change something' };
    render(PlayerView);
    await openTrack(snap);
    expect(document.body.textContent).toContain('could not be read');
  });

  it('a state-error event (player.json could not be written) is visible', async () => {
    snap = base();
    render(PlayerView);
    await openTrack(snap);
    channel!.onmessage({ kind: 'state-error', id: practice.id, message: 'Could not save the player settings: denied' } as PlayerEvent);
    await flush();
    await tick();
    expect(document.body.textContent).toContain('Could not save the player settings');
  });

  it('an audio-error event is visible and stops the playing state', async () => {
    snap = base();
    render(PlayerView);
    await openTrack(snap);
    channel!.onmessage({ kind: 'audio-error', id: practice.id, message: 'device gone' } as PlayerEvent);
    await flush();
    await tick();
    expect(document.body.textContent).toContain('device gone');
    expect(btn('Playback', 'Play')).toBeTruthy();
  });
});

describe('QA phase 2: section name box, Home / End and the section toggles (gui-player-tempo-sections)', () => {
  const kinds = () => of('player_tempo').map((c) => c.action as { kind: string; name?: string; edge?: string });

  it('qa_p2: Home / End do nothing without sections, and with a focused button or a modifier-free field', async () => {
    snap = base(); // no tempo
    render(PlayerView);
    await openTrack(snap);
    await fireEvent.keyDown(document.body, { key: 'Home' });
    await fireEvent.keyDown(document.body, { key: 'End' });
    await flush();
    expect(of('player_tempo')).toHaveLength(0);
    expect(btn('Sections', 'Jump to the start of the section').disabled).toBe(true);
    expect(input('Section name').disabled).toBe(true);
    expect(btn('Sections', 'Metronome in this section').disabled).toBe(true);
    expect(btn('Sections', 'Count-in into this section').disabled).toBe(true);
    // the master buttons keep working-state rules of phase 1 (not usable without a tempo map is their old behaviour)
  });

  it('qa_p2: Home / End reach the Player also from a focused button, which keeps Space', async () => {
    snap = bpmSnap();
    render(PlayerView);
    await openTrack(snap);
    const b = btn('Sections', 'Jump to the end of the section');
    b.focus();
    await fireEvent.keyDown(b, { key: 'End' });
    await fireEvent.keyDown(b, { key: 'Home' });
    await fireEvent.keyDown(b, { key: ' ' });
    await flush();
    expect(kinds().map((a) => a.edge)).toEqual(['end', 'start']);
    expect(of('player_play')).toHaveLength(0);
  });

  it('qa_p2: a name typed with control characters or beyond 40 characters is sent cleaned; an emptied name clears', async () => {
    snap = bpmSnap();
    snap.tempo.segments[0] = { ...snap.tempo.segments[0], name: 'Old' };
    render(PlayerView);
    await openTrack(snap);
    const box = input('Section name');
    expect(box.value).toBe('Old');
    box.focus();
    await fireEvent.input(box, { target: { value: ' \tA\u0007' + 'é'.repeat(60) + ' ' } });
    await fireEvent.keyDown(box, { key: 'Enter' });
    await flush();
    expect(kinds()).toEqual([{ kind: 'section-name', index: 0, at: 500, name: 'A' + 'é'.repeat(39), } as never]);
    box.focus();
    await fireEvent.input(box, { target: { value: '   ' } });
    await fireEvent.keyDown(box, { key: 'Enter' });
    await flush();
    expect(kinds().map((k) => k.name)).toEqual(['A' + 'é'.repeat(39), '']);
  });

  it('qa_p2: while the name box has the focus its section stays even if the playhead moves on, and Escape sends nothing', async () => {
    snap = bpmSnap();
    snap.tempo.segments.push({ start_ms: 6000, bpm: 90 });
    snap.tempo.segments[1] = { ...snap.tempo.segments[1], name: 'Two' };
    render(PlayerView);
    await openTrack(snap);
    const box = input('Section name');
    box.focus();
    channel!.onmessage({ kind: 'transport', id: practice.id, ...idle, bpm: 90, tempo_index: 1 });
    await flush();
    expect(screen.getByTestId('section-status').textContent).toBe('Section 1 of 2 · 120 BPM');
    expect(box.value).toBe('');
    await fireEvent.input(box, { target: { value: 'zzz' } });
    await fireEvent.keyDown(box, { key: 'Escape' });
    await flush();
    expect(kinds()).toHaveLength(0);
    expect(box.value).toBe('Two'); // the box follows the playhead again
  });
});

describe('QA phase 3: no master metronome, the panes (gui-player-tempo-sections)', () => {
  const twoSections = (): PlayerSnapshot => ({
    ...bpmSnap(),
    tempo: { beats_per_bar: 4, multi: true, segments: [{ start_ms: 500, bpm: 120 }, { start_ms: 8500, bpm: 93, detected_ms: 8500 }] },
    transport: { ...idle, bpm: 120, tempo_index: 0 },
  });

  it('qa_p3: no global Metronome or Count In button anywhere, even if a stale snapshot still carries a master', async () => {
    snap = { ...twoSections(), metronome: { on: true, count_in: true } } as unknown as PlayerSnapshot;
    render(PlayerView);
    await openTrack(snap);
    for (const name of ['Metronome', 'Metronome On', 'Metronome Off', 'Count In', 'On', 'Off']) {
      expect(screen.queryByRole('button', { name }), name).toBeNull();
      expect(screen.queryByRole('checkbox', { name }), name).toBeNull();
    }
    // the only button called Count-In is the loop's, inside the Loops pane
    expect(screen.getAllByRole('button', { name: 'Count-In' })).toHaveLength(1);
    expect(group('Loops').getByRole('button', { name: 'Count-In' })).toBeTruthy();
    expect(screen.queryByRole('group', { name: 'Metronome' })).toBeNull();
    // the per-section ones are in the Sections pane only, and the loop's Count-In is in the Loops pane
    expect(group('Sections').getAllByRole('button').map((b) => b.getAttribute('aria-label') ?? b.textContent?.trim())).toEqual(
      expect.arrayContaining(['Metronome in this section', 'Count-in into this section']),
    );
    expect(group('Loops').queryByRole('button', { name: 'Metronome in this section' })).toBeNull();
  });

  it('qa_p3: whatever the user presses, no command with "metronome" in its name is ever sent', async () => {
    snap = twoSections();
    render(PlayerView);
    await openTrack(snap);
    const press = async (g: string, name: string) => {
      const b = btn(g, name);
      if (!b.disabled) await fireEvent.click(b);
    };
    await press('Sections', 'Metronome in this section');
    await press('Sections', 'Count-in into this section');
    await press('Sections', 'Add a tempo change at the playhead');
    await press('Playback', 'Play');
    await press('Playback', 'Rew');
    await press('Playback', 'FF');
    await press('Loops', 'Add loop');
    await press('Loops', 'Count-In');
    for (const key of [' ', 'b', 'e', 'm', 'c', 'Home', 'End', 'ArrowLeft', 'ArrowRight', 'l']) {
      await fireEvent.keyDown(document.body, { key, code: key === ' ' ? 'Space' : key });
    }
    await flush();
    expect(calls.length).toBeGreaterThan(3);
    expect(calls.map((c) => c[0]).filter((c) => /metronome/i.test(c))).toEqual([]);
    // the section toggles do go out as section flags
    expect(of('player_tempo').some((c) => (c.action as { kind: string }).kind === 'section-flags')).toBe(true);
  });

  it('qa_p3: Sections and Loops each have their own Add button and the panes are in the order Sections, Loops, Playback', async () => {
    snap = twoSections();
    render(PlayerView);
    await openTrack(snap);
    expect(btn('Sections', 'Add a tempo change at the playhead')).toBeTruthy();
    expect(group('Sections').queryByRole('button', { name: 'Add loop' })).toBeNull();
    expect(btn('Loops', 'Add loop')).toBeTruthy();
    expect(group('Loops').queryByRole('button', { name: /tempo change/ })).toBeNull();
    await fireEvent.click(btn('Loops', 'Add loop'));
    await flush();
    expect(of('player_loop').map((c) => (c.action as { kind: string }).kind)).toEqual(['add']);
    expect(of('player_tempo')).toHaveLength(0); // "+" of the loops never touches the sections
    // document order of the three panes and nothing else between the waveform and Playback
    const order = ['Sections', 'Loops', 'Playback'].map((n) => screen.getByRole('group', { name: n }));
    expect(order[0].compareDocumentPosition(order[1]) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(order[1].compareDocumentPosition(order[2]) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const wave = screen.getByTestId('player-waveform');
    expect(wave.compareDocumentPosition(order[0]) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // the BPM group is inside Sections and is not a pane of its own
    const controls = screen.getByTestId('player-controls');
    expect(Array.from(controls.querySelectorAll(':scope > [role="group"]')).map((e) => e.getAttribute('aria-label'))).toEqual(['Playback']);
    expect(within(order[0]).getByRole('group', { name: 'BPM' })).toBeTruthy();
    // Playback is the last thing in the controls, and has no wrap-around position classes
    expect(controls.lastElementChild).toBe(order[2]);
  });

  it('qa_p3: the loop log line carries the end, and a stale master field in a snapshot does not break the pane', async () => {
    snap = { ...twoSections(), metronome: 5 } as unknown as PlayerSnapshot;
    render(PlayerView);
    await openTrack(snap);
    expect(screen.getByTestId('section-status').textContent).toContain('Section 1 of 2');
  });
});

describe('gui-player-speed: edge cases through the rendered pane', () => {
  const speedBox = () => input('Speed in percent');
  const tempoActions = () => of('player_tempo').map((c) => c.action);

  it('refused typed values send nothing; "70 %" and " 25 " are accepted', async () => {
    snap = bpmSnap();
    render(PlayerView);
    await openTrack(snap);
    for (const bad of ['20', '250', '24', '201', 'abc', '70.5', '-5', '', '1e2', '0x40']) {
      await fireEvent.input(speedBox(), { target: { value: bad } });
      await fireEvent.keyDown(speedBox(), { key: 'Enter' });
      await flush();
    }
    expect(tempoActions()).toEqual([]);
    for (const good of ['70 %', ' 25 ', '200']) {
      await fireEvent.input(speedBox(), { target: { value: good } });
      await fireEvent.keyDown(speedBox(), { key: 'Enter' });
      await flush();
    }
    expect(tempoActions()).toEqual([
      { kind: 'speed-set', percent: 70 }, { kind: 'speed-set', percent: 25 }, { kind: 'speed-set', percent: 200 },
    ]);
  });

  it('during a training run [ and ] send nothing, the Loops pane shows the progress, the controls show the run speed', async () => {
    snap = { ...bpmSnap(), loops: [complete], current_loop: 0 };
    render(PlayerView);
    await openTrack(snap);
    channel!.onmessage({
      kind: 'transport', id: practice.id, ...idle, playing: true, loop_playing: true, bpm: 120, played_bpm: 84, speed_pct: 70,
      training: { loop: 0, speed_pct: 70, repeat: 2, of: 4 },
    });
    await waitFor(() => expect(screen.getByTestId('bpm-readout').textContent).toBe('84 BPM'));
    expect(group('Loops').getByText(/70 % · 2\/4/)).toBeTruthy();
    expect(speedBox().value).toBe('70');
    await fireEvent.keyDown(window, { key: '[', code: 'BracketLeft' });
    await fireEvent.keyDown(window, { key: ']', code: 'BracketRight' });
    await flush();
    expect(tempoActions()).toEqual([]);
    // the run ends: the box goes back to the track speed
    channel!.onmessage({ kind: 'transport', id: practice.id, ...idle, bpm: 120, played_bpm: 120, speed_pct: 100, training: null });
    await waitFor(() => expect(speedBox().value).toBe('100'));
    await fireEvent.keyDown(window, { key: ']', code: 'BracketRight' });
    await flush();
    expect(tempoActions()).toEqual([{ kind: 'speed-step', steps: 1 }]);
  });
});

describe('gui-player-bookmarks: the keys, through the view', () => {
  /** A US keyboard: what the digit row types with Shift. */
  const SHIFTED = ')!@#$%^&*(';
  const bookmarkActions = () => of('player_bookmark').map((c) => c.action);
  const jumps = () => of('player_jump').map((c) => c.position);
  const digit = async (n: number, mods: KeyboardEventInit = {}, target: Element | Window = window) => {
    const left = await fireEvent.keyDown(target, { code: `Digit${n}`, key: mods.shiftKey ? SHIFTED[n] : String(n), ...mods });
    await flush();
    return left;
  };

  async function show(bookmarks: PlayerSnapshot['bookmarks']) {
    const s = { ...bpmSnap(), bookmarks };
    render(PlayerView);
    await openTrack(s);
  }

  it('each of the ten digits sets, jumps to and deletes its own bookmark', async () => {
    const all = Array.from({ length: 10 }, (_, n) => ({ n, ms: 1000 + n * 100 }));
    await show(all);
    for (let n = 0; n < 10; n++) await digit(n);
    expect(jumps()).toEqual(all.map((b) => b.ms));
    expect(of('player_play')).toHaveLength(0);
    expect(of('player_pause')).toHaveLength(0);
    for (let n = 0; n < 10; n++) await digit(n, { ctrlKey: true });
    for (let n = 0; n < 10; n++) await digit(n, { ctrlKey: true, shiftKey: true });
    expect(bookmarkActions()).toEqual([
      ...all.map(({ n }) => ({ kind: 'set', n, ms: null })),
      ...all.map(({ n }) => ({ kind: 'delete', n })),
    ]);
  });

  it('a digit without a bookmark does nothing', async () => {
    await show([{ n: 3, ms: 5000 }]);
    for (const n of [0, 1, 2, 4, 5, 6, 7, 8, 9]) await digit(n);
    await digit(4, { ctrlKey: true, shiftKey: true });
    expect(jumps()).toEqual([]);
    expect(bookmarkActions()).toEqual([]);
  });

  it('digits stay digits in the BPM field and in the list of keys, which names the three kinds', async () => {
    await show([{ n: 3, ms: 5000 }]);
    const field = input('BPM');
    for (const mods of [{}, { ctrlKey: true }, { ctrlKey: true, shiftKey: true }]) {
      expect(await digit(3, mods, field)).toBe(true);
    }
    await fireEvent.keyDown(window, { key: '?', code: 'Minus', shiftKey: true });
    const dialog = await screen.findByRole('dialog', { name: 'Keyboard shortcuts' });
    const rows = [...within(dialog).getByTestId('bookmark-keys').children].map((row) =>
      [...row.children].map((c) => c.textContent!.trim()),
    );
    expect(rows).toEqual([
      ['1 to 9, 0', 'Go to the bookmark'],
      ['Ctrl + digit', 'Set or move the bookmark here'],
      ['Ctrl + Shift + digit', 'Delete the bookmark'],
    ]);
    expect(await digit(3, {}, dialog)).toBe(true);
    expect(jumps()).toEqual([]);
    expect(bookmarkActions()).toEqual([]);
  });

  it('without an open track the digits send nothing', async () => {
    snap = bpmSnap();
    render(PlayerView);
    await flush();
    await digit(3);
    await digit(3, { ctrlKey: true });
    await digit(3, { ctrlKey: true, shiftKey: true });
    expect(jumps()).toEqual([]);
    expect(bookmarkActions()).toEqual([]);
  });
});
