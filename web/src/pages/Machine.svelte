<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Pattern } from '../lib/api/Pattern';
  import type { Plan } from '../lib/api/Plan';
  import type { State } from '../lib/api/State';
  import { client } from '../lib/client.ts';
  import { FACES, writeTurn } from '../lib/cube/cube.ts';
  import { pretty, spoken } from '../lib/cube/notation.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { view } from '../lib/state/view.svelte.ts';
  import { isSecret } from '../lib/state/duel.ts';
  import { writtenDone } from '../lib/state/race.ts';
  import { isCalibrated, lasting, runTitle, seconds, STAGES, TIPS, verdict } from '../lib/state/describe.ts';
  import CameraPicture from '../lib/ui/CameraPicture.svelte';
  import LiveCube from '../lib/ui/LiveCube.svelte';
  import Net from '../lib/ui/Net.svelte';
  import DuelPanel from '../lib/ui/DuelPanel.svelte';
  import DuelView from '../lib/ui/DuelView.svelte';
  import PuppetView from '../lib/ui/PuppetView.svelte';
  import RacePanel from '../lib/ui/RacePanel.svelte';
  import SmartCube from '../lib/ui/SmartCube.svelte';
  import SpeedPicker from '../lib/ui/SpeedPicker.svelte';
  import Trouble from '../lib/ui/Trouble.svelte';
  import TurnList from '../lib/ui/TurnList.svelte';

  let { state: machine }: { state: State } = $props();

  type Panel = 'scramble' | 'pattern' | 'turns' | 'race' | 'duel' | null;
  let panel = $state<Panel>(null);
  const racing = $derived(machine.race.now !== null && machine.race.now.phase !== 'done');
  // A race that begins elsewhere shows here, unless something else is open.
  $effect(() => {
    if (racing) untrack(() => (panel ??= 'race'));
  });
  /** Somebody may want the machine for something else between two rounds. */
  const dueling = $derived(machine.duel !== null && (isSecret(machine.duel) || machine.run === null));
  const puppet = $derived(machine.run?.action.kind === 'puppet');
  const timing = $derived.by(() => {
    if (puppet) return false;
    if (machine.duel && dueling) return true;
    return panel === 'race' && (machine.race.now?.phase === 'ready' || machine.race.now?.phase === 'going');
  });
  $effect(() => {
    view.timing = timing;
    return () => (view.timing = false);
  });
  let scramble = $state.raw<Plan | null>(null);
  let picking = $state(false);
  let patterns = $state.raw<Pattern[]>([]);
  let dismissed = $state<number | null>(null);

  const run = $derived(machine.run);
  const smart = $derived(machine.smart_cubes.connected[0]);
  const turnsBy = $derived(run?.action.kind === 'repeat' ? run.action.turns_by : null);
  const last = $derived(machine.last_run);
  const steps = $derived(run?.plan?.steps ?? []);
  /** A solve that somebody wrote down is shown in their own turns. */
  const written = $derived(run?.plan?.written ?? []);
  const done = $derived(run?.plan && written.length > 0 ? writtenDone(run.plan, run.steps_done) : 0);
  const blocked = $derived(run ? null : app.whyNot);
  const cutShort = $derived(!run && last && last.outcome !== 'done' && last.id !== dismissed ? last : null);
  const notice = $derived(!run && last?.outcome === 'done' && last.problem && last.id !== dismissed ? last : null);
  const why = $derived(app.whyNot ? app.whyNot.message : null);
  const calibrated = $derived(isCalibrated(machine));
  const tips = $derived(TIPS[machine.machine.tips]);

  /** Steps of the last finished run stay in view until the next one starts. */
  let lastSteps = $state.raw<string[][]>([]);
  let lastDone = $state(0);
  $effect(() => {
    // A new run clears the list, so a run that never got a plan doesn't show older turns.
    if (run) [lastSteps, lastDone] = [run.plan?.steps ?? [], run.steps_done];
  });
  const times = $derived(run?.times ?? last?.times ?? null);

  onMount(() => {
    if (!machine.run && machine.last_run) {
      client.run(machine.last_run.id).then((d) => {
        if (lastSteps.length === 0) [lastSteps, lastDone] = [d.steps, d.step_ms.length];
      }, () => {});
    }
  });

  async function another() {
    picking = true;
    await app.act(async () => (scramble = await client.preview({ kind: 'scramble', cube: null })));
    picking = false;
  }
  function open(next: Panel) {
    panel = next;
    if (next === 'scramble') void another();
    if (next === 'pattern' && patterns.length === 0) void app.act(async () => (patterns = await client.patterns()));
  }
  async function go(action: Parameters<typeof app.run>[0]) {
    if (await app.run(action)) panel = null;
  }
