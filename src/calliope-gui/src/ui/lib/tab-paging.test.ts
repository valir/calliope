import { describe, expect, it } from 'vitest';
import { lastTop, moveTop, pageDown, pageUp, rowsThatFit, stepZoom } from './tab-paging';

const rows = [100, 120, 100, 150, 100];

describe('stepZoom', () => {
  it.each([
    [100, 1, 110],
    [100, -1, 90],
    [190, 1, 200],
    [200, 1, 200],
    [60, -1, 50],
    [50, -1, 50],
  ] as const)('%i by %i is %i', (zoom, dir, want) => expect(stepZoom(zoom, dir)).toBe(want));
});

describe('rowsThatFit', () => {
  it.each([
    [0, 320, 3],
    [0, 319, 2],
    [0, 321, 3],
    [0, 100, 1],
    [0, 99, 0],
    [0, 0, 0],
    [3, 1000, 2],
    [4, 100, 1],
    [5, 1000, 0],
  ])('from row %i in %i px: %i', (top, space, want) => expect(rowsThatFit(rows, top, space)).toBe(want));
  it('has no rows in an empty tab', () => expect(rowsThatFit([], 0, 500)).toBe(0));
});

describe('lastTop', () => {
  it.each([
    [570, 0],
    [569, 1],
    [350, 2],
    [349, 3],
    [250, 3],
    [249, 4],
    [100, 4],
    [99, 4],
    [0, 4],
  ])('in %i px: %i', (space, want) => expect(lastTop(rows, space)).toBe(want));
  it('is 0 for an empty tab', () => expect(lastTop([], 500)).toBe(0));
});

describe('moving', () => {
  it('moves by rows and stops at both ends', () => {
    expect(moveTop(rows, 0, 1, 250)).toBe(1);
    expect(moveTop(rows, 2, 1, 250)).toBe(3);
    expect(moveTop(rows, 3, 1, 250)).toBe(3);
    expect(moveTop(rows, 1, -1, 250)).toBe(0);
    expect(moveTop(rows, 0, -1, 250)).toBe(0);
    expect(moveTop([], 0, 1, 250)).toBe(0);
  });
  it('pages without skipping or repeating a row', () => {
    expect(pageDown(rows, 0, 250)).toBe(2);
    expect(pageDown(rows, 2, 250)).toBe(3);
    expect(pageDown(rows, 3, 250)).toBe(3);
    expect(pageUp(rows, 3, 250)).toBe(1);
    expect(pageUp(rows, 1, 250)).toBe(0);
    expect(pageUp(rows, 0, 250)).toBe(0);
  });
  it('still moves when a row is higher than the space', () => {
    expect(pageDown(rows, 0, 50)).toBe(1);
    expect(pageUp(rows, 4, 50)).toBe(3);
    expect(pageDown([], 0, 50)).toBe(0);
    expect(pageUp([], 0, 50)).toBe(0);
  });
});
