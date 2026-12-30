/** Where the music is in a synced tab. `bars` holds the start of every bar in played order, in ms; null = not in the recording. */

export interface Place {
  /** Index into `bars`. */
  bar: number;
  /** 0 at the start of the bar, 1 at its end. */
  part: number;
}

/** The bar playing at `ms`: the last non-null start at or before it; null before the first start or at/after end. */
export function placeAt(bars: (number | null)[], end: number, holes: Record<number, number>, ms: number): Place | null {
  if (ms >= end) return null;
  let bar = -1;
  for (let i = 0; i < bars.length; i++) {
    const start = bars[i];
    if (start !== null && start <= ms) bar = i;
  }
  if (bar === -1) return null;
  const start = bars[bar] as number;
  let stop = holes[bar];
  if (stop === undefined) {
    stop = end;
    for (let i = bar + 1; i < bars.length; i++) {
      const next = bars[i];
      if (next !== null) {
        stop = next;
        break;
      }
    }
  }
  return { bar, part: stop <= start ? 1 : Math.min(1, (ms - start) / (stop - start)) };
}

/** The pass of a drawn bar: index of the entry with the start nearest to `ms`, earlier one on a tie; -1 when none. */
export function passOf(bars: (number | null)[], drawn: number[], drawnBar: number, ms: number): number {
  let best = -1;
  let bestDist = Infinity;
  for (let i = 0; i < bars.length; i++) {
    const start = bars[i];
    if (drawn[i] === drawnBar && start !== null && Math.abs(start - ms) < bestDist) {
      best = i;
      bestDist = Math.abs(start - ms);
    }
  }
  return best;
}

/**
 * The pass of a drawn bar without a time whose neighbours' times (the nearest start before and after it) are
 * nearest to `ms`, earlier one on a tie; -1 when the bar has no such pass.
 */
export function missingPassOf(bars: (number | null)[], drawn: number[], drawnBar: number, ms: number): number {
  const timed = (start: number | null) => start !== null;
  let best = -1;
  let bestDist = Infinity;
  for (let i = 0; i < bars.length; i++) {
    if (drawn[i] !== drawnBar || bars[i] !== null) continue;
    const before = bars.slice(0, i).findLast(timed);
    const after = bars.slice(i + 1).find(timed);
    const dist = Math.max(0, (before ?? after ?? ms) - ms, ms - (after ?? before ?? ms));
    if (dist < bestDist) {
      best = i;
      bestDist = dist;
    }
  }
  return best;
}

/** Index of the non-null bar whose start is nearest to `ms`, earlier one on a tie; -1 when none. */
export function nearestBar(bars: (number | null)[], ms: number): number {
  let best = -1;
  let bestDist = Infinity;
  for (let i = 0; i < bars.length; i++) {
    const start = bars[i];
    if (start !== null && Math.abs(start - ms) < bestDist) {
      best = i;
      bestDist = Math.abs(start - ms);
    }
  }
  return best;
}
