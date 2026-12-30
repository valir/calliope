<script lang="ts">
  import { onMount, tick } from 'svelte';
  import TrackBrowser from '../components/library/TrackBrowser.svelte';
  import PlayerPane from '../components/player/PlayerPane.svelte';
  import { load, lib, selectedTrack } from '$lib/library-state.svelte';
  import {
    attachPlayer, syncSelection, togglePlay, stop, skip, loop, jumpSection, speedStep, speedReset, shownSpeed,
    setTraining, setSectionFlags, targetSection, pl,
  } from '$lib/player-state.svelte';
  import { deleteBookmark, jumpBookmark, setBookmark } from '$lib/bookmarks.svelte';
  import { blurAfterClick, bookmarkKey, ownerOf, playerKey, PLAYER_KEYS, type BookmarkKey, type PlayerAction } from '$lib/player-keys';
  import { hidePlayerParts, ui } from '$lib/app-state.svelte';
  import { pageTab, tab, zoomTab } from '$lib/tab-state.svelte';
  import { follow, lookAround, setPointHere, syncView, undoPoint } from '$lib/tab-sync.svelte';
  import { sectionClicks, sectionCountIn } from '$lib/section-meta';
  import { DEFAULT_TRAINING } from '$lib/speed-format';
  import ShortcutsDialog from '../components/player/ShortcutsDialog.svelte';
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

  let shortcuts = $state(false);

  /** Runs a key's action; each does nothing where its button is disabled. */
  function run(action: PlayerAction): void {
    const snap = pl.snap;
    const active = pl.status === 'active' && snap !== null;
    const cur = snap && snap.current_loop !== null ? snap.loops[snap.current_loop] : null;
    const complete = active && cur != null && cur.end !== null;
    switch (action) {
      case 'play': return void togglePlay();
      case 'stop': return void stop();
      case 'rew': return void skip(-5000);
      case 'ff': return void skip(5000);
      case 'slower': return void speedStep(-1, 'key');
      case 'faster': return void speedStep(1, 'key');
      case 'speed-reset':
        if (shownSpeed() !== 100) void speedReset();
        return;
      case 'loop-play':
        if (complete) void loop({ kind: pl.transport.loop_playing ? 'stop' : 'play' });
        return;
      case 'loop-on':
        if (cur && cur.end !== null) void loop({ kind: 'flags', repeat: !cur.repeat, count_in: cur.count_in });
        return;
      case 'count-in':
        if (complete) void loop({ kind: 'flags', repeat: cur!.repeat, count_in: !cur!.count_in });
        return;
      case 'train':
        if (complete) {
          const plan = cur!.training ?? DEFAULT_TRAINING;
          void setTraining({ ...plan, on: !plan.on });
        }
        return;
      case 'prev-loop': return void loop({ kind: 'select', delta: -1 });
      case 'next-loop': return void loop({ kind: 'select', delta: 1 });
      case 'add-loop': return void loop({ kind: 'add' });
      case 'mark-start': return void loop({ kind: 'mark', edge: 'start' });
      case 'mark-end': return void loop({ kind: 'mark', edge: 'end' });
      case 'section-start': return void jumpSection('start');
      case 'section-end': return void jumpSection('end');
      case 'click': {
        const index = targetSection();
        const section = index === null ? undefined : snap?.tempo.segments[index];
        if (active && section) void setSectionFlags(!sectionClicks(section), sectionCountIn(section));
        return;
      }
      case 'zoom-in': return zoomTab(1);
      case 'zoom-out': return zoomTab(-1);
      case 'page-up': return lookAround('key', () => pageTab(-1));
      case 'page-down': return lookAround('key', () => pageTab(1));
      case 'tab-point': return void setPointHere();
      case 'tab-undo': return void undoPoint();
      case 'tab-follow': return follow('key');
      case 'hide': return hidePlayerParts(ui.playerHidden === 'all' ? 'none' : 'all', 'key');
      case 'help':
        shortcuts = true;
    }
  }

  function runBookmark({ n, act }: BookmarkKey): void {
    void frontendLog(`player key=${{ jump: '', set: 'Ctrl+', delete: 'Ctrl+Shift+' }[act]}${n}`);
    if (act === 'jump') void jumpBookmark(n, 'key');
    else if (act === 'set') void setBookmark(n, null, 'key');
    else void deleteBookmark(n, 'key');
  }

  // In the capture phase: dropdowns and the tree handle their keys before the window would see them.
  function onplayerkey(e: KeyboardEvent): void {
    if (e.defaultPrevented || e.isComposing) return;
    const owner = ownerOf(e.target);
    const bookmark = bookmarkKey(e, owner);
    if (bookmark) {
      e.preventDefault();
      e.stopPropagation();
      if (!e.repeat) runBookmark(bookmark);
      return;
    }
    const action = playerKey(e, owner);
    const forTab = action === 'zoom-in' || action === 'zoom-out' || action === 'page-up' || action === 'page-down';
    const forSync = action === 'tab-point' || action === 'tab-undo' || action === 'tab-follow';
    if (action === null || ((forTab || forSync) && tab.sheet === null) || (forSync && !syncView())) {
      // Letters on a closed dropdown must not pick an entry.
      if (owner === 'dropdown' && e.key.length === 1 && e.key !== ' ' && !e.ctrlKey && !e.altKey && !e.metaKey) e.stopPropagation();
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    const entry = PLAYER_KEYS.find((k) => k.action === action)!;
    if (e.repeat && !entry.repeat) return;
    void frontendLog(`player key=${entry.key === ' ' ? 'Space' : entry.key}`);
    run(action);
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
    }
  }
</script>

<svelte:window onkeydowncapture={onplayerkey} onkeydown={onKeydown} onclick={blurAfterClick} />

<section class="flex h-full min-h-0" aria-labelledby="view-heading">
  <TrackBrowser heading="Player" bind:searchRef {collapsed} onexpand={() => void setCollapsed(false)} />
  <PlayerPane />
</section>

<ShortcutsDialog bind:open={shortcuts} />
