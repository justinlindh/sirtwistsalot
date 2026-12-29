<script lang="ts">
  import { untrack } from 'svelte';
  import type { Problem } from '../lib/api/Problem';
  import type { RunDetail } from '../lib/api/RunDetail';
  import { client, problemOf } from '../lib/client.ts';
  import { schemeOf, toMachine } from '../lib/cube/scheme.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { actionInFull, lasting, OUTCOMES, seconds, verdict, whenInText } from '../lib/state/describe.ts';
  import Log from '../lib/ui/Log.svelte';
  import Net from '../lib/ui/Net.svelte';
  import Replay from '../lib/ui/Replay.svelte';
  import Trouble from '../lib/ui/Trouble.svelte';
  import TurnList from '../lib/ui/TurnList.svelte';
  import { pretty } from '../lib/cube/notation.ts';

  let { id }: { id: number } = $props();

  let run = $state.raw<RunDetail | null>(null);
  let missing = $state.raw<Problem | null>(null);
  let at = $state(0);
  let gone = $state.raw<string[]>([]);

  $effect(() => {
    if (!app.live || untrack(() => run)) return;
    client.run(id).then(
      (r) => {
        run = r;
        missing = null;
      },
      (e: unknown) => (missing = problemOf(e)),
    );
  });
  const pictureName = (path: string) => {
    const name = path.split('/').at(-1)!.replace(/\.\w+$/, '').replaceAll(/[-_]/g, ' ');
    return name[0]!.toUpperCase() + name.slice(1);
  };
  const took = (r: RunDetail, i: number) => r.step_ms[i]! - (i > 0 ? r.step_ms[i - 1]! : 0);
  /** The turns are the machine's own, so the replay shows the cube the way it was in there. */
  const scheme = $derived(schemeOf(run?.orientation));
  const settings = $derived(Object.entries(run?.settings ?? {}).sort(([a], [b]) => a.localeCompare(b)));
</script>

{#snippet time(label: string, ms: number | null)}
  <div><dt>{label}</dt><dd class="number">{ms === null ? '–' : seconds(ms)}</dd></div>
{/snippet}

<div class="page">
  <p><a href="#/history">All runs</a></p>
  {#if missing}
    <Trouble problem={missing} />
  {:else if run}
    {const s = $derived(run.summary)}
    <div class="stack">
      <h1>{actionInFull(s.action)}</h1>
      <p><strong>{s.outcome === 'done' ? verdict(s) : OUTCOMES[s.outcome]}</strong><span class="muted">, {whenInText(s.started_at)}, with {s.profile}</span></p>
      {#if s.action.kind === 'repeat' && s.action.turns_by}<p>Turns by <strong>{s.action.turns_by}</strong>.</p>{/if}
      {#if s.problem}<Trouble problem={lasting(s.problem, s.outcome)} tone={s.outcome === 'done' ? 'note' : 'wrong'} />{/if}
      {#if s.part_of !== null}<p>Part of <a href="#/history/{s.part_of}">a longer run</a>.</p>{/if}
    </div>

    <div class="layout">
      <div class="stack">
        {#if run.start !== null && run.steps.length > 0}
          <Replay start={toMachine(run.start, scheme)} {scheme} steps={run.steps} times={run.step_ms} bind:at />
          <TurnList steps={run.steps} done={at} active />
        {:else}
          <p class="muted">Nothing turned in this run, so there is nothing to replay.</p>
        {/if}
      </div>
      <div class="stack side">
        <section aria-labelledby="stages">
          <h2 id="stages">Time</h2>
          <dl>
            {@render time('Read', s.times.read_ms)}
            {@render time('Plan', s.times.plan_ms)}
            {@render time('Turn', s.times.turn_ms)}
            {@render time('Check', s.times.check_ms)}
            {@render time('Total', s.times.total_ms)}
          </dl>
          {#if run.step_ms.length > 0}
            <details>
              <summary>Time of each turn</summary>
              <ol class="each">
                {#each run.steps as step, i (i)}
                  {#if run.step_ms[i] !== undefined}<li><span>{step.map(pretty).join(' ')}</span> <span class="number muted">{took(run, i)} ms</span></li>{/if}
                {/each}
              </ol>
            </details>
          {/if}
        </section>
        <section aria-labelledby="stickers">
          <h2 id="stickers">Stickers at the start</h2>
          <Net cube={run.start} label="Stickers at the start" />
          {#if run.reading?.stickers.some((x) => x.corrected)}<p class="muted">Some were corrected by hand.</p>{/if}
        </section>
      </div>
    </div>

    {#if run.pictures.length > gone.length}
      <section aria-labelledby="pictures">
        <h2 id="pictures">Pictures</h2>
        <div class="pictures">
          {#each run.pictures.filter((p) => !gone.includes(p)) as p (p)}
            <figure>
              <img src={p.startsWith('/') ? p : `/${p}`} alt={pictureName(p)} loading="lazy" onerror={() => (gone = [...gone, p])} />
              <figcaption class="muted small-text">{pictureName(p)}</figcaption>
            </figure>
          {/each}
        </div>
      </section>
    {/if}

    <section class="stack" aria-labelledby="events">
      <h2 id="events">Events</h2>
      <Log lines={run.log} label="Events of this run" />
      <details>
        <summary>Settings used</summary>
        <dl class="settings">
          {#each settings as [key, value] (key)}<div><dt>{key}</dt><dd class="number">{String(value)}</dd></div>{/each}
        </dl>
      </details>
    </section>
  {:else if app.live}
    <p class="muted">Loading the run.</p>
  {/if}
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr);
    gap: 32px 64px;
  }
  .side {
    gap: 32px;
  }
  section h2 {
    margin-bottom: 12px;
  }
  dl {
    display: grid;
    gap: 6px;
    max-width: 280px;
  }
  dl div {
    display: flex;
    justify-content: space-between;
    gap: 20px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    font-weight: 600;
  }
  .settings {
    max-width: 460px;
    margin-top: 12px;
  }
  summary {
    min-height: 44px;
    padding: 10px 0;
    font-weight: 600;
    cursor: pointer;
  }
  .each {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(100px, 1fr));
    gap: 4px 20px;
  }
  .each li {
    display: flex;
    justify-content: space-between;
  }
  .pictures {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 240px), 1fr));
    gap: 16px;
  }
  img {
    display: block;
    width: 100%;
    border-radius: 4px;
    background: var(--base);
  }
  figcaption {
    margin-top: 6px;
  }
  @media (max-width: 980px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  @media (max-width: 640px) {
    .pictures {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
