// What lies under the rows of a synced tab (gui-tablature-sync plan 2.9): the cursor, the notes to play, the tint of its bar, the
// marks of the points set by hand and the numbers of the bookmarks. Each row gets one layer, before its picture, so that nothing is drawn
// over alphaTab's logo. Plain DOM: the cursor moves in every frame, without a Svelte update.
import type { TabBox, TabLayout } from './tab-sheet';
import { markSlots } from './waveform-geometry';

/** Half of the cursor's width and of a point's mark, in px (app.css). */
const CURSOR_HALF = 1.5;
const POINT_HALF = 6;
/** How far the light of a note reaches out of its fret numbers, in px. */
const NOTE_PAD = 3;
/** At 100 %: a bookmark's box, the room of a bar's number right of its bar line, and of alphaTab's logo in row 0. */
const BOOKMARK_SIZE = 16;
const BAR_NUMBER_WIDTH = 14;
const LOGO_WIDTH = 64;
const BOOKMARK_GAP = 2;

function element(className: string): HTMLDivElement {
  const div = document.createElement('div');
  div.className = className;
  return div;
}

function layerOf(row: Element): Element {
  const first = row.firstElementChild!;
  if (first.classList.contains('tab-under')) return first;
  const layer = element('tab-under');
  layer.setAttribute('aria-hidden', 'true');
  row.prepend(layer);
  return layer;
}

export class TabMarks {
  private line = element('tab-cursor');
  private tint = element('tab-tint');
  private lit: readonly TabBox[] = [];
  private lights: HTMLDivElement[] = [];

  /** Takes everything away. */
  clear(rows: Element): void {
    for (const layer of rows.querySelectorAll('.tab-under')) layer.remove();
    for (const row of rows.querySelectorAll('.tab-row')) row.removeAttribute('title');
  }

  /** A triangle under the bar line of each of the drawn `bars`, in the rows shown from row `top` on. */
  points(rows: Element, layout: TabLayout, top: number, bars: number[]): void {
    for (const mark of rows.querySelectorAll('.tab-point')) mark.remove();
    [...rows.children].forEach((row, i) => {
      const layer = layerOf(row);
      const staff = layout.staff(top + i);
      for (const bar of new Set(bars)) {
        const box = bar === undefined ? null : layout.barBox(bar);
        if (!staff || box?.row !== top + i) continue;
        const mark = element('tab-point');
        mark.dataset.bar = String(bar);
        mark.style.transform = `translate(${box.x - POINT_HALF}px, ${staff.y + staff.height}px)`;
        layer.append(mark);
      }
    });
  }

  /** The number of each bookmark above its drawn `bar`, right of the bar's number; `zoom` in percent. */
  bookmarks(
    rows: Element,
    layout: TabLayout,
    top: number,
    items: readonly { n: number; bar: number; ms: number }[],
    zoom: number,
    width: number,
  ): void {
    for (const mark of rows.querySelectorAll('.tab-bookmark')) mark.remove();
    const scale = zoom / 100;
    const size = Math.min(28, Math.max(12, Math.round(BOOKMARK_SIZE * scale)));
    const slot = size + BOOKMARK_GAP;
    // Equal places in the order of the keys, 1 to 9, then 0, as on the waveform.
    const inOrder = [...items].sort((a, b) => a.ms - b.ms || (a.n || 10) - (b.n || 10));
    [...rows.children].forEach((row, i) => {
      const staff = layout.staff(top + i);
      const here = inOrder.flatMap((item) => {
        const box = layout.barBox(item.bar);
        return box?.row === top + i ? [{ ...item, x: box.x + BAR_NUMBER_WIDTH * scale }] : [];
      });
      if (!staff || here.length === 0) return;
      const end = top + i === 0 ? width - LOGO_WIDTH * scale : width;
      const lefts = markSlots(here.map((item) => item.x + slot / 2), slot, end + BOOKMARK_GAP);
      const layer = layerOf(row);
      here.forEach(({ n, bar }, j) => {
        const mark = element('tab-bookmark');
        mark.textContent = String(n);
        mark.dataset.bar = String(bar);
        mark.style.transform = `translate(${lefts[j]}px, ${Math.max(0, staff.y - size - 1)}px)`;
        mark.style.width = mark.style.height = mark.style.lineHeight = `${size}px`;
        mark.style.fontSize = `${Math.round(size * 0.8)}px`;
        layer.append(mark);
      });
    });
  }

  /**
   * The cursor at `part` of a drawn bar in `row`; null = no cursor, also for a row that is not shown. The tint
   * and the heights are written only with `entered` or in another row.
   */
  cursor(row: Element | null, layout?: TabLayout, index = 0, bar = 0, part = 0, entered = false): void {
    const x = row ? layout!.xAt(bar, part) : null;
    const staff = row ? layout!.staff(index) : null;
    const box = row ? layout!.barBox(bar) : null;
    if (!row || x === null || !staff || !box) {
      this.line.remove();
      this.tint.remove();
      this.light(null, []);
      return;
    }
    const layer = layerOf(row);
    if (entered || this.line.parentElement !== layer) {
      this.tint.style.transform = `translate(${box.x}px, ${staff.y}px)`;
      this.tint.style.width = `${box.width}px`;
      this.tint.style.height = this.line.style.height = `${staff.height}px`;
      layer.append(this.tint, this.line);
    }
    this.line.style.transform = `translate(${x - CURSOR_HALF}px, ${staff.y}px)`;
    this.light(layer, layout!.notesAt(bar, part));
  }

  /** Lights the beats in `boxes`; the DOM is written only when they are others, or in another layer. */
  private light(layer: Element | null, boxes: readonly TabBox[]): void {
    if (boxes === this.lit && (this.lights.length === 0 || this.lights[0].parentElement === layer)) return;
    for (const light of this.lights) light.remove();
    this.lit = boxes;
    this.lights = boxes.map((box) => {
      const light = element('tab-note');
      light.style.transform = `translate(${box.x - NOTE_PAD}px, ${box.y - NOTE_PAD}px)`;
      light.style.width = `${box.width + 2 * NOTE_PAD}px`;
      light.style.height = `${box.height + 2 * NOTE_PAD}px`;
      return light;
    });
    layer?.append(...this.lights);
  }
}
