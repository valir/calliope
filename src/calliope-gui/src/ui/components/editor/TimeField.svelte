<script lang="ts">
  import { formatPosition, parsePosition } from '$lib/time-format';

  let {
    positionMs,
    durationMs,
    active,
    onseek,
    onnudge,
  }: {
    positionMs: number;
    durationMs: number;
    active: boolean;
    onseek: (ms: number) => void;
    onnudge: (delta: number) => void;
  } = $props();

  // Unsaved text while the user edits; null means the field follows the transport position.
  let text = $state<string | null>(null);
  let invalid = $state<string | null>(null);
  const shown = $derived(text ?? formatPosition(positionMs));

  function commit(): void {
    if (text === null) return;
    const ms = parsePosition(text);
    if (ms === null || ms > durationMs) {
      invalid = `Enter a time between 0:00.0 and ${formatPosition(durationMs)}`;
      return;
    }
    text = null;
    invalid = null;
    onseek(ms);
  }
  function revert(): void {
    text = null;
    invalid = null;
  }
  function onkeydown(e: KeyboardEvent): void {
    if (e.key === 'Enter') {
      e.preventDefault();
      commit();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      revert();
    }
  }
  function onblur(): void {
    if (text === null) return;
    commit();
    if (invalid !== null) revert();
  }
  function onwheel(e: WheelEvent): void {
    e.preventDefault();
    // With Shift some webviews report the wheel as `deltaX`.
    const delta = e.deltaY || (e.shiftKey ? e.deltaX : 0);
    if (!active || delta === 0) return;
    revert();
    onnudge(Math.sign(delta) * (e.shiftKey ? 10 : 100));
  }
</script>

<div class="flex w-32 shrink-0 flex-col items-center">
  <input
    type="text"
    class="w-full rounded-md border border-input bg-background px-2 py-1 text-center text-2xl font-semibold tabular-nums"
    data-testid="time-text"
    aria-label="Position (minutes:seconds.tenths)"
    aria-invalid={invalid !== null ? 'true' : undefined}
    disabled={!active}
    value={shown}
    oninput={(e) => { text = e.currentTarget.value; invalid = null; }}
    {onkeydown}
    {onblur}
    {onwheel}
  />
  {#if invalid}
    <span class="text-sm text-destructive" role="alert" data-testid="time-error">{invalid}</span>
  {/if}
</div>
