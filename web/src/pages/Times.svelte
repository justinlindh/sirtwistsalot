<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import type { TimesOverview } from '../lib/api/TimesOverview';
  import type { TimeSummary } from '../lib/api/TimeSummary';
  import { client } from '../lib/client.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { digits, result } from '../lib/state/times.ts';
  import Choice from '../lib/ui/Choice.svelte';
  import SmartClock from '../lib/ui/SmartClock.svelte';
  import TimeList from '../lib/ui/TimeList.svelte';
  import TimesGraph from '../lib/ui/TimesGraph.svelte';
  import TypedTime from '../lib/ui/TypedTime.svelte';
  import UndoBar from '../lib/ui/UndoBar.svelte';

  const FIRST = 50;
  const MORE = 200;
  const UNDO_MS = 10_000;

  let all = $state.raw<TimesOverview | null>(null);
  let limit = $state(FIRST);
  let part = $state<'solves' | 'practice'>('solves');
  /** The case that is open, with its times. */
  let picked = $state<string | null>(null);
  let ofCase = $state.raw<TimeSummary[]>([]);

  const clocks = $derived(app.state?.smart_clocks ?? []);
  const session = $derived(all?.sessions.find((s) => s.id === all?.session));
  // Without any practice there is nothing to choose.
  const practice = $derived(part === 'practice' && (all?.practice.length ?? 0) > 0);
  /** With 2 before 10. */
  const cases = $derived((all?.practice ?? []).toSorted((a, b) => a.case.localeCompare(b.case, 'en', { numeric: true })));
  const practiced = $derived(practice ? all?.practice.find((p) => p.case === picked) : undefined);

  // Loads again after every change. A slow old answer is dropped.
  let turn = 0;
  $effect(() => {
    void app.timesRevision;
    const [count, name] = [limit, picked];
    const mine = ++turn;
    if (!app.live) return;
    void app.load('times', async () => {
      const [overview, times] = await Promise.all([
        client.times(count),
        name === null ? [] : client.timesOfCase(name, count),
      ]);
      if (mine === turn) [all, ofCase] = [overview, times];
    });
  });
  function show(name: string | null) {
    limit = FIRST;
    ofCase = [];
    picked = name;
  }

  async function choose(id: number) {
    limit = FIRST;
    await app.act(() => client.chooseSession(id));
  }
  let name = $state<string | null>(null);
  let field = $state<HTMLInputElement>();
  async function edit() {
    name = session?.name ?? '';
    await tick();
    field?.select();
  }
  async function save() {
    const [text, now] = [name?.trim(), session];
    name = null;
    if (text && now && text !== now.name) await app.act(() => client.renameSession(now.id, text));
  }

  interface Deleted {
    what: string;
    isTime: boolean;
    restore: () => Promise<void>;
  }
  let deleted = $state.raw<Deleted[]>([]);
  const gone = $derived.by(() => {
    if (deleted.length === 1) return `${deleted[0]!.what} deleted`;
    return deleted.every((d) => d.isTime) ? `${deleted.length} times deleted` : `${deleted.length} deleted`;
  });
  let timer: ReturnType<typeof setTimeout> | undefined;
  async function remove(send: () => Promise<void>, back: Deleted) {
    if (!(await app.act(send))) return;
    deleted = [...deleted, back];
    clearTimeout(timer);
    timer = setTimeout(() => (deleted = []), UNDO_MS);
  }
  const removeTime = (t: TimeSummary) =>
    remove(() => client.deleteTime(t.id), { what: result(t), isTime: true, restore: () => client.restoreTime(t.id) });
  function removeSession() {
    const now = session;
    name = null;
    if (!now) return;
    limit = FIRST;
    void remove(() => client.deleteSession(now.id), { what: now.name, isTime: false, restore: () => client.restoreSession(now.id) });
  }
  async function undo() {
    // The last one first, so that the session that was open at the beginning is open again.
    const back = deleted.toReversed();
    deleted = [];
    await app.act(async () => {
      for (const d of back) await d.restore();
    });
  }
  onDestroy(() => clearTimeout(timer));

  const time = (ms: number | null) => (ms === null ? 'DNF' : digits(ms));
  const orNone = (ms: number | null) => (ms === null ? '–' : digits(ms));
</script>

