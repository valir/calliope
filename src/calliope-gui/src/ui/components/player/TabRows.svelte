<!-- The rows of the tab below the top row: measures the room, lays the lane out and shows whole rows only. -->
<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { ui } from '$lib/app-state.svelte';
  import { frontendLog } from '$lib/ipc';
  import { pl } from '$lib/player-state.svelte';
  import { layoutTab } from '$lib/tab-sheet';
  import {
    clickBar, drawnBars, follow, going, heardMs, hintSync, lookAround, running, setPointAtBar, syncRed, syncView, tabSync,
  } from '$lib/tab-sync.svelte';
  import { TabMarks } from '$lib/tab-marks';
  import { bookmarkBar, passOf, placeAt, timeText } from '$lib/tab-follow';
  import { canMoveTab, failTab, moveTab, noRoom, showAdded, shownLane, tab, tabRows } from '$lib/tab-state.svelte';

  const RESIZE_DELAY_MS = 100;
  /** The least height in which a line of text can be read. */
  const TEXT_HEIGHT = 28;
  /** Wheel distance of one row. */
  const WHEEL_STEP = 100;
  /** `wheelDeltaY` of one notch. */
  const WHEEL_TICK = 120;

  const WAY_OUT = { none: 'Hide the panels (H) or zoom out.', panels: 'Hide all (H) or zoom out.', all: 'Zoom out.' };

  let area: HTMLDivElement;
  let rows: HTMLDivElement;
  let width = $state(0);
  let logged = '';
  let wheel = 0;

  const marks = new TabMarks();
  /** The layout's row that is the first of `rows`; `tabRows()` is ahead until the rows are drawn again. */
  let drawnTop = 0;
  /** The row of the cursor when it was last placed; -1 = put it on top again. */
  let lastRow = -1;
  let lastBar = -1;
  let lastRed: unknown = null;
  let lastLayout = '';
  let lastWant = '';

  /** Puts the row of a bar (counted from 0) at the top. */
  export function showBar(bar: number): void {
    tab.topBar = bar;
  }

  onMount(() => {
    if (typeof ResizeObserver === 'undefined') return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const observer = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (!rect) return;
      tab.space = Math.floor(rect.height);
      const next = Math.floor(rect.width);
      clearTimeout(timer);
      // The first layout is made at once; a new width one only after the last change.
      if (width === 0) width = next;
      else if (next !== width) timer = setTimeout(() => (width = next), RESIZE_DELAY_MS);
    });
    observer.observe(area);
    return () => {
      clearTimeout(timer);
      observer.disconnect();
      tab.space = -1;
      tab.sheet = null;
    };
  });

  $effect(() => {
    const file = tab.file;
    const lane = shownLane();
    const zoom = ui.tabZoom;
    const dark = ui.theme === 'dark';
    const w = width;
    untrack(() => {
      if (!file || lane === null || w <= 0) {
        tab.sheet = null;
        return;
      }
      // A file that is here has only failed to be laid out or drawn: this is a new try.
      tab.error = '';
      const start = performance.now();
      try {
        const layout = layoutTab(file, lane, w, zoom, dark);
        tab.sheet = { file, lane, layout, zoom, width: w, ms: Math.round(performance.now() - start) };
      } catch (error) {
        failTab(file.name, error);
      }
    });
  });

  let drawn: unknown = null;
  let drawnRows = '';
  $effect(() => {
    const sheet = tab.sheet;
    const space = tab.space;
    void tab.topBar;
    void tab.added;
    untrack(() => {
      if (!sheet || space < 0) {
        rows.replaceChildren();
        drawn = null;
        logged = '';
        return;
      }
      const { heights, top, shown } = tabRows();
      try {
        if (drawn !== sheet || drawnRows !== `${top} ${shown}`) {
          rows.replaceChildren(
            ...Array.from({ length: shown }, (_, i) => {
              const row = document.createElement('div');
              row.className = 'tab-row';
              row.append(sheet.layout.draw(top + i));
              row.addEventListener('click', (e) => onRowClick(row, top + i, e));
              row.addEventListener('mousemove', (e) => onRowPointer(row, top + i, e));
              return row;
            }),
          );
        }
      } catch (error) {
        failTab(sheet.file.name, error);
        return;
      }
      const bars = shown === 0 ? 'none' : `${sheet.layout.rows[top].firstBar + 1}-${sheet.layout.rows[top + shown - 1].lastBar + 1}`;
      const line = `tab view rows=${heights.length} top=${top} shown=${shown} bars=${bars} zoom=${sheet.zoom} width=${sheet.width}`;
      // A new layout is logged also when its numbers are the same (another lane).
      if (drawn !== sheet || line !== logged) void frontendLog(`${line} layout_ms=${sheet.ms}`);
      drawn = sheet;
      drawnTop = top;
      drawnRows = `${top} ${shown}`;
      logged = line;
      showAdded();
      update(true);
    });
  });

  // --- the synced tab: cursor, red notes, points ---

  /** The drawn bar under the pointer. */
  function barUnder(row: HTMLElement, index: number, e: MouseEvent): number | null {
    return tab.sheet?.layout.barAt(index, e.clientX - row.getBoundingClientRect().left) ?? null;
  }

  function onRowClick(row: HTMLElement, index: number, e: MouseEvent): void {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    if (!syncView()) return hintSync();
    const bar = barUnder(row, index, e);
    if (bar === null) return;
    void (e.shiftKey ? setPointAtBar(bar) : clickBar(bar));
  }

  /** The bookmarks that have a bar in the synced tab: the drawn bar, and which of its passes. */
  function bookmarked(): { n: number; ms: number; bar: number; time: string }[] {
    const view = syncView();
    if (!view || pl.trackId !== tab.trackId) return [];
    const drawn = drawnBars();
    return (pl.snap?.bookmarks ?? []).flatMap(({ n, ms }) => {
      const pass = ms === null ? -1 : bookmarkBar(view.bars, view.end, view.holes, ms);
      return pass < 0 ? [] : [{ n, ms: ms!, bar: drawn[pass], time: timeText(drawn, pass) }];
    });
  }

  function onRowPointer(row: HTMLElement, index: number, e: MouseEvent): void {
    const view = syncView();
    const bar = view ? barUnder(row, index, e) : null;
    let title = '';
    if (view && bar !== null) {
      const drawn = drawnBars();
      const pass = passOf(view.bars, drawn, bar, heardMs() ?? pl.transport.position_ms);
      const doubt = view.doubtful[pass];
      const gone = drawn.some((b, i) => b === bar && view.bars[i] === null);
      title =
        pass < 0 ? 'This bar is not in the recording. Shift + click: it starts here.'
        : `${doubt ? 'May be out of time. ' : syncRed()?.[pass].size ? 'Not heard in the recording. ' : ''}${gone ? 'One of its repeats is not in the recording. ' : ''}Click: play from here. Shift + click: this bar starts here.`;
      for (const mark of bookmarked()) if (mark.bar === bar) title += ` Bookmark ${mark.n}${mark.time}.`;
    }
    if (row.title !== title) row.title = title;
  }

  /** The red of a row: of each bar the pass being played, else the one a click would go to, and every pass
   * without a time. */
  function paintRows(playing: number, ms: number): void {
    const sheet = tab.sheet!;
    const red = syncRed();
    const view = syncView();
    const drawn = drawnBars();
    [...rows.children].forEach((element, i) => {
      const { firstBar, lastBar } = sheet.layout.rows[drawnTop + i];
      const keys = new Set<string>();
      for (let bar = firstBar; view && red && bar <= lastBar; bar++) {
        const pass = drawn[playing] === bar ? playing : passOf(view.bars, drawn, bar, ms);
        drawn.forEach((b, i) => {
          if (b !== bar || (i !== pass && view.bars[i] !== null)) return;
          for (const key of red[i] ?? []) keys.add(key);
        });
      }
      const svg = sheet.layout.paint(drawnTop + i, keys);
      if (element.lastElementChild !== svg) element.lastElementChild!.replaceWith(svg);
    });
  }

  /**
   * Puts cursor, red, points and bookmarks where they belong. Called for every frame while the music moves; only the
   * cursor's transform is written then, unless it enters another bar. `changed`: the rows or the sync are new.
   */
  function update(changed = false): void {
    const sheet = tab.sheet;
    if (!sheet || sheet.file !== tab.file) return;
    const view = syncView();
    const events = sheet.file.events;
    try {
      if (!view || !events) {
        marks.clear(rows);
        if (lastRed) paintRows(-1, 0);
        lastRow = lastBar = -1;
        lastRed = null;
        return;
      }
      const ms = heardMs();
      const place = ms === null ? null : placeAt(view.bars, view.end, view.holes, ms);
      const playing = place?.bar ?? -1;
      const entered = playing !== lastBar;
      lastBar = playing;

      const red = syncRed();
      if (changed || entered || red !== lastRed || !running()) paintRows(playing, ms ?? pl.transport.position_ms);
      lastRed = red;

      if (changed) {
        marks.points(rows, sheet.layout, drawnTop, Object.keys(view.points).map((p) => events.bars[Number(p)]?.[2]));
        marks.bookmarks(rows, sheet.layout, drawnTop, bookmarked(), sheet.zoom, sheet.width);
      }

      // Zoom, size, hiding and another lane give a new layout; Play, `F` and a click ask by themselves.
      const layout = `${sheet.lane} ${sheet.width} ${sheet.zoom} ${tab.space}`;
      const want = `${tabSync.following} ${tabSync.retop}`;
      if (layout !== lastLayout || want !== lastWant) lastRow = -1;
      lastLayout = layout;
      lastWant = want;

      if (!place) {
        marks.cursor(null);
        return;
      }
      const bar = events.bars[place.bar][2];
      const row = sheet.layout.rowOfBar(bar);
      if (entered) void frontendLog(`tab cursor bar=${place.bar} row=${row}`);
      if (row !== lastRow && row >= 0) {
        lastRow = row;
        if (tabSync.following) tab.topBar = sheet.layout.rows[row].firstBar;
      }
      marks.cursor(rows.children[row - drawnTop] ?? null, sheet.layout, row, bar, place.part, changed || entered);
    } catch (error) {
      failTab(sheet.file.name, error);
    }
  }

  // As text: a snapshot with the same bookmarks redraws nothing.
  const bookmarkKey = $derived(pl.snap?.bookmarks.map((b) => `${b.n}:${b.ms}`).join() ?? '');
  // A new sync, or one that is gone, the points and the bookmarks.
  $effect(() => {
    void [syncView(), syncRed(), bookmarkKey];
    untrack(() => update(true));
  });
  // Every transport: a jump while paused, and the start of the music.
  $effect(() => {
    void [pl.transport, pl.status, tabSync.following, tabSync.retop];
    untrack(() => update());
  });

  const playing = $derived(going());
  let went = untrack(() => playing);
  $effect(() => {
    const now = playing;
    untrack(() => {
      if (now && !went) follow('play');
      went = now;
    });
  });

  // One loop, only while the cursor moves.
  const moving = $derived(running() && pl.status === 'active' && syncView() !== null && tab.sheet !== null);
  $effect(() => {
    if (!moving) return;
    let frame = requestAnimationFrame(function step() {
      update();
      frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  });

  function onWheel(e: WheelEvent): void {
    // With nothing to move through the wheel scrolls the pane as everywhere.
    if (!canMoveTab() || e.ctrlKey) return;
    e.preventDefault();
    // WebKitGTK gives a notch a `deltaY` that grows with the window's height (86 px at 800); `wheelDeltaY`
    // is 120 for a notch in every size.
    const ticks = (e as WheelEvent & { wheelDeltaY?: number }).wheelDeltaY;
    const delta = ticks
      ? (-ticks / WHEEL_TICK) * WHEEL_STEP
      : e.deltaMode === WheelEvent.DOM_DELTA_LINE
        ? e.deltaY * WHEEL_STEP
        : e.deltaY;
    if (Math.sign(delta) !== Math.sign(wheel)) wheel = 0;
    wheel += delta;
    const steps = Math.trunc(wheel / WHEEL_STEP);
    if (steps === 0) return;
    wheel -= steps * WHEEL_STEP;
    lookAround('wheel', () => moveTab(steps));
  }
</script>

<!-- With panels hidden it keeps room for a row of the tab below the top row, also when that one wraps. -->
<div bind:this={area} class="relative mt-1 flex-1 {ui.playerHidden === 'none' ? 'min-h-0' : 'min-h-[10.75rem]'}" onwheel={onWheel} data-testid="tab-area">
  <!-- Reaches into the gap above, for what sticks out of the first row. -->
  <div class="absolute inset-x-0 -top-1 bottom-0 overflow-hidden pt-1">
    {#if tab.space >= TEXT_HEIGHT && (tab.error || noRoom())}
      <p class="px-3 py-1 text-base {tab.error ? 'text-destructive' : 'text-muted-foreground'}" role={tab.error ? 'alert' : 'status'} data-testid="tab-message">
        {tab.error || `No room for a row of the tab. ${WAY_OUT[ui.playerHidden]}`}
      </p>
    {/if}
    <!-- Filled by the effects above. -->
    <div bind:this={rows} class="relative" data-testid="tab-rows"></div>
  </div>
</div>
