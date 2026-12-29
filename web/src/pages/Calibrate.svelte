<script lang="ts">
  import type { CalibrationInput } from '../lib/api/CalibrationInput';
  import type { CalibrationStep } from '../lib/api/CalibrationStep';
  import type { State } from '../lib/api/State';
  import { client } from '../lib/client.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { isCalibrated, volts, whenInText } from '../lib/state/describe.ts';
  import { Latest } from '../lib/state/latest.ts';
  import Corners from '../lib/ui/Corners.svelte';

  let { state: machine }: { state: State } = $props();

  type Quads = Extract<CalibrationInput, { kind: 'corners' }>['corners'];
  const STEPS: Record<CalibrationStep, { name: string; about: string }> = {
    cutoffs: { name: 'Cutoffs', about: "Checks that the lid, the lever and the heat switch each cut the motors' power." },
    directions: { name: 'Directions', about: 'Turns each motor slowly and asks which way it went.' },
    square: { name: 'Square', about: 'Steps each motor until the camera sees its tip square, then checks a quarter turn on and back.' },
    cameras: { name: 'Cameras', about: 'Sets the focus, and lets you drag the corners of each face over the picture.' },
    colors: { name: 'Colors', about: 'Stores the six colors and the brightness of each region. Needs a solved cube.' },
    speed: { name: 'Speed', about: 'Raises the speed until a tip misses square, then suggests a profile with a margin.' },
  };

  const active = $derived(machine.calibration.active);
  const steps = $derived(machine.calibration.steps);
  const ready = $derived(isCalibrated(machine));
  const isDone = (step: CalibrationStep) => steps.some((s) => s.step === step && s.done_at !== null);
  let busy = $state(false);

  async function send(f: () => Promise<void>) {
    if (busy) return;
    busy = true;
    await app.act(f);
    busy = false;
  }
  const corners = new Latest((c: Quads) => app.act(() => client.answerCalibration('cameras', { kind: 'corners', corners: c })));
  const answer = (input: CalibrationInput) =>
    active &&
    send(async () => {
      // Saving must not overtake the last corner that was moved.
      await corners.settled();
      await client.answerCalibration(active.step, input);
    });
  let panel = $state<HTMLElement>();
  $effect(() => {
    // Bring a step into view when it opens, for people who can't see that it did.
    if (!active?.step || !panel) return;
    panel.focus({ preventScroll: true });
    panel.scrollIntoView({ block: 'nearest' });
  });
</script>

