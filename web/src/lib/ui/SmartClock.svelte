<script lang="ts">
  import type { SmartClock } from '../api/SmartClock';
  import { client } from '../client.ts';
  import { app } from '../state/app.svelte.ts';
  import { digits, nearly } from '../state/times.ts';
  import RunningClock from './RunningClock.svelte';
  import SplitBars from './SplitBars.svelte';

  /** The clock that a smart cube starts and stops by itself. */
  let { clock, large = false }: { clock: SmartClock; large?: boolean } = $props();

  /** After that, a time is only one of many in the list. Beside the cube there is no list. */
  const NEWS_MS = 60_000;
  let old = $state(false);
  $effect(() => {
    old = false;
    if (clock.phase !== 'stopped' || !large) return;
    const timer = setTimeout(() => (old = true), NEWS_MS);
    return () => clearTimeout(timer);
  });
</script>

{#if !old}
  <div class={['clock', clock.phase, { large }]} data-testid="smart-clock">
    <p class="time number" role="timer">
      {#if clock.phase === 'stopped'}{nearly(clock.ms, clock.unsure_ms)}{:else}<RunningClock ms={clock.ms} running={clock.phase === 'running'} thousandths={false} />{/if}
    </p>
    {#if clock.phase === 'ready'}<p class="muted small-text">Your first turn starts it</p>{/if}
    {#if clock.splits.length > 0}
      {#if large}
        <div class="bars"><SplitBars splits={clock.splits} /></div>
      {:else}
        <dl class="small-text">
          {#each clock.splits as s (s.name)}<dt class="muted">{s.name}</dt><dd class="number">{digits(s.ms)}</dd>{/each}
        </dl>
      {/if}
    {/if}
    {#if !large && clock.time !== null && clock.turns > 0}
      {const id = $derived(clock.time)}
      <button class="button small" disabled={!app.canStart} title="Put your cube back in, and the machine repeats your solve" onclick={() => app.act(() => client.watchTime(id, 'real'))}>Watch yourself</button>
    {/if}
  </div>
{/if}

<style>
  .clock {
    display: grid;
    gap: 4px;
    margin-bottom: 10px;
  }
  .time {
    font-variation-settings: 'wdth' 115;
    font-size: 2.1rem;
    font-weight: 800;
    letter-spacing: -0.02em;
    line-height: 1.1;
  }
  .ready .time {
    color: var(--muted);
  }
  dl {
    display: grid;
    grid-template-columns: auto auto;
    justify-content: center;
    gap: 0 12px;
  }
  dt {
    text-align: left;
  }
  dd {
    text-align: right;
  }
  .large {
    margin-bottom: 0;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 280px), 1fr));
    align-items: center;
    gap: 14px 40px;
  }
  .large .time {
    font-size: clamp(3.2rem, 2rem + 5vw, 5.4rem);
    line-height: 1;
  }
</style>
