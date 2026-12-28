<script lang="ts">
  import { onMount } from 'svelte';
  import { frontendLog } from '$lib/ipc';
  import { selectedTrack } from '$lib/library-state.svelte';
  import {
    pl, selectSource, targetSection, selectSection, editSectionBpm, commitSectionBpm, cancelSectionBpm, startAdd, removeChange, moveChange, seekClick,
  } from '$lib/player-state.svelte';
  import { loopExportLine } from '$lib/loop-export.svelte';
  import LoopsSection from './LoopsSection.svelte';
  import PlaybackSection from './PlaybackSection.svelte';
  import WaveformView from './WaveformView.svelte';
  import SectionsSection from './SectionsSection.svelte';
  import SourceSelect from './SourceSelect.svelte';

  const track = $derived(selectedTrack());
  const loops = $derived(pl.snap?.loops ?? []);
  const sources = $derived(pl.snap?.sources ?? []);
  // Messages that take the placeholder text's place; "inactive" (e.g. "Select a track") keeps it.
  const exportLine = $derived(loopExportLine());
  const other = $derived(pl.status === 'loading' || pl.status === 'error' || !!pl.audioError || !!pl.stateError || !!pl.snap?.note);
  const busy = $derived(other || exportLine !== null);
  const message = $derived(busy || (pl.status === 'inactive' && !!pl.message));
  // With the export line beside another message, each takes one line.
  const oneLine = $derived(exportLine !== null && (other || (pl.status === 'inactive' && !!pl.message)));
  const cut = $derived(oneLine ? 'truncate' : '');

  // Logs the pane's overflow, width and whether Loops sits beside Sections once its size has settled.
  let pane = $state<HTMLElement | null>(null);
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
        if (!b) return 'none';
        const k = window.devicePixelRatio || 1;
        return `${Math.round((b.left + b.width / 2) * k)},${Math.round((b.top + b.height / 2) * k)}`;
      };
      const beside = top('Sections') !== undefined && top('Sections') === top('Loops');
      void frontendLog(`player layout overflow=${el.scrollHeight - el.clientHeight} width=${el.clientWidth} loops_beside=${beside ? 1 : 0} sections_w=${Math.round(wd('Sections'))} loops_w=${Math.round(wd('Loops'))} hscroll=${el.scrollWidth - el.clientWidth} playback_w=${Math.round(wd('Playback'))} tascam=${at('loop-tascam')} tascam_folder=${at('loop-tascam-folder')}`);
    };
    const ro = new ResizeObserver(() => {
      clearTimeout(timer);
      timer = setTimeout(report, 300);
    });
    ro.observe(el);
    const controls = el.querySelector('[data-testid="player-controls"]');
    if (controls) ro.observe(controls);
    return () => {
      clearTimeout(timer);
      ro.disconnect();
    };
  });
</script>

<section bind:this={pane} aria-label="Player" class="flex min-h-0 min-w-0 flex-1 flex-col gap-2 overflow-y-auto p-4">
  <div class="flex flex-wrap items-center gap-x-3 gap-y-1" data-testid="player-source-row">
    <span class="text-lg">Play:</span>
    <SourceSelect {sources} value={pl.snap?.source ?? ''} disabled={pl.status !== 'active' || sources.length === 0} onchange={(k) => void selectSource(k)} />
    <span class="min-w-0 truncate text-lg font-semibold" data-testid="player-title">{track?.title ?? ''}</span>
  </div>
  <!-- The pane's messages take the place of the placeholder text so the layout does not shift. -->
  <div class="flex flex-1 flex-col justify-center overflow-hidden rounded-lg {message ? 'min-h-fit' : 'min-h-9'} border border-dashed border-border px-2 py-1" data-testid="placeholder">
    {#if pl.status === 'loading'}
      <p class="text-base leading-tight {cut}" role="status">Loading... {Math.round(pl.progress * 100)}%</p>
    {:else if pl.status === 'error'}
      <p class="text-base leading-tight text-destructive {cut}" role="alert" title={oneLine ? pl.message : undefined}>{pl.message}</p>
    {:else if pl.status === 'inactive' && pl.message}
      <p class="text-base leading-tight {cut}" role="status" title={oneLine ? pl.message : undefined}>{pl.message}</p>
    {/if}
    {#if pl.audioError}
      <p class="text-base leading-tight text-destructive {cut}" role="alert" title={oneLine ? pl.audioError : undefined}>{pl.audioError}</p>
    {/if}
    {#if pl.stateError}
      <p class="truncate text-base text-destructive" role="alert" title={pl.stateError} data-testid="player-state-error">{pl.stateError}</p>
    {/if}
    {#if pl.snap?.note}
      <p class="truncate text-base" role="status" title={pl.snap.note} data-testid="player-note">{pl.snap.note}</p>
    {/if}
    {#if exportLine}
      <p class="text-base leading-tight [overflow-wrap:anywhere] {oneLine ? 'line-clamp-1' : 'line-clamp-2'} {exportLine.error ? 'text-destructive' : ''}"
        role={exportLine.error ? 'alert' : 'status'} title={exportLine.text} data-testid="loop-export-line">{exportLine.text}</p>
    {/if}
    {#if !busy}
      <p class="truncate text-lg">The tablature will be shown here (gui-tablatures).</p>
    {/if}
  </div>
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
  />
  <div class="@container flex shrink-0 flex-col gap-2" data-testid="player-controls">
    <!-- Below each other; side by side (equal heights) once both fit with their two rows unwrapped. -->
    <div class="flex flex-col gap-2 @min-[1760px]:flex-row">
      <SectionsSection />
      <LoopsSection />
    </div>
    <PlaybackSection />
  </div>
</section>
