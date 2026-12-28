<script lang="ts">
  import { onMount } from 'svelte';
  import type { MockFault } from '../api/MockFault';
  import type { MockScenario } from '../api/MockScenario';
  import type { MockState } from '../api/MockState';
  import { client } from '../client.ts';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import { hold } from './hold.ts';
  import Ring from './Ring.svelte';

  let { mock }: { mock: MockState } = $props();

  let scenarios = $state.raw<MockScenario[]>([]);
  let scenario = $state('');
  let byHand = $state('');
  const chosen = $derived(scenarios.find((s) => s.id === scenario));

  onMount(() => {
    client.scenarios().then(
      (list) => {
        scenarios = list;
        scenario = list[0]?.id ?? '';
      },
      () => {},
    );
  });

  const FAULTS: { label: string; fault: MockFault }[] = [
    { label: 'Stall Right', fault: { kind: 'stall_motor', face: 'R' } },
    { label: 'Trip driver', fault: { kind: 'driver_fault' } },
    { label: 'Stick motor switch', fault: { kind: 'switch_stuck' } },
    { label: 'Unplug top camera', fault: { kind: 'camera_unplugged', camera: 'top' } },
    { label: 'Dim lights', fault: { kind: 'dim_lights' } },
    { label: 'Misread sticker', fault: { kind: 'misread_sticker', index: 2 } },
    { label: 'Freeze Pi link', fault: { kind: 'link_frozen' } },
  ];
  const isOn = (fault: MockFault) =>
    mock.faults.some((f) => f.kind === fault.kind && (f.kind !== 'stall_motor' || fault.kind !== 'stall_motor' || f.face === fault.face));

  const press = hold(
    () => void app.mock({ kind: 'start', pressed: true }),
    // A lost release would leave the button down for good, so it is worth repeating.
    () => void app.mock({ kind: 'start', pressed: false }).then((ok) => ok || app.mock({ kind: 'start', pressed: false })),
  );
</script>

