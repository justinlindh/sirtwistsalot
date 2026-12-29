<script lang="ts">
  import type { Time } from '../api/Time';
  import type { TimeSummary } from '../api/TimeSummary';
  import { client } from '../client.ts';
  import { applyTurns, SOLVED } from '../cube/cube.ts';
  import { parseNotation, pretty } from '../cube/notation.ts';
  import { USUAL } from '../cube/scheme.ts';
  import { app } from '../state/app.svelte.ts';
  import { seconds, whenInText } from '../state/describe.ts';
  import { SOURCES } from '../state/times.ts';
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

  const start = $derived.by(() => {
    if (!whole?.scramble || whole.turns.length === 0) return null;
    const parsed = parseNotation(whole.scramble);
    return 'turns' in parsed ? applyTurns(SOLVED, parsed.turns) : null;
  });
</script>

<div class="detail">
  <p class="muted">{(time.ms / 1000).toFixed(3)} s, {SOURCES[time.source].toLowerCase()}, {whenInText(time.at)}</p>
  {#if whole}
    {#if whole.scramble}<p class="scramble"><span class="muted">Scramble</span> {whole.scramble.split(/\s+/).map(pretty).join(' ')}</p>{/if}
    {#if whole.machine_ms !== null}<p>The machine took {seconds(whole.machine_ms)} for the same scramble.</p>{/if}
    {#if whole.splits.length > 0}<SplitBars splits={whole.splits} />{/if}
    {#if start}<Replay {start} scheme={USUAL} steps={whole.turns.map((t) => [t.turn])} times={whole.turns.map((t) => t.ms)} />{/if}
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
