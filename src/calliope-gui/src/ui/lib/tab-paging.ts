/** Paging of a tab made of whole rows with different heights. `top` is the index of the first row shown. */

export const MIN_ZOOM = 50;
export const MAX_ZOOM = 200;
export const ZOOM_STEP = 10;

/** The next zoom in percent, one step down (-1) or up (+1), within the limits. */
export function stepZoom(zoom: number, dir: -1 | 1): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom + dir * ZOOM_STEP));
}

/** How many whole rows fit in `space`, counted from row `top`. 0 when not even that one fits. */
export function rowsThatFit(heights: number[], top: number, space: number): number {
  let used = 0;
  let rows = 0;
  while (top + rows < heights.length && used + heights[top + rows] <= space) {
    used += heights[top + rows];
    rows++;
  }
  return rows;
}

/** The largest `top` worth showing: from there on all rows to the end fit. The last row when even that does not fit. */
export function lastTop(heights: number[], space: number): number {
  let sum = 0;
  let top = Math.max(0, heights.length - 1);
  for (let i = heights.length - 1; i >= 0; i--) {
    sum += heights[i];
    if (sum > space) {
      break;
    }
    top = i;
  }
  return top;
}

/** `top` moved by `rows`, kept between the first row and `lastTop`. */
export function moveTop(heights: number[], top: number, rows: number, space: number): number {
  return Math.min(lastTop(heights, space), Math.max(0, top + rows));
}

/** One page down: the first row that is not shown becomes the top one. Always moves at least one row. */
export function pageDown(heights: number[], top: number, space: number): number {
  return moveTop(heights, top, Math.max(1, rowsThatFit(heights, top, space)), space);
}

/** One page up: as many rows as fit above the present top row. Always moves at least one row. */
export function pageUp(heights: number[], top: number, space: number): number {
  let sum = 0;
  let shown = 0;
  while (shown < top && sum + heights[top - shown - 1] <= space) {
    sum += heights[top - shown - 1];
    shown++;
  }
  return moveTop(heights, top, -Math.max(1, shown), space);
}
