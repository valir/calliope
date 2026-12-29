import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { layoutTab, openTab, TabError, type TabFile, type TabLayout } from './tab-sheet';

const fixture = (name: string): Uint8Array =>
  new Uint8Array(readFileSync(resolve(import.meta.dirname, '../../../tests/fixtures/tablature', name)));

const convert = 'Open it in TuxGuitar and save it as .gp5, then add that file.';
const damaged = (name: string) => `${name} is damaged or not a tablature Calliope can read. ${convert}`;

/** A small generator with a fixed seed, so a failure can be repeated. */
function random(length: number, prefix = ''): Uint8Array {
  let state = 1;
  const bytes = Uint8Array.from({ length }, () => (state = (state * 48271) % 2147483647) & 0xff);
  bytes.set([...prefix].map((c) => c.charCodeAt(0)));
  return bytes;
}

let band: TabFile;
beforeAll(async () => {
  // jsdom has no canvas and says so at every try; alphaTab then measures texts by its own tables.
  HTMLCanvasElement.prototype.getContext = () => null;
  band = await openTab('band.gp', fixture('band.gp'));
});

describe('openTab', () => {
  it('lists the lanes without the drums and starts with the first guitar', () => {
    expect(band.bars).toBe(40);
    expect(band.lanes.map((l) => l.name)).toEqual(['Voice', 'Guitar one', 'Guitar two', 'Bass']);
    expect(band.lanes.map((l) => l.index)).toEqual([0, 1, 2, 3]);
    expect(band.defaultLane).toBe(1);
  });

  it('lists one lane of a solo', async () => {
    const solo = await openTab('solo.gp', fixture('solo.gp'));
    expect(solo.lanes).toEqual([{ index: 0, name: 'Solo' }]);
    expect(solo.defaultLane).toBe(0);
  });

  it.each([
    ['drums.gp', () => fixture('drums.gp'), 'no-lane', 'drums.gp has no tablature, only standard notation or drums.'],
    ['damaged.gp', () => fixture('damaged.gp'), 'damaged', damaged('damaged.gp')],
    ['song.tg', () => fixture('song.tg'), 'unsupported', `Calliope cannot show TuxGuitar files (.tg). ${convert}`],
    ['song.ptb', () => random(100), 'unsupported', `Calliope cannot show Power Tab files (.ptb). ${convert}`],
    ['empty.gp', () => new Uint8Array(), 'damaged', damaged('empty.gp')],
    ['random.gp', () => random(5000), 'damaged', damaged('random.gp')],
    ['zip.gp', () => random(5000, 'PK\x03\x04'), 'damaged', damaged('zip.gp')],
    ['old.gp5', () => random(5000, '\x18FICHIER GUITAR PRO'), 'damaged', damaged('old.gp5')],
  ])('%s is refused with its text', async (name, bytes, reason, message) => {
    const error = await openTab(name, bytes()).then(
      () => null,
      (e: unknown) => e,
    );
    expect(error).toBeInstanceOf(TabError);
    expect(error).toMatchObject({ reason, message });
  });
});

describe('a zip with many entries', () => {
  /** `count` empty stored entries in front of the fixture's own: alphaTab reads such a file. */
  function padded(count: number): Uint8Array {
    const entry = new Uint8Array(30);
    entry.set([0x50, 0x4b, 3, 4]);
    const file = fixture('band.gp');
    const bytes = new Uint8Array(count * entry.length + file.length);
    for (let i = 0; i < count; i++) bytes.set(entry, i * entry.length);
    bytes.set(file, count * entry.length);
    return bytes;
  }
  const own = fixture('band.gp').join(',').split('80,75,3,4').length - 1;

  it('is read with 64 entries and refused as damaged with 65', async () => {
    expect((await openTab('band.gp', padded(64 - own))).bars).toBe(40);
    await expect(openTab('band.gp', padded(65 - own))).rejects.toMatchObject({
      reason: 'damaged',
      message: damaged('band.gp'),
      detail: 'too many zip entries',
    });
  });
});

/** All coordinates of a path's `d`, as [x, y] pairs. */
function points(d: string): [number, number][] {
  // An arc is written `A rx,ry rotation flag,flag x,y`: only its end point is a place.
  const places = d.replace(/A[\d.]+,[\d.]+ [\d.]+ [01],[01]/g, ' ');
  return [...places.matchAll(/(-?[\d.]+(?:e-?\d+)?),(-?[\d.]+(?:e-?\d+)?)/g)].map((m) => [Number(m[1]), Number(m[2])]);
}

