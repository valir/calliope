<script lang="ts">
  import { Button } from '$lib/components/ui/button/index.js';
  import { formatBar, parseBar, formatLoopTime, parseLoopTime } from '$lib/bar-format';
  import type { Boundary, PlayerLoop } from '$lib/ipc';
  import TrainingPopover from './TrainingPopover.svelte';
  import FolderIcon from '@lucide/svelte/icons/folder';
  import { onMount, untrack } from 'svelte';
  import ConfirmDialog from '../ConfirmDialog.svelte';
  import { confirmText } from '$lib/export-format';
  import { cancel, ex, isRunning } from '$lib/export-state.svelte';
  import {
    answerLoopConfirm, changeTascamFolder, clearLoopExport, exportLoop, loopExportShort, tx,
  } from '$lib/loop-export.svelte';
  import { formatTraining } from '$lib/speed-format';
  import { loop, pl } from '$lib/player-state.svelte';

  const snap = $derived(pl.snap);
  const active = $derived(pl.status === 'active' && snap !== null);
  const loops = $derived(snap?.loops ?? []);
  const cur = $derived<PlayerLoop | null>(snap && snap.current_loop !== null ? (snap.loops[snap.current_loop] ?? null) : null);
  const complete = $derived(cur !== null && cur.end !== null);
  const bpmMode = $derived(snap?.mode === 'bpm');
  const perBar = $derived(snap?.tempo.beats_per_bar ?? 4);
  const boxText = $derived(snap ? `${snap.current_loop === null ? 0 : snap.current_loop + 1}/${loops.length}` : '0/0');
  const pct = $derived(
    cur && cur.end_ms !== null && cur.end_ms > cur.start_ms
      ? Math.min(100, Math.max(0, Math.round(((pl.transport.position_ms - cur.start_ms) / (cur.end_ms - cur.start_ms)) * 100)))
      : 0,
  );
  const pressed = 'bg-amber-500! text-black! hover:bg-amber-500/90!';

  function show(b: Boundary | null, ms: number | null): string {
    if (b === null) return '';
    if (bpmMode && 'tick' in b) return formatBar(b.tick, perBar);
    return formatLoopTime(ms ?? ('ms' in b ? b.ms : 0));
  }

  // One entry per edge: unsaved text while editing, null follows the loop.
  let texts = $state<{ start: string | null; end: string | null }>({ start: null, end: null });
  let invalid = $state<{ start: boolean; end: boolean }>({ start: false, end: false });
  const shown = (edge: 'start' | 'end'): string =>
    texts[edge] ?? (cur ? (edge === 'start' ? show(cur.start, cur.start_ms) : show(cur.end, cur.end_ms)) : '');

  function commit(edge: 'start' | 'end'): Promise<boolean> {
    const t = texts[edge];
    if (t === null) return Promise.resolve(true);
    let value: Boundary | null = null;
    if (bpmMode) {
      const tick = parseBar(t, perBar);
      if (tick !== null && tick >= 0) value = { tick };
    } else {
      const ms = parseLoopTime(t);
      if (ms !== null) value = { ms };
    }
    if (value === null) {
      invalid[edge] = true;
      return Promise.resolve(false);
    }
    texts[edge] = null;
    invalid[edge] = false;
    return loop({ kind: 'set', edge, value });
  }
  function revert(edge: 'start' | 'end'): void {
    texts[edge] = null;
    invalid[edge] = false;
  }
  function keydown(edge: 'start' | 'end', e: KeyboardEvent): void {
    if (e.key === 'Enter') {
      e.preventDefault();
      void commit(edge);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      revert(edge);
    }
  }
  function blur(edge: 'start' | 'end'): void {
    if (texts[edge] !== null && !invalid[edge]) void commit(edge);
    if (invalid[edge]) revert(edge);
  }
  const flags = (repeat: boolean, count_in: boolean): void => void loop({ kind: 'flags', repeat, count_in });
  const btn = 'h-[3.25rem] px-2 text-lg';
  // Why the text a press on "To Tascam" found in a bar box was not taken.
  let boxError = $state('');
  $effect(() => {
    void pl.snap;
    boxError = '';
  });
  const error = $derived(boxError || snap?.loop_message || pl.actionError || '');
  const running = $derived(isRunning());
  // A whole track (from the Export view) writes to the same drive: cancelled here too.
  const exporting = $derived(running && (ex.snap?.target === 'tascam' || ex.snap?.target === 'tascam-loop'));
  const short = $derived(loopExportShort());
  // Priority: loop error, export progress, Training progress, export result.
  const status = $derived(
    error || (exporting && short) || (pl.transport.training ? `Training ${formatTraining(pl.transport.training)}` : short),
  );
  const statusIsError = $derived(error !== '' || status === 'Export failed');
  // Why "To Tascam" is disabled; null while it is enabled or reads "Cancel".
  const tascamReason = $derived(
    exporting ? null : !active ? 'Open a track first' : !complete ? 'Set the loop end first' : running ? 'An export is running' : null,
  );

  // The bar box edit ended by the press on the button, for the click that follows.
  let pressEdit: Promise<boolean> | null = null;

  // Runs before the box loses the focus, so the click knows what became of its text.
  function tascamPress(): void {
    pressEdit = null;
    boxError = '';
    const edge = (['start', 'end'] as const).find((x) => texts[x] !== null);
    if (!edge) return;
    pressEdit = commit(edge);
    if (!invalid[edge]) return;
    revert(edge);
    if (!exporting) boxError = bpmMode ? 'Not a bar position' : 'Not a time';
  }

  function tascamClick(e: MouseEvent): void {
    // The second click of a double click does nothing: it must neither cancel nor export again.
    if (e.detail > 1) return;
    // A click from the keyboard (detail 0) has no press.
    const edit = e.detail === 0 ? null : pressEdit;
    pressEdit = null;
    if (exporting) void cancel();
    else void exportLoop(edit);
  }

  // A result or refusal belongs to the track it was shown on.
  let shownTrack = pl.trackId;
  $effect(() => {
    const id = pl.trackId;
    if (id === shownTrack) return;
    shownTrack = id;
    untrack(clearLoopExport);
  });

  // An overwrite question does not outlive the view: "No", also for one set after the view had gone.
  onMount(() => {
    void answerLoopConfirm(false);
    return () => void answerLoopConfirm(false);
  });

  let confirmOpen = $state(false);
  let confirmMessage = $state('');
  $effect(() => {
    if (tx.confirm) {
      confirmMessage = confirmText(tx.confirm.path);
      confirmOpen = true;
    }
  });
  const box = 'w-20 rounded-md border border-input bg-background px-2 py-1 text-center text-xl tabular-nums';
