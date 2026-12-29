<script lang="ts">
  import type { SmartCubeName } from '../api/SmartCubeName';
  import type { SmartCubes } from '../api/SmartCubes';
  import { client } from '../client.ts';
  import { app } from '../state/app.svelte.ts';

  let { cubes }: { cubes: SmartCubes } = $props();

  const none = $derived(cubes.connected.length + cubes.known.length + cubes.nearby.length === 0);
  const all = $derived([...cubes.connected, ...cubes.known, ...cubes.nearby]);
  /** Two of a kind can only be told apart by what they call themselves. */
  const title = (c: SmartCubeName) => (all.filter((o) => o.model === c.model).length > 1 ? `${c.model} (${c.name})` : c.model);
  const tell = (id: string, order: 'take' | 'forget' | 'solved') => app.act(() => client.smartCube(id, order));
</script>

{#snippet line(cube: SmartCubeName, how: string, orders: ['take' | 'forget' | 'solved', string][])}
  <li>
    <div>
      <p><strong>{title(cube)}</strong></p>
      <p class="muted small-text">{how}</p>
    </div>
    <div class="row">
      {#each orders as [order, label] (order)}
        <button class="button small" aria-label="{title(cube)}: {label}" onclick={() => tell(cube.id, order)}>{label}</button>
      {/each}
    </div>
  </li>
{/snippet}

{#if !cubes.radio && cubes.connected.length === 0}
  <p class="muted">The machine has no Bluetooth right now, so it can't hear smart cubes. Everything else works.</p>
{:else if none}
  <p class="muted">Turn a side of a GAN smart cube, and it connects by itself.</p>
{/if}
{#if !none}
  <ul>
    {#each cubes.connected as cube (cube.id)}
      {@render line(cube, cube.in_machine ? 'In the machine' : 'Connected', [['solved', "It's solved now"], ['forget', 'Forget']])}
    {/each}
    {#each cubes.known as cube (cube.id)}
      {@render line(cube, 'Asleep or away. Turn a side to wake it.', [['forget', 'Forget']])}
    {/each}
    {#each cubes.nearby as cube (cube.id)}
      {@render line(cube, 'Awake nearby', [['take', 'Use this one']])}
    {/each}
  </ul>
{/if}

<style>
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 20px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }
</style>