<section id="mock" aria-labelledby="mock-title">
  <div class="head">
    <h2 id="mock-title">Mock machine</h2>
    <button class="button main small" onclick={() => app.mock({ kind: 'demo' })}>Demo</button>
    <button class="button small close" onclick={() => (view.mockOpen = false)}>Close</button>
  </div>

  <div class="body">
    <div class="start">
      <button class={['press', { blink: app.state?.machine.ring.endsWith('_blink') }]} style:--color="var(--ring-{(app.state?.machine.ring ?? 'dark').replace('_blink', '')})" {@attach press}>
        START
      </button>
      <p class="muted small-text">Tap to solve.<br />Hold to scramble.</p>
    </div>

    <fieldset>
      <legend>Hands</legend>
      <div class="set">
        <button class="button small" aria-pressed={mock.lid_closed} onclick={() => app.mock({ kind: 'lid', closed: !mock.lid_closed })}>
          Lid <b>{mock.lid_closed ? 'closed' : 'open'}</b>
        </button>
        <button class="button small" aria-pressed={mock.lever_closed} onclick={() => app.mock({ kind: 'lever', closed: !mock.lever_closed })}>
          Lever <b>{mock.lever_closed ? 'in' : 'out'}</b>
        </button>
        <button class="button small" aria-pressed={mock.heat_tripped} onclick={() => app.mock({ kind: 'heat', tripped: !mock.heat_tripped })}>
          Heat <b>{mock.heat_tripped ? 'tripped' : 'ok'}</b>
        </button>
        <button class="button small" aria-pressed={mock.stop_pressed} onclick={() => app.mock({ kind: 'stop_button', pressed: !mock.stop_pressed })}>
          Red button <b>{mock.stop_pressed ? 'pressed' : 'released'}</b>
        </button>
        <button class="button small" aria-pressed={mock.power_on} onclick={() => app.mock({ kind: 'power', on: !mock.power_on })}>
          Power <b>{mock.power_on ? 'on' : 'off'}</b>
        </button>
      </div>
    </fieldset>

    <fieldset>
      <legend>Cube {mock.cube === null ? '(none)' : mock.loaded_wrong ? '(rotated)' : ''}</legend>
      <div class="set">
        <button class="button small" disabled={mock.cube === null} onclick={() => app.mock({ kind: 'take_cube' })}>Take out</button>
        <button class="button small" onclick={() => app.mock({ kind: 'put_cube', scrambled: false, wrong_way: false })}>Put in solved</button>
        <button class="button small" onclick={() => app.mock({ kind: 'put_cube', scrambled: true, wrong_way: false })}>Put in scrambled</button>
        <button class="button small" onclick={() => app.mock({ kind: 'put_cube', scrambled: true, wrong_way: true })}>Put in rotated</button>
      </div>
      <form
        class="set"
        onsubmit={(e) => {
          e.preventDefault();
          if (byHand.trim()) void app.mock({ kind: 'turn_by_hand', text: byHand });
        }}
      >
        <input type="text" aria-label="Turns to make by hand" placeholder="R U2 F'" autocapitalize="characters" autocomplete="off" spellcheck="false" bind:value={byHand} />
        <button class="button small">Turn by hand</button>
      </form>
    </fieldset>

    <fieldset>
      <legend>Faults</legend>
      <div class="set">
        {#each FAULTS as { label, fault } (label)}
          <button class="button small" aria-pressed={isOn(fault)} onclick={() => app.mock({ kind: 'fault', fault, on: !isOn(fault) })}>
            {label}{#if isOn(fault)}<b>on</b>{/if}
          </button>
        {/each}
        <button class="button small" disabled={!mock.power_on} onclick={() => app.mock({ kind: 'power', on: false })}>Cut power now</button>
      </div>
    </fieldset>

    <fieldset>
      <legend>Scenario and speed</legend>
      <div class="set scenario">
        <select aria-label="Scenario" bind:value={scenario}>
          {#each scenarios as s (s.id)}<option value={s.id}>{s.name}</option>{/each}
        </select>
        <button class="button small" disabled={!chosen} onclick={() => app.mock({ kind: 'scenario', id: scenario })}>Play</button>
      </div>
      {#if chosen}<p class="muted small-text about">{chosen.about}</p>{/if}
      <div class="set speeds" role="group" aria-label="Speed of the mock">
        {#each [0.5, 1, 2, 5] as factor (factor)}
          <button class="button small" aria-pressed={mock.speed === factor} onclick={() => app.mock({ kind: 'speed', factor })}>{factor}×</button>
        {/each}
      </div>
    </fieldset>
  </div>
  <p class="sr" role="status"><Ring ring={app.state?.machine.ring ?? null} /> Ring: {(app.state?.machine.ring ?? 'unknown').replace('_', ' ')}</p>
</section>

<style>
  section {
    position: sticky;
    bottom: 0;
    z-index: 9;
    max-height: min(52dvh, 520px);
    overflow-y: auto;
    overscroll-behavior: contain;
    border-top: 2px dashed var(--ink);
    background: var(--base);
    padding: 12px var(--gutter) 18px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-bottom: 12px;
  }
  .close {
    margin-left: auto;
  }
  .body {
    display: flex;
    flex-wrap: wrap;
    gap: 18px 36px;
  }
  .start {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .press {
    width: 88px;
    height: 88px;
    border: 9px solid var(--color);
    border-radius: 50%;
    background: var(--raised);
    font-weight: 800;
    font-size: 0.85rem;
    cursor: pointer;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
  }
  .press:active {
    background: var(--pressed);
  }
  .press:focus-visible {
    border-radius: 50%;
  }
  .blink {
    animation: blink 1s steps(2, jump-none) infinite;
  }
  @keyframes blink {
    to {
      border-color: var(--line);
    }
  }
  fieldset {
    flex: 1 1 250px;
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
  .set + .set {
    margin-top: 8px;
  }
  .set input,
  .set select {
    flex: 1 1 130px;
    width: auto;
    min-width: 0;
    min-height: 36px;
    padding-block: 4px;
  }
  .set b {
    font-weight: 700;
  }
  .button[aria-pressed='true'] {
    background: var(--pressed);
    border-color: var(--ink);
  }
  .scenario {
    flex-wrap: nowrap;
  }
  .about {
    margin: 6px 0 8px;
  }
  @media (max-width: 860px) {
    section {
      position: fixed;
      right: 0;
      bottom: calc(61px + env(safe-area-inset-bottom));
      left: 0;
      max-height: 50dvh;
    }
  }
</style>
