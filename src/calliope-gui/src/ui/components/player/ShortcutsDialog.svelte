<!-- The `?` list, made from the table the key handler uses. -->
<script lang="ts">
  import * as Dialog from '$lib/components/ui/dialog/index.js';
  import { keyName, playerKey, PLAYER_KEYS, BOOKMARK_KEYS } from '$lib/player-keys';

  let { open = $bindable(false) }: { open: boolean } = $props();

  // `?` closes it again; Escape is the dialog's own.
  function onkeydown(e: KeyboardEvent): void {
    if (e.repeat || playerKey(e, 'page') !== 'help') return;
    e.preventDefault();
    open = false;
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Content class="max-h-[calc(100%_-_2rem)] overflow-y-auto sm:max-w-2xl" aria-describedby={undefined} {onkeydown}>
    <Dialog.Header>
      <Dialog.Title>Keyboard shortcuts</Dialog.Title>
    </Dialog.Header>
    <dl class="grid grid-cols-2 gap-x-6 gap-y-1 text-sm">
      {#each PLAYER_KEYS as k (k.key)}
        <div class="flex items-baseline gap-2">
          <dt class="w-24 shrink-0"><kbd class="rounded border border-border px-1.5 font-mono">{keyName(k.key)}</kbd></dt>
          <dd>{k.text}</dd>
        </div>
      {/each}
    </dl>
    <dl class="grid gap-y-1 text-sm" data-testid="bookmark-keys">
      {#each BOOKMARK_KEYS as b (b.keys)}
        <div class="flex items-baseline gap-2">
          <dt class="w-44 shrink-0"><kbd class="rounded border border-border px-1.5 font-mono">{b.keys}</kbd></dt>
          <dd>{b.text}</dd>
        </div>
      {/each}
    </dl>
  </Dialog.Content>
</Dialog.Root>
