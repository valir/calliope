import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import * as alphaTab from '@coderline/alphatab/core';
import { beforeAll, describe, expect, it } from 'vitest';
import { tabEvents, type TabEvents } from './tab-events';

const gui = resolve(import.meta.dirname, '../../..');
const path = (name: string) => resolve(gui, 'tests/fixtures/tablature', name);
const load = (name: string) =>
  alphaTab.importer.ScoreLoader.loadScoreFromBytes(new Uint8Array(readFileSync(path(name))), new alphaTab.Settings());
const tex = (text: string) => alphaTab.importer.ScoreLoader.loadAlphaTex(`\\tempo 120 . ${text}`);
const events = (score: alphaTab.model.Score) => tabEvents(alphaTab, score);

const BAR = 4 * 960;
const committed = JSON.parse(readFileSync(path('sync-events.json'), 'utf8')) as TabEvents;

/** The notes starting in a played bar, from its start. */
const notesIn = (e: TabEvents, played: number) =>
  e.notes
    .filter(([tick]) => tick >= e.bars[played]![0] && tick < e.bars[played]![1])
    .map(([tick, ...rest]) => [tick - e.bars[played]![0], ...rest]);

beforeAll(() => {
  // jsdom has no canvas and says so at every try.
  HTMLCanvasElement.prototype.getContext = () => null;
  alphaTab.Logger.logLevel = alphaTab.LogLevel.Warning;
});

describe('sync.gp', () => {
  let e: TabEvents;
  beforeAll(() => {
    e = events(load('sync.gp'));
  });

  const range = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => from + i);

  it('plays the repeat with its two endings, bar after bar', () => {
    // Drawn bars counted from 0: 4 to 11 are repeated, 12 is the first ending and 13 the second.
    const order = [...range(0, 12), ...range(4, 11), ...range(13, 23)];
    expect(order).toHaveLength(32);
    expect(e.bars).toEqual(order.map((drawn, i) => [i * BAR, (i + 1) * BAR, drawn]));
    expect(e.tempo).toEqual([[0, 120]]);
  });

  it('gives the notes of both passes', () => {
    // Played bars 4 to 11 are the first pass, 13 to 20 the second.
    for (let i = 4; i <= 11; i++) {
      expect(notesIn(e, i).length).toBeGreaterThan(0);
      expect(notesIn(e, i + 9)).toEqual(notesIn(e, i));
    }
    expect(notesIn(e, 12)).not.toEqual(notesIn(e, 21));
    const perBar = range(0, 31).map((i) => notesIn(e, i).length);
    expect(perBar.reduce((a, b) => a + b)).toBe(e.notes.length);
  });

  it('names the lanes and keeps every note inside the bars', () => {
    expect(e.lanes).toEqual([
      { index: 0, program: 29, drums: false },
      { index: 1, program: 27, drums: false },
      { index: 2, program: 33, drums: false },
      { index: 3, program: 0, drums: true },
    ]);
    expect(new Set(e.notes.filter((n) => n[3] === 3).map((n) => n[2]))).toEqual(new Set([36, 38, 42, 45, 49]));
    for (const lane of e.lanes) expect(e.notes.filter((n) => n[3] === lane.index).length).toBeGreaterThan(100);
    for (const [tick, length] of e.notes) {
      expect(length).toBeGreaterThan(0);
      expect(tick + length).toBeLessThanOrEqual(32 * BAR);
    }
  });

  it('is what the committed sync-events.json holds, also through the script', () => {
    expect(e).toEqual(committed);
    const out = execFileSync(process.execPath, [resolve(gui, 'scripts/tab-events.mjs'), path('sync.gp')], {
      encoding: 'utf8',
    });
    expect(out).toBe(readFileSync(path('sync-events.json'), 'utf8'));
  });
});

