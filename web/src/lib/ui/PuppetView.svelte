<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { RunProgress } from '../api/RunProgress';
  import type { SmartCube } from '../api/SmartCube';
  import { between } from '../cube/cube.ts';
  import { TurnPlayer } from '../cube3d/player.ts';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import CameraPicture from './CameraPicture.svelte';
  import CubeView from './CubeView.svelte';

  /**
   * The cube in the hand and the one that follows it, both with white up and green in front. Below them the
   * cameras show the real one turning.
   */
  let { run, hand }: { run: RunProgress; hand: SmartCube | undefined } = $props();

  /** The hand has already done the turn when it arrives, so the picture hurries after it. */
  const QUICK_MS = 110;
  /** A turn or two that is done at once is no news. */
  const PATIENCE_MS = 350;

  const players = { hand: new TurnPlayer(QUICK_MS), inside: new TurnPlayer() };
  const draw = { hand: () => {}, inside: () => {} };
  function show(which: 'hand' | 'inside', cube: string | null) {
    const player = players[which];
    const before = player.latest;
    if (before === cube) return;
    const turns = before === null || cube === null || view.hidden ? null : between(before, cube);
    if (turns) player.push(turns, cube!, performance.now());
    else player.set(cube);
    draw[which]();
  }
  // Both also change without a turn: at the beginning, and after some were lost.
  $effect(() => show('inside', run.puppet?.cube ?? null));
  $effect(() => show('hand', hand?.cube ?? null));
  onMount(() =>
    app.listen((event) => {
      if (event.event === 'smart_turn' && event.data.id === hand?.id) show('hand', event.data.cube);
    }),
  );

  const behind = $derived(run.puppet?.behind);
  const alike = $derived(behind === 0);
  /** It has been behind for a while. */
  let trails = $state(untrack(() => !alike));
  $effect(() => {
    if (alike) {
      trails = false;
      return;
    }
    const timer = setTimeout(() => (trails = true), PATIENCE_MS);
    return () => clearTimeout(timer);
  });
</script>

{#snippet cube(which: 'hand' | 'inside', title: string)}
  <figure>
    <div class="cube"><CubeView player={players[which]} bare name="puppet-{which}" label={title} onready={(f) => { draw[which] = f; f(); }} /></div>
    <figcaption>
      <h2>{title}</h2>
      {#if which === 'inside'}
        <p class="muted number" role="status">
          {#if alike || !trails}<span class="alike"><span aria-hidden="true">✓</span><span class="sr">Both are alike</span></span>
          {:else if behind}{behind} {behind === 1 ? 'turn' : 'turns'} behind
          {:else if run.puppet}Finding the way
          {:else}Looking at the cube{/if}
        </p>
      {/if}
    </figcaption>
  </figure>
{/snippet}

<section aria-label="Puppet">
  <div class="words">
    <p class="title">Puppet</p>
    <p>Turn the cube in your hand. This ends by itself after half a minute without a turn.</p>
  </div>
  <div class="pair">
    {@render cube('hand', 'In your hand')}
    {@render cube('inside', 'In the machine')}
  </div>
  <div class="cameras">
    <CameraPicture camera="top" />
    <CameraPicture camera="lower" />
  </div>
</section>

<style>
  section {
    display: grid;
    gap: 20px;
    max-width: 1480px;
    margin: 0 auto;
    padding: 28px var(--gutter);
  }
  .title {
    font-variation-settings: 'wdth' 122;
    font-size: 2rem;
    font-weight: 800;
    letter-spacing: -0.02em;
    line-height: 1.1;
  }
  .words {
    display: grid;
    gap: 6px;
  }
  .pair,
  .cameras {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 28px;
  }
  /* The cubes, the pictures and all words fit on the page without scrolling. */
  .cameras {
    --high: max(150px, calc((100dvh - 350px) * 0.6));
    grid-template-columns: repeat(2, minmax(0, calc(var(--high) * 16 / 9)));
    justify-content: center;
  }
  figure {
    min-width: 0;
    margin: 0;
  }
  .cube {
    height: max(130px, calc((100dvh - 350px) * 0.4));
  }
  /* As high with a word below as without one, so that nothing moves. */
  figcaption {
    display: flex;
    align-items: baseline;
    justify-content: center;
    gap: 12px;
    min-height: 34px;
  }
  h2 {
    font-size: 1.15rem;
  }
  .alike {
    color: var(--ring-green);
    font-weight: 700;
  }
  /* On a phone the pictures are one below the other. */
  @media (max-width: 700px) {
    section {
      gap: 8px;
      padding-block: 12px 0;
    }
    .title {
      font-size: 1.5rem;
    }
    .words {
      font-size: 0.95rem;
      gap: 2px;
    }
    .pair {
      gap: 8px;
    }
    figcaption {
      gap: 6px;
    }
    h2 {
      font-size: 1rem;
      white-space: nowrap;
    }
    .cameras {
      --high: max(120px, calc((100dvh - 412px) * 0.35));
      grid-template-columns: minmax(0, calc(var(--high) * 16 / 9));
      gap: 6px;
    }
    .cube {
      height: max(110px, calc((100dvh - 412px) * 0.3));
    }
  }
</style>
