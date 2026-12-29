<script lang="ts">
  import type { Mat } from '../api/Mat';
  import type { MatPhase } from '../api/MatPhase';
  import { app } from '../state/app.svelte.ts';
  import { clockText } from '../state/clock.ts';
  import RunningClock from './RunningClock.svelte';

  /** Shows each mat that is plugged in, and nothing at all without one. */
  let { mats }: { mats: Mat[] } = $props();

  // Only what the mat itself tells. Many never say `hands` or `ready`.
  const WORDS: Record<MatPhase, string> = {
    reset: 'Speed mat',
    hands: 'Hold',
    ready: 'Let go to start',
    running: 'Touch to stop',
    stopped: 'On the mat',
  };

  let now = $state(performance.now());
  const stands = $derived(mats.some((m) => m.phase === 'stopped'));
  $effect(() => {
    if (!stands) return;
    const timer = setInterval(() => (now = performance.now()), 1000);
    return () => clearInterval(timer);
  });
  /** The one of the mock panel comes after the real ones. */
  const mock = $derived(app.state?.mock?.mat.plugged ? mats.at(-1)?.jack : undefined);
  const isOld = (mat: Mat) => {
    void app.timesRevision;
    return mat.phase === 'stopped' && app.standing.isOld(mat.jack, now);
  };
</script>

{#if mats.length > 0}
  <section aria-label={mats.length > 1 ? 'Speed mats' : 'Speed mat'}>
    {#each mats as mat (mat.jack)}
      <div class={[mat.phase, { old: isOld(mat) }]} data-testid="mat">
        <p class="time number" role="timer"><RunningClock ms={mat.ms} running={mat.phase === 'running'} thousandths={mat.thousandths} /></p>
        <p class="muted">{WORDS[mat.phase]}{#if mats.length > 1}, {mat.jack === mock ? 'mock' : mat.jack}{/if}</p>
        <p class="sr" role="status">{mat.phase === 'stopped' ? clockText(mat.ms, mat.thousandths) : ''}</p>
      </div>
    {/each}
  </section>
{/if}

<style>
  section {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 48px;
    padding: 10px var(--gutter);
    border-bottom: 1px solid var(--line);
    background: var(--base);
  }
  div {
    display: flex;
    align-items: baseline;
    gap: 14px;
  }
  .time {
    font-variation-settings: 'wdth' 118;
    font-size: clamp(2.6rem, 1.8rem + 3vw, 4.2rem);
    font-weight: 800;
    letter-spacing: -0.02em;
    line-height: 1;
  }
  .old {
    align-items: baseline;
    flex-direction: row-reverse;
    font-size: 0.95rem;
  }
  .old .time {
    color: var(--muted);
    font-size: inherit;
    font-weight: 600;
    letter-spacing: 0;
  }
  .hands .time {
    color: var(--ring-red);
  }
  .ready .time {
    color: var(--ring-green);
  }
</style>
