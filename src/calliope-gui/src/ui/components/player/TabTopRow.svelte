<!-- Top row of the tablature box: file, Add, lane, zoom, sync and the buttons that hide the Player's panels. -->
<script lang="ts">
  import { Button } from '$lib/components/ui/button/index.js';
  import * as Select from '$lib/components/ui/select/index.js';
  import { ui } from '$lib/app-state.svelte';
  import { lib } from '$lib/library-state.svelte';
  import { blurClosedDropdown } from '$lib/player-keys';
  import { MAX_ZOOM, MIN_ZOOM } from '$lib/tab-paging';
  import { addTab, chooseLane, chooseTab, shownLane, shownName, tab, zoomTab } from '$lib/tab-state.svelte';
  import PlusIcon from '@lucide/svelte/icons/plus';
  import HideButtons from './HideButtons.svelte';
  import SyncButton from './SyncButton.svelte';

  const editing = $derived(lib.mode === 'edit' && lib.selectedId === tab.trackId);
  const addTitle = $derived(editing ? 'Finish editing the track in the Library first' : null);
  const addDisabled = $derived(editing || tab.adding || !tab.ready);
  const name = $derived(shownName() ?? '');
  const lanes = $derived(tab.file && tab.file.name === name ? tab.file.lanes : []);
  const lane = $derived(shownLane());
  const laneName = $derived(lanes.find((l) => l.index === lane)?.name ?? '');

  const trigger = 'h-[2.75rem]! w-auto min-w-28 gap-1 @max-[50rem]:min-w-24';
  // As wide as the name, and most of the room that is left when that is too little. The basis stays 0: with the
  // name's own width a long one would wrap the row.
  const fileTrigger = `${trigger} max-w-max flex-[3_1_0%]`;
  const laneTrigger = `${trigger} max-w-64 flex-1`;
  const square = 'h-[2.75rem] w-11 px-0 text-lg';
</script>

<!-- Add gives up its text first (below 56 rem of the box, Sync below 50 rem): with both texts and two hide
     buttons the row would wrap below 55 rem. -->
{#snippet add(label: string, testid: string, compact: boolean)}
  <!-- A disabled button gets no pointer events: the title is also on the wrapper. -->
  <span class="flex shrink-0" title={addTitle ?? label}>
    <Button variant="outline" class="h-[2.75rem] gap-1 text-base {compact ? '@max-[56rem]:w-11 @max-[56rem]:px-0' : ''}"
      aria-label={label} title={addTitle ?? label} disabled={addDisabled} data-testid={testid} onclick={() => void addTab()}>
      {#if compact}
        <PlusIcon class="size-5" />
        <span class="@max-[56rem]:sr-only">{label}</span>
      {:else}
        {label}
      {/if}
    </Button>
  </span>
{/snippet}

<div class="flex min-h-[2.75rem] shrink-0 flex-wrap items-center gap-1.5" data-testid="tab-top-row">
  {#if tab.trackId && tab.files.length === 0}
    <p class="min-w-0 truncate pl-3 text-base text-muted-foreground" title="No tablature for this track.">No tablature for this track.</p>
    {@render add('Browse...', 'browse', false)}
  {:else if tab.trackId}
    <Select.Root type="single" onOpenChange={blurClosedDropdown} value={name} items={tab.files.map((f) => ({ value: f, label: f }))} onValueChange={(v) => { if (v) chooseTab(v); }}>
      <Select.Trigger aria-label="Tablature file" title={name} class={fileTrigger} data-testid="tab-select">
        <span class="min-w-0 truncate">{name}</span>
      </Select.Trigger>
      <Select.Content>
        {#each tab.files as f (f)}
          <Select.Item value={f} label={f} />
        {/each}
      </Select.Content>
    </Select.Root>
    {@render add('Add tablature', 'tab-add', true)}
    {#if lanes.length > 1}
      <Select.Root type="single" onOpenChange={blurClosedDropdown} value={String(lane)} items={lanes.map((l) => ({ value: String(l.index), label: l.name }))} onValueChange={(v) => { if (v) chooseLane(Number(v)); }}>
        <Select.Trigger aria-label="Lane" title={laneName} class={laneTrigger} data-testid="tab-lane">
          <span class="min-w-0 truncate">{laneName}</span>
        </Select.Trigger>
        <Select.Content>
          {#each lanes as l (l.index)}
            <Select.Item value={String(l.index)} label={l.name} />
          {/each}
        </Select.Content>
      </Select.Root>
    {/if}
    <div class="hidden h-0 basis-full @max-[26rem]:block"></div>
    <div class="flex shrink-0 items-center">
      <Button variant="outline" class={square} aria-label="Zoom out" title="Zoom out" data-testid="zoom-out"
        disabled={!tab.ready || ui.tabZoom <= MIN_ZOOM} onclick={() => zoomTab(-1)}>-</Button>
      <span class="w-[3.4rem] text-center text-base tabular-nums" data-testid="tab-zoom">{ui.tabZoom} %</span>
      <Button variant="outline" class={square} aria-label="Zoom in" title="Zoom in" data-testid="zoom-in"
        disabled={!tab.ready || ui.tabZoom >= MAX_ZOOM} onclick={() => zoomTab(1)}>+</Button>
    </div>
    <SyncButton />
  {/if}
  <div class="ml-auto flex shrink-0 items-center gap-1.5">
    <HideButtons />
  </div>
</div>
