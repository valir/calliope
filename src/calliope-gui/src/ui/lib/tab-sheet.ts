/**
 * The only module that knows alphaTab: reads a tab file, lists its lanes and lays one lane out as whole
 * rows. alphaTab's code is loaded when the first tab is opened.
 *
 * alphaTab draws its logo into the first row of longer songs. It must stay visible and complete
 * (https://alphatab.net/docs/attribution): rows are drawn whole and must be shown whole.
 */
import type * as AlphaTab from '@coderline/alphatab/core';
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
  /** alphaTab's own objects, for `layoutTab` only. */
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

export interface TabLayout {
  rows: TabRow[];
  /** The row's picture, made once. It goes into an element with the class `tab-row`. */
  draw(row: number): SVGSVGElement;
  rowOfBar(bar: number): number;
  /** Where a bar is, `x` from the row's left edge. */
  barBox(bar: number): { row: number; x: number; width: number } | null;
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
  dark: { numbers: '#f5f5f5', lines: '#808080', barNumbers: '#f59e0b' },
  light: { numbers: '#171717', lines: '#8a8a8a', barNumbers: '#b45309' },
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

  return {
    name,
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
  const rowOfBar = (bar: number): number => rows.findIndex((r) => bar >= r.firstBar && bar <= r.lastBar);

  return {
    rows,
    rowOfBar,
    draw(row) {
      if (drawn[row]) return drawn[row];
      const { id } = partials[row];
      renderer.renderResult(id);
      check();
      const svg = tabSvg(pictures.get(id)!);
      // alphaTab cuts a fraction of a pixel off.
      svg.setAttribute('height', `${rows[row].height}px`);
      pictures.delete(id);
      drawn[row] = svg;
      return svg;
    },
    barBox(bar) {
      const bounds = renderer.boundsLookup?.findMasterBarByIndex(bar)?.realBounds;
      const row = rowOfBar(bar);
      return bounds && row >= 0 ? { row, x: bounds.x - partials[row].x, width: bounds.w } : null;
    },
  };
}
