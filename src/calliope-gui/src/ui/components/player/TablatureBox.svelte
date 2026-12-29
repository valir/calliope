<!-- The tab's room in the Player: the top row and, below it, whole rows of the tab. -->
<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { ui } from '$lib/app-state.svelte';
  import { lib, selectedTrack } from '$lib/library-state.svelte';
  import { flushTab, retryFailedTab, syncTab } from '$lib/tab-state.svelte';
  import TabRows from './TabRows.svelte';
  import TabTopRow from './TabTopRow.svelte';

  $effect(() => {
    const track = selectedTrack();
    // The library is still loading.
    if (lib.selectedId && !track) return;
    void [track?.id, track?.revision, track?.tablatures.join('/')];
    untrack(() => syncTab(track));
  });

  onDestroy(() => {
    void flushTab();
    retryFailedTab();
  });
</script>

<!-- With panels hidden it keeps at least its top row and 11 rem for a row of the tab. -->
<div class="@container flex flex-1 flex-col rounded-lg border border-border {ui.playerHidden === 'none' ? '' : 'min-h-[calc(13.75rem+2px)]'}" data-testid="tab-box">
  <TabTopRow />
  <TabRows />
</div>
