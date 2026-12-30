<!-- "Sync tab" in the tablature box's top row: start, progress and cancel, "Follow", and the panel of a synced tab. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import * as AlertDialog from '$lib/components/ui/alert-dialog/index.js';
  import { Button } from '$lib/components/ui/button/index.js';
  import * as Popover from '$lib/components/ui/popover/index.js';
  import { Switch } from '$lib/components/ui/switch/index.js';
  import { tab } from '$lib/tab-state.svelte';
  import {
    cancelSync, dismissSyncMessage, follow, keyText, loadSync, setPoint, shownKey, startSync, stopFollowing,
    syncBlocked, syncedText, syncNote, syncReady, syncView, tabSync, WEAK_TEXT,
  } from '$lib/tab-sync.svelte';
  import AudioLinesIcon from '@lucide/svelte/icons/audio-lines';
  import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';
  import LocateIcon from '@lucide/svelte/icons/locate-fixed';
  import XIcon from '@lucide/svelte/icons/x';

  $effect(() => {
    // Also after a file was updated under the same name, and when the view comes back.
    if (tab.file) untrack(() => void loadSync());
  });

  const key = $derived(shownKey());
  const view = $derived(syncView());
  const running = $derived(tabSync.job !== null && tabSync.job.key === key);
  const blocked = $derived(syncBlocked());
  const percent = $derived(Math.round((tabSync.job?.progress ?? 0) * 100));
  const kind = $derived(running ? 'cancel' : view && !tabSync.following ? 'follow' : view ? 'synced' : 'sync');
  const points = $derived(view ? Object.entries(view.points).map(([bar, ms]) => ({ bar: Number(bar), ms })).sort((a, b) => a.bar - b.bar) : []);

  let open = $state(false);
  /** The tab for which "Sync again" asks about the points. */
  let asking = $state<string | null>(null);
  let cancelButton = $state<HTMLElement | null>(null);
  /** The panel was opened with the mouse: closing it leaves no focus on the button, so that Space plays again. */
  let byMouse = false;

  function panelClosed(e: Event): void {
    if (byMouse) {
      e.preventDefault();
      const focused = document.activeElement;
      if (focused instanceof HTMLElement && focused.dataset.testid === 'tab-sync') focused.blur();
    }
    byMouse = false;
  }

  // Neither the panel nor the question goes over to another tab.
  $effect(() => {
    void [key, kind, blocked];
    untrack(() => {
      if (kind !== 'synced' || blocked) open = false;
    });
  });
  const askOpen = $derived(asking !== null && asking === key && !blocked && !running && points.length > 0);
  $effect(() => {
    if (asking !== null && asking !== key) asking = null;
  });

  /** "bar 96 (2nd time)": the drawn bar, and which of its passes. */
  function barName(played: number): string {
    const bars = tab.file!.events!.bars;
    const drawn = bars[played][2];
    const time = bars.slice(0, played + 1).filter((b) => b[2] === drawn).length;
    const ordinal = `${time}${time % 100 >= 11 && time % 100 <= 13 ? 'th' : (['th', 'st', 'nd', 'rd'][time % 10] ?? 'th')}`;
    return `bar ${drawn + 1}${time > 1 ? ` (${ordinal} time)` : ''}`;
  }

  const clock = (ms: number): string =>
    `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}.${String(ms % 1000).padStart(3, '0')}`;

  function again(): void {
    open = false;
    if (points.length > 0) asking = key;
    else void startSync();
  }

  function answer(keep: boolean): void {
    asking = null;
    void startSync(keep);
  }

  const label = $derived({ cancel: `Cancel ${percent} %`, follow: 'Follow', synced: 'Sync', sync: 'Sync tab' }[kind]);
  const title = $derived(
    kind === 'cancel' ? 'Cancel'
    : kind === 'follow' ? 'Follow the music'
    : (blocked ?? (kind === 'synced' ? 'Synced with the recording' : (syncNote() ?? 'Sync tab'))),
  );
  const disabled = $derived((kind === 'synced' || kind === 'sync') && (blocked !== null || !syncReady()));
  // A fixed width, so that the progress moves nothing; below 50 rem of the box an icon button.
  const base = 'h-[2.75rem] w-[8rem] gap-1 px-2 text-base tabular-nums @max-[50rem]:w-[2.75rem] @max-[50rem]:px-0';
  const amber = 'border-amber-500 dark:border-amber-500';
  const icon = 'hidden size-5 @max-[50rem]:block';
