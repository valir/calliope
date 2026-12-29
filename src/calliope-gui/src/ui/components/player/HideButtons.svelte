<script lang="ts">
  import { Button } from '$lib/components/ui/button/index.js';
  import { hidePlayerParts, ui } from '$lib/app-state.svelte';
  import { noRoom } from '$lib/tab-state.svelte';
  import PanelOpenIcon from '@lucide/svelte/icons/panel-bottom-open';
  import PanelCloseIcon from '@lucide/svelte/icons/panel-bottom-close';
  import MaximizeIcon from '@lucide/svelte/icons/maximize-2';
  import MinimizeIcon from '@lucide/svelte/icons/minimize-2';

  const hidden = $derived(ui.playerHidden);
  const allLabel = $derived(hidden === 'all' ? 'Show all' : 'Hide all');
  // Below 50 rem of the tab box (the nearest container) the buttons are icons with the same name.
  const btn = 'h-[2.75rem] text-base @max-[50rem]:w-11 @max-[50rem]:px-0';
  const icon = 'hidden size-5 @max-[50rem]:block';
  // Points at the way out when not even one row of the tab fits.
  const amber = $derived(hidden === 'none' && noRoom());
  const amberClass = 'border-amber-500 bg-amber-500 text-black hover:bg-amber-400 hover:text-black dark:border-amber-500 dark:bg-amber-500 dark:hover:bg-amber-400';
</script>

{#if hidden !== 'all'}
  {@const label = hidden === 'panels' ? 'Show panels' : 'Hide panels'}
  <Button variant="outline" class="{btn} {amber ? amberClass : ''}" aria-label={label} title={label} data-testid="hide-panels" data-amber={amber}
    onclick={() => hidePlayerParts(hidden === 'panels' ? 'none' : 'panels', 'button')}>
    {#if hidden === 'panels'}<PanelOpenIcon class={icon} />{:else}<PanelCloseIcon class={icon} />{/if}
    <span class="@max-[50rem]:sr-only">{label}</span>
  </Button>
{/if}
<Button variant="outline" class={btn} aria-label={allLabel} title={allLabel} data-testid="hide-all"
  onclick={() => hidePlayerParts(hidden === 'all' ? 'none' : 'all', 'button')}>
  {#if hidden === 'all'}<MinimizeIcon class={icon} />{:else}<MaximizeIcon class={icon} />{/if}
  <span class="@max-[50rem]:sr-only">{allLabel}</span>
</Button>
