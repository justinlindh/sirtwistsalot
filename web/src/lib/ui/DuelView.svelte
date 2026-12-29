<script lang="ts">
  import type { Duel } from '../api/Duel';
  import type { RunProgress } from '../api/RunProgress';
  import { client } from '../client.ts';
  import { pretty } from '../cube/notation.ts';
  import { app } from '../state/app.svelte.ts';
  import { STAGES } from '../state/describe.ts';
  import { duelText, isSecret } from '../state/duel.ts';
  import { digits, nearly } from '../state/times.ts';

  /** A whole page, since the scramble must not show anywhere on it, and nobody should solve a cube by accident. */
  let { duel, run }: { duel: Duel; run: RunProgress | null } = $props();

  const phase = $derived(duel.phase);
  const timing = $derived(phase === 'ready' || phase === 'done');

  /** When each side's clock started, by this page's own time. */
  let began = $state<[number | null, number | null]>([null, null]);
  /** Which of them run on this page. */
  let mine = $state<[boolean, boolean]>([false, false]);
  let ticks = $state(performance.now());
  // Only what is new about the duel, not every change around it: how long a clock has run is as old as that.
  const told = $derived(duel);
  $effect(() => {
    for (const n of [0, 1] as const) {
      const ms = told.sides[n].running_ms;
      if (!mine[n]) began[n] = ms === null ? null : performance.now() - ms;
    }
  });
  const runs = $derived(began.some((at) => at !== null));
  $effect(() => {
    if (!runs) return;
    let frame = requestAnimationFrame(function tick() {
      ticks = performance.now();
      frame = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(frame);
  });

  function clock(n: 0 | 1) {
    const now = performance.now();
    const at = began[n];
    if (at === null) {
      [began[n], mine[n]] = [now, true];
      void app.act(() => client.duelClock({ side: n, running: true, ms: null }));
    } else if (mine[n]) {
      [began[n], mine[n]] = [null, false];
      void app.act(() => client.duelClock({ side: n, running: false, ms: Math.round(now - at) }));
    }
  }
  const time = (n: 0 | 1) => {
    const side = duel.sides[n];
    if (side.ms !== null) return nearly(side.ms, side.unsure_ms);
    const at = began[n];
    return digits(at === null ? 0 : Math.max(0, ticks - at));
  };
  const word = (n: 0 | 1) => {
    if (duel.sides[n].ms !== null || (began[n] !== null && !mine[n])) return duel.sides[n].clock ?? '';
    return began[n] === null ? 'Tap to start' : 'Tap to stop';
  };
</script>

<section aria-label="Duel">
  <p class="score">
    <span>{duel.sides[0].player}</span>
    <strong class="number">{duel.sides[0].wins} : {duel.sides[1].wins}</strong>
    <span>{duel.sides[1].player}</span>
  </p>
  <p class="say" role="status">{duelText(duel)}</p>

  {#if timing}
    <div class="two">
      {#each [0, 1] as const as n (n)}
        {const side = $derived(duel.sides[n])}
        <button
          class={['clock', { running: began[n] !== null, won: phase === 'done' && duel.winner === n }]}
          disabled={side.ms !== null || (began[n] !== null && !mine[n])}
          aria-label="Clock of {side.player}"
          onpointerdown={(e) => { if (e.button === 0) clock(n); }}
          onkeydown={(e) => { if (!e.repeat && (e.key === ' ' || e.key === 'Enter')) { e.preventDefault(); clock(n); } }}
        >
          <span class="number">{time(n)}</span>
          <span>{word(n)}</span>
        </button>
      {/each}
    </div>
  {:else if run}
    <div class="turning">
      <progress max={Math.max(1, run.plan?.steps.length ?? 1)} value={run.steps_done} aria-label="Turns done"></progress>
      <p class="muted">{STAGES[run.stage]}</p>
    </div>
  {/if}

  <div class="row">
    {#if phase === 'swap'}
      <button class="button main" disabled={!app.canStart} onclick={() => app.act(() => client.duelSwapped())}>The other cube is in</button>
    {:else if phase === 'done' || phase === null}
      <button class="button main" disabled={!app.canStart} onclick={() => app.act(() => client.duel({ players: null }))}>Again</button>
    {/if}
    {#if !run}<button class="button" onclick={() => app.act(() => client.leaveDuel())}>Leave</button>{/if}
  </div>
  {#if app.whyNot && !run && phase !== 'ready'}<p class="muted">{app.whyNot.message} {app.whyNot.fix ?? ''}</p>{/if}
  {#if isSecret(duel)}<p class="muted">The scramble stays secret until you're both done.</p>{/if}
  {#if duel.scramble}<p class="scramble"><span class="muted">Scramble</span> {duel.scramble.split(/\s+/).map(pretty).join(' ')}</p>{/if}
</section>

<style>
  section {
    display: grid;
    justify-items: center;
    gap: 18px;
    max-width: 1080px;
    margin: 0 auto;
    padding: 28px var(--gutter);
    text-align: center;
  }
  .score {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: clamp(12px, 4vw, 40px);
    width: 100%;
    text-align: right;
  }
  .score span {
    overflow-wrap: anywhere;
    font-size: clamp(1.2rem, 0.9rem + 1.6vw, 2rem);
    font-weight: 700;
  }
  .score span:last-child {
    text-align: left;
  }
  .score strong {
    font-variation-settings: 'wdth' 118;
    font-size: clamp(2.6rem, 1.8rem + 4vw, 5rem);
    font-weight: 800;
    line-height: 1;
  }
  .say {
    max-width: 40ch;
    min-height: 2.6em;
    font-size: 1.25rem;
    font-weight: 600;
  }
  .two {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: clamp(10px, 2vw, 24px);
    width: 100%;
  }
  .clock {
    display: grid;
    align-content: center;
    justify-items: center;
    gap: 10px;
    min-height: clamp(190px, 36dvh, 380px);
    padding: 12px 6px;
    border: 2px solid var(--edge);
    border-radius: var(--radius);
    background: var(--raised);
    color: var(--ink);
    cursor: pointer;
    touch-action: manipulation;
    user-select: none;
  }
  .clock:disabled {
    cursor: default;
  }
  .clock .number {
    font-variation-settings: 'wdth' 115;
    font-size: clamp(2.5rem, 1.2rem + 6vw, 6rem);
    font-weight: 800;
    letter-spacing: -0.02em;
    line-height: 1;
  }
  .running {
    border-color: var(--accent);
  }
  .won {
    border-color: var(--ring-green);
    box-shadow: inset 0 0 0 1px var(--ring-green);
  }
  .turning {
    display: grid;
    gap: 8px;
    width: min(100%, 420px);
  }
  progress {
    width: 100%;
    accent-color: var(--accent);
  }
  .row {
    justify-content: center;
  }
  .scramble {
    overflow-wrap: anywhere;
    word-spacing: 0.2em;
  }
</style>
