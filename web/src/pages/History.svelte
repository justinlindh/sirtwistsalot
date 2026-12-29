<script lang="ts">
  import type { Outcome } from '../lib/api/Outcome';
  import type { RunSummary } from '../lib/api/RunSummary';
  import type { State } from '../lib/api/State';
  import type { Statistics } from '../lib/api/Statistics';
  import { client } from '../lib/client.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { actionInFull, OUTCOMES, seconds, when } from '../lib/state/describe.ts';
  import Choice from '../lib/ui/Choice.svelte';
  import TimesChart from '../lib/ui/TimesChart.svelte';

  let { state: machine }: { state: State } = $props();

  type Filter = Outcome | 'all';
  let filter = $state<Filter>('all');
  let runs = $state.raw<RunSummary[]>([]);
  let next = $state<number | null>(null);
  let recent = $state.raw<RunSummary[]>([]);
  let statistics = $state.raw<Statistics | null>(null);
  let loaded = $state(false);
  let loading = $state(false);

  const solves = $derived(recent.filter((r) => r.action.kind === 'solve' && r.times.total_ms !== null).slice(0, 60));

  // Loads again whenever a run ends or the filter changes. A slow old answer is dropped.
  let turn = 0;
  $effect(() => {
    void machine.last_run?.id;
    const outcome = filter === 'all' ? null : filter;
    const mine = ++turn;
    if (!app.live) return;
    void app.load('history', async () => {
      const [page, stats, done] = await Promise.all([
        client.runs({ outcome, limit: 25 }),
        client.statistics(),
        client.runs({ outcome: 'done', limit: 120 }),
      ]);
      if (mine !== turn) return;
      runs = page.runs;
      next = page.next;
      statistics = stats;
      recent = done.runs;
      loaded = true;
    });
  });
  async function more() {
    if (loading) return;
    loading = true;
    const mine = turn;
    await app.act(async () => {
      const page = await client.runs({ outcome: filter === 'all' ? null : filter, limit: 25, before: next });
      if (mine !== turn) return;
      runs = [...runs, ...page.runs];
      next = page.next;
    });
    loading = false;
  }

  let limit = $state<'rounds' | 'minutes'>('rounds');
  let amount = $state<number | null>(10);
  const amountOk = $derived(amount !== null && Number.isInteger(amount) && amount >= 1 && amount <= 1000);
  async function endure() {
    if (!amountOk) return;
    const started = await app.run({ kind: 'endurance', rounds: limit === 'rounds' ? amount : null, minutes: limit === 'minutes' ? amount : null });
    if (started) location.hash = '#/machine';
  }
</script>

