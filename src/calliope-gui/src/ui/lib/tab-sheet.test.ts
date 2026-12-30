import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { layoutTab, openTab, redKeys, TabError, type TabFile, type TabLayout } from './tab-sheet';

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

type Note = TabFile['score']['tracks'][number]['staves'][number]['bars'][number]['voices'][number]['beats'][number]['notes'][number];

/** A tab of one guitar written for the test, opened as a file is. */
async function written(tex: string): Promise<TabFile> {
  const core = await import('@coderline/alphatab/core');
  const score = core.importer.ScoreLoader.loadAlphaTex(
    `\\tempo 120 . \\track "Guitar" \\instrument 29 \\tuning (E4 B3 G3 D3 A2 E2) ${tex}`,
  );
  return openTab('test.gp', new core.exporter.Gp7Exporter().export(score, new core.Settings()));
}

/** The fret numbers in red, and in the colour of numbers, as texts with their places. */
function numbers(svg: SVGSVGElement, fill: string): string[] {
  return [...svg.querySelectorAll('text')]
    .filter((t) => t.getAttribute('fill')?.toLowerCase() === fill)
    .map((t) => {
      const places = [t, t.parentElement, t.parentElement?.parentElement].map(
        (e) => `${e?.getAttribute('x') ?? ''},${e?.getAttribute('y') ?? ''},${e?.getAttribute('transform') ?? ''}`,
      );
      return `${t.textContent} ${places.join(' ')}`;
    });
}

const RED = '#ff5c5c';
const WHITE = '#f5f5f5';
const redTexts = (svg: SVGSVGElement): string[] => numbers(svg, RED).map((n) => n.split(' ')[0]);

const beatsOf = (file: TabFile, lane: number, bar: number) =>
  file.score.tracks[lane].staves[0].bars[bar].voices[0].beats;

describe('events', () => {
  it('come with the file, or say why not while the tab is still drawn', async () => {
    expect(band.events!.bars).toHaveLength(40);
    expect(band.eventsError).toBe('');
    const long = await written(`${Array(40).fill('\\ro \\rc 200 1.1.1').join(' | ')}`);
    expect(long.events).toBeNull();
    expect(long.eventsError).toBe('The tab has more than 5000 played bars.');
    expect(layoutTab(long, 0, 911, 100, true).rows.length).toBeGreaterThan(0);
    expect(redKeys(long, 0, [[0, 0]], [0])).toEqual([]);
  });
});

