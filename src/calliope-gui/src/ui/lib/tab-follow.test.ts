import { describe, expect, it } from 'vitest';
import { bookmarkBar, missingPassOf, nearestBar, passOf, placeAt, pointPassOf, timeText } from './tab-follow';

// Drawn bars 0 1 2, then 1 2 again, then 3; the second pass of bar 2 is not in the recording.
const bars = [1000, 3000, 5000, 7000, null, 9000];
const drawn = [0, 1, 2, 1, 2, 3];

describe('placeAt', () => {
  it.each([
    [999, null],
    [1000, { bar: 0, part: 0 }],
    [2000, { bar: 0, part: 0.5 }],
    [3000, { bar: 1, part: 0 }],
    [8000, { bar: 3, part: 0.5 }],
    [9500, { bar: 5, part: 0.25 }],
    [11000, null],
  ])('%i ms', (ms, want) => expect(placeAt(bars, 11000, {}, ms)).toEqual(want));

  it('waits at the end of a bar before a hole', () => {
    expect(placeAt(bars, 11000, { 1: 4000 }, 3500)).toEqual({ bar: 1, part: 0.5 });
    expect(placeAt(bars, 11000, { 1: 4000 }, 4500)).toEqual({ bar: 1, part: 1 });
  });

  it('has no place without bars, and survives a bar without length', () => {
    expect(placeAt([], 100, {}, 50)).toBeNull();
    expect(placeAt([null, null], 100, {}, 50)).toBeNull();
    expect(placeAt([50], 60, { 0: 50 }, 55)).toEqual({ bar: 0, part: 1 });
  });
});

describe('bookmarkBar', () => {
  const plain = [1000, 3000, 5000, 7000];
  it.each([
    [749, -1],
    [750, 0],
    [1000, 0],
    [2500, 0],
    [2749, 0],
    [2750, 1],
    [2999, 1],
    [3000, 1],
    [8999, 3],
    [9000, -1],
  ])('%i ms is bar %i', (ms, want) => expect(bookmarkBar(plain, 9000, {}, ms)).toBe(want));
  // Bar 1 has no second pass in the recording and ends at the hole.
  it.each([
    [4999, 1],
    [5000, -1],
    [6700, -1],
    [6750, 3],
    [7000, 3],
  ])('with a hole: %i ms is bar %i', (ms, want) =>
    expect(bookmarkBar([1000, 3000, null, 7000], 9000, { 1: 5000 }, ms)).toBe(want)
  );
  // A long bar 0: the eighth of its length reaches over 4500 ms.
  it.each([
    [4499, 0],
    [4500, 2],
  ])('a long bar: %i ms is bar %i', (ms, want) => expect(bookmarkBar([1000, null, 5000], 7000, {}, ms)).toBe(want));
  it('has none without bars', () => {
    expect(bookmarkBar([], 10, {}, 5)).toBe(-1);
    expect(bookmarkBar([null, null], 10, {}, 5)).toBe(-1);
  });
});

describe('timeText', () => {
  it('names the later passes of a drawn bar', () => {
    const drawn = Array<number>(23).fill(4);
    expect([0, 1, 2, 3, 10, 11, 12, 20, 21, 22].map((pass) => timeText(drawn, pass))).toEqual(
      ['', ...['2nd', '3rd', '4th', '11th', '12th', '13th', '21st', '22nd', '23rd'].map((o) => ` (${o} time)`)],
    );
    expect(timeText([0, 1, 0], 1)).toBe('');
  });
});

describe('passOf', () => {
  it.each([
    [1, 0, 1],
    [1, 6000, 3],
    [1, 5000, 1],
    [2, 9000, 2],
    [3, 0, 5],
    [7, 0, -1],
  ])('drawn bar %i at %i ms is %i', (bar, ms, want) => expect(passOf(bars, drawn, bar, ms)).toBe(want));
});

describe('missingPassOf', () => {
  // Drawn bars 0 and 1 are played twice; the second pass of bar 0 and both of bar 1 have no time.
  const times = [1000, null, 3000, null, null, 9000];
  const bars = [0, 1, 2, 0, 1, 3];
  it.each([
    [1, 0, 1],
    [1, 2000, 1],
    [1, 2999, 1],
    [1, 5000, 4],
    [1, 20000, 4],
    [0, 0, 3],
    [2, 2000, -1],
    [7, 0, -1],
  ])('drawn bar %i at %i ms is %i', (bar, ms, want) => expect(missingPassOf(times, bars, bar, ms)).toBe(want));
  it('takes the only neighbour at the ends of the tab', () => {
    expect(missingPassOf([null, 2000, null], [0, 1, 0], 0, 1900)).toBe(0);
    expect(missingPassOf([null, 2000, null], [0, 1, 0], 0, 2100)).toBe(0);
    expect(missingPassOf([null, 2000, 8000, null], [0, 1, 2, 0], 0, 7000)).toBe(3);
  });
});

describe('pointPassOf', () => {
  // Drawn bar 0 is played at 1000 and once more between 7000 and 9000, without a time.
  const times = [1000, 3000, 7000, null, 9000];
  const bars = [0, 1, 2, 0, 3];
  it.each([
    [900, 0],
    [2000, 0],
    [4000, 0],
    [4001, 3],
    [6500, 3],
    [8000, 3],
    [20000, 3],
  ])('at %i ms is %i', (ms, want) => expect(pointPassOf(times, bars, 0, ms)).toBe(want));
  // |: A B :| C, one time through not in the recording: B at 3000 is next to the gap.
  it.each([
    ['second', [1000, 3000, null, null, 5000], 1, 1],
    ['first', [null, null, 1000, 3000, 5000], 0, 2],
  ])('is the pass with a time near its start, also beside the gap (%s missing)', (_, starts, bar, want) => {
    for (const off of [-900, -30, 0, 30, 500, 900]) {
      expect(pointPassOf(starts, [0, 1, 0, 1, 2], bar, starts[want]! + off), `${off} ms`).toBe(want);
    }
  });
  it('is the pass with a time in a repeat of one bar, and the other one well away from it', () => {
    const starts = [1000, 3000, null, 5000, 7000];
    for (const off of [-30, 30, 500]) expect(pointPassOf(starts, [0, 1, 1, 2, 3], 1, 3000 + off)).toBe(1);
    expect(pointPassOf(starts, [0, 1, 1, 2, 3], 1, 4900)).toBe(2);
  });
  it('has the timed pass on a tie, the only kind there is, or none', () => {
    expect(pointPassOf([1000, null, 5000], [0, 0, 1], 0, 1000)).toBe(0);
    expect(pointPassOf([1000, 3000], [0, 0], 0, 2900)).toBe(1);
    expect(pointPassOf([1000, null], [0, 1], 1, 0)).toBe(1);
    expect(pointPassOf([1000], [0], 5, 0)).toBe(-1);
  });
});

describe('nearestBar', () => {
  it.each([
    [0, 0],
    [2000, 0],
    [2001, 1],
    [8100, 5],
    [99999, 5],
  ])('%i ms is bar %i', (ms, want) => expect(nearestBar(bars, ms)).toBe(want));
  it('has none', () => expect(nearestBar([null], 5)).toBe(-1));
});
