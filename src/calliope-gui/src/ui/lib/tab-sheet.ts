/**
 * The only module that knows alphaTab: reads a tab file, lists its lanes and lays one lane out as whole
 * rows. alphaTab's code is loaded when the first tab is opened.
 *
 * alphaTab draws its logo into the first row of longer songs. It must stay visible and complete
 * (https://alphatab.net/docs/attribution): rows are drawn whole and must be shown whole.
 */
import type * as AlphaTab from '@coderline/alphatab/core';
import { tabEvents, type TabEvents } from './tab-events';
import { tabFormat } from './tab-format';
import { tabSvg } from './tab-svg';

type Core = typeof AlphaTab;

export interface TabLane {
  /** The track's index in the file. */
  index: number;
  name: string;
}

export interface TabFile {
  name: string;
  bars: number;
  lanes: TabLane[];
  defaultLane: number;
  /** The notes as played, for the sync; null when the tab is beyond its limits. */
  events: TabEvents | null;
  /** Why there are no `events`, for the sync button; empty when there are. */
  eventsError: string;
  /** alphaTab's own objects, for this module only. */
  core: Core;
  score: AlphaTab.model.Score;
}

export interface TabRow {
  /** In CSS px. */
  height: number;
  /** Bars are counted from 0. */
  firstBar: number;
  lastBar: number;
}

export interface TabBox {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface TabLayout {
  rows: TabRow[];
  /** The row's picture, made once. It goes into an element with the class `tab-row`. */
  draw(row: number): SVGSVGElement;
  /**
   * The row's picture with red fret numbers: `<bar>` is every note of a drawn bar, `<bar>:<tick in the bar>`
   * the beat of the shown lane sounding there, without its dead notes (`redKeys` makes both). Keys of other
   * rows are ignored. Without red notes it is `draw(row)`; else the same element as long as the row's keys
   * are the same.
   */
  paint(row: number, red: ReadonlySet<string>): SVGSVGElement;
  rowOfBar(bar: number): number;
  /** Where a bar is, `x` from the row's left edge. */
  barBox(bar: number): { row: number; x: number; width: number } | null;
  /** The drawn bar at `x` from the row's left edge; null beside the bars. */
  barAt(row: number, x: number): number | null;
  /** `x` at `part` (0 to 1) of a bar's time: from each beat of the shown lane to the next one evenly. */
  xAt(bar: number, part: number): number | null;
  /** Where the notes sounding at `part` of a bar's time have their fret numbers, one box for the numbers of each beat,
   * from the row's top left corner; the same array for the same boxes. A tied note without a number of its own keeps
   * the one it is held from lit. */
  notesAt(bar: number, part: number): readonly TabBox[];
  /** The strings' lines of a row, `y` from the row's top. */
  staff(row: number): { y: number; height: number } | null;
}

/** Why a file cannot be shown; the message is the text for the user, `detail` is for the log. */
export class TabError extends Error {
  readonly reason: 'unsupported' | 'damaged' | 'no-lane';
  readonly detail: string;