</script>

{#snippet time(label: string, ms: number | null | undefined)}
  <div>
    <dt>{label}</dt>
    <dd class="number">{ms === null || ms === undefined ? '–' : seconds(ms)}</dd>
  </div>
{/snippet}

{#if run && puppet}
  <h1 class="sr">Machine</h1>
  <PuppetView {run} hand={machine.smart_cubes.connected.find((c) => !c.in_machine)} />
{:else if machine.duel && dueling}
  <h1 class="sr">Machine</h1>
  <DuelView duel={machine.duel} run={machine.run} />
{:else}
<div class="machine">
  <h1 class="sr">Machine</h1>

  <section class="actions" aria-label="Actions">
    <div class={['first', { open: panel !== null && !run }]}>
      {#if run}
        <div class="now">
          <p class="big">{#if run.countdown}<span class="number">{run.countdown}</span>{:else}{STAGES[run.stage]}{/if}{#if run.stage === 'turn'}{' '}<span class="number">{run.steps_done} of {steps.length}</span>{/if}</p>
          {#if run.plan?.timing && run.stage === 'turn'}
            <p class="clock number">{seconds(app.turnTime)}{#if run.plan.timing.limited}{' '}<span class="muted">of {seconds(run.plan.timing.total_ms)}, as fast as it goes</span>{/if}</p>
            {#if written.length > 0}
              <p>{written[done]?.text ? pretty(written[done].text) : ''} <span class="muted">Motors: {(steps[run.steps_done] ?? []).map(pretty).join(' and ')}</span></p>
            {/if}
          {:else}
            <p class="muted">{runTitle(run)}{run.preparing ? ', the scramble first' : ''}, <span class="number">{seconds(app.runTime)}</span></p>
          {/if}
          {#if turnsBy}<p class="muted">Turns by <strong>{turnsBy}</strong></p>{/if}
          <progress max={Math.max(1, steps.length)} value={run.steps_done} aria-label="Turns done"></progress>
        </div>
      {:else}
        <button class="solve" disabled={!app.canStart} aria-describedby="why" onclick={() => app.run({ kind: 'solve' })}>Solve</button>
        <div id="why" class="why">
          {#if blocked}
            <Trouble problem={blocked} tone="note">
              {#if machine.mock && machine.mock.cube === null}
                <button class="button small demo" onclick={() => app.mock({ kind: 'demo' })}>Play the demo</button>
              {/if}
            </Trouble>
          {:else}
            <p class="muted">Or press Start on the machine.</p>
          {/if}
        </div>
        {#if machine.machine.notice}<Trouble problem={machine.machine.notice} tone="note" />{/if}
        {#if cutShort?.problem && cutShort.problem.message !== blocked?.message}
          <Trouble problem={lasting(cutShort.problem, cutShort.outcome)} title={verdict(cutShort)} ondismiss={() => (dismissed = cutShort.id)}>
            {#if machine.reading?.problem}<a href="#/cameras">Look at the stickers</a>{/if}
          </Trouble>
        {:else if notice?.problem}
          <Trouble problem={notice.problem} tone="note" ondismiss={() => (dismissed = notice.id)} />
        {/if}
      {/if}
    </div>

    {#if panel === null}
      <div class="others">
        <button class="button" disabled={!app.canStart} onclick={() => open('scramble')}>Scramble</button>
        <a class="button" href="#/cube">Set to…</a>
        <button class="button" onclick={() => open('pattern')}>Pattern</button>
        <button class="button" onclick={() => open('turns')}>Turn faces</button>
      </div>
      <div class="games" role="group" aria-label="Play">
        <button onclick={() => open('race')}><strong>Race it</strong><span>You against the machine</span></button>
        <button onclick={() => open('duel')}><strong>Duel</strong><span>Two people, one scramble</span></button>
      </div>
    {:else}
      <div class="panel">
        <div class="row head">
          <h2>{{ scramble: 'Scramble', pattern: 'Pattern', turns: 'Turn faces', race: 'Race the machine', duel: 'Duel' }[panel]}</h2>
          <button class="button small" onclick={() => (panel = null)}>Back</button>
        </div>
        {#if panel === 'scramble'}
          <div class="sequence" aria-live="polite" aria-busy={picking}>
            {#if scramble?.scramble}
              <TurnList steps={scramble.scramble.split(' ').map((t) => [t])} label="Scramble" />
            {:else}
              <p class="muted">{picking ? 'Picking one' : 'No scramble yet.'}</p>
            {/if}
          </div>
          <div class="row">
            <button class="button" disabled={picking} onclick={another}>Another</button>
            <button class="button main grow" disabled={!app.canStart || picking || !scramble} onclick={() => scramble && go(scramble.action)}>Go</button>
          </div>
        {:else if panel === 'pattern'}
          <ul class="patterns">
            {#each patterns as p (p.id)}
              <li>
                <button disabled={!app.canStart} onclick={() => go({ kind: 'pattern', id: p.id })}>
                  <Net cube={p.cube} label="" />
                  {p.name}
                </button>
              </li>
            {/each}
          </ul>
        {:else if panel === 'race'}
          <RacePanel race={machine.race} />
        {:else if panel === 'duel'}
          <DuelPanel />
        {:else}
          <div class="faces">
            {#each FACES as face (face)}
              {#each [1, 3, 2] as const as quarters (quarters)}
                {const turn = $derived({ face, quarters })}
                <button class="button" disabled={!app.canStart} aria-label={spoken(turn)} onclick={() => app.run({ kind: 'turns', text: writeTurn(turn) })}>
                  {pretty(writeTurn(turn))}
                </button>
              {/each}
            {/each}
          </div>
        {/if}
        {#if why}<p class="muted">{why}</p>{/if}
      </div>
    {/if}

    <div class="row setup">
      <SpeedPicker settings={machine.settings} disabled={run !== null} onlyFirst={!calibrated} />
    </div>
    <p class="tips">{tips.name}, {tips.use}</p>
    {#if run}<p class="small-text muted">The speed can change again after the run.</p>{/if}
    {#if !calibrated}
      <p class="small-text muted">Faster speeds come after steps 1 to 3 of calibration. <a href="#/calibrate">Calibrate</a></p>
    {/if}
  </section>

  <div class={['show', { with: smart }]}>
    <section class="stage" aria-label="Cube">
      <LiveCube />
    </section>
    {#if smart}
      <div class="smart">{#key smart.id}<SmartCube cube={smart} clock={machine.smart_clocks.find((c) => c.id === smart.id)} />{/key}</div>
    {/if}

    <section class="strip" aria-label="Turns">
      {#if run}
        {#if written.length > 0}
          <TurnList steps={written.map((t) => [t.text])} {done} active={run.stage === 'turn'} />
        {:else if steps.length > 0}
          <TurnList {steps} done={run.steps_done} active={run.stage === 'turn'} />
        {:else}
          <p class="muted">The turns appear here once the cube has been read.</p>
        {/if}
      {:else if last}
        <p class="verdict">{verdict(last)} <a href="#/history/{last.id}">See this run</a></p>
        {#if lastSteps.length > 0}<TurnList steps={lastSteps} done={lastDone} />{/if}
      {:else}
        <p class="muted">Nothing has run yet. The turns of a run appear here.</p>
      {/if}
      {#if times}
        <dl>
          {@render time('Read', times.read_ms)}
          {@render time('Plan', times.plan_ms)}
          {@render time('Turn', times.turn_ms)}
          {@render time('Check', times.check_ms)}
        </dl>
      {/if}
    </section>

  </div>

  <section class="cameras" aria-label="Cameras">
    <CameraPicture camera="top" />
    <CameraPicture camera="lower" />
  </section>
</div>
{/if}


<style>
  .machine {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(380px, 460px);
    grid-template-rows: auto 1fr;
    grid-template-areas:
      'show actions'
      'show cameras';
    gap: 0 48px;
    max-width: 1480px;
    margin: 0 auto;
    padding: 20px var(--gutter) 40px;
  }
  .actions {
    grid-area: actions;
    display: grid;
    align-content: start;
    gap: 20px;
    padding-top: 12px;
  }
  .show {
    grid-area: show;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-content: start;
  }
  .stage {
    height: clamp(380px, 64dvh, 720px);
  }
  /* Beside the large cube, which makes room for it. */
  .with {
    grid-template-columns: 160px minmax(0, 1fr);
    grid-template-areas: 'smart stage' 'strip strip';
    column-gap: 16px;
  }
  .with .stage {
    grid-area: stage;
  }
  .with .strip {
    grid-area: strip;
  }
  .smart {
    grid-area: smart;
  }
  .strip {
    display: grid;
    align-content: start;
    gap: 14px;
    margin-top: 16px;
    padding-top: 18px;
    border-top: 1px solid var(--line);
  }
  .cameras {
    grid-area: cameras;
    display: grid;
    grid-template-columns: 1fr 1fr;
    align-content: start;
    gap: 14px;
    margin-top: 24px;
  }
  .first {
    display: grid;
    align-content: start;
    gap: 14px;
    min-height: 168px;
  }
  .solve {
    min-height: 108px;
    border: 0;
    border-radius: 8px;
    background: var(--accent);
    color: var(--on-accent);
    font-variation-settings: 'wdth' 125;
    font-size: 2.6rem;
    font-weight: 800;
    letter-spacing: -0.02em;
    cursor: pointer;
  }
  .solve:hover:not(:disabled) {
    background: var(--accent-hover);
  }
  .solve:active:not(:disabled) {
    translate: 0 1px;
  }
  .solve:disabled {
    background: var(--raised);
    color: #918a7e;
    cursor: not-allowed;
  }
  .now {
    display: grid;
    align-content: center;
    justify-items: start;
    gap: 8px;
    min-height: 168px;
  }
  .big {
    font-variation-settings: 'wdth' 122;
    font-size: 2rem;
    font-weight: 800;
    letter-spacing: -0.02em;
    line-height: 1.1;
  }
  .clock {
    font-size: 1.6rem;
    font-weight: 700;
  }
  .clock .muted {
    font-size: 1rem;
    font-weight: 400;
  }
  progress {
    appearance: none;
    width: 100%;
    height: 8px;
    margin-top: 8px;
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
  .demo {
    margin-top: 8px;
  }
  /* What can be done with the cube, in one quiet row. */
  .others {
    display: grid;
    grid-template-columns: repeat(4, auto);
    gap: 8px;
  }
  .others .button {
    padding-inline: 4px;
    font-size: 0.95rem;
    white-space: nowrap;
  }
  /* What can be played. */
  .games {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .games button {
    display: grid;
    gap: 2px;
    padding: 12px 14px;
    border: 0;
    border-radius: 8px;
    background: var(--raised);
    color: var(--ink);
    text-align: left;
    cursor: pointer;
  }
  .games button:hover {
    background: var(--pressed);
  }
  .games strong {
    font-variation-settings: 'wdth' 118;
    font-size: 1.2rem;
    font-weight: 800;
  }
  .games span {
    color: var(--muted);
    font-size: 0.9rem;
  }
  .panel {
    display: grid;
    gap: 14px;
    padding: 18px 0;
    border-block: 1px solid var(--line);
  }
  .head {
    justify-content: space-between;
  }
  .sequence {
    min-height: 66px;
  }
  .grow {
    flex: 1;
  }
  .patterns {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
    gap: 16px 14px;
  }
  .patterns button {
    display: grid;
    gap: 6px;
    width: 100%;
    padding: 6px;
    border: 0;
    border-radius: var(--radius);
    background: none;
    font-size: 0.9rem;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }
  .patterns button:hover:not(:disabled) {
    background: var(--raised);
  }
  .patterns button:disabled {
    color: #918a7e;
    cursor: not-allowed;
  }
  .faces {
    display: grid;
    grid-template-columns: repeat(6, 1fr);
    grid-template-rows: repeat(3, auto);
    grid-auto-flow: column;
    gap: 8px;
  }
  .faces .button {
    padding-inline: 0;
    font-size: 1.1rem;
  }
  .setup {
    flex-wrap: nowrap;
    gap: 28px;
  }
  .tips {
    margin-top: -8px;
  }
  .verdict {
    font-size: 1.15rem;
    font-weight: 700;
  }
  .verdict a {
    margin-left: 10px;
    font-size: 0.95rem;
    font-weight: 600;
  }
  dl {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 28px;
  }
  dl div {
    display: flex;
    gap: 8px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    font-weight: 600;
  }

  @media (max-width: 980px) {
    .machine {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: none;
      grid-template-areas: 'actions' 'show' 'cameras';
      padding-top: 8px;
    }
    .first,
    .now {
      min-height: 146px;
    }
    .first.open {
      min-height: 0;
    }
    .solve {
      min-height: 92px;
      font-size: 2.3rem;
    }
    .stage {
      height: min(92vw, 460px);
      margin-top: 12px;
    }
    .with {
      grid-template-columns: minmax(0, 1fr);
      grid-template-areas: 'smart' 'stage' 'strip';
    }
    .smart {
      margin-top: 16px;
    }
  }
</style>
