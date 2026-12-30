<script lang="ts">
  import type { MockStartTrouble } from '../api/MockStartTrouble';
  import type { MockState } from '../api/MockState';
  import { app } from '../state/app.svelte.ts';

  /** Starts the mock machine anew, which is best seen on its touchscreen. */
  let { mock }: { mock: MockState } = $props();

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
</script>

<div class="set">
  <button class="button small" onclick={offAndOn}>Switch off and on</button>
  <button class="button small" disabled={!mock.pi_on} onclick={() => app.mock({ kind: 'restart_pi' })}>Restart Pi</button>
  <button class="button small" disabled={!mock.pi_on} onclick={() => app.mock({ kind: 'shut_down_pi' })}>Shut down Pi</button>
  <select aria-label="How the next start goes" value={mock.start_trouble ?? ''} onchange={(e) => setTrouble(e.currentTarget.value)}>
    <option value="">The next start works</option>
    {#each Object.entries(TROUBLES) as [key, name] (key)}<option value={key}>{name}</option>{/each}
  </select>
</div>

<style>
  .set {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
    margin-top: 8px;
  }
  select {
    width: auto;
    min-width: 0;
    min-height: 36px;
    padding-block: 4px;
  }
</style>
