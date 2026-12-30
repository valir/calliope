import { describe, expect, it } from 'vitest';
import { missingPassOf, nearestBar, passOf, placeAt } from './tab-follow';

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
