<script lang="ts">
  import type { Action } from '../lib/api/Action';
  import type { Face } from '../lib/api/Face';
  import type { Practice } from '../lib/api/Practice';
  import type { PracticeChoice } from '../lib/api/PracticeChoice';
  import type { PracticeSet } from '../lib/api/PracticeSet';
  import type { SolveStage } from '../lib/api/SolveStage';
  import type { PracticedCase } from '../lib/api/PracticedCase';
  import type { State } from '../lib/api/State';
  import type { TimeSummary } from '../lib/api/TimeSummary';
  import { client } from '../lib/client.ts';
  import { COLOR_NAMES, COLORS } from '../lib/cube/colors.ts';
  import { FACES, OPPOSITE } from '../lib/cube/cube.ts';
  import { schemeOf, WAYS } from '../lib/cube/scheme.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { handoverOf, lasting, STAGES, verdict } from '../lib/state/describe.ts';
  import { digits, result } from '../lib/state/times.ts';
  import CaseDrawing from '../lib/ui/CaseDrawing.svelte';
  import HeldCube from '../lib/ui/HeldCube.svelte';
  import RunningClock from '../lib/ui/RunningClock.svelte';
  import Trouble from '../lib/ui/Trouble.svelte';

  let { state: machine }: { state: State } = $props();

  const SETS: Record<PracticeSet, { name: string; about: string }> = {
    pll: { name: 'PLL', about: 'Only the last places are left.' },
    oll: { name: 'OLL', about: 'The first two layers are done.' },
    last_layer: { name: 'Last layer', about: 'The first two layers are done, with anything on top.' },
    f2l: { name: 'F2L', about: 'One pair is missing.' },
    cross: { name: 'Cross', about: 'Everything is mixed. Start with the cross.' },
  };
  const hasCases = (set: PracticeSet): set is 'pll' | 'oll' | 'f2l' => set === 'pll' || set === 'oll' || set === 'f2l';

  let practice = $state.raw<Practice | null>(null);
  let choice = $state.raw<PracticeChoice | null>(null);
  $effect(() => {
    void app.practiceRevision;
    if (!app.live) return;
    void app.load('practice', async () => {
      // What was chosen here is on its way, and counts more than what another screen says.
      await saving;
      const before = saving;
      const now = await client.practice();
      practice ??= now;
      if (saving === before) choice = now.choice;
    });
  });

  // One after the other, so that the last choice is the one that stays.
  let saving: Promise<unknown> = Promise.resolve();
  function choose(change: Partial<PracticeChoice>) {
    if (!choice) return;
    const next = (choice = { ...choice, ...change });
    saving = saving.then(() => app.act(() => client.choosePractice(next)));
  }

  const set = $derived(choice?.set ?? 'pll');
  const cases = $derived(practice && hasCases(set) ? practice[set] : []);
  const chosen = $derived(choice && hasCases(set) ? choice[set] : []);
  function toggle(id: string) {
    if (hasCases(set)) choose({ [set]: chosen.includes(id) ? chosen.filter((c) => c !== id) : [...chosen, id] });
  }
  /** The cases are drawn in the colors that the person will see on top. */
  const scheme = $derived(schemeOf(WAYS.find((w) => w.up === OPPOSITE[choice?.color ?? 'U'])));

  const run = $derived(machine.run);
  const last = $derived(machine.last_run);
  const handover = $derived(last ? handoverOf(last.action) : null);
  const made = $derived(last && last.outcome === 'done' && handover ? { run: last.id, cube: handover.cube, hold: handover.hold } : null);
  let dismissed = $state<number | null>(null);
  const failed = $derived(!run && last && last.outcome !== 'done' && last.id !== dismissed ? last : null);
  /** What the two halves of the page say belongs to the half that started the run. */
  const kind = $derived((run ?? last)?.action.kind);

  /** The run whose case somebody asked for. */
  let told = $state<number | null>(null);
  const named = $derived(made && handover && last?.action.kind === 'practice' && hasCases(last.action.set) ? handover.case : null);

  /** How long the person took for the cube that the last run left, and all their times with that case. */
  let solved = $state.raw<{ run: number; time: TimeSummary; all: PracticedCase; look: number | null } | null>(null);
  /** Longer than this, somebody did something else first. */
  const LONGEST_LOOK_MS = 60_000;
  $effect(() => {
    void app.timesRevision;
    if (!app.live || !made || !handover) return;
    const [name, id, since] = [handover.case, made.run, last!.started_at];
    void app.load('time', async () => {
      const [[time], { practice }] = await Promise.all([client.timesOfCase(name, 1), client.times(1)]);
      const all = practice.find((p) => p.case === name);
      const fresh = time && all && time.at > since ? { run: id, time, all } : null;
      const look = fresh ? ((await client.time(fresh.time.id)).look_ms ?? null) : null;
      if (id === made?.run) solved = fresh && { ...fresh, look: look !== null && look < LONGEST_LOOK_MS ? look : null };
    });
  });
  const mine = $derived(made && solved?.run === made.run ? solved : null);

  /** A smart cube times by itself. */
  const running = $derived(machine.smart_clocks.find((c) => c.phase === 'running'));

  const STOPS: Record<SolveStage, { name: string; to: string; left: string }> = {
    cross: { name: 'Cross', to: 'the cross', left: 'The pairs and the last layer are yours.' },
    one_pair: { name: 'One pair', to: 'one pair', left: 'Three pairs and the last layer are yours.' },
    two_pairs: { name: 'Two pairs', to: 'two pairs', left: 'Two pairs and the last layer are yours.' },
    three_pairs: { name: 'Three pairs', to: 'three pairs', left: 'One pair and the last layer are yours.' },
    f2l: { name: 'F2L', to: 'F2L', left: 'The last layer is yours.' },
    oll: { name: 'OLL', to: 'OLL', left: 'Only the last places are yours.' },
  };

  /** The second cube is drawn once somebody scrolls near it. */
  let near = $state(false);
  function watch(node: HTMLElement) {
    const watcher = new IntersectionObserver(([seen]) => (near ||= seen!.isIntersecting), { rootMargin: '100px' });
    watcher.observe(node);
    return () => watcher.disconnect();
  }

  const colorName = (f: Face) => COLOR_NAMES[f].toLowerCase();
  const doing = $derived.by(() => {
    if (!run) return null;
    return run.stage === 'turn' ? `Turning, ${run.steps_done} of ${run.plan?.steps.length ?? 0}` : STAGES[run.stage];
  });