describe('the other fixtures', () => {
  it('drums.gp: eight empty bars in a drum lane', () => {
    const e = events(load('drums.gp'));
    expect(e.bars).toHaveLength(8);
    expect(e.lanes).toEqual([{ index: 0, program: expect.any(Number), drums: true }]);
    expect(e.notes).toEqual([]);
  });

  it('solo.gp: 24 bars of one guitar', () => {
    const e = events(load('solo.gp'));
    expect(e.bars.map((b) => b[2])).toEqual(Array.from({ length: 24 }, (_, i) => i));
    expect(e.lanes).toEqual([{ index: 0, program: 29, drums: false }]);
    expect(notesIn(e, 0)).toHaveLength(8);
    expect(e.notes.every((n) => n[3] === 0)).toBe(true);
  });
});

describe('what a file may hold', () => {
  it('moves a grace note ahead of the first bar to its start', () => {
    const e = events(tex('3.6{gr bb} 5.6.4 5.6.4 5.6.4 5.6.4'));
    expect(e.bars).toEqual([[0, BAR, 0]]);
    expect(e.notes).toHaveLength(5);
    const grace = e.notes.find((n) => n[2] === 43)!;
    expect(grace[0]).toBe(0);
    expect(grace[1]).toBeGreaterThanOrEqual(0);
    expect(e.notes.every((n) => n[0] >= 0)).toBe(true);
  });

  it('leaves out keys that MIDI does not have, and keeps the time of an unknown drum sound', () => {
    const score = tex('3.6.4 3.6 3.6 3.6');
    score.tracks[0]!.staves[0]!.bars[0]!.voices[0]!.beats[0]!.notes[0]!.fret = 200;
    expect(events(score).notes).toHaveLength(3);

    const drums = tex('\\instrument percussion \\articulation defaults (36).4 (38) (36) (38)');
    drums.tracks[0]!.staves[0]!.bars[0]!.voices[0]!.beats[0]!.notes[0]!.percussionArticulation = 5000;
    expect(events(drums).notes.map((n) => n[2])).toEqual([0, 38, 36, 38]);
  });

  it('gives an instrument number within MIDI', () => {
    const score = tex('3.6.1');
    score.tracks[0]!.playbackInfo.program = 255;
    expect(events(score).lanes[0]!.program).toBe(127);
    score.tracks[0]!.playbackInfo.program = -1;
    expect(events(score).lanes[0]!.program).toBe(0);
  });

  it.each([5, 1500, 0, Number.NaN])('refuses a tempo of %s', (bpm) => {
    const score = tex('3.6.1 | 3.6.1');
    score.masterBars[0]!.tempoAutomations[0]!.value = bpm;
    expect(() => events(score)).toThrow('The tab has a tempo outside 10 to 1000 BPM.');
  });
});

describe('limits', () => {
  /** `bars` written bars, all of them repeated `times` times. */
  const repeated = (bars: number, times: number, bar: string) =>
    tex(Array.from({ length: bars }, (_, i) => `${i === 0 ? '\\ro' : ''} ${i === bars - 1 ? `\\rc ${times}` : ''} ${bar}`).join(' | '));

  const quickly = (score: alphaTab.model.Score, message: string) => {
    const start = performance.now();
    expect(() => events(score)).toThrow(message);
    expect(performance.now() - start).toBeLessThan(1000);
  };

  it('stops after 5,000 played bars', () => {
    quickly(repeated(100, 200, '3.6.1'), 'The tab has more than 5000 played bars.');
    expect(events(repeated(100, 50, '3.6.1')).bars).toHaveLength(5000);
  });

  it('stops after 5,000 played bars of rests', () => {
    quickly(repeated(100, 200, 'r.1'), 'The tab has more than 5000 played bars.');
  });

  it('stops after 100,000 notes', () => {
    const chord = '(1.1 1.2 1.3 1.4 1.5 1.6)';
    quickly(repeated(20, 60, `:16 ${Array(16).fill(chord).join(' ')}`), 'The tab has more than 100000 notes.');
  });
});