  constructor(reason: TabError['reason'], message: string, detail = '') {
    super(message);
    this.name = 'TabError';
    this.reason = reason;
    this.detail = detail;
  }
}

/** The largest size a compressed file may unpack to. */
const MAX_DECODED_BYTES = 32 * 1024 * 1024;

/** alphaTab unpacks every entry of a zip, each up to the size above; real files have about 25. */
const MAX_ZIP_ENTRIES = 64;

const CONVERT = 'Open it in TuxGuitar and save it as .gp5, then add that file.';

/** alphaTab cannot read `oklch`, so the colours of the themes are given here. */
const PALETTES = {
  dark: { numbers: '#f5f5f5', lines: '#808080', barNumbers: '#f59e0b', red: '#ff5c5c' },
  light: { numbers: '#171717', lines: '#8a8a8a', barNumbers: '#b45309', red: '#dc2626' },
};

const damaged = (name: string, error: unknown): TabError =>
  new TabError(
    'damaged',
    `${name} is damaged or not a tablature Calliope can read. ${CONVERT}`,
    error instanceof Error ? error.message : String(error),
  );

/** Zip data with more local file headers (`PK\x03\x04`) than a tab has. */
function tooManyEntries(bytes: Uint8Array): boolean {
  let entries = 0;
  for (let i = bytes.indexOf(0x50); i >= 0 && entries <= MAX_ZIP_ENTRIES; i = bytes.indexOf(0x50, i + 1)) {
    if (bytes[i + 1] === 0x4b && bytes[i + 2] === 3 && bytes[i + 3] === 4) entries++;
  }
  return entries > MAX_ZIP_ENTRIES;
}

export async function openTab(name: string, bytes: Uint8Array): Promise<TabFile> {
  // Checked first: alphaTab would try its slow text reader on anything it does not know.
  const format = tabFormat(name, bytes);
  if (format === 'tuxguitar' || format === 'power-tab') {
    const kind = format === 'tuxguitar' ? 'TuxGuitar files (.tg)' : 'Power Tab files (.ptb)';
    throw new TabError('unsupported', `Calliope cannot show ${kind}. ${CONVERT}`);
  }
  if (format === 'unknown') throw damaged(name, 'unknown content');
  // Only data that starts as a zip is unpacked.
  if (bytes[0] === 0x50 && bytes[1] === 0x4b && tooManyEntries(bytes)) throw damaged(name, 'too many zip entries');

  const core = await import('@coderline/alphatab/core');
  let score: AlphaTab.model.Score;
  try {
    const settings = new core.Settings();
    settings.importer.maxDecodingBufferSize = MAX_DECODED_BYTES;
    score = core.importer.ScoreLoader.loadScoreFromBytes(bytes, settings);
  } catch (error) {
    throw damaged(name, error);
  }

  // Percussion has no strings to draw: it would give an empty box.
  const tracks = score.tracks.filter((track) =>
    track.staves.some((s) => s.showTablature && s.stringTuning.tunings.length > 0 && !s.isPercussion),
  );
  if (tracks.length === 0) {
    throw new TabError('no-lane', `${name} has no tablature, only standard notation or drums.`);
  }
  // The first track is often the voice, written on six strings: prefer a guitar (MIDI programs 24 to 31).
  const guitar = tracks.find((t) => t.playbackInfo.program >= 24 && t.playbackInfo.program <= 31);

  // The music font, so the first row is not drawn with boxes. jsdom has no `document.fonts`.
  await document.fonts?.load('36px Bravura').catch((error) => console.warn('music font:', error));

  // A tab that cannot be synced is still shown.
  let events: TabEvents | null = null;
  let eventsError = '';
  try {
    events = tabEvents(core, score);
  } catch (error) {
    eventsError = error instanceof Error ? error.message : String(error);
  }

  return {
    name,
    events,
    eventsError,
    bars: score.masterBars.length,
    lanes: tracks.map((t) => ({ index: t.index, name: t.name || `Track ${t.index + 1}` })),
    defaultLane: (guitar ?? tracks[0]).index,
    core,
    score,
  };
}

function settingsFor(core: Core, zoom: number, dark: boolean): AlphaTab.Settings {
  const settings = new core.Settings();
  settings.core.engine = 'svg';
  settings.core.useWorkers = false;
  // For `notesAt`.
  settings.core.includeNoteBounds = true;
  // The layout is done at once, a row is drawn when asked for.
  settings.core.enableLazyLoading = true;
  settings.display.layoutMode = core.LayoutMode.Page;
  settings.display.staveProfile = core.StaveProfile.Tab;
  settings.display.scale = zoom / 100;
  // Left, top, right, bottom; without the sides the first bar number is cut.
  settings.display.padding = [8, 0, 8, 0];
  settings.notation.rhythmMode = core.TabRhythmMode.ShowWithBars;
  const hidden = [
    'ScoreTitle',
    'ScoreSubTitle',
    'ScoreArtist',
    'ScoreAlbum',
    'ScoreWords',
    'ScoreMusic',
    'ScoreWordsAndMusic',
    'ScoreCopyright',
    'GuitarTuning',
    'TrackNames',
    'ChordDiagrams',
  ] as const;
  for (const element of hidden) settings.notation.elements.set(core.NotationElement[element], false);

  // Every colour is set: alphaTab's defaults are black.
  const palette = dark ? PALETTES.dark : PALETTES.light;
  const color = (hex: string) => core.model.Color.fromJson(hex)!;
  const resources = settings.display.resources;
  resources.mainGlyphColor = color(palette.numbers);
  resources.secondaryGlyphColor = color(palette.numbers);
  resources.scoreInfoColor = color(palette.numbers);
  resources.staffLineColor = color(palette.lines);
  resources.barSeparatorColor = color(palette.lines);
  resources.barNumberColor = color(palette.barNumbers);
  return settings;
}

/** A beat that makes a note: the played bar it does so in, and its key for `paint`. */
interface Origin {
  pass: number;
  key: string;
}

const origins = new WeakMap<TabFile, Map<string, Origin[]>>();

/**
 * From `<lane>:<played tick>`, as in `file.events`, to the beats that sound a note there. The tick of a note
 * need not be that of its beat (grace notes, strums, triplet feel, ornaments), so alphaTab's generator plays
 * the tab once more and is watched: `_generateNote` is private to it, and a test guards an update.
 */
function noteOrigins(file: TabFile): Map<string, Origin[]> {
  let found = origins.get(file);
  if (found) return found;
  const map = new Map<string, Origin[]>();
  let playing: AlphaTab.model.Note | null = null;
  const ignore = (): void => {};
  const handler: AlphaTab.midi.IMidiFileHandler = {
    addNote(track, start) {
      if (!playing) return;
      const pass = generator.tickLookup.masterBars.length - 1;
      const { bar } = playing.beat.voice;
      // A simile bar plays the notes of an earlier one, which are not drawn in it.
      if (bar.index !== generator.tickLookup.masterBars[pass].masterBar.index) return;
      // As in `tabEvents`: whole ticks, none ahead of the first bar.
      const at = `${track}:${Math.max(0, Math.round(start))}`;
      const key = `${bar.index}:${playing.beat.playbackStart}`;
      const list = map.get(at);
      if (!list) map.set(at, [{ pass, key }]);
      else if (!list.some((o) => o.pass === pass && o.key === key)) list.push({ pass, key });
    },
    addTempo: ignore,
    addTimeSignature: ignore,
    addMetronome: ignore,
    addRest: ignore,
    addControlChange: ignore,
    addProgramChange: ignore,
    addNoteBend: ignore,
    addBend: ignore,
    finishTrack: ignore,
    addTickShift: ignore,
  };
  const generator = new file.core.midi.MidiFileGenerator(file.score, new file.core.Settings(), handler);
  const hooked = generator as unknown as { _generateNote(note: AlphaTab.model.Note, ...rest: unknown[]): void };
  const generate = hooked._generateNote;
  hooked._generateNote = (note, ...rest) => {
    playing = note;
    generate.call(generator, note, ...rest);
    playing = null;
  };
  generator.generate();
  found = map;
  origins.set(file, found);
  return found;
}

/**
 * The stored red notes of a sync as keys for `TabLayout.paint`, one set for each played bar (the index into
 * `file.events.bars`), so that each pass of a repeat keeps its own. `unheard` holds [lane, played tick],
 * `redBars` indexes of played bars. A row is painted with the union of the sets of the passes chosen for its
 * bars; a set with something in it means the lane has red notes in that played bar.
 */
export function redKeys(
  file: TabFile,
  lane: number,
  unheard: readonly (readonly [number, number])[],
  redBars: Iterable<number>,
): ReadonlySet<string>[] {
  const bars = file.events?.bars ?? [];
  const red = bars.map(() => new Set<string>());
  if (!file.events) return red;
  const staves = file.score.tracks[lane]?.staves ?? [];
  for (const pass of redBars) {
    const bar = bars[pass]?.[2];
    if (bar === undefined) continue;
    const played = staves.some((s) => s.bars[bar].voices.some((v) => v.beats.some((b) => b.notes.length > 0)));
    if (played) red[pass].add(`${bar}`);
  }
  for (const [of, tick] of unheard) {
    if (of !== lane) continue;
    for (const { pass, key } of noteOrigins(file).get(`${lane}:${tick}`) ?? []) red[pass].add(key);
  }
  return red;
}

/** The notes that `keys` name in a drawn bar of a lane (`TabLayout.paint`). */
function redNotes(score: AlphaTab.model.Score, lane: number, bar: number, keys: string[]): AlphaTab.model.Note[] {
  const beats = score.tracks[lane].staves.flatMap((s) => s.bars[bar].voices.flatMap((v) => v.beats));
  const notes: AlphaTab.model.Note[] = [];
  for (const key of keys) {
    const [, tick] = key.split(':');
    if (tick === undefined) {
      notes.push(...beats.flatMap((b) => b.notes));
      continue;
    }
    const at = Number(tick);
    let found = beats.filter((b) => b.playbackStart === at);
    if (found.length === 0) {
      found = beats.filter((b) => at > b.playbackStart && at < b.playbackStart + b.playbackDuration);
    }
    notes.push(...found.flatMap((b) => b.notes.filter((n) => !n.isDead)));
  }
  return notes;
}

/** Runs `draw` with these fret numbers in `color`; their own styles are put back. */
function coloured(core: Core, notes: Set<AlphaTab.model.Note>, color: AlphaTab.model.Color, draw: () => void): void {
  const own = [...notes].map((note) => [note, note.style] as const);
  try {
    for (const [note, style] of own) {
      const next = Object.assign(new core.model.NoteStyle(), style);
      next.colors = new Map(style?.colors);
      next.colors.set(core.model.NoteSubElement.GuitarTabFretNumber, color);
      note.style = next;
    }
    draw();
  } finally {
    for (const [note, style] of own) note.style = style;
  }
}

/** `lane` is a track index from `file.lanes`, `width` in CSS px, `zoom` in percent. */
export function layoutTab(file: TabFile, lane: number, width: number, zoom: number, dark: boolean): TabLayout {
  const { core, score } = file;
  const renderer = new core.rendering.ScoreRenderer(settingsFor(core, zoom, dark));
  const partials: AlphaTab.rendering.RenderFinishedEventArgs[] = [];
  const pictures = new Map<string, string>();
  let failure: unknown = null;
  renderer.partialLayoutFinished.on((partial) => {
    // Partials without bars are not rows.
    if (partial.firstMasterBarIndex >= 0) partials.push(partial);
  });
  renderer.partialRenderFinished.on((partial) => pictures.set(partial.id, partial.renderResult as string));
  renderer.error.on((error) => (failure = error));
  const check = (): void => {
    if (failure !== null) throw damaged(file.name, failure);
  };

  renderer.width = width;
  renderer.renderScore(score, [lane]);
  check();

  // Rounded up: a row is never cut.
  const rows = partials.map((p) => ({
    height: Math.ceil(p.height),
    firstBar: p.firstMasterBarIndex,
    lastBar: p.lastMasterBarIndex,
  }));
  const drawn: SVGSVGElement[] = [];
  const painted: { keys: string; svg: SVGSVGElement }[] = [];
  const red = (dark ? PALETTES.dark : PALETTES.light).red;
  /** The text of each row that is drawn, for `paint`. */
  const texts: string[] = [];
  const render = (row: number): string => {
    const { id } = partials[row];
    renderer.renderResult(id);
    check();
    const text = pictures.get(id)!;
    pictures.delete(id);
    return text;
  };
  const element = (row: number, text: string): SVGSVGElement => {
    const svg = tabSvg(text);
    // alphaTab cuts a fraction of a pixel off.
    svg.setAttribute('height', `${rows[row].height}px`);
    return svg;
  };
  const draw = (row: number): SVGSVGElement => (drawn[row] ??= element(row, (texts[row] ??= render(row))));
  /**
   * The row as first drawn, with the red of a second rendering copied onto its texts. The second rendering is
   * not shown itself: alphaTab writes the paths of its logo differently every time, and it must stay as it is.
   */
  const reddened = (row: number, notes: Set<AlphaTab.model.Note>): SVGSVGElement => {
    draw(row);
    let styled = '';
    coloured(core, notes, core.model.Color.fromJson(red)!, () => (styled = render(row)));
    const svg = element(row, texts[row]);
    const own = svg.querySelectorAll('text');
    tabSvg(styled)
      .querySelectorAll('text')
      .forEach((text, i) => {
        if (text.getAttribute('fill')?.toLowerCase() === red) own[i].setAttribute('fill', text.getAttribute('fill')!);
      });
    return svg;
  };
  const boundsOf = (bar: number) => renderer.boundsLookup?.findMasterBarByIndex(bar) ?? null;
  const rowOfBar = (bar: number): number => rows.findIndex((r) => bar >= r.firstBar && bar <= r.lastBar);

  const barBox: TabLayout['barBox'] = (bar) => {
    const bounds = boundsOf(bar)?.realBounds;
    const row = rowOfBar(bar);
    return bounds && row >= 0 ? { row, x: bounds.x - partials[row].x, width: bounds.w } : null;
  };

  /** The beats with notes of a bar: from tick, to tick, the boxes around the fret numbers they light. */
  const sounding = new Map<number, { from: number; to: number; boxes: TabBox[] }[]>();
  const beatsOf = (bar: number) => {
    let found = sounding.get(bar);
    if (!found) {
      const row = rowOfBar(bar);
      const partial = partials[row];
      const beatsIn = (i: number) => (partial ? (boundsOf(i)?.bars ?? []) : []).flatMap((b) => b.beats);
      const beats = beatsIn(bar);
      // A tie has no number unless it opens its bar: its bounds have no size. The number it is held from can be in
      // an earlier bar of the row.
      const first = rows[row]?.firstBar ?? bar;
      const numbers = new Map(
        Array.from({ length: bar - first + 1 }, (_, i) => beatsIn(first + i))
          .flat()
          .flatMap((b) => b.notes ?? [])
          .filter(({ noteHeadBounds: h }) => h.w > 0 && h.h > 0)
          .map((n) => [n.note, n.noteHeadBounds]),
      );
      // One object for each place, so that beats that light the same are told apart from others.
      const places = new Map<string, TabBox>();
      const around = (heads: AlphaTab.rendering.Bounds[]): TabBox => {
        const x = Math.min(...heads.map((h) => h.x));
        const y = Math.min(...heads.map((h) => h.y));
        const width = Math.max(...heads.map((h) => h.x + h.w)) - x;
        const height = Math.max(...heads.map((h) => h.y + h.h)) - y;
        const key = `${x} ${y} ${width} ${height}`;
        if (!places.has(key)) places.set(key, { x: x - partial.x, y: y - partial.y, width, height });
        return places.get(key)!;
      };
      found = beats
        .filter((b) => b.notes?.length)
        .map(({ beat, notes }) => {
          // By the beat that shows the numbers: held and newly struck notes of a chord light apart.
          const heads = new Map<AlphaTab.model.Beat, AlphaTab.rendering.Bounds[]>();
          for (let { note } of notes!) {
            while (!numbers.has(note) && note.isTieDestination && note.tieOrigin) note = note.tieOrigin;
            const head = numbers.get(note);
            if (head) heads.set(note.beat, [...(heads.get(note.beat) ?? []), head]);
          }
          return {
            from: beat.playbackStart,
            to: beat.playbackStart + beat.playbackDuration,
            boxes: [...heads.values()].map(around),
          };
        });
      sounding.set(bar, found);
    }
    return found;
  };
  let lit: TabBox[] = [];

  return {
    rows,
    rowOfBar,
    draw,
    barBox,
    paint(row, keys) {
      const { firstBar, lastBar } = rows[row];
      const byBar = new Map<number, string[]>();
      for (const key of keys) {
        const bar = Number(key.split(':', 1)[0]);
        if (bar >= firstBar && bar <= lastBar) byBar.set(bar, [...(byBar.get(bar) ?? []), key]);
      }
      const notes = new Set([...byBar].flatMap(([bar, of]) => redNotes(score, lane, bar, of)));
      if (notes.size === 0) return draw(row);
      const signature = [...byBar.values()].flat().sort().join(' ');
      if (painted[row]?.keys !== signature) painted[row] = { keys: signature, svg: reddened(row, notes) };
      return painted[row].svg;
    },
    barAt(row, x) {
      for (let bar = rows[row]?.firstBar ?? 0; bar <= (rows[row]?.lastBar ?? -1); bar++) {
        const box = barBox(bar);
        if (box && x >= box.x && x < box.x + box.width) return bar;
      }
      return null;
    },
    xAt(bar, part) {
      const box = barBox(bar);
      if (!box) return null;
      const left = partials[box.row].x;
      const right = box.x + box.width;
      // [tick in the bar, x] of the beats; a grace note ahead of the bar line has no place in the bar's time.
      const beats = boundsOf(bar)!
        .bars.flatMap((b) => b.beats)
        .map((b) => [b.beat.playbackStart, b.onNotesX - left])
        .filter(([tick]) => tick >= 0)
        .sort((a, b) => a[0] - b[0] || a[1] - b[1]);
      const end = score.masterBars[bar].calculateDuration();
      const at = Math.max(0, Math.min(1, part)) * end;
      let from = [0, beats[0]?.[0] === 0 ? beats[0][1] : box.x];
      for (const beat of [...beats, [end, right]]) {
        // Never backwards, whatever the voices and staves say.
        const to = [beat[0], Math.max(from[1], Math.min(right, beat[1]))];
        if (to[0] > at) return from[1] + ((to[1] - from[1]) * (at - from[0])) / (to[0] - from[0]);
        if (to[0] > from[0]) from = to;
      }
      return from[1];
    },
    notesAt(bar, part) {
      const tick = part * (score.masterBars[bar]?.calculateDuration() ?? 0);
      const boxes = beatsOf(bar)
        .filter((b) => b.from <= tick && tick < b.to)
        .flatMap((b) => b.boxes);
      if (boxes.length !== lit.length || boxes.some((b, i) => b !== lit[i])) lit = boxes;
      return lit;
    },
    staff(row) {
      if (!rows[row]) return null;
      const lines = (boundsOf(rows[row].firstBar)?.bars ?? []).map((b) => ({
        top: b.firstLineY,
        bottom: b.firstLineY + b.lineSpacing * (b.bar.staff.tuning.length - 1),
      }));
      if (lines.length === 0) return null;
      const top = Math.min(...lines.map((l) => l.top));
      return { y: top - partials[row].y, height: Math.max(...lines.map((l) => l.bottom)) - top };
    },
  };
}
