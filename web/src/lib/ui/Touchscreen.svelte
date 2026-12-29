<script lang="ts">
  import { onMount } from 'svelte';
  import type { MockStartTrouble } from '../api/MockStartTrouble';
  import type { MockState } from '../api/MockState';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import { Touchscreen } from '../touchscreen.svelte.ts';

  let { mock }: { mock: MockState } = $props();

  // svelte-ignore state_referenced_locally
  const screen = new Touchscreen(mock.power_on);
  $effect(() => screen.setPower(mock.power_on));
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

  const TROUBLES: Record<MockStartTrouble, string> = {
    pi_slow: 'Raspberry Pi is slow',
    pi_silent: 'Raspberry Pi says nothing',
    card_slow: 'Memory card is slow',
    card_fails: 'Memory card fails',
    card_silent: 'Silent at the memory card',
    program_slow: 'Program is slow',
    program_fails: 'Program fails',
    program_silent: 'Silent at the program',
    motors_slow: 'Motors are slow',
    motors_missing: 'Motors are missing',
    cameras_slow: 'Cameras are slow',
    cameras_missing: 'A camera is missing',
  };
  const setTrouble = (key: string) => app.mock({ kind: 'start_trouble', trouble: key in TROUBLES ? (key as MockStartTrouble) : null });
  /** Long enough to see that the screen goes dark. */
  const OFF_MS = 700;
  async function offAndOn() {
    await app.mock({ kind: 'power', on: false });
    await new Promise((resolve) => setTimeout(resolve, OFF_MS));
    // Otherwise the motors' drivers may not have noticed.
    await app.mock({ kind: 'drain' });
    await app.mock({ kind: 'power', on: true });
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
      {:else if screen.wire === 'in' && !mock.power_on}
        It is dark, since the power is off.
      {/if}
    </p>
  </div>
  {#if screen.shown}
    <div class="set">
      <button class="button small" onclick={offAndOn}>Switch off and on</button>
      <button class="button small" disabled={!mock.pi_on} onclick={() => app.mock({ kind: 'restart_pi' })}>Restart Pi</button>
      <button class="button small" disabled={!mock.pi_on} onclick={() => app.mock({ kind: 'shut_down_pi' })}>Shut down Pi</button>
      <select aria-label="How the next start goes" value={mock.start_trouble ?? ''} onchange={(e) => setTrouble(e.currentTarget.value)}>
        <option value="">The next start works</option>
        {#each Object.entries(TROUBLES) as [key, name] (key)}<option value={key}>{name}</option>{/each}
      </select>
    </div>
  {/if}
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
  .set + .set {
    margin-top: 8px;
  }
  select {
    width: auto;
    min-width: 0;
    min-height: 36px;
    padding-block: 4px;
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
