<script lang="ts">
  import type { MockMat } from '../api/MockMat';
  import type { MockMatAction } from '../api/MockMatAction';
  import type { MockMatKind } from '../api/MockMatKind';
  import { app } from '../state/app.svelte.ts';
  import { hold } from './hold.ts';
  import RunningClock from './RunningClock.svelte';

  let { mat }: { mat: MockMat } = $props();

  const KINDS: Record<MockMatKind, string> = {
    full: 'Tells hands, start and stop',
    start_stop: 'Tells start and stop',
    time_only: 'Tells only the time',
  };

  const act = (action: MockMatAction) => app.mock({ kind: 'mat', action });
  let pads = $state<HTMLButtonElement>();
  let justPlugged = $state(false);

  function plug() {
    justPlugged = !mat.plugged;
    void act({ kind: 'plug', plugged: justPlugged });
  }
  // The space bar works at once. The mat only appears when the machine tells about it, which may be after the answer.
  $effect(() => {
    if (!justPlugged || !pads) return;
    justPlugged = false;
    pads.focus();
  });
  function reset() {
    pads?.focus();
    void act({ kind: 'reset' });
  }
  function down() {
    // A real one wants its reset button pressed before the next solve.
    if (!mat.running && mat.ms > 0) void act({ kind: 'reset' });
    void act({ kind: 'touch', hands: [true, true] });
  }
  async function up() {
    // Hands that stay down for good would be a puzzle, so letting go is worth repeating.
    if (!(await act({ kind: 'touch', hands: [false, false] }))) await act({ kind: 'touch', hands: [false, false] });
  }
  const press = hold(down, () => void up());
</script>

<fieldset class={{ plugged: mat.plugged }}>
  <legend>Speed mat</legend>
  <div class="set">
    <button class="button small" aria-pressed={mat.plugged} onclick={plug}>{mat.plugged ? 'Unplug mat' : 'Plug in mat'}</button>
    {#if mat.plugged}
      <select aria-label="What the mat tells" value={mat.kind} onchange={(e) => act({ kind: 'swap', to: e.currentTarget.value as MockMatKind, thousandths: mat.thousandths })}>
        {#each Object.entries(KINDS) as [kind, name] (kind)}<option value={kind}>{name}</option>{/each}
      </select>
      <button class="button small" onclick={() => act({ kind: 'swap', to: mat.kind, thousandths: !mat.thousandths })}>
        Counts <b>{mat.thousandths ? 'thousandths' : 'hundredths'}</b>
      </button>
      <button class="button small" aria-pressed={mat.noisy} onclick={() => act({ kind: 'noise', on: !mat.noisy })}>
        Noisy cable{#if mat.noisy}{' '}<b>on</b>{/if}
      </button>
      <button class="button small" onclick={reset}>Reset</button>
    {/if}
  </div>
  {#if mat.plugged}
    <button class="mat" bind:this={pads} aria-label="Both hands on the mat" aria-describedby="mat-how" {@attach press}>
      <span class={['pad', { on: mat.hands[0] }]}></span>
      <span class="display">
        <span class="number"><RunningClock ms={mat.ms} running={mat.running} thousandths={mat.thousandths} /></span>
        <span class="lights"><i class={{ red: mat.hands[0] && mat.hands[1] && !mat.running && !mat.ready && mat.ms === 0 }}></i><i class={{ green: mat.ready }}></i></span>
      </span>
      <span class={['pad', { on: mat.hands[1] }]}></span>
    </button>
    <p id="mat-how" class="muted small-text">Hold the mat or the space bar until it's green, and let go to start. Touch it again to stop.</p>
  {/if}
</fieldset>

<style>
  fieldset {
    flex: 1 1 250px;
  }
  .plugged {
    flex-basis: 100%;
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
    gap: 6px;
  }
  select {
    flex: 0 1 260px;
    min-width: 0;
    min-height: 36px;
    padding-block: 4px;
  }
  .set b {
    font-weight: 700;
  }
  .set .button[aria-pressed='true'] {
    background: var(--pressed);
    border-color: var(--ink);
  }
  .mat {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(116px, 1.2fr) minmax(0, 1fr);
    align-items: center;
    gap: 12px;
    width: 100%;
    max-width: 560px;
    margin: 10px 0 6px;
    padding: 12px;
    border: 0;
    border-radius: 14px;
    background: #0d2f52;
    cursor: pointer;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
  }
  .pad {
    height: 84px;
    border-radius: 12px;
    background: #f4c430;
  }
  .mat:hover .pad,
  .pad.on {
    background: #ffd95e;
  }
  .pad.on {
    box-shadow: inset 0 0 0 4px #fff3c4;
  }
  .display {
    display: grid;
    justify-items: center;
    gap: 8px;
    padding: 12px 6px;
    border-radius: 8px;
    background: #b7c4a6;
    color: #17200f;
    font-size: 1.35rem;
    font-weight: 700;
  }
  .lights {
    display: flex;
    gap: 14px;
  }
  .lights i {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: #7f8b70;
  }
  .lights .red {
    background: #c62a21;
  }
  .lights .green {
    background: #0c8f4d;
  }
</style>