{#snippet stat(label: string, value: string | null)}
  <div>
    <dt>{label}</dt>
    <dd class="number">{value ?? '–'}</dd>
  </div>
{/snippet}

<div class="page">
  <h1>History</h1>

  {#if loaded && statistics}
    <section class="numbers" aria-label="Statistics of solves">
      <dl>
        {@render stat('Best', statistics.best_ms === null ? null : seconds(statistics.best_ms))}
        {@render stat('Average', statistics.mean_ms === null ? null : seconds(statistics.mean_ms))}
        {@render stat('Last 5', statistics.average_of_5_ms === null ? null : seconds(statistics.average_of_5_ms))}
        {@render stat('Last 12', statistics.average_of_12_ms === null ? null : seconds(statistics.average_of_12_ms))}
        {@render stat('Success', statistics.success_rate === null ? null : `${Math.round(statistics.success_rate * 100)}%`)}
        {@render stat('Solves', String(statistics.solves))}
      </dl>
      {#if solves.length > 1}<TimesChart runs={solves} />{/if}
    </section>
  {/if}

  <div class="layout">
    <section class="stack" aria-label="Runs">
      <Choice
        label="Result"
        bind:value={filter}
        options={[{ value: 'all', label: 'All' }, ...(['done', 'wrong', 'stopped', 'failed'] as const).map((o) => ({ value: o as Filter, label: o === 'wrong' ? 'Wrong' : OUTCOMES[o] }))]}
      />
      {#if runs.length > 0}
        <table>
          <thead>
            <tr><th scope="col">When</th><th scope="col">Action</th><th scope="col">Result</th><th scope="col" class="end">Turns</th><th scope="col" class="end">Time</th></tr>
          </thead>
          <tbody>
            {#each runs as r (r.id)}
              <tr>
                <td class="number when">{when(r.started_at)}</td>
                <td><a href="#/history/{r.id}">{actionInFull(r.action)}<span class="sr"> from {when(r.started_at)}</span></a></td>
                <td class={{ bad: r.outcome !== 'done' }}>{OUTCOMES[r.outcome]}</td>
                <td class="number end">{r.turns}</td>
                <td class="number end">{r.times.total_ms === null ? '–' : seconds(r.times.total_ms)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if next !== null}<button class="button" disabled={loading} onclick={more}>Show older runs</button>{/if}
      {:else if loaded}
        <p class="none">{filter === 'all' ? 'No runs yet. Every solve and scramble is kept here.' : 'No runs with this result.'}</p>
      {/if}
    </section>

    <section class="stack" aria-labelledby="endurance">
      <h2 id="endurance">Endurance</h2>
      <p class="muted">Scrambles and solves again and again, with a rest of {machine.settings.values['endurance.rest_s'] ?? 10} s in between. It stops at the first failure.</p>
      <form
        class="stack"
        onsubmit={(e) => {
          e.preventDefault();
          void endure();
        }}
      >
        <div class="row amount">
          <input type="number" min="1" max="1000" aria-label="How many" bind:value={amount} />
          <Choice label="Unit" hideLabel bind:value={limit} options={[{ value: 'rounds', label: 'Rounds' }, { value: 'minutes', label: 'Minutes' }]} />
        </div>
        <button class="button" disabled={!app.canStart || !amountOk} aria-describedby="why-endure">Start endurance</button>
        <p id="why-endure" class="muted">
          {#if app.whyNot}{app.whyNot.message} {app.whyNot.fix ?? ''}{:else if !amountOk}Enter a whole number from 1 to 1000.{:else}Feel the motors afterwards. None should be too hot to touch.{/if}
        </p>
      </form>
    </section>
  </div>
</div>

<style>
  .numbers {
    display: grid;
    grid-template-columns: minmax(280px, 1fr) minmax(0, 2fr);
    gap: 24px 64px;
    align-items: center;
  }
  dl {
    display: grid;
    grid-template-columns: repeat(3, auto);
    gap: 20px 28px;
  }
  dt {
    color: var(--muted);
    font-size: 0.9rem;
  }
  dd {
    font-variation-settings: 'wdth' 112;
    font-size: 1.5rem;
    font-weight: 700;
    white-space: nowrap;
  }
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 320px;
    gap: 40px 64px;
    padding-top: 28px;
    border-top: 1px solid var(--line);
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th {
    padding: 8px 12px 8px 0;
    color: var(--muted);
    font-size: 0.9rem;
    font-weight: 500;
    text-align: left;
  }
  td {
    padding: 11px 12px 11px 0;
    border-top: 1px solid var(--line);
  }
  td a {
    font-weight: 600;
  }
  .end {
    padding-right: 0;
    padding-left: 12px;
    text-align: right;
  }
  .bad {
    font-weight: 700;
  }
  .bad::before {
    content: '✕ ';
    color: var(--ring-red);
  }
  .none {
    padding: 28px 0;
    font-size: 1.1rem;
  }
  .amount {
    flex-wrap: nowrap;
  }
  .amount input {
    width: 90px;
  }
  @media (max-width: 980px) {
    .numbers,
    .layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  @media (max-width: 640px) {
    dl {
      gap: 16px 20px;
    }
    dd {
      font-size: 1.2rem;
    }
    td,
    th {
      padding-right: 6px;
      font-size: 0.92rem;
    }
    .end {
      padding-left: 4px;
    }
  }
</style>
