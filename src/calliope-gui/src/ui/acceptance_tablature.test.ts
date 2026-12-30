// Acceptance tests of gui-tablatures: what the spec promises and the implementer's tests do not reach.
// Fixtures are our own music (tests/fixtures/tablature/make-fixtures.mjs).
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import PlayerPane from './components/player/PlayerPane.svelte';
import { ui } from '$lib/app-state.svelte';
import { resetPlayer } from '$lib/player-state.svelte';
import { resetExport } from '$lib/export-state.svelte';
import { resetLoopExport } from '$lib/loop-export.svelte';
import { lib, resetLibrary, selectTrack } from '$lib/library-state.svelte';
import { chooseLane, resetTab, tab } from '$lib/tab-state.svelte';
import { lastTop, pageDown, pageUp, rowsThatFit } from '$lib/tab-paging';
import { layoutTab, openTab, TabError, type TabLayout } from '$lib/tab-sheet';
import { PLAYER_FIXTURE_TRACKS } from '$lib/fixture-tracks';
import type { TabView, TrackRecord } from '$lib/ipc';

const fixture = (name: string): Uint8Array =>
  new Uint8Array(readFileSync(resolve(import.meta.dirname, '../../tests/fixtures/tablature', name)));
const ascii = (text: string): Uint8Array => new TextEncoder().encode(text);

beforeAll(() => {
  HTMLCanvasElement.prototype.getContext = () => null;
});

/** The fret numbers as drawn: the digit texts in the colour of the numbers. */
function frets(layout: TabLayout): number[] {
  return layout.rows.flatMap((_, i) =>
    [...layout.draw(i).querySelectorAll('text')]
      .filter((t) => t.getAttribute('fill')?.toLowerCase() === '#f5f5f5' && /^\d+$/.test(t.textContent!.trim()))
      .map((t) => Number(t.textContent)),
  );
}

// Lane 1 and lane 2 of the `formats` song, bar by bar (make-fixtures.mjs, SONG).
const GUITAR = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17];
const BASS = [3, 3, 3, 3, 5, 5, 5, 5, 7, 7, 7, 8, 8, 8, 2, 2, 2];

describe('the formats the spec promises', () => {
  it.each([
    // GP3 to GP5 are Windows-1252 files, which have no "ă".
    ['formats.gp3', 'Chitarã'],
    ['formats.gp4', 'Chitarã'],
    ['formats.gp5', 'Chitarã'],
    ['formats-510.gp5', 'Chitarã'],
    ['formats.gpx', 'Chitară'],
    ['formats.musicxml', 'Chitară'],
    ['formats.xml', 'Chitară'],
    ['formats.mxl', 'Chitară'],
  ])('%s opens with its lanes and draws every note of each', async (name, guitar) => {
    const file = await openTab(name, fixture(name));
    expect(file.bars).toBe(5);
    expect(file.lanes.map((l) => l.name)).toEqual([guitar, 'Bass']);
    expect(file.defaultLane).toBe(0);
    for (const [lane, want] of [[0, GUITAR], [1, BASS]] as const) {
      const layout = layoutTab(file, lane, 911, 100, true);
      expect(layout.rows.at(-1)!.lastBar).toBe(4);
      expect(frets(layout)).toEqual(want);
    }
  });

  it('goes by the content, not the extension, except for .tg and .ptb', async () => {
    for (const [from, as] of [['formats.gp5', 'a.gp3'], ['formats.gp3', 'a.gpx'], ['formats.gpx', 'a.gp'], ['band.gp', 'a.xml'], ['formats.musicxml', 'a.gp5']]) {
      expect((await openTab(as, fixture(from))).lanes.length, `${from} as ${as}`).toBeGreaterThan(1);
    }
    await expect(openTab('a.tg', fixture('formats.gp5'))).rejects.toMatchObject({ reason: 'unsupported' });
    await expect(openTab('a.ptb', fixture('formats.gp5'))).rejects.toMatchObject({ reason: 'unsupported' });
  });
});

describe('wrong, truncated and hostile files', () => {
  it.each([
    ['a text tab', 'e|--0--|\nB|--1--|\n'],
    ['a PDF', '%PDF-1.7\n1 0 obj'],
    ['a web page', '<!DOCTYPE html><html><body>404 not found</body></html>'],
    ['other XML', '<?xml version="1.0"?><playlist/>'],
    ['broken XML', '<?xml version="1.0"?><score-partwise><part'],
    ['an empty zip', 'PK\x05\x06' + '\0'.repeat(18)],
  ])('%s is refused with a text for the user', async (_, content) => {
    await expect(openTab('a.gp5', ascii(content))).rejects.toBeInstanceOf(TabError);
  });

  it('a score without a tablature staff has no lane', async () => {
    const xml = '<?xml version="1.0"?><score-partwise><part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>';
    await expect(openTab('flute.musicxml', ascii(xml))).rejects.toMatchObject({ reason: 'no-lane' });
  });

  it.each(['formats.gp3', 'formats.gp4', 'formats.gp5', 'formats.gpx', 'formats.musicxml', 'formats.mxl', 'band.gp'])(
    '%s cut short is refused or draws what is left, and nothing else is thrown',
    async (name) => {
      const whole = fixture(name);
      for (const percent of [1, 10, 30, 50, 70, 90, 99]) {
        const cut = whole.slice(0, Math.floor((whole.length * percent) / 100));
        const result = await openTab(name, cut).then(
          (file) => {
            const layout = layoutTab(file, file.defaultLane, 911, 100, true);
            layout.rows.forEach((_, i) => layout.draw(i));
            return 'drawn';
          },
          (e: unknown) => (e instanceof TabError ? 'refused' : String(e)),
        );
        expect(['drawn', 'refused'], `${name} at ${percent} %`).toContain(result);
      }
    },
  );
});

