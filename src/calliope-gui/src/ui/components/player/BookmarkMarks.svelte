<script lang="ts">
  // The bookmarks' triangles on the Player's waveform (gui-player-bookmarks plan 2.6).
  import * as Popover from '$lib/components/ui/popover/index.js';
  import { Button } from '$lib/components/ui/button/index.js';
  import { ui } from '$lib/app-state.svelte';
  import { deleteBookmark, jumpBookmark, setBookmark } from '$lib/bookmarks.svelte';
  import { frontendLog, type PlayerSnapshot } from '$lib/ipc';
  import { formatPosition } from '$lib/time-format';
  import { markSlots, xOf } from '$lib/waveform-geometry';

  interface Props {
    bookmarks: PlayerSnapshot['bookmarks'];
    durationMs: number;
    /** The canvas's width; its 1 px borders come on top. */
    width: number;
  }
  let { bookmarks, durationMs, width }: Props = $props();

  const SIZE = 24;
  const DRAG_PX = 4;

  /** The pointer on a triangle; `moved` once it is a drag. */
  let press = $state<{ n: number; x0: number; ms0: number; ms: number; moved: boolean } | null>(null);
  /** Where one was dropped, until Rust answers: it does not show at its old place in between. */
  let dropped = $state.raw<{ n: number; ms: number } | null>(null);
  /** Kept after the drag ends, to swallow the click that follows. */
  let dragged = false;
  let menu = $state<number | null>(null);
  let buttons = $state<Record<number, HTMLElement | null>>({});

  const tipOf = (ms: number): number => 1 + xOf(ms, durationMs, width);
  const drag = $derived(press?.moved ? press : null);

  const marks = $derived.by(() => {
    if (width <= 0 || durationMs <= 0) return [];
    const drawn = bookmarks.flatMap((b) => (b.ms === null ? [] : [{ n: b.n, ms: b.n === dropped?.n ? dropped.ms : b.ms }]));
    // In the order of the keys, which decides between equal places: 1 to 9, then 0.
    const rest = drawn.filter((b) => b.n !== drag?.n).sort((a, b) => (a.n || 10) - (b.n || 10));
    const lefts = markSlots(rest.map((b) => tipOf(b.ms)), SIZE, width + 2);
    return drawn.map((b) => {
      const dragging = b.n === drag?.n;
      const tip = tipOf(dragging ? drag!.ms : b.ms);
      const left = dragging ? tip - SIZE / 2 : lefts[rest.findIndex((r) => r.n === b.n)];
      return { ...b, left, tip: tip - left, dragging };
    });
  });

  /** A leaning triangle gets straight sides under the top, so that the number stays inside it. */
  const shape = (tip: number): string => (Math.abs(tip - SIZE / 2) <= 4 ? `0,0 24,0 ${tip},24` : `0,0 24,0 24,14 ${tip},24 0,14`);

  $effect(() => {
    if (press && !marks.some((m) => m.n === press!.n)) press = null;
    if (menu !== null && !marks.some((m) => m.n === menu)) menu = null;
  });

  // Where the tops are, for the GUI tests (they click there); hiding panels moves them without changing them.
  let logged = false;
  const places = $derived(marks.map((m) => `${m.n}:${m.left}`).join());
  $effect(() => {
    void [places, width, ui.playerHidden];
    const timer = setTimeout(() => {
      const k = window.devicePixelRatio || 1;
      const rects = marks.flatMap((m) => {
        const r = buttons[m.n]?.getBoundingClientRect();
        return r ? [{ n: m.n, x: Math.round((r.left + r.width / 2) * k), y: Math.round((r.top + r.height / 2) * k) }] : [];
      });
      if (!rects.length && !logged) return;
      logged = rects.length > 0;
      void frontendLog(`player bookmarks marks=${rects.map((r) => `${r.n}:${r.x}`).join()} y=${rects[0]?.y ?? 0}`);
    }, 300);
    return () => clearTimeout(timer);
  });

  function onpointerdown(e: PointerEvent, n: number, ms: number): void {
    menu = null;
    if (e.button > 0) return;
    // The focus stays where it is.
    e.preventDefault();
    dragged = false;
    press = { n, x0: e.clientX, ms0: ms, ms, moved: false };
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
  }

  function onpointermove(e: PointerEvent): void {
    if (!press) return;
    const dx = e.clientX - press.x0;
    if (!press.moved && Math.abs(dx) < DRAG_PX) return;
    dragged = press.moved = true;
    press.ms = Math.min(Math.max(press.ms0 + (dx / Math.max(width - 1, 1)) * durationMs, 0), durationMs);
  }

  function onpointerup(): void {
    if (drag) void drop({ n: drag.n, ms: drag.ms });
    press = null;
  }

  async function drop(to: { n: number; ms: number }): Promise<void> {
    dropped = to;
    await setBookmark(to.n, to.ms, 'mouse');
    if (dropped === to) dropped = null;
  }

  function onwindowkeydown(e: KeyboardEvent): void {
    if (drag && e.key === 'Escape') {
      press = null;
      e.preventDefault();
    }
  }

  function remove(n: number): void {
    menu = null;
    void deleteBookmark(n, 'mouse');
  }
</script>

<svelte:window onkeydown={onwindowkeydown} />

<div class="pointer-events-none absolute top-0 left-0">
  {#each marks as m (m.n)}
    <button
      bind:this={buttons[m.n]}
      type="button"
      tabindex="-1"
      aria-label="Bookmark {m.n}"
      data-bookmark={m.n}
      class="pointer-events-auto absolute top-0 size-[24px] cursor-pointer touch-none {m.dragging ? 'z-10' : ''}"
      style:left="{m.left}px"
      onpointerdown={(e) => onpointerdown(e, m.n, m.ms)}
      {onpointermove}
      {onpointerup}
      onpointercancel={() => (press = null)}
      onclick={() => { if (!dragged) void jumpBookmark(m.n, 'mouse'); }}
      oncontextmenu={(e) => { e.preventDefault(); press = null; menu = m.n; }}
    >
      <svg class="pointer-events-none block size-[24px] overflow-visible" viewBox="0 0 24 24" aria-hidden="true">
        <polygon class="fill-(--bookmark) stroke-background" points={shape(m.tip)} />
        <text class="fill-(--bookmark-foreground) text-[13px] font-bold" x="12" y="11.5" text-anchor="middle">{m.n}</text>
      </svg>
    </button>
  {/each}
</div>

{#if drag}
  <div class="pointer-events-none absolute top-[26px] left-1 rounded bg-background/90 px-2 py-0.5 text-base" data-testid="bookmark-readout">
    Bookmark {drag.n}: {formatPosition(drag.ms)}
  </div>
{/if}

<Popover.Root open={menu !== null} onOpenChange={(v) => { if (!v) menu = null; }}>
  {#if menu !== null}
    <Popover.Content
      customAnchor={buttons[menu]}
      collisionPadding={8}
      class="w-auto p-1"
      role="dialog"
      aria-label="Bookmark {menu}"
      onCloseAutoFocus={(e) => e.preventDefault()}
      onInteractOutside={(e) => { if ((e.target as Element).closest('[data-bookmark]')) e.preventDefault(); }}
    >
      <Button variant="ghost" class="h-[2.75rem] px-4 text-lg" onclick={() => remove(menu!)}>Delete bookmark {menu}</Button>
    </Popover.Content>
  {/if}
</Popover.Root>
