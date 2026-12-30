<script lang="ts">
  import { onMount } from 'svelte';
  import type { MockState } from '../api/MockState';
  import { view } from '../state/view.svelte.ts';
  import { windows } from '../state/windows.svelte.ts';
  import { Touchscreen } from '../touchscreen.svelte.ts';
  import MockStart from './MockStart.svelte';

  /** `own` is a window with nothing else in it. */
  let { mock, own = false }: { mock: MockState; own?: boolean } = $props();

  // svelte-ignore state_referenced_locally
  const screen = new Touchscreen(mock.power_on);
  $effect(() => screen.setPower(mock.power_on));
  let canvas: HTMLCanvasElement;
  // The panel goes away while the machine can't be reached.
  onMount(() => {
    if (own || view.screenPlugged) void screen.plugIn(canvas);
    return () => screen.destroy();
  });

  function plug(into: boolean) {
    view.screenPlugged = into;
    if (into) void screen.plugIn(canvas);
    else screen.unplug();
  }

  const plugged = $derived(screen.wire === 'in' || screen.wire === 'starting');
</script>

{#snippet status()}
  {#if screen.wire === 'missing'}
    The touchscreen's program isn't built yet. Run <code>make screen</code>, then <code>make demo</code>.
  {:else if screen.wire === 'broken'}
    The touchscreen's program didn't start. Reload the page and try again.
  {:else if screen.wire === 'replaced'}
    It is plugged in on another page now.
  {:else if screen.wire === 'starting'}
    Starting.
  {:else if screen.wire === 'out'}
    Unplugged.
  {:else if screen.wire === 'in' && !mock.power_on}
    It is dark, since the power is off.
  {/if}
{/snippet}

{#snippet picture()}
  <canvas bind:this={canvas} width="800" height="480" class={{ shown: screen.shown }} aria-label="Touchscreen of the mock machine"></canvas>
{/snippet}

{#if own}
  <div class="own">
    {@render picture()}
    {#if screen.wire !== 'in'}
      <p role="status">
        {@render status()}
        {#if screen.wire === 'replaced'}<button class="button small" onclick={() => plug(true)}>Plug in</button>{/if}
      </p>
    {/if}
  </div>
{:else}
  <fieldset>
    <legend>Touchscreen</legend>
    <div class="set">
      <button class="button small" aria-pressed={plugged} disabled={screen.wire === 'starting'} onclick={() => plug(!plugged)}>
        {plugged ? 'Unplug' : 'Plug in'}
      </button>
      <button class="button small" onclick={() => windows.detach('screen')}>Own window</button>
      <p class="muted small-text" role="status">
        {@render status()}
      </p>
    </div>
    {#if screen.shown}
      <MockStart {mock} />
    {/if}
    {@render picture()}
  </fieldset>
{/if}

<style>
  fieldset {
    flex: 1 1 100%;
    min-width: 0;
  }
  legend {
    margin-bottom: 6px;
    padding: 0;
    color: var(--muted);
    font-size: 0.9rem;
  }
  .set {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
  }
  canvas {
    display: none;
    width: 100%;
    /* All of it fits into the panel, which is about half as high as the window. */
    max-width: clamp(300px, (var(--mock-height, 50dvh) - 80px) * 5 / 3, 800px);
    height: auto;
    aspect-ratio: 800 / 480;
    margin-top: 10px;
    border-radius: 6px;
    background: #000;
    touch-action: none;
  }
  canvas.shown {
    display: block;
  }
  .own {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 12px;
    height: 100dvh;
    background: #000;
  }
  .own canvas {
    width: min(100vw, 100dvh * 800 / 480);
    max-width: none;
    margin: 0;
    border-radius: 0;
  }
  .own p {
    padding: 0 20px;
    text-align: center;
  }
</style>
