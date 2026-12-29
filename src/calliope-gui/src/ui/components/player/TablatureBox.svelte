<!-- The tab's room in the Player: the top row and, below it, whole rows of the tab. -->
<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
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

<div class="@container flex flex-1 flex-col rounded-lg border border-border" data-testid="tab-box">
  <TabTopRow />
  <TabRows />
</div>
