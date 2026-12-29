<script lang="ts">
  import type { Race } from '../api/Race';
  import type { RaceLevel } from '../api/RaceLevel';
  import { client } from '../client.ts';
  import { app } from '../state/app.svelte.ts';
  import { LEVELS, phaseText } from '../state/race.ts';
  import { digits } from '../state/times.ts';

  let { race }: { race: Race } = $props();

  const now = $derived(race.now);
  const running = $derived(now?.phase === 'going');
  const timing = $derived(now?.phase === 'ready' || running);
  let level = $state<RaceLevel>('even');
  let twoCubes = $state(false);
  // Whoever opens the page during a race sees that one's choices.
  $effect(() => {
    if (now?.against.kind === 'machine') [level, twoCubes] = [now.against.level, now.two_cubes];
  });

  /** When this page's clock started, or one elsewhere. */
  let began = $state<number | null>(null);
  let mine = $state(false);
  let ticks = $state(performance.now());
  $effect(() => {
    if (!running) {
      if (!mine) began = null;
      return;
    }
    if (!mine) began = performance.now() - (now?.clock_ms ?? 0);
  });
  $effect(() => {
    if (began === null) return;
    let frame = requestAnimationFrame(function tick() {
      ticks = performance.now();
      frame = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(frame);
  });
  const shown = $derived(began === null ? (now?.result?.ms ?? 0) : Math.max(0, ticks - began));

  function clock() {
    if (began === null || !mine) {
      [began, mine] = [performance.now(), true];
      void app.act(() => client.raceClock({ running: true, ms: null }));
      return;
    }
    const ms = Math.round(performance.now() - began);
    [began, mine] = [null, false];
    void app.act(() => client.raceClock({ running: false, ms }));
  }
  /** After a race the machine may still finish its cube, but nobody has to wait for that. */
  const over = $derived(now?.phase === 'done');
  const busy = $derived(app.state?.run != null && !over);
  const canRace = $derived(app.canStart || (over && app.live && app.state?.run != null));
</script>

<div class="levels" role="group" aria-label="How fast the machine goes">
  {#each race.levels as l (l.level)}
    <button class="button" aria-pressed={level === l.level} disabled={busy || running} onclick={() => (level = l.level)}>
      <strong class="number">{digits(l.ms)}</strong>
      {LEVELS[l.level]}
    </button>
  {/each}
</div>

<label class="two"><input type="checkbox" bind:checked={twoCubes} disabled={busy || running} /> Two cubes, both at once</label>

{#if now}
  <p class="say" role="status">{phaseText(now)}</p>
  {#if now.limited && (now.phase === 'ready' || now.phase === 'again')}
    <p class="muted"><span class="number">{digits(now.rival_ms)}</span>, as fast as these tips go.</p>
  {/if}
{:else}
  <p class="muted">
    {#if !race.knows_you}Even takes a minute the first time. Then it knows how fast you are.
    {:else if twoCubes}One cube each. Both start with your clock.
    {:else}The machine goes first. Then you get the same scramble.{/if}
  </p>
{/if}

{#if timing || began !== null}
  <button class={['clock', { running: began !== null }]} onpointerdown={(e) => { if (e.button === 0) clock(); }} onkeydown={(e) => { if (!e.repeat && (e.key === ' ' || e.key === 'Enter')) { e.preventDefault(); clock(); } }}>
    <span class="number">{digits(shown)}</span>
    <span>{began === null ? 'Start' : mine ? 'Stop' : 'Another clock runs'}</span>
  </button>
  {#if running && now}
    <progress max={now.rival_ms} value={Math.min(shown, now.rival_ms)} aria-label="The machine's time"></progress>
  {/if}
{/if}

<div class="row">
  {#if now?.phase === 'machine'}
    <button class="button grow" onclick={() => app.act(() => client.raceSkip())}>Skip, my turn</button>
  {:else if now?.phase === 'swap'}
    <button class="button main grow" disabled={!app.canStart} onclick={() => app.act(() => client.raceSwapped())}>My other cube is in</button>
  {/if}
  {#if !busy && !running}
    <button class={['button', 'grow', { main: !timing && now?.phase !== 'swap' }]} disabled={!canRace} onclick={() => app.act(() => client.race({ level, two_cubes: twoCubes }))}>
      {now ? 'New race' : 'Race'}
    </button>
  {/if}
</div>

{#if race.won.length > 1}
  <p class="muted">You won {race.won.filter(Boolean).length} of the last {race.won.length}.</p>
{/if}

<style>
  .levels {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px;
  }
  .levels .button {
    display: grid;
    justify-items: center;
    gap: 2px;
    padding: 8px 4px;
    font-size: 0.9rem;
  }
  .levels strong {
    font-size: 1.15rem;
  }
  .levels [aria-pressed='true'] {
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .two {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 32px;
  }
  .say {
    font-weight: 600;
  }
  .clock {
    display: grid;
    justify-items: center;
    gap: 2px;
    width: 100%;
    padding: 18px;
    border: 1px solid var(--edge);
    border-radius: var(--radius);
    background: var(--raised);
    cursor: pointer;
    touch-action: manipulation;
  }
  .clock .number {
    font-size: 2.6rem;
    font-weight: 800;
    line-height: 1.1;
  }
  .running {
    border-color: var(--accent);
  }
  progress {
    width: 100%;
    accent-color: var(--accent);
  }
  .grow {
    flex: 1;
  }
</style>
