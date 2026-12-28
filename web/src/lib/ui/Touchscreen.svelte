<script lang="ts">
  import { onMount } from 'svelte';
  import { view } from '../state/view.svelte.ts';
  import { Touchscreen } from '../touchscreen.svelte.ts';

  const screen = new Touchscreen();
  let canvas: HTMLCanvasElement;
  // The panel goes away while the machine can't be reached.
  onMount(() => {
    if (view.screenPlugged) void screen.plugIn(canvas);
    return () => screen.destroy();
  });

  function plug(into: boolean) {
    view.screenPlugged = into;
    if (into) void screen.plugIn(canvas);
    else screen.unplug();
  }

  const plugged = $derived(screen.wire === 'in' || screen.wire === 'starting');
</script>

<fieldset>
  <legend>Touchscreen</legend>
  <div class="set">
    <button class="button small" aria-pressed={plugged} disabled={screen.wire === 'starting'} onclick={() => plug(!plugged)}>
      {plugged ? 'Unplug' : 'Plug in'}
    </button>
    <p class="muted small-text" role="status">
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
      {/if}
    </p>
  </div>
  <canvas bind:this={canvas} width="800" height="480" class={{ shown: screen.shown }} aria-label="Touchscreen of the mock machine"></canvas>
</fieldset>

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
    max-width: clamp(300px, (50dvh - 80px) * 5 / 3, 800px);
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
</style>