{#snippet number(label: string, ms: number | null, best?: number | null)}
  <div>
    <dt>{label}</dt>
    <dd class="number">
      {time(ms)}
      {#if best !== undefined}<span class="best">best {time(best)}</span>{/if}
    </dd>
  </div>
{/snippet}

<div class="page times">
  <div class="head">
    <h1>Times</h1>
    {#if all && !practice}
      <div class="session">
        {#if name === null}
          <select aria-label="Session" value={all.session} onchange={(e) => choose(Number(e.currentTarget.value))}>
            {#each all.sessions as s (s.id)}<option value={s.id}>{s.name} ({s.solves})</option>{/each}
          </select>
          <button class="button" onclick={edit}>Edit</button>
          <button class="button" onclick={() => app.act(client.newSession)}>New session</button>
        {:else}
          <form
            onsubmit={(e) => {
              e.preventDefault();
              void save();
            }}
          >
            <input type="text" aria-label="Name of the session" maxlength="60" bind:this={field} bind:value={name} onblur={(e) => e.currentTarget.form?.contains(e.relatedTarget as Node | null) || save()} />
            <button class="button main">Save</button>
            <!-- Keeps the focus where it is, or leaving the field would close all this before the click. -->
            <button type="button" class="button" onpointerdown={(e) => e.preventDefault()} onclick={removeSession}>Delete session</button>
          </form>
        {/if}
      </div>
    {/if}
  </div>

  {#each clocks as clock (clock.id)}
    {#if clock.phase !== 'stopped' || all?.times.some((t) => t.id === clock.time)}<SmartClock {clock} large />{/if}
  {/each}

  {#if all}
    {#if all.practice.length > 0}
      <Choice
        label="Show"
        hideLabel
        bind:value={part}
        onchange={() => show(null)}
        options={[{ value: 'solves', label: 'Solves' }, { value: 'practice', label: 'Cases' }]}
      />
    {/if}

    {#if practiced}
      <div class="stack">
        <p><button class="button plain back" onclick={() => show(null)}>All cases</button></p>
        <h2>{practiced.case}</h2>
        <TimeList times={ofCase} total={practiced.solves} label="Times of {practiced.case}" ondelete={removeTime} onmore={() => (limit += MORE)} />
      </div>
    {:else if practice}
      <table class="cases">
        <thead><tr><th scope="col">Case</th><th scope="col">Solves</th><th scope="col">Best</th><th scope="col">Average of 5</th><th scope="col" class="wide">Average of 12</th></tr></thead>
        <tbody>
          {#each cases as p (p.case)}
            <tr>
              <td><button class="button plain" onclick={() => show(p.case)}>{p.case}</button></td>
              <td class="number">{p.solves}</td>
              <td class="number">{orNone(p.best_ms)}</td>
              <td class="number">{orNone(p.average_of_5_ms)}</td>
              <td class="number wide">{orNone(p.average_of_12_ms)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {:else if all.solves === 0}
      <p class="none">No times yet. Solve a cube with a smart cube, a speed mat or the timer on the touchscreen, and your time shows up here.</p>
      <TypedTime />
    {:else}
      <dl>
        {@render number('Best', all.best_ms)}
        {#each all.averages as a (a.of)}{@render number(`Average of ${a.of}`, a.now_ms, a.best_ms)}{/each}
      </dl>
      {#if all.graph.length > 1}<TimesGraph points={all.graph} />{/if}
      {#key all.session}
        <div class="stack">
          <TypedTime />
          <TimeList times={all.times} total={all.solves} label="Times" ondelete={removeTime} onmore={() => (limit += MORE)} />
        </div>
      {/key}
    {/if}
  {/if}
</div>

{#if deleted.length > 0}
  <UndoBar text={gone} onundo={undo} />
{/if}

<style>
  .times {
    max-width: calc(1080px + 2 * var(--gutter));
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 14px 32px;
  }
  .session {
    display: flex;
    flex: 0 1 540px;
    gap: 10px;
  }
  .session select {
    flex: 1;
    min-width: 0;
    text-overflow: ellipsis;
  }
  .session .button {
    flex: none;
  }
  form {
    display: flex;
    flex: 1;
    gap: 10px;
  }
  dl {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
    gap: 18px 20px;
  }
  dt,
  .best {
    color: var(--muted);
    font-size: 0.95rem;
  }
  dd {
    font-variation-settings: 'wdth' 115;
    font-size: 1.9rem;
    font-weight: 800;
    line-height: 1.25;
    white-space: nowrap;
  }
  .best {
    display: block;
    font-variation-settings: normal;
    font-weight: 400;
  }
  .none {
    padding: 28px 0;
    font-size: 1.1rem;
  }
  .back {
    padding-left: 0;
  }
  .cases {
    width: 100%;
    border-collapse: collapse;
  }
  .cases th {
    padding: 8px 0 8px 12px;
    color: var(--muted);
    font-size: 0.9rem;
    font-weight: 500;
    text-align: right;
  }
  .cases td {
    padding: 2px 0 2px 12px;
    border-top: 1px solid var(--line);
    text-align: right;
  }
  .cases :is(th, td):first-child {
    padding-left: 0;
    text-align: left;
  }
  .cases .button {
    padding-left: 0;
  }
  @media (max-width: 640px) {
    .wide {
      display: none;
    }
    .session {
      flex-wrap: wrap;
      flex-basis: 100%;
    }
    .session select {
      flex-basis: 100%;
    }
    .session > .button {
      flex: 1;
    }
    form {
      flex-wrap: wrap;
    }
    form .button {
      flex: 1;
    }
    dl {
      grid-template-columns: repeat(3, minmax(0, 1fr));
      gap: 16px 10px;
    }
    dt,
    .best {
      font-size: 0.88rem;
    }
    dd {
      font-size: 1.4rem;
    }
  }
</style>