describe('paint', () => {
  it.each([
    [true, RED, WHITE],
    [false, '#dc2626', '#171717'],
  ])('makes the given beat red and nothing else, all of a chord (dark: %s)', async (dark, red, own) => {
    const file = await written('(1.1 2.2 3.3).4 4.1 (5.1 6.2).4 7.1 | 8.1.1');
    const layout = layoutTab(file, 0, 911, 100, dark);
    const plain = layout.draw(0);
    expect(numbers(plain, red)).toEqual([]);

    const painted = layout.paint(0, new Set(['0:0']));
    expect(numbers(painted, red).map((n) => n.split(' ')[0]).sort()).toEqual(['1', '2', '3']);
    expect([...numbers(painted, red), ...numbers(painted, own)].sort()).toEqual(numbers(plain, own).sort());
    // A tick inside a beat belongs to it.
    expect(numbers(layout.paint(0, new Set(['0:2000'])), red).map((n) => n.split(' ')[0]).sort()).toEqual(['5', '6']);
    // A whole bar.
    expect(numbers(layout.paint(0, new Set(['1'])), red).map((n) => n.split(' ')[0])).toEqual(['8']);
  });

  it('keeps the picture, lays nothing out again and puts the own colours back', async () => {
    const core = await import('@coderline/alphatab/core');
    const renderScore = vi.spyOn(core.rendering.ScoreRenderer.prototype, 'renderScore');
    const layout = layoutTab(band, 1, 911, 100, true);
    const renderer = renderScore.mock.contexts[0] as InstanceType<typeof core.rendering.ScoreRenderer>;
    let layouts = 0;
    renderer.partialLayoutFinished.on(() => layouts++);

    const note = beatsOf(band, 1, 0)[0].notes[0];
    const style = new core.model.NoteStyle();
    const blue = core.model.Color.fromJson('#0000ff')!;
    style.colors.set(core.model.NoteSubElement.GuitarTabFretNumber, blue);
    note.style = style;

    const plain = layout.draw(0);
    expect(numbers(plain, '#0000ff')).toHaveLength(1);
    expect(layout.paint(0, new Set())).toBe(plain);
    // Keys of other rows change nothing.
    expect(layout.paint(0, new Set(['39']))).toBe(plain);

    const painted = layout.paint(0, new Set(['0']));
    expect(numbers(painted, RED).length).toBeGreaterThan(0);
    expect(numbers(painted, '#0000ff')).toEqual([]);
    expect(layout.paint(0, new Set(['39', '0']))).toBe(painted);
    expect(painted.getAttribute('height')).toBe(plain.getAttribute('height'));
    expect(note.style).toBe(style);
    expect(style.colors.get(core.model.NoteSubElement.GuitarTabFretNumber)).toBe(blue);
    expect(beatsOf(band, 1, 0)[1].notes[0].style).toBeUndefined();

    // Drawn anew without red: as before.
    const other = layout.paint(0, new Set(['1']));
    expect(other).not.toBe(painted);
    expect(numbers(other, '#0000ff')).toHaveLength(1);
    expect(layout.paint(0, new Set())).toBe(plain);
    const texts = (svg: SVGSVGElement) => [...svg.querySelectorAll('text')].map((t) => t.outerHTML);
    expect(texts(layoutTab(band, 1, 911, 100, true).draw(0))).toEqual(texts(plain));

    expect(layouts).toBe(0);
    note.style = undefined as unknown as Note['style'];
    renderScore.mockRestore();
  });

  it.each([
    [911, true, '#808080'],
    [376, true, '#808080'],
    [911, false, '#8a8a8a'],
  ])('leaves the logo unchanged (%i px, dark: %s)', (width, dark, lines) => {
    const layout = layoutTab(band, 1, width, 100, dark);
    const logo = logoPaths(layout.draw(0), lines);
    expect(logo).toHaveLength(1);
    const all = new Set(Array.from({ length: 40 }, (_, i) => `${i}`));
    const painted = layout.paint(0, all);
    expect(painted).not.toBe(layout.draw(0));
    expect(logoPaths(painted, lines)).toEqual(logo);
    expect(painted.getAttribute('height')).toBe(layout.draw(0).getAttribute('height'));
  });

  it('leaves dead notes white in a chord that is not heard, not in a red bar', async () => {
    const file = await written('(3.1 x.2).1');
    const layout = layoutTab(file, 0, 911, 100, true);
    expect(redTexts(layout.paint(0, new Set(['0:0'])))).toEqual(['3']);
    expect(redTexts(layout.paint(0, new Set(['0']))).sort()).toEqual(['3', 'x']);
  });
});