</script>

{#snippet face()}
  {#if kind === 'cancel'}
    <span class="@max-[50rem]:hidden">{label}</span>
    <span class="hidden text-sm @max-[50rem]:inline" aria-hidden="true">{percent} %</span>
  {:else}
    {#if kind === 'follow'}<LocateIcon class={icon} />{:else}<AudioLinesIcon class={icon} />{/if}
    <span class="@max-[50rem]:sr-only">{label}</span>
    {#if kind === 'synced'}<ChevronDownIcon class="size-4 @max-[50rem]:hidden" />{/if}
  {/if}
{/snippet}

<!-- A disabled button gets no pointer events: the title is also on the wrapper. -->
<span class="flex shrink-0" {title}>
  {#if kind === 'synced'}
    <Popover.Root bind:open onOpenChange={(v) => { if (v) dismissSyncMessage(); }}>
      <Popover.Trigger>
        {#snippet child({ props })}
          <Button {...props} variant="outline" class={base} aria-label={label} {title} {disabled} data-testid="tab-sync" data-state-sync={kind}
            onclickcapture={(e: MouseEvent) => (byMouse = e.detail > 0)}>
            {@render face()}
          </Button>
        {/snippet}
      </Popover.Trigger>
      <Popover.Content align="start" collisionPadding={8} class="max-h-(--bits-popover-content-available-height) w-[26rem] max-w-[calc(100vw-1rem)] overflow-y-auto p-3" role="dialog" aria-label="Sync" onCloseAutoFocus={panelClosed}>
        {#if view}
          <div class="flex flex-col gap-2 text-base" data-testid="sync-panel">
            <p>{syncedText(view)}</p>
            {#if keyText(view)}<p>{keyText(view)}</p>{/if}
            {#if view.weak}<p>{WEAK_TEXT}</p>{/if}
            {#if points.length > 0}
              <div>
                <p>Set by hand:</p>
                <ul class="flex flex-col gap-1">
                  {#each points as p (p.bar)}
                    <li class="flex items-center justify-between gap-2">
                      <span class="tabular-nums">{barName(p.bar)} &nbsp;{clock(p.ms)}</span>
                      <Button variant="outline" class="size-11 shrink-0" aria-label="Remove the point at {barName(p.bar)}" title="Remove this point"
                        onclick={() => void setPoint(p.bar, null)}><XIcon class="size-4" /></Button>
                    </li>
                  {/each}
                </ul>
              </div>
            {/if}
            <p class="text-muted-foreground">D: the bar at the cursor starts here. Shift + click: that bar. U: undo.</p>
            <p class="text-muted-foreground">For an exact point, pause and turn the mouse wheel over the time, with Shift for 0.01 s.</p>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <label class="flex items-center gap-2">
                <Switch checked={tabSync.following} aria-label="Follow the music" onCheckedChange={(v) => (v ? follow('panel') : stopFollowing('panel'))} />
                Follow the music
              </label>
              <Button variant="outline" class="h-11 px-4 text-base" onclick={again}>Sync again</Button>
            </div>
          </div>
        {/if}
      </Popover.Content>
    </Popover.Root>
  {:else}
    <Button variant="outline" class="{base} {kind === 'sync' ? amber : ''}" aria-label={label} {title} {disabled} data-testid="tab-sync" data-state-sync={kind}
      onclick={() => { if (kind === 'cancel') cancelSync(); else if (kind === 'follow') follow('button'); else void startSync(); }}>
      {@render face()}
    </Button>
  {/if}
</span>

<AlertDialog.Root open={askOpen} onOpenChange={(v) => { if (!v) asking = null; }}>
  <AlertDialog.Content onOpenAutoFocus={(e) => { e.preventDefault(); cancelButton?.focus(); }}>
    <AlertDialog.Header>
      <AlertDialog.Title>Sync again</AlertDialog.Title>
      <AlertDialog.Description>
        {points.length === 1 ? '1 point was set by hand.' : `${points.length} points were set by hand.`}
      </AlertDialog.Description>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel bind:ref={cancelButton}>Cancel</AlertDialog.Cancel>
      <AlertDialog.Action variant="outline" onclick={() => answer(false)}>{points.length === 1 ? 'Remove it' : 'Remove them'}</AlertDialog.Action>
      <AlertDialog.Action onclick={() => answer(true)}>{points.length === 1 ? 'Keep the point' : `Keep the ${points.length} points`}</AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