/** A MusicXML part on a six-string tablature staff. */
function score(measures: string[], name = 'Guitar', attributes = ''): Uint8Array {
  const tuning = ['E2', 'A2', 'D3', 'G3', 'B3', 'E4']
    .map((n, i) => `<staff-tuning line="${i + 1}"><tuning-step>${n[0]}</tuning-step><tuning-octave>${n[1]}</tuning-octave></staff-tuning>`)
    .join('');
  const staff = `<attributes><divisions>8</divisions><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>TAB</sign></clef><staff-details><staff-lines>6</staff-lines>${tuning}</staff-details>${attributes}</attributes>`;
  const body = measures.map((m, i) => `<measure number="${i + 1}">${i === 0 ? staff : ''}${m}</measure>`).join('');
  return new TextEncoder().encode(
    `<?xml version="1.0" encoding="UTF-8"?><score-partwise version="4.0"><part-list><score-part id="P1"><part-name>${name}</part-name></score-part></part-list><part id="P1">${body}</part></score-partwise>`,
  );
}
const note = (duration: number, type: string) =>
  `<note><pitch><step>E</step><octave>4</octave></pitch><duration>${duration}</duration><type>${type}</type><notations><technical><string>1</string><fret>0</fret></technical></notations></note>`;
const repeatEnd = '<barline location="right"><repeat direction="backward"/></barline>';
const time = (beats: number, type: number) => `<attributes><time><beats>${beats}</beats><beat-type>${type}</beat-type></time></attributes>`;

describe('pickups, repeats, time signatures and dense bars', () => {
  // A pickup, then 24 bars with repeats, changing signatures and some very full bars.
  const bars = [note(8, 'quarter')];
  for (let i = 1; i <= 24; i++) {
    const dense = i % 7 === 0;
    let m = dense ? note(1, '32nd').repeat(32) : note(8, 'quarter').repeat(4);
    if (i === 9) m = time(7, 8) + note(4, 'eighth').repeat(7);
    if (i === 10) m = time(4, 4) + m;
    if (i % 4 === 0) m += repeatEnd;
    bars.push(m);
  }

  it.each([
    [911, 100],
    [376, 100],
    [376, 200],
    [911, 50],
  ])('at %i px and %i %%: all bars are in rows, none past the edge, and paging skips no row', async (width, zoom) => {
    const file = await openTab('long.musicxml', score(bars));
    const layout = layoutTab(file, 0, width, zoom, true);
    expect(file.bars).toBe(25);
    expect(layout.rows[0].firstBar).toBe(0);
    expect(layout.rows.at(-1)!.lastBar).toBe(24);
    for (let bar = 0; bar < 25; bar++) {
      const box = layout.barBox(bar)!;
      expect(box.x + box.width, `bar ${bar}`).toBeLessThanOrEqual(width);
      expect(layout.rowOfBar(bar)).toBe(box.row);
    }
    const heights = layout.rows.map((r) => r.height);
    for (const space of [Math.max(...heights), Math.max(...heights) * 2 + 17, 613]) {
      for (const [page, start, end] of [[pageDown, 0, lastTop(heights, space)], [pageUp, heights.length - 1, 0]] as const) {
        const seen = new Set<number>();
        for (let top: number = start, i = 0; i <= heights.length; i++) {
          const shown = rowsThatFit(heights, top, space);
          for (let r = 0; r < shown; r++) seen.add(top + r);
          if (top === end) break;
          top = page(heights, top, space);
        }
        const from = page === pageDown ? heights : heights.slice(0, start + rowsThatFit(heights, start, space));
        expect(seen.size, `${page.name} in ${space} px`).toBe(from.length);
      }
    }
  });
});

// --- through the Player's pane --------------------------------------------------------------

const [base] = PLAYER_FIXTURE_TRACKS;
const track = (tablatures: string[], revision = 'r1'): TrackRecord => ({
  ...base, id: '0199c0a0-0000-7000-8000-000000000911', title: 'Song', tablatures, revision,
});

