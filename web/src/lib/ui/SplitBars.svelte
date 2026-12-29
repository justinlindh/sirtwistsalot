<script lang="ts">
  import type { Split } from '../api/Split';
  import { digits } from '../state/times.ts';

  let { splits }: { splits: readonly Split[] } = $props();
  const longest = $derived(Math.max(1, ...splits.map((s) => s.ms)));
  const looked = $derived(splits.some((s) => s.look_ms !== null));
  const part = (ms: number) => `${(ms / longest) * 100}%`;
</script>

<div>
  <dl>
    {#each splits as s, i (i)}
      <dt>{s.name}</dt>
      <dd>
        <span class="bar" aria-hidden="true">
          {#if s.look_ms}<i class="look" style:width={part(s.look_ms)}></i>{/if}
          <i class="turn" style:width={part(s.ms - (s.look_ms ?? 0))}></i>
        </span>
        <span class="number">{digits(s.ms)}{#if s.look_ms !== null}<span class="sr">, {digits(s.look_ms)} of it looking</span>{/if}</span>
      </dd>
    {/each}
  </dl>
  {#if looked}<p class="keys small-text muted" aria-hidden="true"><i class="look"></i>Looking <i class="turn"></i>Turning</p>{/if}
</div>

<style>
  dl {
    display: grid;
    grid-template-columns: minmax(auto, 30%) minmax(0, 1fr);
    gap: 8px 14px;
    align-items: center;
  }
  dt {
    overflow-wrap: anywhere;
  }
  dd {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 4.2em;
    gap: 12px;
    align-items: center;
    text-align: right;
  }
  .bar {
    display: flex;
    gap: 2px;
    height: 20px;
  }
  .bar i {
    border-radius: 3px;
  }
  .look {
    background: var(--edge);
  }
  .turn {
    background: var(--accent);
  }
  .keys {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 10px;
  }
  .keys i {
    width: 14px;
    height: 10px;
    border-radius: 3px;
  }
  .keys .turn {
    margin-left: 10px;
  }
</style>
