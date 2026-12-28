<script lang="ts">
  import { onMount, tick } from 'svelte';
  import TrackBrowser from '../components/library/TrackBrowser.svelte';
  import PlayerPane from '../components/player/PlayerPane.svelte';
  import { load, lib, selectedTrack } from '$lib/library-state.svelte';
  import { attachPlayer, syncSelection, togglePlay, loop, jumpSection, speedStep, pl } from '$lib/player-state.svelte';
  import { frontendLog } from '$lib/ipc';
  import { attachExport, ex } from '$lib/export-state.svelte';

  let searchRef = $state<HTMLInputElement | null>(null);
  let collapsed = $state(false);

  onMount(() => {
    // An unfinished Library edit keeps its data; otherwise rescan.
    if (lib.mode !== 'edit') void load();
    // After a webview reload the backend may still hold a session.
    if (!lib.selectedId) void attachPlayer();
    // The same for an export, whose progress the Loops group shows.
    if (!ex.snap && !ex.preparing) void attachExport();
  });

  // The player follows the selected track (shared with the Library).
  $effect(() => {
    void pl.reopen; // the backend closed the session: open the track again
    const track = selectedTrack();
    if (lib.selectedId && !track) return;
    syncSelection(track);
  });

  async function setCollapsed(value: boolean): Promise<void> {
    if (collapsed === value) return;
    collapsed = value;
    void frontendLog(`player tree collapsed=${value}`);
    await tick();
    if (value) document.getElementById('view-heading')?.focus();
    else searchRef?.focus();
  }

  // Elements that keep these keys for themselves (the focus rules of the plan, 2.8).
  const OWN_KEYS =
    'input, textarea, select, button, a[href], [role="checkbox"], [role="slider"], [role="tree"], [role="treeitem"], [role="tab"], [role="combobox"], [role="listbox"], [role="option"], [contenteditable="true"]';

  const KEYS = ['b', 'e', 'l', 'L', 'Home', 'End', '[', ']'];

  function plainKey(e: KeyboardEvent): void {
    const t = e.target;
    if (t instanceof Element) {
      const own = t.closest(OWN_KEYS);
      // The waveform keeps the arrows, but Space, b, e and l/L keep their Player meaning.
      const passes =
        own?.hasAttribute('data-player-keys') && (e.code === 'Space' || KEYS.includes(e.key));
      if (own && !passes) return;
    }
    // Auto-repeat of a held key must not toggle or mark again.
    if (e.repeat && (e.code === 'Space' || KEYS.includes(e.key))) {
      if (e.code === 'Space' || e.key === 'Home' || e.key === 'End') e.preventDefault();
      return;
    }
    const snap = pl.snap;
    const cur = snap && snap.current_loop !== null ? snap.loops[snap.current_loop] : null;
    if (e.code === 'Space' && !e.shiftKey) {
      e.preventDefault();
      void togglePlay();
    } else if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      void jumpSection(e.key === 'Home' ? 'start' : 'end');
    } else if (e.shiftKey) {
      if (e.key !== 'L') return;
      e.preventDefault();
      if (cur && cur.end !== null) void loop({ kind: 'flags', repeat: !cur.repeat, count_in: cur.count_in });
    } else if (e.key === 'b' || e.key === 'e') {
      e.preventDefault();
      void loop({ kind: 'mark', edge: e.key === 'b' ? 'start' : 'end' });
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      void loop({ kind: 'select', delta: e.key === 'ArrowLeft' ? -1 : 1 });
    } else if (e.key === 'l') {
      e.preventDefault();
      if (cur && cur.end !== null) void loop({ kind: 'flags', repeat: !cur.repeat, count_in: cur.count_in });
    } else if (e.key === '[' || e.key === ']') {
      e.preventDefault();
      void speedStep(e.key === '[' ? -1 : 1, 'key');
    }
  }

  function onKeydown(e: KeyboardEvent): void {
    if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && e.code === 'KeyL') {
      e.preventDefault();
      void setCollapsed(!collapsed);
      return;
    }
    if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && e.code === 'KeyF' && !collapsed) {
      e.preventDefault();
      searchRef?.focus();
      searchRef?.select();
      return;
    }
    if (!e.ctrlKey && !e.altKey && !e.metaKey && !e.defaultPrevented) plainKey(e);
  }
</script>

<svelte:window onkeydown={onKeydown} />

<section class="flex h-full min-h-0" aria-labelledby="view-heading">
  <TrackBrowser heading="Player" bind:searchRef {collapsed} onexpand={() => void setCollapsed(false)} />
  <PlayerPane />
</section>
