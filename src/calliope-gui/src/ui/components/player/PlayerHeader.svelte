<!-- The Player's top row: the audio source, the messages, and what the hidden panels would show. -->
<script lang="ts">
  import { ui } from '$lib/app-state.svelte';
  import { selectedTrack } from '$lib/library-state.svelte';
  import { playerMessages } from '$lib/player-messages.svelte';
  import { pl, playLabel, selectSource, shownSpeed, targetSection } from '$lib/player-state.svelte';
  import { sectionClicks } from '$lib/section-meta';
  import { formatPosition } from '$lib/time-format';
  import PlayIcon from '@lucide/svelte/icons/play';
  import PauseIcon from '@lucide/svelte/icons/pause';
  import SourceSelect from './SourceSelect.svelte';

  const hidden = $derived(ui.playerHidden);
  const title = $derived(selectedTrack()?.title ?? '');
  const sources = $derived(pl.snap?.sources ?? []);
  const messages = $derived(playerMessages());
  const whole = $derived(messages.map((m) => m.text).join(' · '));

  const loops = $derived(pl.snap?.loops ?? []);
  const index = $derived(pl.snap?.current_loop ?? null);
  const cur = $derived(index === null ? null : (loops[index] ?? null));
  const times = $derived(
    cur ? `${formatPosition(cur.start_ms)} - ${cur.end_ms === null ? '' : formatPosition(cur.end_ms)}`.trim() : '',
  );
  // "Playing" also during a count-in, as the Play button reads "Pause" then.
  const playing = $derived(playLabel() === 'Pause');
  const running = $derived(pl.transport.training);
  const section = $derived(targetSection());
  const chips = $derived([
    { id: 'loop-on', label: 'Loop On', on: !!cur && cur.repeat && cur.end !== null, width: '' },
    { id: 'count-in', label: 'Count-In', on: !!cur?.count_in, width: '' },
    {
      id: 'train',
      label: 'Train',
      // Left out below 26 rem, where the speed is shown anyway (the header's or Playback's).
      extra: running ? `${running.speed_pct} %` : '',
      on: !!running || !!cur?.training.on,
      width: 'min-w-[6.5em] @max-[26rem]:min-w-0',
    },
    { id: 'click', label: 'Click', on: section !== null && sectionClicks(pl.snap!.tempo.segments[section]), width: '' },
  ]);
</script>

{#snippet text()}
  <div class="min-w-0 flex-1" data-testid="player-messages">
    {#if messages.length === 0}
      <p class="truncate {hidden === 'none' ? 'text-lg' : 'text-base'} leading-tight font-semibold" title={title} data-testid="player-title">{title}</p>
    {:else}
      <p class="{hidden === 'none' && messages.length === 1 ? 'line-clamp-2 [overflow-wrap:anywhere]' : 'truncate'} text-base leading-tight" title={whole}>
        {#each messages as m, i (i)}
          {#if i > 0}<span aria-hidden="true">{' · '}</span>{/if}<span class={m.error ? 'text-destructive' : ''} role={m.error ? 'alert' : 'status'} title={whole} data-testid={m.testid}>{m.text}</span>
        {/each}
      </p>
    {/if}
  </div>
{/snippet}

{#snippet loopStatus()}
  <span class="shrink-0 tabular-nums" data-testid="header-loop">
    {#if index === null}
      No loop
    {:else}
      <span class="@max-[26rem]:sr-only">Loop</span> {index + 1}/{loops.length}
      <span class="ml-1 @max-[50rem]:hidden">{times}</span>
    {/if}
  </span>
  <span class="flex shrink-0 items-center gap-1 @max-[26rem]:gap-0.5" data-testid="header-chips">
    {#each chips as c (c.id)}
      <span class="rounded-md border px-1.5 text-center text-sm leading-[1.1rem] whitespace-nowrap tabular-nums @max-[26rem]:px-0.5 @max-[26rem]:text-xs {c.width} {c.on ? 'border-amber-500 bg-amber-500 text-black' : 'border-border text-muted-foreground'}"
        data-testid="chip-{c.id}" data-on={c.on}>{c.label}{#if 'extra' in c && c.extra}<span class="@max-[26rem]:hidden">{' '}{c.extra}</span>{/if}<span class="sr-only">{c.on ? ' on' : ' off'}</span></span>
    {/each}
  </span>
{/snippet}

<!-- A fixed height for each state, so that a message never moves the tab below. -->
<div class="@container relative -mx-[5px] flex shrink-0 flex-col justify-center overflow-x-clip px-[5px] {hidden === 'all' ? 'h-[45px]' : 'h-[59px]'}" data-testid="player-header">
  <div class="flex min-w-0 items-center gap-x-3 @max-[50rem]:gap-x-2 @max-[26rem]:gap-x-1 {hidden === 'all' ? 'h-[22px] text-base leading-[22px] @max-[50rem]:text-sm' : ''}">
    <!-- Kept mounted while hidden: only its display changes. -->
    <div class="flex min-w-0 items-center gap-3 @max-[50rem]:gap-2" hidden={hidden === 'all'} data-hides="all">
      <span class="text-lg @max-[26rem]:hidden">Play:</span>
      <div class="flex w-60 min-w-20 shrink [&>button]:h-8! [&>button]:w-full [&>button]:min-w-0">
        <SourceSelect {sources} value={pl.snap?.source ?? ''} disabled={pl.status !== 'active' || sources.length === 0} onchange={(k) => void selectSource(k)} />
      </div>
    </div>
    {#if hidden === 'none'}
      {@render text()}
    {:else if hidden === 'panels'}
      <div class="flex shrink-0 items-center gap-x-3 text-base @max-[50rem]:gap-x-2 @max-[50rem]:text-sm @max-[26rem]:gap-x-1">{@render loopStatus()}</div>
    {:else}
      <span class="flex shrink-0 items-center gap-1 font-semibold" data-testid="header-playing">
        {#if playing}<PlayIcon class="size-4" />{:else}<PauseIcon class="size-4" />{/if}
        <span class="@max-[26rem]:sr-only">{playing ? 'Playing' : 'Paused'}</span>
      </span>
      <span class="shrink-0 tabular-nums" data-testid="header-position">
        {formatPosition(pl.transport.position_ms)}<span class="@max-[50rem]:hidden">{' / '}{formatPosition(pl.snap?.duration_ms ?? 0)}</span>
      </span>
      <span class="shrink-0 tabular-nums" data-testid="header-speed">{shownSpeed()} %</span>
      {@render loopStatus()}
    {/if}
  </div>
  {#if hidden !== 'none'}
    {@render text()}
  {/if}
</div>
