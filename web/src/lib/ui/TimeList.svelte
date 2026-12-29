<script lang="ts">
  import type { TimeSummary } from '../api/TimeSummary';
  import { when } from '../state/describe.ts';
  import { result, SOURCES } from '../state/times.ts';
  import TimeDetail from './TimeDetail.svelte';

  interface Props {
    /** The newest first. */
    times: readonly TimeSummary[];
    /** How many there are, with those not shown. */
    total: number;
    label: string;
    ondelete: (time: TimeSummary) => void;
    onmore: () => void;
  }
  let { times, total, label, ondelete, onmore }: Props = $props();
  let open = $state<number | null>(null);
</script>

<table aria-label={label}>
  <thead class="sr"><tr><th scope="col">Number</th><th scope="col">Time</th><th scope="col">Measured by</th><th scope="col">When</th><th scope="col">Delete</th></tr></thead>
  <tbody>
    {#each times as t, i (t.id)}
      <tr>
        <td class="number muted n">{total - i}</td>
        <td><button class="time number" aria-expanded={open === t.id} onclick={() => (open = open === t.id ? null : t.id)}>{result(t)}</button></td>
        <td class="muted source">{t.player ?? SOURCES[t.source]}</td>
        <td class="muted number wide">{when(t.at)}</td>
        <td class="end"><button class="button plain" onclick={() => ondelete(t)}>Delete<span class="sr"> time {total - i}, {result(t)}</span></button></td>
      </tr>
      {#if open === t.id}
        <tr class="more"><td></td><td colspan="4"><TimeDetail time={t} /></td></tr>
      {/if}
    {/each}
  </tbody>
</table>
{#if times.length < total}<button class="button older" onclick={onmore}>Show older times</button>{/if}

<style>
  table {
    width: 100%;
    border-collapse: collapse;
  }
  td {
    padding: 0 16px 0 0;
    border-top: 1px solid var(--line);
  }
  .more td {
    border-top: 0;
  }
  .n {
    width: 1%;
  }
  .time {
    min-width: 5.5em;
    min-height: 48px;
    padding: 0 12px 0 0;
    border: 0;
    background: transparent;
    font-size: 1.15rem;
    font-weight: 700;
    text-align: left;
    cursor: pointer;
  }
  .time:hover {
    color: var(--accent-hover);
  }
  .end {
    padding-right: 0;
    text-align: right;
  }
  .older {
    justify-self: start;
  }
  @media (max-width: 640px) {
    .wide {
      display: none;
    }
    td {
      padding-right: 10px;
    }
  }
</style>
