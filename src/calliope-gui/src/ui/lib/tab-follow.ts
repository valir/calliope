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

/** " (2nd time)" for a later pass of a drawn bar, "" for its first; `drawn` holds the drawn bar of every pass. */
export function timeText(drawn: number[], pass: number): string {
  const time = drawn.slice(0, pass + 1).filter((bar) => bar === drawn[pass]).length;
  if (time < 2) return '';
  return ` (${time}${time % 100 >= 11 && time % 100 <= 13 ? 'th' : (['th', 'st', 'nd', 'rd'][time % 10] ?? 'th')} time)`;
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

/** The pass without a time whose neighbours' times are nearest to `ms`, and how far off they are. */
function missing(bars: (number | null)[], drawn: number[], drawnBar: number, ms: number): { pass: number; dist: number } {
  const timed = (start: number | null) => start !== null;
  let pass = -1;
  let dist = Infinity;
  for (let i = 0; i < bars.length; i++) {
    if (drawn[i] !== drawnBar || bars[i] !== null) continue;
    const before = bars.slice(0, i).findLast(timed);
    const after = bars.slice(i + 1).find(timed);
    const off = Math.max(0, (before ?? after ?? ms) - ms, ms - (after ?? before ?? ms));
    if (off < dist) {
      pass = i;
      dist = off;
    }
  }
  return { pass, dist };
}

/**
 * The pass of a drawn bar without a time whose neighbours' times (the nearest start before and after it) are
 * nearest to `ms`, earlier one on a tie; -1 when the bar has no such pass.
 */
export const missingPassOf = (bars: (number | null)[], drawn: number[], drawnBar: number, ms: number): number =>
  missing(bars, drawn, drawnBar, ms).pass;

/** The usual length of a bar: the median from one start to the next one, where both bars have a time. */
function usualLength(bars: (number | null)[]): number {
  const lengths = bars
    .flatMap((start, i) => (start !== null && bars[i + 1] != null ? [bars[i + 1]! - start] : []))
    .sort((a, b) => a - b);
  return lengths[Math.floor(lengths.length / 2)] ?? 0;
}

/**
 * The pass of a drawn bar that a point at `ms` is for: the one without a time when `ms` is nearer to the gap it
 * belongs in than to the start of every pass with a time; -1 when the bar is not drawn from any. The gap reaches
 * over the bar before it, which may be the pass with a time: within half a bar of its start it is always that one.
 */
export function pointPassOf(bars: (number | null)[], drawn: number[], drawnBar: number, ms: number): number {
  const timed = passOf(bars, drawn, drawnBar, ms);
  if (timed < 0) return missingPassOf(bars, drawn, drawnBar, ms);
  const off = Math.abs(bars[timed]! - ms);
  const gap = missing(bars, drawn, drawnBar, ms);
  return off > usualLength(bars) / 2 && gap.dist < off ? gap.pass : timed;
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

/** The bar a bookmark at `ms` belongs to: the next bar within an eighth of its start, else the bar playing at `ms`; -1 for none. */
export function bookmarkBar(bars: (number | null)[], end: number, holes: Record<number, number>, ms: number): number {
  const next = bars.findIndex((start) => start !== null && start > ms);
  const place = placeAt(bars, end, holes, ms);
  const length = place ? (holes[place.bar] ?? (next >= 0 ? bars[next]! : end)) - bars[place.bar]! : usualLength(bars);
  if (next >= 0 && bars[next]! - ms <= length / 8) return next;
  if (!place) return -1;
  return holes[place.bar] !== undefined && ms >= holes[place.bar] ? -1 : place.bar;
}
