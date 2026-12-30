<script lang="ts">
  import { onMount } from 'svelte';
  import type { Face } from '../api/Face';
  import type { Filament } from '../api/Filament';
  import type { MockFault } from '../api/MockFault';
  import type { MockScenario } from '../api/MockScenario';
  import type { MockModel } from '../api/MockModel';
  import type { MockSmartAction } from '../api/MockSmartAction';
  import type { MockState } from '../api/MockState';
  import { client } from '../client.ts';
  import { COLOR_NAMES } from '../cube/colors.ts';
  import { WAYS } from '../cube/scheme.ts';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import { windows } from '../state/windows.svelte.ts';
  import Edge from './Edge.svelte';
  import { hold } from './hold.ts';
  import MockMat from './MockMat.svelte';
  import MockStart from './MockStart.svelte';
  import Ring from './Ring.svelte';
  import Touchscreen from './Touchscreen.svelte';

  /** `own` fills a window of its own. */
  let { mock, own = false }: { mock: MockState; own?: boolean } = $props();
  let panel = $state<HTMLElement>();
  const height = $derived(own || view.mockHeight === null ? null : `${view.mockHeight}px`);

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

  /** Every way to put a cube in, by its colors. The empty one lets the mock pick. */
  const ways = WAYS.map((w) => ({ key: w.up + w.front, ...w }));
  let way = $state('');
  const colors = (w: { up: Face; front: Face }) => `${COLOR_NAMES[w.up].toLowerCase()} up, ${COLOR_NAMES[w.front].toLowerCase()} in front`;
  function put(scrambled: boolean) {
    const w = ways.find((w) => w.key === way);
    void app.mock({ kind: 'put_cube', scrambled, up: w?.up ?? null, front: w?.front ?? null });
  }

  const FILAMENTS: Record<Filament, string> = {
    as_drawn: 'orange or yellow',
    black: 'matte black',
    white: 'matte white',
    avocado_green: 'avocado green',
    violet: 'violet',
    baby_blue: 'baby blue',
    clear_blue: 'translucent blue',
    black_abs: 'black ABS',
  };
  const tipsInReach = $derived(mock.cube === null && !mock.lid_closed && !mock.lever_closed);

  const FAULTS: { label: string; fault: MockFault }[] = [
    { label: 'Stall Right', fault: { kind: 'stall_motor', face: 'R' } },
    { label: 'Trip driver', fault: { kind: 'driver_fault' } },
    { label: 'Blow MOTORS fuse', fault: { kind: 'motor_fuse' } },
    { label: 'Stick motor switch', fault: { kind: 'switch_stuck' } },
    { label: 'Unplug top camera', fault: { kind: 'camera_unplugged', camera: 'top' } },
    { label: 'Cover top camera', fault: { kind: 'camera_covered', camera: 'top' } },
    { label: 'Dim lights', fault: { kind: 'dim_lights' } },
    { label: 'Cut lights', fault: { kind: 'dead_lights' } },
    { label: 'Misread sticker', fault: { kind: 'misread_sticker', index: 2 } },
    { label: 'Odd left tip', fault: { kind: 'odd_tip', face: 'L' } },
    { label: 'Freeze Pi link', fault: { kind: 'link_frozen' } },
    { label: 'Unplug Bluetooth', fault: { kind: 'no_bluetooth' } },
  ];
  const isOn = (fault: MockFault) =>
    mock.faults.some((f) => f.kind === fault.kind && (f.kind !== 'stall_motor' || fault.kind !== 'stall_motor' || f.face === fault.face));

  const MODELS: { model: MockModel; name: string }[] = [
    { model: 'gan_i3', name: 'GAN i3' },
    { model: 'gan_i_carry4', name: 'GAN i Carry 4' },
  ];
  let model = $state<MockModel>('gan_i3');
  let smartTurns = $state("R U R' U'");
  const smart = $derived(mock.smart.find((s) => s.model === model));
  const how = $derived(!smart ? 'in its box' : `${smart.in_machine ? 'in the machine' : 'in the hand'}, ${smart.connected ? 'connected' : smart.awake ? 'awake' : 'asleep'}`);
  const withSmart = (act: MockSmartAction) => app.mock({ kind: 'smart_cube', model, act });

  // The Pico takes a very short press for a bouncing contact, and a key can be that quick.
  const SHORTEST_PRESS_MS = 100;
  let pressedAt = 0;
  async function letGo() {
    await new Promise((resolve) => setTimeout(resolve, pressedAt + SHORTEST_PRESS_MS - performance.now()));
    // A lost release would leave the button down for good, so it is worth repeating.
    if (!(await app.mock({ kind: 'start', pressed: false }))) await app.mock({ kind: 'start', pressed: false });
  }
  const press = hold(
    () => {
      pressedAt = performance.now();
      void app.mock({ kind: 'start', pressed: true });
    },
    () => void letGo(),
  );