<div class="page">
  <div class="stack intro">
    <h1>Calibrate</h1>
    {#if !ready}<p>Until steps 1 to 3 are done, only the <strong>First run</strong> profile and single turns work.</p>{/if}
    {#if active}<p class="muted">{STEPS[active.step].name} is open. Finish or cancel it before you start another step.</p>{/if}
  </div>

  {#if machine.machine.switch_test_due}
    <section class="daily" aria-labelledby="daily">
      <div>
        <h2 id="daily">Test the lid and the lever today</h2>
        <p>They keep the motors off while your hands are inside. {isDone('cutoffs') ? 'Repeat' : 'Start'} Cutoffs below, and open them one at a time.</p>
      </div>
      <p class="volts number" role="status">{volts(machine.machine.inputs.motor_mv)}</p>
    </section>
  {/if}

  <ol>
    {#each steps as s, i (s.step)}
      {const open = $derived(active?.step === s.step)}
      <li class={{ open }}>
        <span class={['mark', { done: s.done_at !== null }]}>{s.done_at !== null ? '✓' : i + 1}</span>
        <div class="text">
          <h2>{STEPS[s.step].name}</h2>
          <p class="muted">{STEPS[s.step].about}</p>
          {#if s.done_at !== null}
            <p>{(s.result ?? 'Done').replace(/\.$/, '')}<span class="muted">, {whenInText(s.done_at)}</span></p>
          {:else if s.result}
            <p>Not done. {s.result.replace(/\.$/, '')}.</p>
          {/if}
          {#if s.blocked && !open}<p>{s.blocked.message} {s.blocked.fix ?? ''}</p>{/if}
        </div>
        {#if !open}
          <button class="button" disabled={busy || active !== null || s.blocked !== null} aria-label="{s.done_at === null ? 'Start' : 'Repeat'} {STEPS[s.step].name}" onclick={() => send(() => client.startCalibration(s.step))}>
            {s.done_at === null ? 'Start' : 'Repeat'}
          </button>
        {/if}
        {#if open && active}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <section class="session" aria-label="{STEPS[s.step].name}, in progress" tabindex="-1" bind:this={panel}>
            <p class="prompt" aria-live="polite">{active.prompt}</p>
            {#if active.corners}<Corners corners={active.corners} onchange={(c) => corners.push(c)} />{/if}
            <div class="row">
              {#each active.choices as c, n (c.value)}
                <button class={['button', { main: active.choices.length === 1 || (n === active.choices.length - 1 && s.step === 'cameras') || (n === 0 && s.step === 'speed') }]} disabled={busy} onclick={() => answer({ kind: 'choose', value: c.value })}>{c.label}</button>
              {/each}
              <button class="button plain" disabled={busy} onclick={() => answer({ kind: 'cancel' })}>Cancel this step</button>
            </div>
            {#if active.progress > 0}<progress max="1" value={active.progress} aria-label="Progress"></progress>{/if}
            {#if active.checks.length > 0}
              <ul>
                {#each active.checks as c (c.label)}
                  <li class={{ waiting: c.passed === null }}>
                    <span aria-hidden="true">{c.passed === null ? '·' : c.passed ? '✓' : '✕'}</span>
                    {c.label}<span class="sr">: {c.passed === null ? 'not seen yet' : c.passed ? 'passed' : 'failed'}</span>
                  </li>
                {/each}
              </ul>
            {/if}
          </section>
        {/if}
      </li>
    {/each}
  </ol>
</div>

<style>
  .page {
    max-width: 1060px;
  }
  .daily {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 8px 24px;
    padding: 4px 0 4px 18px;
    border-left: 6px solid var(--accent);
  }
  .daily > div {
    flex: 1 1 300px;
  }
  .daily p {
    margin-top: 4px;
  }
  .volts {
    font-variation-settings: 'wdth' 118;
    font-size: 1.9rem;
    font-weight: 800;
    white-space: nowrap;
  }
  ol > li {
    display: grid;
    grid-template-columns: 44px minmax(0, 1fr) auto;
    gap: 4px 18px;
    align-items: start;
    padding: 22px 0;
    border-top: 1px solid var(--line);
  }
  .mark {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border: 2px solid var(--edge);
    border-radius: 50%;
    font-weight: 700;
  }
  .mark.done {
    border-color: var(--ink);
    background: var(--ink);
    color: var(--base);
  }
  .text {
    display: grid;
    gap: 4px;
  }
  .session {
    grid-column: 2 / -1;
    display: grid;
    gap: 18px;
    margin-top: 14px;
    padding: 4px 0 4px 20px;
    border-left: 4px solid var(--accent);
  }
  .session:focus {
    outline: none;
  }
  .prompt {
    font-size: 1.35rem;
    font-weight: 600;
    line-height: 1.3;
    text-wrap: balance;
  }
  .session ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
    gap: 4px 24px;
  }
  .session li {
    display: flex;
    gap: 10px;
  }
  .session li span:first-child {
    width: 1em;
    text-align: center;
    font-weight: 700;
  }
  .session .plain {
    margin-left: -8px;
  }
  .session .button + .plain {
    margin-left: 0;
  }
  .waiting {
    color: var(--muted);
  }
  progress {
    appearance: none;
    width: 100%;
    height: 8px;
    border: 0;
    border-radius: 4px;
    overflow: hidden;
    background: var(--pressed);
  }
  progress::-webkit-progress-bar {
    background: var(--pressed);
  }
  progress::-webkit-progress-value {
    background: var(--accent);
  }
  progress::-moz-progress-bar {
    background: var(--accent);
  }
  @media (max-width: 640px) {
    ol > li {
      grid-template-columns: 40px minmax(0, 1fr);
      gap: 4px 14px;
    }
    ol > li > .button {
      grid-column: 2;
      justify-self: start;
      margin-top: 8px;
    }
    .session {
      grid-column: 1 / -1;
      padding-left: 14px;
    }
  }
</style>
