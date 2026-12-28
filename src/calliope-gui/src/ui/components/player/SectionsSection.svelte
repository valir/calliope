<script lang="ts">
  import BpmSection from './BpmSection.svelte';
  import SectionOffset from './SectionOffset.svelte';
  import { Button } from '$lib/components/ui/button/index.js';
  import { detectRunning, formatBpm, scaleBpm } from '$lib/bpm-format';
  import { sectionClicks, sectionCountIn, MAX_SECTION_NAME } from '$lib/section-meta';
  import {
    pl, removeChange, scaleSection, startAdd, targetSection, setSectionFlags, jumpSection,
    beginNameEdit, commitSectionName, cancelSectionName, stepSection,
  } from '$lib/player-state.svelte';

  const segs = $derived(pl.snap?.tempo.segments ?? []);
  const none = $derived(pl.status !== 'active' || segs.length === 0);
  // While the name box has the focus, everything shows the section captured on focus.
  const edit = $derived(pl.nameEdit ?? pl.offsetEdit);
  const target = $derived(none ? null : edit ? Math.min(edit.index, segs.length - 1) : targetSection());
  const bpm = $derived(target === null ? null : segs[target].bpm);
  const status = $derived(
    target === null || bpm === null ? 'No tempo' : `Section ${target + 1} of ${segs.length} · ${formatBpm(bpm)} BPM`,
  );
  const NEED_BPM = 'Type a BPM first';
  const noRemove = $derived(none || target === null || target === 0);
  const noDouble = $derived(none || bpm === null || scaleBpm(bpm, 2) === null);
  const noHalve = $derived(none || bpm === null || scaleBpm(bpm, 0.5) === null);
  const meta = $derived(target === null ? null : segs[target]);
  const clicks = $derived(meta ? sectionClicks(meta) : false);
  const countIn = $derived(meta ? sectionCountIn(meta) : false);
  const noCountIn = $derived(none);
  const pressed = 'bg-amber-500! text-black! hover:bg-amber-500/90!';
  const nameValue = $derived(pl.nameEdit ? pl.nameEdit.draft : (meta?.name ?? ''));
  const message = $derived(pl.sectionError || pl.sectionNote || (segs.length === 0 && pl.status === 'active' ? NEED_BPM : ''));
  const noPrev = $derived(none || target === null || target === 0);
  const noNext = $derived(none || target === null || target === segs.length - 1);
  let bpmInvalid = $state<string | null>(null);