</script>

{#snippet way(hold: { up: Face; front: Face })}
  Take it out like this: <strong>{colorName(hold.up)} on top, {colorName(hold.front)} in front.</strong>
{/snippet}

{#snippet timed({ time, all, look }: { time: TimeSummary; all: PracticedCase; look: number | null })}
  <strong class="time">{result(time)}</strong>
  {#if all.solves > 1 && digits(time.ms) === digits(all.best_ms ?? 0)}Your best yet.{/if}
  {#if all.average_of_5_ms !== null}
    Average of 5: {digits(all.average_of_5_ms)}
  {:else if all.best_ms !== null && digits(time.ms) !== digits(all.best_ms)}
    Best: {digits(all.best_ms)}
  {/if}
  {#if look !== null}
    <span class="look muted">First turn {digits(look).slice(0, -1)} s after you opened the machine</span>
  {/if}
{/snippet}

{#snippet below(half: Action['kind'], first: string)}
  <p class="hold" role="status">
    {#if doing && kind === half}{doing}{:else if running && made && kind === half}<strong class="time" aria-hidden="true"><RunningClock ms={running.ms} running thousandths={false} /></strong>{:else if mine && kind === half}{@render timed(mine)}{:else if made && kind === half}{@render way(made.hold)}{:else}<span class="muted">{first}</span>{/if}
  </p>
{/snippet}

{#snippet trouble(half: Action['kind'], id: string)}
  <div {id}>
    {#if failed?.problem && kind === half}
      <Trouble problem={lasting(failed.problem, failed.outcome)} title={verdict(failed)} ondismiss={() => (dismissed = failed.id)} />
    {/if}
    {#if made && !machine.machine.inputs.loop_closed}
      {#if kind === half}<p class="muted">Put it back in when you're done.</p>{/if}
    {:else if app.whyNot && !run}
      <p class="muted">{app.whyNot.message} {app.whyNot.fix ?? ''}</p>
    {/if}
  </div>
{/snippet}

<div class="page">
  <div class="row head">
    <h1>Practice</h1>
    {#if choice}
      <fieldset class="colors">
        <legend>Cross</legend>
        {#each [...FACES, null] as f (f)}
          <label title={f ? COLOR_NAMES[f] : 'Any color'}>
            <input class="sr" type="radio" name="cross" checked={choice.color === f} onchange={() => choose({ color: f })} />
            <span class={['swatch', { any: f === null }]} style:--color={f ? COLORS[f] : null}></span>
            <span class="sr">{f ? COLOR_NAMES[f] : 'Any color'}</span>
          </label>
        {/each}
      </fieldset>
    {/if}
  </div>

  {#if choice}
    <section class="block" aria-label="Cases">
      <div class="sets" role="group" aria-label="What to practice">
        {#each Object.entries(SETS) as [id, s] (id)}
          <button class="button" aria-pressed={set === id} onclick={() => choose({ set: id as PracticeSet })}>{s.name}</button>
        {/each}
      </div>

      <div class="choice">
        {#if cases.length > 0}
          <div class="cases">
            {#each cases as c (c.id)}
              <button aria-pressed={chosen.includes(c.id)} aria-label="{SETS[set].name} {c.id}" onclick={() => toggle(c.id)}>
                <CaseDrawing {set} cube={c.cube} {scheme} />
                {c.id}
              </button>
            {/each}
          </div>
        {/if}
        <p class="about muted">
          <span>
            {SETS[set].about}
            {#if cases.length > 0}
              {chosen.length > 0 ? `${chosen.length} of ${cases.length} picked.` : `All ${cases.length} cases, at random.`}
            {/if}
          </span>
          {#if chosen.length > 0}
            <button class="button small plain" onclick={() => hasCases(set) && choose({ [set]: [] })}>Use all</button>
          {/if}
        </p>
      </div>

      <div class="result">
        <div class="cube"><HeldCube {made} label="The cube" /></div>
        {@render below('practice', 'Put the cube in and tap Next.')}
        <div class="go">
          <button
            class="button main next"
            disabled={!app.canStart}
            aria-describedby="why-next"
            onclick={() => app.run({ kind: 'practice', set, cases: chosen, color: choice?.color ?? null, handover: null })}
          >
            Next
          </button>
          {#if named && mine && !run}
            <strong class="case">{named}</strong>
          {:else}
            <button class="button which" disabled={!named || run !== null} onclick={() => (told = told === last!.id ? null : last!.id)}>
              {named && !run && told === last?.id ? named : 'Which case?'}
            </button>
          {/if}
        </div>
        {@render trouble('practice', 'why-next')}
      </div>
    </section>

    <section class="block up-to" aria-labelledby="up-to">
      <div class="stops">
        <h2 id="up-to">Solve up to here</h2>
        <div class="sets" role="group" aria-label="Where to stop">
          {#each Object.entries(STOPS) as [id, s] (id)}
            <button class="button" aria-pressed={choice.stage === id} onclick={() => choose({ stage: id as SolveStage })}>{s.name}</button>
          {/each}
        </div>
        <p>{STOPS[choice.stage].left}</p>
        <button
          class="button main solve"
          disabled={!app.canStart}
          aria-describedby="why-solve"
          onclick={() => choice && app.run({ kind: 'solve_up_to', stage: choice.stage, color: choice.color, handover: null })}
        >
          Solve up to {STOPS[choice.stage].to}
        </button>
        {@render trouble('solve_up_to', 'why-solve')}
      </div>
      <div class="result">
        <div class="cube" {@attach watch}>{#if near}<HeldCube {made} label="The cube, to solve up to here" />{/if}</div>
        {@render below('solve_up_to', 'Any cube will do, however mixed.')}
      </div>
    </section>
  {:else}
    <p class="muted">Loading the cases.</p>
  {/if}
</div>

<style>
  .head {
    justify-content: space-between;
  }
  .colors {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .colors legend {
    float: left;
    padding: 0 8px 0 0;
    color: var(--muted);
  }
  .colors label {
    display: grid;
    place-items: center;
    width: 40px;
    height: 44px;
    cursor: pointer;
  }
  .swatch {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    background: var(--color);
  }
  .any {
    background: conic-gradient(#f4f2ec 0 60deg, #c8202f 0 120deg, #1f9d55 0 180deg, #f7d02c 0 240deg, #ff8a1f 0 300deg, #2458c5 0);
  }
  .colors :checked + .swatch {
    outline: 3px solid var(--ink);
    outline-offset: 3px;
  }
  .colors :focus-visible + .swatch {
    outline: 3px solid var(--accent);
    outline-offset: 3px;
  }
  .block {
    display: grid;
    grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr);
    grid-template-areas:
      'sets result'
      'choice result';
    grid-template-rows: auto 1fr;
    gap: 18px 48px;
  }
  .sets {
    grid-area: sets;
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .choice {
    grid-area: choice;
  }
  .up-to {
    grid-template-areas: 'stops result';
    grid-template-rows: none;
    padding-top: 28px;
    border-top: 1px solid var(--line);
  }
  .stops {
    grid-area: stops;
    display: grid;
    align-content: start;
    justify-items: start;
    gap: 18px;
  }
  .stops h2 {
    font-size: 1.5rem;
  }
  .stops .sets {
    grid-area: auto;
  }
  .solve {
    min-height: 60px;
    padding-inline: 28px;
    font-variation-settings: var(--wide);
    font-size: 1.2rem;
    font-weight: 800;
  }
  .up-to .cube {
    height: clamp(260px, 36dvh, 360px);
  }
  .sets [aria-pressed='true'],
  .sets [aria-pressed='true']:hover,
  .cases [aria-pressed='true'] {
    background: var(--ink);
    border-color: var(--ink);
    color: var(--base);
  }
  .cases {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(72px, 1fr));
    gap: 8px;
  }
  .cases button {
    display: grid;
    justify-items: center;
    gap: 3px;
    padding: 7px 7px 4px;
    border: 1px solid var(--line);
    border-radius: 8px;
    font-weight: 600;
    cursor: pointer;
  }
  .cases button:not([aria-pressed='true']) {
    background: transparent;
  }
  .cases button:hover:not([aria-pressed='true']) {
    background: var(--raised);
    border-color: var(--edge);
  }
  .about {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 10px;
    min-height: 44px;
    margin-top: 10px;
  }
  .result {
    grid-area: result;
    display: grid;
    align-content: start;
    gap: 12px;
  }
  .cube {
    height: clamp(280px, 44dvh, 440px);
  }
  .hold {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    align-content: center;
    justify-content: center;
    gap: 0 0.3em;
    min-height: 2.5rem;
    text-align: center;
  }
  .case {
    display: grid;
    place-items: center;
    font-size: 1.2rem;
  }
  .time {
    margin-right: 0.3em;
    font-variation-settings: var(--wide);
    font-variant-numeric: tabular-nums;
    font-size: 1.7rem;
    line-height: 1.3;
  }
  .go {
    display: grid;
    grid-template-columns: 1fr minmax(136px, auto);
    gap: 10px;
  }
  .next {
    min-height: 72px;
    font-variation-settings: var(--wide);
    font-size: 1.6rem;
    font-weight: 800;
  }
  @media (max-width: 980px) {
    .block {
      grid-template-columns: minmax(0, 1fr);
      grid-template-areas: 'sets' 'result' 'choice';
      grid-template-rows: none;
    }
    .up-to {
      grid-template-areas: 'stops' 'result';
    }
    .cube,
    .up-to .cube {
      height: 260px;
    }
    .cases {
      grid-template-columns: repeat(auto-fill, minmax(64px, 1fr));
    }
  }
  @media (max-width: 480px) {
    .page {
      gap: 14px;
      padding-top: 16px;
    }
    .block {
      gap: 12px;
    }
    .sets {
      gap: 5px;
    }
    .solve {
      width: 100%;
    }
    .sets .button {
      flex: auto;
      padding-inline: 8px;
      font-size: 0.95rem;
    }
  }
</style>