</script>

<section id="mock" aria-labelledby="mock-title" class={{ own, sized: height !== null }} style:--mock-height={own ? '100dvh' : height} bind:this={panel}>
  {#if !own}<Edge {panel} />{/if}
  <div class="head">
    <h2 id="mock-title">Mock machine</h2>
    <button class="button main small" onclick={() => app.mock({ kind: 'demo' })}>Demo</button>
    {#if own}
      <button class="button small aside" onclick={() => windows.bringBack('mock')}>Back into the page</button>
    {:else if windows.open.mock}
      <button class="button small aside" onclick={() => (view.mockOpen = false)}>Close</button>
    {:else}
      <button class="button small aside" onclick={() => windows.detach('mock')}>Own window</button>
      <button class="button small" onclick={() => (view.mockOpen = false)}>Close</button>
    {/if}
  </div>

  {#if windows.open.mock && !own}
    <p class="away">It has a window of its own. <button class="button small" onclick={() => windows.bringBack('mock')}>Bring it back</button></p>
  {:else}
    <div class="body">
      <div class="start">
        <!-- The click comes with letting go, after the press has had its answer. -->
        <button data-keeps-message class={['press', { blink: app.state?.machine.ring.endsWith('_blink') }]} style:--color="var(--ring-{(app.state?.machine.ring ?? 'dark').replace('_blink', '')})" {@attach press}>
          START
        </button>
        <p class="muted small-text">Tap to solve.<br />Hold to scramble.<br />Press to stop.</p>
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
          <button class="button small" aria-pressed={mock.power_on} onclick={() => app.mock({ kind: 'power', on: !mock.power_on })}>
            Power <b>{mock.power_on ? 'on' : 'off'}</b>
          </button>
          <button class="button small" disabled={!tipsInReach} aria-describedby="tips-reach" onclick={() => app.mock({ kind: 'fit_tips', tips: mock.tips === 'claw' ? 'corner' : 'claw' })}>
            Swap tips <b>{mock.tips === 'claw' ? 'robot' : 'standard'}</b>
          </button>
          <label class="filament">
            Printed in
            <select
              disabled={!tipsInReach}
              aria-describedby="tips-reach"
              value={mock.filament}
              onchange={(e) => app.mock({ kind: 'tip_filament', filament: e.currentTarget.value as Filament })}
            >
              {#each Object.entries(FILAMENTS) as [value, name] (value)}<option {value}>{name}</option>{/each}
            </select>
          </label>
        </div>
        <div class="set">
          <button class="button small" aria-pressed={mock.away} onclick={() => app.mock({ kind: 'carry', away: !mock.away })}>
            {mock.away ? 'Take it home' : 'Take it somewhere else'}
          </button>
        </div>
        <p class="muted small-text">Somewhere else it knows no Wi-Fi. The password of every made-up network is <b>speedcube</b>.</p>
        {#if !tipsInReach}<p id="tips-reach" class="muted small-text">To swap the tips, take the cube out and leave everything open.</p>{/if}
      </fieldset>

      <fieldset>
        <legend>Cube: {mock.cube === null ? 'none' : colors(mock)}</legend>
        <div class="set">
          <button class="button small" disabled={mock.cube === null} onclick={() => app.mock({ kind: 'take_cube' })}>Take out</button>
          <button class="button small" onclick={() => put(false)}>Put in solved</button>
          <button class="button small" onclick={() => put(true)}>Put in scrambled</button>
          <select aria-label="Which way round to put it in" bind:value={way}>
            <option value="">Any way round</option>
            {#each ways as w (w.key)}<option value={w.key}>{colors(w)}</option>{/each}
          </select>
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

      <MockMat mat={mock.mat} />

      {#if app.state?.mode.mock_smart_cubes}
        <fieldset>
          <legend>Smart cube: {how}</legend>
          <form
            class="set"
            onsubmit={(e) => {
              e.preventDefault();
              if (smartTurns.trim()) void withSmart({ kind: 'turn', text: smartTurns });
            }}
          >
            <select aria-label="Which smart cube" bind:value={model}>
              {#each MODELS as m (m.model)}<option value={m.model}>{m.name}</option>{/each}
            </select>
            <input type="text" aria-label="Turns of the smart cube" autocapitalize="characters" autocomplete="off" spellcheck="false" bind:value={smartTurns} />
            <button class="button small" disabled={smart?.in_machine}>Turn it</button>
          </form>
          <div class="set">
            {#if model === 'gan_i3'}<button class="button small" onclick={() => withSmart({ kind: 'hold' })}>Hold another way</button>{/if}
            <button class="button small" disabled={smart?.in_machine} onclick={() => withSmart({ kind: 'put_in' })}>Put it in</button>
            <button class="button small" disabled={!smart?.awake} onclick={() => withSmart({ kind: 'sleep' })}>Fall asleep</button>
            <button class="button small" disabled={!smart?.connected} onclick={() => withSmart({ kind: 'cut_off' })}>Cut it off</button>
            <button class="button small" aria-pressed={smart?.loses_packets ?? false} onclick={() => withSmart({ kind: 'lose_packets', on: !smart?.loses_packets })}>
              Lose packets{#if smart?.loses_packets}<b>on</b>{/if}
            </button>
            <button class="button small" onclick={() => withSmart({ kind: 'confuse' })}>Confuse it</button>
            <button class="button small" onclick={() => withSmart({ kind: 'battery', percent: (smart?.battery ?? 80) > 15 ? 8 : 80 })}>
              Battery <b>{smart?.battery ?? 80} %</b>
            </button>
          </div>
        </fieldset>
      {/if}

      <fieldset>
        <legend>Network</legend>
        <div class="set"><button class="button small" onclick={() => app.act(client.mockFamous)}>New famous solve</button></div>
      </fieldset>

      {#if app.state?.mode.mock_screen && windows.open.screen}
        <fieldset>
          <legend>Touchscreen: in its own window</legend>
          <div class="set"><button class="button small" onclick={() => windows.bringBack('screen')}>Bring it back</button></div>
          <MockStart {mock} />
        </fieldset>
      {:else if app.state?.mode.mock_screen}
        <Touchscreen {mock} />
      {/if}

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

      <!-- Used the least, so it's folded away, unless one is on. -->
      <details open={mock.faults.length > 0}>
        <summary>Faults</summary>
        <div class="set">
          {#each FAULTS as { label, fault } (label)}
            <button class="button small" aria-pressed={isOn(fault)} onclick={() => app.mock({ kind: 'fault', fault, on: !isOn(fault) })}>
              {label}{#if isOn(fault)}<b>on</b>{/if}
            </button>
          {/each}
          <button class="button small" disabled={!mock.power_on} onclick={() => app.mock({ kind: 'power', on: false })}>Cut power now</button>
        </div>
      </details>
    </div>
  {/if}
  <p class="sr" role="status"><Ring ring={app.state?.machine.ring ?? null} /> Ring: {(app.state?.machine.ring ?? 'unknown').replace('_', ' ')}</p>
</section>

<style>
  section {
    position: sticky;
    bottom: 0;
    z-index: 9;
    display: flex;
    flex-direction: column;
    max-height: min(52dvh, 520px);
    border-top: 2px dashed var(--ink);
    background: var(--base);
  }
  section.sized {
    height: var(--mock-height);
    max-height: calc(100dvh - 130px);
  }
  section.own {
    height: 100dvh;
    max-height: none;
    padding-top: 12px;
    border-top: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 16px;
    flex: none;
    padding: 0 var(--gutter) 12px;
  }
  .aside {
    margin-left: auto;
  }
  .away {
    padding: 0 var(--gutter) 18px;
  }
  .body {
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 0 var(--gutter) 18px;
    display: flex;
    flex-wrap: wrap;
    gap: 18px 36px;
  }
  .filament {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  details {
    flex-basis: 100%;
  }
  summary {
    padding: 4px 0;
    color: var(--muted);
    font-size: 0.9rem;
    cursor: pointer;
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
    section:not(.own) {
      position: fixed;
      right: 0;
      bottom: calc(61px + env(safe-area-inset-bottom));
      left: 0;
      max-height: 50dvh;
    }
    section.sized {
      max-height: calc(100dvh - 200px);
    }
  }
</style>