</script>
<div class="flex w-full min-w-0 flex-col gap-1 rounded-lg border-2 border-border bg-card p-3 @min-[1760px]:w-auto @min-[1760px]:grow @min-[1760px]:basis-[920px]" role="group" aria-label="Sections">
  <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
    <span class="text-lg font-semibold">Sections</span>
    <BpmSection nested bind:invalid={bpmInvalid} />
    <input
      type="text"
      class="h-9 min-w-24 max-w-40 flex-1 basis-24 rounded-md border border-input bg-background px-2 text-base disabled:opacity-50"
      aria-label="Section name"
      placeholder="Name this section"
      maxlength={MAX_SECTION_NAME}
      disabled={none}
      title={none ? NEED_BPM : undefined}
      value={nameValue}
      onfocus={beginNameEdit}
      oninput={(e) => { if (pl.nameEdit) pl.nameEdit.draft = e.currentTarget.value; }}
      onblur={() => void commitSectionName()}
      onkeydown={(e) => {
        if (e.key === 'Enter') { e.preventDefault(); e.currentTarget.blur(); }
        else if (e.key === 'Escape') { e.preventDefault(); cancelSectionName(); e.currentTarget.blur(); }
      }}
    />
    <SectionOffset {target} />
  </div>
  <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
    <div class="flex min-w-0 max-w-full flex-wrap gap-x-1.5 gap-y-2">
      <Button
        variant="outline"
        class="h-[3.25rem] w-11 px-0 text-lg"
        aria-label="Add a tempo change at the playhead"
        disabled={none}
        title={none ? NEED_BPM : undefined}
        onclick={() => startAdd()}
      >+</Button>
      <Button
        variant="outline"
        class="h-[3.25rem] w-11 px-0 text-lg"
        aria-label="Remove the tempo change"
        disabled={noRemove}
        title={none ? NEED_BPM : noRemove ? 'The first section has no tempo change to remove' : undefined}
        onclick={() => void removeChange()}
      >−</Button>
      <Button
        variant="outline"
        class="h-[3.25rem] w-11 px-0 text-lg"
        aria-label="Double the section's BPM"
        disabled={noDouble}
        title={none ? NEED_BPM : noDouble ? 'Doubling would go over 300 BPM' : undefined}
        onclick={() => void scaleSection(2)}
      >×2</Button>
      <Button
        variant="outline"
        class="h-[3.25rem] w-11 px-0 text-lg"
        aria-label="Halve the section's BPM"
        disabled={noHalve}
        title={none ? NEED_BPM : noHalve ? 'Halving would go under 20 BPM' : undefined}
        onclick={() => void scaleSection(0.5)}
      >÷2</Button>
      <Button
        variant="outline"
        class="h-[3.25rem] w-11 px-0 text-base"
        aria-label="Go to the start of the previous section"
        disabled={noPrev}
        title={none ? NEED_BPM : noPrev ? 'This is the first section' : undefined}
        onclick={() => void stepSection(-1)}
      >Prev</Button>
      <Button
        variant="outline"
        class="h-[3.25rem] w-11 px-0 text-lg"
        aria-label="Jump to the start of the section"
        disabled={none}
        title={none ? NEED_BPM : undefined}
        onclick={() => void jumpSection('start')}
      >|◀</Button>
      <Button
        variant="outline"
        class="h-[3.25rem] w-11 px-0 text-lg"
        aria-label="Jump to the end of the section"
        disabled={none}
        title={none ? NEED_BPM : undefined}
        onclick={() => void jumpSection('end')}
      >▶|</Button>
      <Button
        variant="outline"
        class="h-[3.25rem] w-11 px-0 text-base"
        aria-label="Go to the start of the next section"
        disabled={noNext}
        title={none ? NEED_BPM : noNext ? 'This is the last section' : undefined}
        onclick={() => void stepSection(1)}
      >Next</Button>
    </div>
    <div class="flex flex-none items-center gap-2" role="group" aria-label="This section" title="This section">
      <Button
        variant="outline"
        class="h-[3.25rem] text-lg {clicks && !none ? pressed : ''}"
        aria-label="Metronome in this section"
        aria-pressed={clicks && !none}
        disabled={none}
        title={none ? NEED_BPM : undefined}
        onclick={() => void setSectionFlags(!clicks, countIn)}
      >Click</Button>
      <Button
        variant="outline"
        class="h-[3.25rem] text-lg {countIn && !noCountIn ? pressed : ''}"
        aria-label="Count-in into this section"
        aria-pressed={countIn && !noCountIn}
        disabled={noCountIn}
        title={none ? NEED_BPM : undefined}
        onclick={() => void setSectionFlags(clicks, !countIn)}
      >Count In</Button>
    </div>
    <span class="min-w-0 flex-1 basis-40 truncate text-base tabular-nums" title={status} data-testid="section-status">{status}</span>
  </div>
  {#if bpmInvalid}
    <span class="min-h-5 w-0 min-w-full truncate text-sm text-destructive" role="alert" title={bpmInvalid} data-testid="bpm-note">{bpmInvalid}</span>
  {:else}
    <span class="min-h-5 w-0 min-w-full truncate text-sm {pl.sectionError ? 'text-destructive' : 'text-muted-foreground'}" role={pl.sectionError ? 'alert' : undefined} title={message || undefined} data-testid="section-message">{pl.findingStart ? 'Finding the start...' : pl.detect ? detectRunning(pl.detect) : message}</span>
  {/if}
</div>
