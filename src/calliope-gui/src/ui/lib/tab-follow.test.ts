import { describe, expect, it } from 'vitest';
import { nearestBar, passOf, placeAt } from './tab-follow';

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
