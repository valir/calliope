<!-- The rows of the tab below the top row: measures the room, lays the lane out and shows whole rows only. -->
<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { ui } from '$lib/app-state.svelte';
  import { frontendLog } from '$lib/ipc';
  import { layoutTab } from '$lib/tab-sheet';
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
    const zoom = tab.zoom;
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
        tab.sheet = { file, layout, zoom, width: w, ms: Math.round(performance.now() - start) };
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
      drawnRows = `${top} ${shown}`;
      logged = line;
      showAdded();
    });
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
    moveTab(steps);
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
    <!-- Filled by the effect above; a cursor of a later feature goes into the same container. -->
    <div bind:this={rows} class="relative" data-testid="tab-rows"></div>
  </div>
</div>