describe('redKeys', () => {
  let sync: TabFile;
  beforeAll(async () => {
    sync = await openTab('sync.gp', fixture('sync.gp'));
  });
  const keys = (sets: ReadonlySet<string>[]) => sets.flatMap((set, pass) => [...set].map((key) => [pass, key]));

  it('keeps the passes of a repeat apart', () => {
    const { bars, notes } = sync.events!;
    // Drawn bar 6 is inside the repeat: played twice.
    const passes = bars.flatMap((bar, pass) => (bar[2] === 6 ? [pass] : []));
    expect(passes).toHaveLength(2);
    const [start] = bars[passes[1]];
    const note = notes.find(([tick, , , lane]) => lane === 1 && tick > start)!;
    const inBar = note[0] - start;
    const red = redKeys(sync, 1, [[1, note[0]], [0, note[0]]], []);
    expect(red).toHaveLength(32);
    expect(keys(red)).toEqual([[passes[1], `6:${inBar}`]]);
    expect(keys(redKeys(sync, 1, [], [passes[0], 99]))).toEqual([[passes[0], '6']]);
  });

  it('finds a beat for every note of a lane', () => {
    for (const { index } of sync.lanes) {
      const notes = sync.events!.notes.filter((n) => n[3] === index);
      for (const [tick] of notes) {
        expect(keys(redKeys(sync, index, [[index, tick]], [])).length).toBeGreaterThan(0);
      }
    }
  });

  it('leaves a bar without notes of the lane out', async () => {
    const file = await written('r.1 | 1.1.1');
    expect(keys(redKeys(file, 0, [], [0, 1]))).toEqual([[1, '1']]);
  });

  /** The beat that each note of the events, on its own, makes red. */
  const reached = (file: TabFile): string[][] =>
    file.events!.notes.map(([tick]) => keys(redKeys(file, 0, [[0, tick]], [])).map(([, key]) => key as string));

  it.each([
    ['a strum', '(1.1 2.2 3.3 4.4 5.5 6.6).4{bd 240} 7.1.4 r.2', ['0:0', '0:960']],
    ['grace notes', '2.1.4 3.1.16{gr bb} 5.1.4 6.1.16{gr ob} 7.1.2', null],
    ['triplet feel', '\\tf triplet8th 1.1.8 2.1.8 3.1.8 4.1.8 5.1.2', ['0:0', '0:480', '0:960', '0:1440', '0:1920']],
    ['a trill and tremolo picking', '1.1{tr 3 16}.2 2.1{tp 16}.2', ['0:0', '0:1920']],
    ['ornaments', '1.1{turn}.2 2.1{umordent}.2', ['0:0', '0:1920']],
  ])('reaches the right beat through %s', async (_, tex, expected) => {
    const file = await written(tex);
    const beats = beatsOf(file, 0, 0).filter((b) => b.notes.length > 0);
    const own = expected ?? beats.map((b) => `0:${b.playbackStart}`);
    const found = reached(file);
    expect(found.every((k) => k.length === 1)).toBe(true);
    expect([...new Set(found.flat())]).toEqual(own);
    // The ticks do differ from the beats' own.
    if (!expected) expect(beats).toHaveLength(5);
    else expect(file.events!.notes.some(([tick]) => !own.includes(`0:${tick}`))).toBe(true);
    // Each key colours its own beat and no other.
    const layout = layoutTab(file, 0, 911, 100, true);
    for (const [i, key] of own.entries()) {
      const frets = beats[i].notes.map((n) => `${n.fret}`);
      // A trill also writes its other fret, in brackets.
      expect(redTexts(layout.paint(0, new Set([key]))).filter((t) => !t.startsWith('(')).sort()).toEqual(frets.sort());
    }
  });

  it('gives a grace note ahead of a bar line to its own bar', async () => {
    const file = await written('1.1.1 | 3.1.16{gr bb} 5.1.1');
    const grace = file.events!.notes.find((n) => n[0] < 3840 && n[0] > 0)!;
    const beat = beatsOf(file, 0, 1)[0];
    expect(keys(redKeys(file, 0, [[0, grace[0]]], []))).toEqual([[1, `1:${beat.playbackStart}`]]);
  });
});

