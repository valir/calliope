// The header row, its messages and the three hide states (gui-tablatures plan 2.7, 2.8).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import type { Channel } from '@tauri-apps/api/core';
import PlayerPane from './PlayerPane.svelte';
import { ui } from '$lib/app-state.svelte';
import { bm } from '$lib/bookmarks.svelte';
import { pl, resetPlayer, syncSelection } from '$lib/player-state.svelte';
import { resetExport } from '$lib/export-state.svelte';
import { resetLoopExport, tx } from '$lib/loop-export.svelte';
import { resetLibrary, selectTrack, lib } from '$lib/library-state.svelte';
import { PLAYER_FIXTURE_TRACKS } from '$lib/fixture-tracks';
import type { PlayerEvent, PlayerHidden, PlayerLoop, PlayerSnapshot, PlayerTransport } from '$lib/ipc';

const [practice] = PLAYER_FIXTURE_TRACKS;
const idle: PlayerTransport = {
  playing: false, counting_in: false, resume_pending: false, position_ms: 0,
  heard_ms: 0, loop_playing: false, bpm: 120, played_bpm: 120, speed_pct: 100, tempo_index: 0, training: null,
};
const training = { on: false, start: 70, end: 100, step: 5, repeats: 2 };
const loop1: PlayerLoop = {
  id: 'loop-1', start: { tick: 64 }, end: { tick: 192 }, start_ms: 31200, end_ms: 45000, repeat: false, count_in: false, training,
};
const snapshot = (over: Partial<PlayerSnapshot> = {}): PlayerSnapshot => ({
  id: practice.id, title: 'T', sources: [{ key: 'backing:backing', label: 'Backing' }], source: 'backing:backing',
  duration_ms: 296000, sample_rate: 44100, peaks: [], mode: 'bpm',
  tempo: { beats_per_bar: 4, segments: [{ start_ms: 0, bpm: 120, metronome: false }], multi: false }, speed_pct: 85,
  loops: [loop1, { ...loop1, id: 'loop-2' }], current_loop: 1, loop_message: null,
  transport: { ...idle, speed_pct: 85 }, note: null, read_only: false, bpm_detect: null, bookmarks: [], ...over,
});

let calls: [string, Record<string, unknown>][];
let channel: Channel<PlayerEvent>;
let snap: PlayerSnapshot;
let saveFails: boolean;
const flush = () => new Promise((r) => setTimeout(r, 0));
const of = (cmd: string) => calls.filter((c) => c[0] === cmd).map((c) => c[1]);
const logs = () => of('frontend_log').map((c) => String(c.message));
const header = () => screen.getByTestId('player-header');
const hiddenNow = (el: Element) => el.closest('[hidden]') !== null;
const group = (name: string) => screen.getByRole('group', { name, hidden: true });
const press = async (name: string) => {
  await fireEvent.click(screen.getByRole('button', { name }));
  await flush();
};
const set = async (h: PlayerHidden) => {
  ui.playerHidden = h;
  await flush();
};

async function open(s = snapshot()) {
  snap = s;
  selectTrack(practice.id);
  syncSelection(practice);
  await waitFor(() => expect(pl.status).toBe('active'));
  await flush();
}

beforeEach(() => {
  calls = [];
  saveFails = false;
  ui.playerHidden = 'none';
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    calls.push([cmd, a]);
    if (cmd === 'open_player') { channel = a.events as Channel<PlayerEvent>; return snap; }
    if (cmd === 'player_tempo' || cmd === 'player_loop') return snap;
    if (cmd.startsWith('player_')) return { ...idle };
    if (cmd === 'set_player_hidden' && saveFails) throw new Error('read-only disk');
    if (cmd === 'list_tracks') return { root: '/r', tracks: [practice], problems: [] };
    return null;
  });
  resetPlayer();
  resetLibrary();
  resetExport();
  resetLoopExport();
  lib.library = { root: '/r', tracks: [practice], problems: [] };
  render(PlayerPane);
});
afterEach(() => {
  cleanup();
  clearMocks();
  ui.playerHidden = 'none';
});

/** Which parts can be seen: the header's source, Sections and Loops, waveform and Playback, the status items. */
function visible() {
  return {
    source: !hiddenNow(screen.getByTestId('source-select')),
    sections: !hiddenNow(group('Sections')),
    loops: !hiddenNow(group('Loops')),
    waveform: !hiddenNow(screen.getByTestId('player-waveform')),
    playback: !hiddenNow(group('Playback')),
    loopStatus: screen.queryByTestId('header-loop') !== null,
    playStatus: screen.queryByTestId('header-playing') !== null,
  };
}
const A = { source: true, sections: true, loops: true, waveform: true, playback: true, loopStatus: false, playStatus: false };
const B = { ...A, sections: false, loops: false, loopStatus: true };
const C = { source: false, sections: false, loops: false, waveform: false, playback: false, loopStatus: true, playStatus: true };

