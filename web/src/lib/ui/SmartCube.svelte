<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { SmartClock as Clock } from '../api/SmartClock';
  import type { SmartCube } from '../api/SmartCube';
  import { after, ahead, type Rotation } from '../cube3d/held.ts';
  import { applyTurns, readTurn } from '../cube/cube.ts';
  import { TurnPlayer } from '../cube3d/player.ts';
  import { client } from '../client.ts';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import CubeView from './CubeView.svelte';
  import SmartClock from './SmartClock.svelte';

  let { cube, clock }: { cube: SmartCube; clock?: Clock | undefined } = $props();

  /** The hand has already done the turn when it arrives, so the picture hurries after it. */
  const QUICK_MS = 110;
  const LOW = 15;
  const LOW_SHOWN_MS = 10_000;

  const player = new TurnPlayer(QUICK_MS);
  let draw = () => {};
  // What comes later has events of its own.
  let held = $state.raw<Rotation | null>(untrack(() => cube.held));
  let home = $state.raw<Rotation | null>(untrack(() => cube.held && ahead(cube.held)));
  const way = $derived(held && home && !cube.in_machine ? after(home, held) : null);

  const low = $derived(cube.battery !== null && cube.battery <= LOW);
  let lowShown = $state(false);
  $effect(() => {
    if (!low) return;
    lowShown = true;
    const timer = setTimeout(() => (lowShown = false), LOW_SHOWN_MS);
    return () => clearTimeout(timer);
  });

  // Also after a correction, which comes without a turn.
  $effect(() => {
    if (player.latest === cube.cube) return;
    player.set(cube.cube);
    draw();
  });
  onMount(() =>
    app.listen((event) => {
      if (event.event === 'smart_turn' && event.data.id === cube.id) {
        const turn = readTurn(event.data.turn);
        const before = player.latest;
        if (turn && !view.hidden && before !== null && applyTurns(before, [turn]) === event.data.cube) {
          player.push([turn], event.data.cube, performance.now());
        } else player.set(event.data.cube);
        draw();
      } else if (event.event === 'smart_held' && event.data.id === cube.id) {
        held = event.data.way;
        home ??= ahead(held);
      }
    }),
  );
</script>

<section aria-label="Smart cube">
  <div class="cube">
    <CubeView {player} bare rotation={way} name="smart-cube" label="The smart cube, live" onready={(f) => { draw = f; f(); }} />
  </div>
  <div class="about">
    {#if clock}<SmartClock {clock} />{/if}
    <h2>{cube.in_machine ? 'In the machine' : 'In your hand'}</h2>
    {#if !cube.in_machine}
      <button class="button main small" disabled={!app.canStart} title="The machine turns its cube along with this one" onclick={() => app.act(client.puppet)}>Puppet</button>
    {/if}
    <p class="muted small-text">{cube.model}{#if cube.battery !== null}, <span class="number charge">battery {cube.battery} %</span>{/if}</p>
    {#if lowShown}<p class="small-text" role="status">Its battery is nearly empty.</p>{/if}
    {#if way}
      <button class="button small" title="Hold it with green in front, then tap" onclick={() => (home = held && ahead(held))}>Straighten</button>
    {/if}
  </div>
</section>

<style>
  section {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .cube {
    flex: none;
    width: 132px;
    height: 132px;
  }
  .about {
    display: grid;
    justify-items: start;
    gap: 4px;
  }
  .charge {
    white-space: nowrap;
  }
  .about .button {
    margin-top: 4px;
  }
  h2 {
    font-size: 1.05rem;
  }
  /* Beside the large cube there is only room for a narrow one. */
  @media (min-width: 981px) {
    section {
      display: grid;
      justify-items: center;
      gap: 6px;
      width: 152px;
      text-align: center;
    }
    .about {
      justify-items: center;
    }
  }
</style>