describe('in the Player', () => {
  const realObserver = globalThis.ResizeObserver;
  let calls: [string, Record<string, unknown>][];
  let files: Record<string, Uint8Array>;
  let view: TabView;
  let writeFails: string | null;

  beforeEach(() => {
    calls = [];
    files = {};
    writeFails = null;
    view = { active: null, lanes: {}, note: null };
    ui.playerHidden = 'none';
    ui.tabZoom = 100;
    globalThis.ResizeObserver = class {
      constructor(private callback: ResizeObserverCallback) {}
      observe(el: Element) {
        if (el.getAttribute('data-testid') !== 'tab-area') return;
        this.callback([{ target: el, contentRect: { width: 911, height: 620 } } as unknown as ResizeObserverEntry], this as never);
      }
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver;
    mockIPC((cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      calls.push([cmd, a]);
      if (cmd === 'get_tablature_view') return view;
      if (cmd === 'set_tablature_view') {
        if (writeFails) throw writeFails;
        return view;
      }
      if (cmd === 'read_tablature') return files[a.name as string].slice().buffer;
      return null;
    });
    resetPlayer();
    resetLibrary();
    resetExport();
    resetLoopExport();
    resetTab();
  });
  afterEach(() => {
    cleanup();
    clearMocks();
    globalThis.ResizeObserver = realObserver;
    ui.playerHidden = 'none';
  });

  async function show(record: TrackRecord) {
    lib.library = { root: '/r', tracks: [record], problems: [] };
    selectTrack(record.id);
    render(PlayerPane);
  }
  const drawn = () => screen.getByTestId('tab-rows');
  const opened = (name: string, bars: number) =>
    waitFor(() => expect([tab.sheet?.file.name, tab.sheet?.file.bars]).toEqual([name, bars]), { timeout: 5000 });
  /** The Player view is left, the Library changes the track, and the view is opened again. */
  async function changedInLibrary(record: TrackRecord) {
    cleanup();
    lib.library = { root: '/r', tracks: [record], problems: [] };
    render(PlayerPane);
  }

  it('follows the Library when the shown file is updated, removed, and the last one removed', async () => {
    files = { 'a.gp': fixture('band.gp'), 'b.gp': fixture('solo.gp') };
    view = { active: 'a.gp', lanes: { 'a.gp': 3 }, note: null };
    await show(track(['a.gp', 'b.gp']));
    await opened('a.gp', 40);

    // Updated under the same name: read again; the stored lane is not in the new file.
    files['a.gp'] = fixture('formats.gp5');
    await changedInLibrary(track(['a.gp', 'b.gp'], 'r2'));
    await opened('a.gp', 5);
    expect(screen.getByTestId('tab-lane').textContent).toContain('Chitarã');

    await changedInLibrary(track(['b.gp'], 'r3'));
    await opened('b.gp', 24);
    expect(screen.getByTestId('tab-select').textContent).toContain('b.gp');
    expect(screen.queryByTestId('tab-message')).toBeNull();

    await changedInLibrary(track([], 'r4'));
    await waitFor(() => expect(screen.getByTestId('browse')).toBeTruthy());
    expect(drawn().children).toHaveLength(0);
  });

  it('shows names with markup, quotes and diacritics as text', async () => {
    const lane = '<img src=x onerror="window.hostile=1">';
    const escaped = lane.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
    const marker = `<direction><direction-type><words>${escaped}</words></direction-type></direction>`;
    const xml = new TextDecoder().decode(score([marker + note(32, 'whole')], escaped));
    // A second part, so that there is a lane dropdown.
    const part = xml.slice(xml.indexOf('<part id="P1">'), xml.indexOf('</score-partwise>'));
    const two = xml
      .replace('</part-list>', '<score-part id="P2"><part-name>Bas &amp; "voce" ș</part-name></score-part></part-list>')
      .replace('</score-partwise>', `${part.replace('id="P1"', 'id="P2"')}</score-partwise>`);
    const name = "Tom's ștrofă & refren.musicxml";
    files = { [name]: ascii(two) };
    await show(track([name]));
    await opened(name, 1);
    expect(screen.getByTestId('tab-select').textContent?.trim()).toBe(name);
    expect(screen.getByTestId('tab-lane').textContent?.trim()).toBe(lane);
    await fireEvent.keyDown(screen.getByRole('button', { name: 'Lane' }), { key: 'ArrowDown' });
    expect((await screen.findAllByRole('option')).map((o) => o.textContent?.trim())).toEqual([lane, 'Bas & "voce" ș']);
    expect(document.querySelector('img')).toBeNull();
    expect((window as unknown as { hostile?: number }).hostile).toBeUndefined();
  });

  it('says when the choices cannot be written (a read-only track folder), and the tab stays', async () => {
    files = { 'a.gp': fixture('band.gp') };
    writeFails = 'cannot write tablature.json: Permission denied (os error 13)';
    await show(track(['a.gp']));
    await opened('a.gp', 40);
    await fireEvent.click(screen.getByTestId('zoom-in'));
    chooseLane(3);
    await waitFor(() =>
      expect(screen.getByTestId('tab-note').textContent).toBe(`The tablature choices could not be saved: ${writeFails}`),
    );
    expect(screen.getByTestId('tab-zoom').textContent).toBe('110 %');
    expect(drawn().children.length).toBeGreaterThan(0);
  });
});
