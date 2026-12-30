<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { frontendLog } from '$lib/ipc';
  import { ui } from '$lib/app-state.svelte';
  import {
    pl, targetSection, selectSection, editSectionBpm, commitSectionBpm, cancelSectionBpm, startAdd, removeChange, moveChange, seekClick,
  } from '$lib/player-state.svelte';
  import TablatureBox from './TablatureBox.svelte';
  import LoopsSection from './LoopsSection.svelte';
  import PlaybackSection from './PlaybackSection.svelte';
  import WaveformView from './WaveformView.svelte';
  import BookmarkMarks from './BookmarkMarks.svelte';
  import SectionsSection from './SectionsSection.svelte';
  import PlayerHeader from './PlayerHeader.svelte';
  import { tab } from '$lib/tab-state.svelte';

  const loops = $derived(pl.snap?.loops ?? []);
  const hidden = $derived(ui.playerHidden);

  // A focused element of a part that gets hidden loses the focus first: a typed value is committed as on any blur.
  $effect.pre(() => {
    const gone = hidden === 'all' ? '[data-hides]' : hidden === 'panels' ? '[data-hides="panels"]' : null;
    if (!gone) return;
    untrack(() => {
      const focused = document.activeElement;
      if (focused instanceof HTMLElement && focused.closest(gone)) focused.blur();
    });
  });

  // Logs the pane's overflow, width and whether Loops sits beside Sections once its size has settled.
  let pane = $state<HTMLElement | null>(null);
  // Set while mounted; the layout is also logged when the hide state or the box's controls change.
  let relayout = $state.raw<(() => void) | null>(null);
  $effect(() => {
    // The box's controls change without a change of size.
    void [hidden, tab.files.length, tab.file];
    relayout?.();
  });
  onMount(() => {
    if (!pane || typeof ResizeObserver === 'undefined') return;
    const el = pane;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const report = () => {
      const top = (name: string) => el.querySelector(`[role="group"][aria-label="${name}"]`)?.getBoundingClientRect().top;
      const wd = (name: string) => el.querySelector(`[role="group"][aria-label="${name}"]`)?.getBoundingClientRect().width ?? 0;
      // Button centres in window pixels (the GUI tests take their click points from them).
      const at = (id: string): string => {
        const b = el.querySelector(`[data-testid="${id}"]`)?.getBoundingClientRect();
        if (!b || b.width === 0) return 'none';
        const k = window.devicePixelRatio || 1;
        return `${Math.round((b.left + b.width / 2) * k)},${Math.round((b.top + b.height / 2) * k)}`;
      };
      const beside = wd('Sections') > 0 && top('Sections') === top('Loops');
      void frontendLog(`player layout overflow=${el.scrollHeight - el.clientHeight} width=${el.clientWidth} loops_beside=${beside ? 1 : 0} sections_w=${Math.round(wd('Sections'))} loops_w=${Math.round(wd('Loops'))} hscroll=${el.scrollWidth - el.clientWidth} playback_w=${Math.round(wd('Playback'))} tascam=${at('loop-tascam')} tascam_folder=${at('loop-tascam-folder')} box_h=${Math.round(el.querySelector('[data-testid="tab-box"]')?.getBoundingClientRect().height ?? 0)} tab_select=${at('tab-select')} tab_add=${at('tab-add')} tab_lane=${at('tab-lane')} tab_sync=${at('tab-sync')} zoom_out=${at('zoom-out')} zoom_in=${at('zoom-in')} hide_panels=${at('hide-panels')} hide_all=${at('hide-all')} browse=${at('browse')}`);
    };
    const later = () => {
      clearTimeout(timer);
      timer = setTimeout(report, 300);
    };
    const ro = new ResizeObserver(later);
    relayout = later;
    ro.observe(el);
    const controls = el.querySelector('[data-testid="player-controls"]');
    if (controls) ro.observe(controls);
    const box = el.querySelector('[data-testid="tab-box"]');
    if (box) ro.observe(box);
    return () => {
      relayout = null;
      clearTimeout(timer);
      ro.disconnect();
    };
  });
</script>

<section bind:this={pane} aria-label="Player" class="flex min-h-0 min-w-0 flex-1 flex-col gap-2 overflow-y-auto p-4">
  <PlayerHeader />
  <TablatureBox />
  <!-- Hidden parts stay mounted: Loops owns the overwrite question and the export's status. -->
  <div class="contents" hidden={hidden === 'all'} data-hides="all">
    <WaveformView
      testid="player-waveform"
      label={`Waveform, ${loops.length} ${loops.length === 1 ? 'loop' : 'loops'}`}
      peaks={pl.snap?.peaks ?? []}
      durationMs={pl.snap?.duration_ms ?? 0}
      positionMs={pl.transport.position_ms}
      {loops}
      currentLoop={pl.snap?.current_loop ?? null}
      segments={pl.snap?.tempo.segments ?? []}
      freeMove
      selected={targetSection()}
      onselect={selectSection}
      onmove={moveChange}
      onlabel={editSectionBpm}
      onseek={seekClick}
      onremove={(i) => { if (i > 0) void removeChange(); }}
      onadd={startAdd}
      bpmEdit={pl.bpmEdit}
      oncommitbpm={(b) => void commitSectionBpm(b)}
      oncancelbpm={cancelSectionBpm}
      oninvalidbpm={(m) => (pl.sectionError = m)}
    >
      {#snippet overlay(width)}
        <BookmarkMarks bookmarks={pl.snap?.bookmarks ?? []} durationMs={pl.snap?.duration_ms ?? 0} {width} />
      {/snippet}
    </WaveformView>
  </div>
  <div class="@container flex shrink-0 flex-col gap-2" data-testid="player-controls" hidden={hidden === 'all'} data-hides="all">
    <!-- Below each other; side by side (equal heights) once both fit with their two rows unwrapped. -->
    <div class="flex flex-col gap-2 @min-[1760px]:flex-row" hidden={hidden !== 'none'} data-hides="panels">
      <SectionsSection />
      <LoopsSection />
    </div>
    <PlaybackSection />
  </div>
</section>