describe('geometry', () => {
  it.each([
    [911, 100],
    [376, 200],
  ])('at %i px and %i %% places bars, times and strings', (width, zoom) => {
    const layout = layoutTab(band, 1, width, zoom, true);
    for (let bar = 0; bar < 40; bar++) {
      const { row, x, width: w } = layout.barBox(bar)!;
      expect(layout.barAt(row, x + 0.5)).toBe(bar);
      expect(layout.barAt(row, x + w - 0.5)).toBe(bar);
      const places = Array.from({ length: 33 }, (_, i) => layout.xAt(bar, i / 32)!);
      places.forEach((place, i) => {
        expect(place).toBeGreaterThanOrEqual(x);
        expect(place).toBeLessThanOrEqual(x + w + 0.001);
        if (i > 0) expect(place).toBeGreaterThan(places[i - 1]);
      });
      expect(places[32]).toBeCloseTo(x + w);
    }
    layout.rows.forEach((row, i) => {
      const { y, height } = layout.staff(i)!;
      expect(y).toBeGreaterThan(0);
      expect(height).toBeGreaterThan(0);
      expect(y + height).toBeLessThan(row.height);
      expect(layout.barAt(i, -5)).toBeNull();
      expect(layout.barAt(i, width + 5)).toBeNull();
    });
    expect(layout.xAt(40, 0)).toBeNull();
    expect(layout.staff(layout.rows.length)).toBeNull();
  });

  it('puts a beat where its note is drawn, at its time', async () => {
    const file = await written('1.1.2 2.1.4 3.1.4');
    const layout = layoutTab(file, 0, 911, 100, true);
    const [one, two, three] = [0, 0.5, 0.75].map((part) => layout.xAt(0, part)!);
    expect(layout.xAt(0, 0.25)).toBeCloseTo((one + two) / 2);
    expect(three).toBeGreaterThan(two);
    expect(layout.xAt(0, -1)).toBe(one);
  });

  it('gives the notes that sound, a chord as one box, none in a rest', async () => {
    // A quarter, a chord of a quarter, a rest of a quarter, a quarter.
    const file = await written('1.1.4 (2.1 3.2).4 r.4 5.1.4');
    const layout = layoutTab(file, 0, 911, 100, true);
    const at = (part: number) => layout.notesAt(0, part);
    expect([0, 0.3, 0.6, 0.8, 1].map((part) => at(part).length)).toEqual([1, 1, 0, 1, 0]);
    expect(at(0.3)).toBe(at(0.4));
    const [one, chord] = [at(0)[0], at(0.3)[0]];
    expect(one.x + one.width / 2).toBeCloseTo(layout.xAt(0, 0)!, -1);
    expect(chord.x).toBeGreaterThan(one.x + one.width);
    expect(chord.height).toBeGreaterThan(1.5 * one.height);
    const { y, height } = layout.staff(0)!;
    for (const box of [one, chord]) {
      const middle = box.y + box.height / 2;
      expect(middle).toBeGreaterThan(y - 1);
      expect(middle).toBeLessThan(y + height + 1);
    }
    expect(layout.notesAt(40, 0)).toEqual([]);
  });

  /** What is lit at `parts` of each bar given. */
  const litAt = async (tex: string, parts: [bar: number, part: number][]) => {
    const layout = layoutTab(await written(tex), 0, 911, 100, true);
    const lit = parts.map(([bar, part]) => layout.notesAt(bar, part));
    for (const box of lit.flat()) {
      expect(box.width).toBeGreaterThan(0);
      expect(box.height).toBeGreaterThan(0);
    }
    return lit;
  };

  it('keeps the number of a tied half note lit', async () => {
    const [struck, held] = await litAt('3.3.2 -.3.2', [[0, 0], [0, 0.5]]);
    expect(struck).toHaveLength(1);
    expect(held).toBe(struck);
  });

  it('keeps the held note of a chord lit at its number and lights the struck one at its own', async () => {
    const [chord, mixed, again] = await litAt('(1.1 2.2).4 (-.1 4.2).4 (-.1 -.2).2', [[0, 0], [0, 0.25], [0, 0.5]]);
    expect(chord).toHaveLength(1);
    expect(mixed).toHaveLength(2);
    const [held, struck] = [...mixed].sort((a, b) => a.x - b.x);
    // The held note is the upper one of the chord, the new one stands to the right of it.
    expect(held.x).toBeCloseTo(chord[0].x);
    expect(held.y).toBeCloseTo(chord[0].y);
    expect(held.height).toBeLessThan(chord[0].height);
    expect(struck.x).toBeGreaterThan(held.x + held.width);
    // Both held on.
    expect(again).toHaveLength(2);
    expect(again).toContain(held);
    expect(again).toContain(struck);
  });

  it('follows a chain of ties back to the drawn number', async () => {
    const [first, ...rest] = await litAt('5.2.4 -.2.4 -.2.4 -.2.4', [[0, 0], [0, 0.25], [0, 0.5], [0, 0.75]]);
    expect(first).toHaveLength(1);
    for (const lit of rest) expect(lit).toBe(first);
  });

  it('lights the number in parentheses of a tie across a bar line', async () => {
    const [before, after, on] = await litAt('5.2.1 | -.2.2 -.2.2', [[0, 0], [1, 0], [1, 0.5]]);
    expect(after).toHaveLength(1);
    expect(after[0].x).toBeGreaterThan(before[0].x + before[0].width);
    expect(on).toBe(after);
  });

  it('goes back over the bar line when another string is struck before the tie', async () => {
    const [before, struck, held] = await litAt('5.2.1 | 3.1.4 -.2.2.', [[0, 0], [1, 0], [1, 0.5]]);
    expect(struck).not.toEqual(before);
    expect(held).toEqual(before);
  });
});
