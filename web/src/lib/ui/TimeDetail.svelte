<script lang="ts">
  import type { RepeatPace } from '../api/RepeatPace';
  import type { Time } from '../api/Time';
  import type { TimeSummary } from '../api/TimeSummary';
  import { client } from '../client.ts';
  import { applyTurns, SOLVED } from '../cube/cube.ts';
  import { parseNotation, pretty } from '../cube/notation.ts';
  import { USUAL } from '../cube/scheme.ts';
  import { app } from '../state/app.svelte.ts';
  import { seconds, whenInText } from '../state/describe.ts';
  import { SOURCES, turnsMade } from '../state/times.ts';
  import Replay from './Replay.svelte';
  import SplitBars from './SplitBars.svelte';

  let { time }: { time: TimeSummary } = $props();

  let whole = $state.raw<Time | null>(null);
  // Another source may add to a time that is already open.
  $effect(() => {
    void app.timesRevision;
    const { id } = time;
    if (!app.live) return;
    void app.load(`time ${id}`, async () => {
      const found = await client.time(id);
      if (id === time.id) whole = found;
    });
  });

  /** Everything that happens on the real cube is on the machine's page. */
  async function watch(pace: RepeatPace) {
    if (await app.act(() => client.watchTime(time.id, pace))) location.hash = '#/machine';
  }

  const start = $derived.by(() => {
    if (!whole?.scramble || whole.turns.length === 0) return null;
    const parsed = parseNotation(whole.scramble);
    return 'turns' in parsed ? applyTurns(SOLVED, parsed.turns) : null;
  });
</script>

{#snippet pace(turns: number, ms: number)}
  <p><span class="number">{turns}</span> turns, <span class="number">{(turns / (ms / 1000)).toFixed(1)}</span> per second</p>
{/snippet}

<div class="detail">
  <p class="muted">{(time.ms / 1000).toFixed(time.unsure_ms < 10 ? 3 : 1)} s, {time.player ? `${time.player}, ` : ''}{SOURCES[time.source].toLowerCase()}, {whenInText(time.at)}</p>
  {#if time.unsure_ms >= 10}
    <p class="muted">A turn got lost on its way from the cube, so this may be off by up to {(Math.ceil(time.unsure_ms / 100) / 10).toFixed(1)} s.</p>
  {/if}
  {#if whole}
    {#if whole.scramble}<p class="scramble"><span class="muted">Scramble</span> {whole.scramble.split(/\s+/).map(pretty).join(' ')}</p>{/if}
    {#if whole.machine_ms !== null}<p>The machine took {seconds(whole.machine_ms)} for the same scramble.</p>{/if}
    {#if whole.splits.length > 0}<SplitBars splits={whole.splits} />{/if}
    {#if whole.turns.length > 0}{@render pace(turnsMade(whole.turns).length, whole.ms)}{/if}
    {#if start}
      <!-- On the real cube, with the person's own pauses. -->
      <div class="row">
        <button class="button main" disabled={!app.canStart} onclick={() => watch('real')}>Watch yourself</button>
        <button class="button" disabled={!app.canStart} onclick={() => watch('quarter')}>Slow motion</button>
        <button class="button" disabled={!app.canStart} onclick={() => watch('double')}>Double speed</button>
      </div>
      {#if app.whyNot}<p class="muted">{app.whyNot.message} {app.whyNot.fix}</p>{/if}
      <Replay {start} scheme={USUAL} steps={whole.turns.map((t) => [t.turn])} times={whole.turns.map((t) => t.ms)} play="Play here" />
    {/if}
  {/if}
</div>

<style>
  .detail {
    display: grid;
    gap: 12px;
    max-width: 640px;
    padding: 2px 0 18px;
  }
  .scramble {
    overflow-wrap: anywhere;
    word-spacing: 0.2em;
  }
</style>