describe('the three states', () => {
  it('shows each part in its states and keeps it mounted; the buttons lead from one to another', async () => {
    await open();
    const loops = group('Loops');
    expect(visible()).toEqual(A);
    expect(header().className).toContain('h-[59px]');
    expect(screen.getByTestId('tab-area').className).not.toContain('min-h-[');

    await press('Hide panels');
    expect(visible()).toEqual(B);
    expect(header().className).toContain('h-[59px]');
    expect(screen.getByTestId('tab-area').className).toContain('min-h-[10.75rem]');

    await press('Hide all');
    expect(visible()).toEqual(C);
    expect(header().className).toContain('h-[45px]');
    expect(screen.queryByRole('button', { name: /panels/ })).toBeNull();
    expect(screen.getByTestId('player-title').textContent).toBe(practice.title);

    await press('Show all');
    expect(visible()).toEqual(A);
    await press('Hide panels');
    await press('Show panels');
    expect(visible()).toEqual(A);
    await press('Hide all');
    expect(visible()).toEqual(C);
    expect(group('Loops')).toBe(loops);
  });

  it('saves and logs each change; a failed save keeps the state and logs an error', async () => {
    await open();
    await press('Hide panels');
    await press('Hide all');
    await press('Show all');
    expect(of('set_player_hidden').map((c) => c.hidden)).toEqual(['panels', 'all', 'none']);
    expect(logs().filter((m) => m.startsWith('player hidden='))).toEqual([
      'player hidden=panels via=button', 'player hidden=all via=button', 'player hidden=none via=button',
    ]);
    saveFails = true;
    await press('Hide all');
    expect(ui.playerHidden).toBe('all');
    expect(visible()).toEqual(C);
    await waitFor(() => expect(logs().some((m) => m.startsWith('error set_player_hidden:'))).toBe(true));
  });

  it('a loaded state applies from the start, also without a track', async () => {
    await set('all');
    expect(screen.getByRole('button', { name: 'Show all' })).toBeTruthy();
    expect(screen.getByTestId('header-loop').textContent?.trim()).toBe('No loop');
  });
});

describe('what stays visible', () => {
  const chip = (id: string) => screen.getByTestId(`chip-${id}`);
  const chips = () => ['loop-on', 'count-in', 'train', 'click'].map((id) => chip(id).getAttribute('data-on'));

  it('shows playing or paused, position, speed and the loop', async () => {
    await open();
    await set('all');
    expect(screen.getByTestId('header-playing').textContent?.trim()).toBe('Paused');
    expect(screen.getByTestId('header-speed').textContent).toBe('85 %');
    expect(screen.getByTestId('header-loop').textContent?.replace(/\s+/g, ' ').trim()).toBe('Loop 2/2 0:31.2 - 0:45.0');
    channel.onmessage({ kind: 'transport', id: practice.id, ...idle, playing: true, position_ms: 83400, speed_pct: 90, training: { loop: 1, speed_pct: 90, repeat: 1, of: 2 } });
    await flush();
    expect(screen.getByTestId('header-playing').textContent?.trim()).toBe('Playing');
    expect(screen.getByTestId('header-position').textContent?.replace(/\s+/g, ' ').trim()).toBe('1:23.4 / 4:56.0');
    expect(screen.getByTestId('header-speed').textContent).toBe('90 %');
  });

  it.each(['panels', 'all'] as const)('has all chips, off and on, with %s hidden', async (h) => {
    await open();
    await set(h);
    expect(chips()).toEqual(['false', 'false', 'false', 'false']);
    expect(chip('train').textContent).toBe('Train off');
    cleanup();
    resetPlayer();
    render(PlayerPane);
    const on = { ...loop1, repeat: true, count_in: true, training: { ...training, on: true } };
    await open(snapshot({ loops: [on], current_loop: 0, tempo: { beats_per_bar: 4, segments: [{ start_ms: 0, bpm: 120, metronome: true }], multi: false } }));
    expect(chips()).toEqual(['true', 'true', 'true', 'true']);
    channel.onmessage({ kind: 'transport', id: practice.id, ...idle, training: { loop: 0, speed_pct: 75, repeat: 1, of: 2 } });
    await flush();
    expect(chip('train').textContent).toBe('Train 75 % on');
  });
});