/** The curved paths in the colour of the staff lines: alphaTab fills its logo together with them. */
const logoPaths = (svg: SVGSVGElement, lines: string): string[] =>
  [...svg.querySelectorAll('path')]
    .filter((p) => p.getAttribute('fill')?.toLowerCase() === lines && p.getAttribute('d')!.includes(' C'))
    .map((p) => p.getAttribute('d')!);

function expectWholeLogo(layout: TabLayout, width: number): void {
  const paths = logoPaths(layout.draw(0), '#808080');
  expect(paths).toHaveLength(1);
  expect(points(paths[0]).length).toBeGreaterThan(100);
  for (const [x, y] of points(paths[0])) {
    expect(x).toBeGreaterThanOrEqual(0);
    expect(x).toBeLessThanOrEqual(width);
    expect(y).toBeGreaterThanOrEqual(0);
    expect(y).toBeLessThanOrEqual(layout.rows[0].height);
  }
}

describe('layoutTab', () => {
  it.each([
    [911, 50],
    [911, 100],
    [911, 200],
    [376, 50],
    [376, 100],
    [376, 200],
  ])('at %i px and %i %% makes rows of all bars within the width', (width, zoom) => {
    const layout = layoutTab(band, band.defaultLane, width, zoom, true);
    expect(layout.rows[0].firstBar).toBe(0);
    expect(layout.rows.at(-1)!.lastBar).toBe(39);
    layout.rows.forEach((row, i) => {
      expect(row.height).toBeGreaterThan(0);
      expect(row.lastBar).toBeGreaterThanOrEqual(row.firstBar);
      if (i > 0) expect(row.firstBar).toBe(layout.rows[i - 1].lastBar + 1);
    });
    for (let bar = 0; bar < 40; bar++) {
      const box = layout.barBox(bar)!;
      expect(box.row).toBe(layout.rowOfBar(bar));
      expect(layout.rows[box.row].firstBar).toBeLessThanOrEqual(bar);
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.width).toBeGreaterThan(0);
      expect(box.x + box.width).toBeLessThanOrEqual(width);
    }
    expect(layout.barBox(40)).toBeNull();
    expect(layout.rowOfBar(40)).toBe(-1);
    expectWholeLogo(layout, width);
  });

  it('fits more bars in a row when zoomed out', () => {
    const rows = (zoom: number) => layoutTab(band, 1, 911, zoom, true).rows.length;
    expect(rows(50)).toBeLessThan(rows(100));
    expect(rows(100)).toBeLessThan(rows(200));
  });

  it('draws a row once, with its size and without a style attribute in the text to parse', () => {
    const layout = layoutTab(band, 1, 911, 100, true);
    const parsed = vi.spyOn(Element.prototype, 'innerHTML', 'set');
    const last = layout.rows.length - 1;
    const svg = layout.draw(last);
    expect(layout.draw(last)).toBe(svg);
    expect(parsed).toHaveBeenCalledOnce();
    expect(parsed.mock.calls[0][0]).toContain('data-s=');
    expect(parsed.mock.calls[0][0]).not.toContain('style=');
    parsed.mockRestore();
    expect(svg.getAttribute('width')).toBe('911px');
    expect(svg.getAttribute('height')).toBe(`${layout.rows[last].height}px`);
    expect(svg.querySelector('text')!.style.stroke).toBe('none');
    expect(svg.querySelector('[data-s]')).toBeNull();
    // The logo is in the first row only.
    expect(logoPaths(svg, '#808080')).toHaveLength(0);
  });

  it.each([
    [true, ['#f5f5f5', '#808080', '#f59e0b']],
    [false, ['#171717', '#8a8a8a', '#b45309']],
  ])('uses the palette (dark: %s) and no other colour', (dark, palette) => {
    const svg = layoutTab(band, 1, 911, 100, dark).draw(0);
    const fills = new Set<string>();
    for (const element of svg.querySelectorAll('path, rect, text')) {
      // A stroked path has no fill; a symbol takes the fill of its own text element.
      if (element.getAttribute('stroke')) fills.add(element.getAttribute('stroke')!.toLowerCase());
      else fills.add(element.getAttribute('fill')?.toLowerCase() ?? `none set on ${element.outerHTML}`);
    }
    expect([...fills].sort()).toEqual([...palette].sort());
  });

  it('lays out the other lanes', () => {
    for (const lane of band.lanes) {
      const layout = layoutTab(band, lane.index, 911, 100, false);
      expect(layout.rows.at(-1)!.lastBar).toBe(39);
      expect(layout.draw(0).querySelectorAll('text').length).toBeGreaterThan(0);
    }
  });
});