</script>

<div class="flex w-full min-w-0 flex-col gap-1 rounded-lg border-2 border-border bg-card p-3 @min-[1760px]:w-auto @min-[1760px]:grow @min-[1760px]:basis-[830px]" role="group" aria-label="Loops">
  <div class="flex flex-wrap items-center gap-x-3 gap-y-2">
    <div class="flex min-w-0 max-w-full flex-wrap items-center gap-x-1 gap-y-2" role="group" aria-label="Loop list">
      <span class="text-lg font-semibold">Loops</span>
      <Button variant="outline" class={btn} disabled={!active || !(snap && snap.loops.length > 0)} onclick={() => void loop({ kind: 'select', delta: -1 })}>Prev</Button>
      <Button variant="outline" class="{btn} w-11 px-0" disabled={!active} aria-label="Add loop" onclick={() => void loop({ kind: 'add' })}>+</Button>
      <input type="text" readonly tabindex="-1" class="w-16 rounded-md border border-input bg-background px-2 py-1 text-center text-xl tabular-nums" aria-label="Loop" data-testid="loop-box" value={boxText} />
      <Button variant="outline" class="{btn} w-11 px-0" disabled={!active || !cur} aria-label="Remove loop" onclick={() => void loop({ kind: 'remove' })}>-</Button>
      <Button variant="outline" class={btn} disabled={!active || !(snap && snap.loops.length > 0)} onclick={() => void loop({ kind: 'select', delta: 1 })}>Next</Button>
    </div>
    <div class="flex min-w-0 flex-1 basis-72 flex-wrap items-center gap-2" role="group" aria-label="Loop range">
      <Button variant="outline" class="{btn} w-12 px-0" disabled={!active || !cur} aria-label="Mark start" onclick={() => void loop({ kind: 'mark', edge: 'start' })}>&gt;</Button>
      <input
        type="text" class={box} aria-label="bar1" placeholder="start" disabled={!active || !cur}
        aria-invalid={invalid.start ? 'true' : undefined} value={shown('start')}
        oninput={(e) => { texts.start = e.currentTarget.value; invalid.start = false; }}
        onkeydown={(e) => keydown('start', e)} onblur={() => blur('start')}
      />
      <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
      <div
        class="relative h-2 min-w-2 flex-1 basis-2 overflow-hidden rounded-full bg-muted"
        role="slider"
        aria-label="Position in the loop"
        aria-readonly="true"
        aria-valuemin="0"
        aria-valuemax="100"
        aria-valuenow={complete ? pct : undefined}
        aria-valuetext={complete ? `${pct}%` : 'No loop end'}
        data-testid="loop-slider"
      >
        {#if complete}
          <div class="absolute inset-y-0 left-0 bg-amber-500" style:width="{pct}%"></div>
        {/if}
      </div>
      <input
        type="text" class={box} aria-label="bar2" placeholder="end" disabled={!active || !cur}
        aria-invalid={invalid.end ? 'true' : undefined} value={shown('end')}
        oninput={(e) => { texts.end = e.currentTarget.value; invalid.end = false; }}
        onkeydown={(e) => keydown('end', e)} onblur={() => blur('end')}
      />
      <Button variant="outline" class="{btn} w-12 px-0" disabled={!active || !cur} aria-label="Mark end" onclick={() => void loop({ kind: 'mark', edge: 'end' })}>&lt;</Button>
    </div>
  </div>
  <div class="flex flex-wrap items-center gap-x-3 gap-y-2">
    <div class="flex min-w-0 max-w-full flex-wrap items-center gap-x-1.5 gap-y-2" role="group" aria-label="Loop playback">
      <Button class="{btn} w-16" disabled={!active || !complete} onclick={() => void loop({ kind: pl.transport.loop_playing ? 'stop' : 'play' })}>
        {pl.transport.loop_playing ? 'Stop' : 'Play'}
      </Button>
      <Button variant="outline" class="{btn} {cur?.repeat && complete ? pressed : ''}" aria-pressed={(cur?.repeat && complete) ?? false} disabled={!active || !complete}
        onclick={() => cur && flags(!cur.repeat, cur.count_in)}>Loop On</Button>
      <Button variant="outline" class="{btn} {cur?.count_in ? pressed : ''}" aria-pressed={cur?.count_in ?? false} disabled={!active || !complete}
        onclick={() => cur && flags(cur.repeat, !cur.count_in)}>Count-In</Button>
      <TrainingPopover />
      <Button variant="outline" class="{btn} w-[6.5rem]" data-testid="loop-tascam" disabled={tascamReason !== null}
        title={tascamReason ?? undefined} onmousedown={tascamPress} onclick={tascamClick}>{exporting ? 'Cancel' : 'To Tascam'}</Button>
      <Button variant="outline" class="{btn} w-11 px-0" data-testid="loop-tascam-folder" disabled={running}
        aria-label="Choose another Tascam folder" title="Choose another Tascam folder" onclick={() => void changeTascamFolder()}><FolderIcon class="size-5" /></Button>
    </div>
    <span class="line-clamp-2 min-h-5 min-w-0 flex-1 basis-48 text-base leading-tight {statusIsError ? 'text-destructive' : ''}" title={status || undefined} role="status" data-testid="loop-status">{status}</span>
  </div>
</div>

<ConfirmDialog
  bind:open={confirmOpen}
  message={confirmMessage}
  onanswer={(yes) => void answerLoopConfirm(yes)}
/>