describe('messages', () => {
  const texts = () => [...header().querySelectorAll('[role="alert"], [role="status"]')].map((e) => [e.textContent, e.getAttribute('role')]);

  const cases: [string, () => void, string, 'alert' | 'status'][] = [
    ['loading', () => { pl.status = 'loading'; pl.progress = 0.4; }, 'Loading... 40%', 'status'],
    ['load error', () => { pl.status = 'error'; pl.message = 'Cannot read the file'; }, 'Cannot read the file', 'alert'],
    ['inactive reason', () => { pl.status = 'inactive'; pl.message = 'Select a track to play it.'; }, 'Select a track to play it.', 'status'],
    ['audio error', () => { pl.audioError = 'No sound device'; }, 'No sound device', 'alert'],
    ['state error', () => { pl.stateError = 'Could not save'; }, 'Could not save', 'alert'],
    ['note', () => { pl.snap!.note = 'player.json is newer'; }, 'player.json is newer', 'status'],
    ['export line', () => { tx.message = 'Tascam folder: /media/T'; }, 'Tascam folder: /media/T', 'status'],
    ['failed export', () => { tx.message = 'Export failed: full'; tx.error = true; }, 'Export failed: full', 'alert'],
  ];

  describe.each(['none', 'panels', 'all'] as const)('with %s hidden', (h) => {
    it.each(cases)('%s', async (_name, cause, text, role) => {
      await open();
      await set(h);
      expect(texts()).toEqual([]);
      cause();
      await flush();
      expect(texts()).toEqual([[text, role]]);
      const el = within(header()).getByRole(role);
      expect(el.title).toBe(text);
      expect(el.className.includes('text-destructive')).toBe(role === 'alert');
      expect(el.parentElement!.className).toContain(h === 'none' ? 'line-clamp-2' : 'truncate');
      expect(screen.queryByTestId('player-title')).toBeNull();
    });
  });

  it('a bookmark note is in the header only with everything hidden, unless it is always shown', async () => {
    await open();
    const note = { trackId: practice.id, text: 'Bookmark 3 deleted.', error: false, always: false };
    for (const always of [false, true]) {
      bm.note = { ...note, always };
      for (const h of ['none', 'panels', 'all'] as const) {
        await set(h);
        expect(texts(), h).toEqual(always || h === 'all' ? [[note.text, 'status']] : []);
      }
    }
  });

  it('joins several in one line, in order, with the whole text as title', async () => {
    await open();
    pl.snap!.note = 'A note';
    pl.audioError = 'No sound device';
    await flush();
    const line = screen.getByTestId('player-messages').firstElementChild as HTMLElement;
    expect(line.textContent).toBe('No sound device · A note');
    expect(line.title).toBe('No sound device · A note');
    expect(line.className).toContain('truncate');
  });

  const refusals: [string, () => void, string, 'alert' | 'status', PlayerHidden[]][] = [
    ['a loop refusal', () => { pl.snap!.loop_message = 'The end must be after the start'; }, 'The end must be after the start', 'alert', ['panels', 'all']],
    ['a refused command', () => { pl.actionError = 'Not now'; }, 'Not now', 'alert', ['panels', 'all']],
    ['a section error', () => { pl.sectionError = 'Too close'; }, 'Too close', 'alert', ['panels', 'all']],
    ['a section note', () => { pl.sectionNote = 'First beat at 0:01'; }, 'First beat at 0:01', 'status', ['panels', 'all']],
    ['a speed error', () => { pl.speedError = 'Too fast'; }, 'Too fast', 'alert', ['all']],
  ];

  it.each(refusals)('%s is in the header only while its panel is hidden', async (_name, cause, text, role, where) => {
    await open();
    cause();
    for (const h of ['none', 'panels', 'all', 'none'] as const) {
      await set(h);
      expect(texts(), h).toEqual(where.includes(h) ? [[text, role]] : []);
    }
  });
});

describe('nothing is lost while hidden', () => {
  it('an overwrite question still opens while Loops is hidden', async () => {
    await open();
    await set('all');
    tx.confirm = { path: '/media/TASCAM/MUSIC/a.wav', exists: true } as typeof tx.confirm;
    const dlg = await screen.findByRole('alertdialog');
    expect(dlg.textContent).toContain('Replace the existing file /media/TASCAM/MUSIC/a.wav?');
    expect(hiddenNow(dlg)).toBe(false);
  });

  it.each(['panels', 'all'] as const)('hiding (%s) with an edited section name commits it', async (h) => {
    await open();
    const name = screen.getByRole('textbox', { name: 'Section name' });
    name.focus();
    await fireEvent.input(name, { target: { value: 'Intro' } });
    await set(h);
    expect(document.activeElement).not.toBe(name);
    expect(of('player_tempo').map((c) => c.action)).toEqual([expect.objectContaining({ kind: 'section-name', name: 'Intro' })]);
  });

  it('the focus stays on a control that is not hidden', async () => {
    await open();
    const to = screen.getByRole('button', { name: 'To start' });
    to.focus();
    await set('panels');
    expect(document.activeElement).toBe(to);
    await set('all');
    expect(document.activeElement).not.toBe(to);
  });
});
