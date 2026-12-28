<script lang="ts">
  import { untrack } from 'svelte';
  import type { Action } from '../lib/api/Action';
  import type { Face } from '../lib/api/Face';
  import type { Pattern } from '../lib/api/Pattern';
  import type { Plan } from '../lib/api/Plan';
  import type { Problem } from '../lib/api/Problem';
  import type { State } from '../lib/api/State';
  import { client, problemOf, RequestError } from '../lib/client.ts';
  import { checkCube } from '../lib/cube/check.ts';
  import { COLOR_NAMES, COLORS, LETTER_COLORS } from '../lib/cube/colors.ts';
  import { applyTurns, FACES, isFace, SOLVED } from '../lib/cube/cube.ts';
  import { type Mistake, type Parsed, parseNotation } from '../lib/cube/notation.ts';
  import { toUsual, USUAL } from '../lib/cube/scheme.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { seconds } from '../lib/state/describe.ts';
  import Choice from '../lib/ui/Choice.svelte';
  import CubeView from '../lib/ui/CubeView.svelte';
  import Net from '../lib/ui/Net.svelte';
  import ScrambleBox from '../lib/ui/ScrambleBox.svelte';
  import Trouble from '../lib/ui/Trouble.svelte';
  import TurnList from '../lib/ui/TurnList.svelte';

  let { state: machine }: { state: State } = $props();

  type Way = 'type' | 'paint' | 'pattern';
  let way = $state<Way>('type');
  let meaning = $state<'set_scramble' | 'turns'>('set_scramble');
  let text = $state('');
  let painted = $state(SOLVED);
  let brush = $state<Face>('U');
  let patterns = $state.raw<Pattern[]>([]);
  let pattern = $state<string | null>(null);

  const typed = $derived(parseNotation(text));
  // The server reads the text too. If it finds a mistake that this page missed, that one is marked.
  let missed = $state.raw<{ text: string; meaning: string; mistake: Mistake } | null>(null);
  const parsed = $derived<Parsed>(typed.ok && missed?.text === text && missed.meaning === meaning ? { ok: false, mistake: missed.mistake } : typed);
  const impossible = $derived(checkCube(painted));

  /** What Go would do, or `null` while the input isn't usable. */
  const action = $derived.by((): Action | null => {
    if (way === 'type') return parsed.ok && parsed.turns.length > 0 ? { kind: meaning, text } : null;
    if (way === 'paint') return impossible ? null : { kind: 'set_state', cube: painted };
    return pattern ? { kind: 'pattern', id: pattern } : null;
  });
  const result = $derived.by((): string | null => {
    if (way === 'paint') return painted.length === 54 ? painted : null;
    if (way === 'pattern') return patterns.find((p) => p.id === pattern)?.cube ?? SOLVED;
    if (!parsed.ok) return null;
    // These turn the machine's own sides, so they are applied before the cube is held the usual way.
    if (meaning === 'turns') return machine.cube && toUsual(applyTurns(machine.cube, parsed.turns), app.scheme);
    return applyTurns(SOLVED, parsed.turns);
  });

  let plan = $state.raw<Plan | null>(null);
  let refused = $state.raw<Problem | null>(null);
  // A refusal may be over when the machine stands differently, so it's asked again then.
  let refusedIn = '';
  let again = $state(0);
  $effect(() => {
    if (refused && app.situation !== refusedIn) untrack(() => again++);
  });
  const idle = $derived(machine.run === null);
  $effect(() => {
    const wanted = action;
    // The turns depend on the cube in the machine and on how it is set up.
    void machine.cube;
    void machine.settings.version;
    void again;
    plan = null;
    refused = null;
    if (!wanted || !idle || !app.live) return;
    let old = false;
    const timer = setTimeout(async () => {
      try {
        const got = await client.preview(wanted);
        if (!old) plan = got;
      } catch (e) {
        if (old) return;
        if (e instanceof RequestError && e.at !== null && way === 'type') {
          missed = { text, meaning, mistake: { at: e.at, length: 1, message: e.problem.message } };
        } else {
          refused = problemOf(e);
          refusedIn = app.situation;
        }
      }
    }, 300);
    return () => {
      old = true;
      clearTimeout(timer);
    };
  });
  $effect(() => {
    if (app.live && way === 'pattern' && patterns.length === 0) void app.load('patterns', async () => (patterns = await client.patterns()));
  });

  function paint(sticker: number, face: Face = brush) {
    if (sticker % 9 === 4) return;
    const letters = [...painted.padEnd(54, '?').slice(0, 54)];
    letters[sticker] = face;
    painted = letters.join('');
  }
  let copied = $state(false);
  async function copy() {
    try {
      await navigator.clipboard.writeText(painted);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      // Plain HTTP has no clipboard access. The text is selected instead, ready to copy.
      document.querySelector<HTMLInputElement>('#letters')?.select();
    }
  }
  const counts = $derived(Object.fromEntries(FACES.map((f) => [f, [...painted].filter((c) => c === f).length])));
  async function go() {
    if (action && (await app.run(action))) location.hash = '#/machine';
  }
</script>

<div class="page cube">
  <div class="stack">
    <h1>Set the cube to…</h1>
    <Choice
      label="How to choose the goal"
      hideLabel
      bind:value={way}
      options={[{ value: 'type', label: 'Scramble' }, { value: 'paint', label: 'Paint' }, { value: 'pattern', label: 'Pattern' }]}
    />

    {#if way === 'type'}
      <ScrambleBox label="Scramble or turns" bind:value={text} {parsed} />
      <fieldset class="meaning">
        <legend class="sr">What to do with it</legend>
        <label>
          <input type="radio" name="meaning" value="set_scramble" bind:group={meaning} />
          <span><strong>Make this scramble</strong><br /><span class="muted">Ends as a solved cube with these turns applied, whatever the cube looks like now.</span></span>
        </label>
        <label>
          <input type="radio" name="meaning" value="turns" bind:group={meaning} />
          <span><strong>Just do these turns</strong><br /><span class="muted">Turns the machine's sides exactly as typed. R is the motor on the right.</span></span>
        </label>
      </fieldset>
    {:else if way === 'paint'}
      <fieldset class="palette">
        <legend>Color to paint with</legend>
        {#each FACES as f (f)}
          <label class={{ on: brush === f }}>
            <input class="sr" type="radio" name="brush" value={f} bind:group={brush} />
            <span class="swatch" style:background={COLORS[f]} style:color={LETTER_COLORS[f]}>{f}</span>
            <span class={['number count', { off: counts[f] !== 9 }]}>{counts[f]}<span class="sr"> {COLOR_NAMES[f]}</span></span>
          </label>
        {/each}
      </fieldset>
      <div class="verdict" aria-live="polite">
        {#if impossible}
          <Trouble problem={{ code: impossible.code, message: impossible.message, fix: null }} />
        {:else}
          <p>This is a possible cube.</p>
        {/if}
      </div>
      <div class="canvas">
        <Net cube={painted} label="Cube to paint" onpick={paint} onletter={paint} centers={false} brush marked={impossible?.stickers ?? []} />
      </div>
      <div>
        <label for="letters" class="muted">As 54 letters, in the order U R F D L B</label>
        <input
          id="letters"
          class="letters"
          type="text"
          autocomplete="off"
          autocapitalize="characters"
          spellcheck="false"
          value={painted}
          oninput={(e) => (painted = [...e.currentTarget.value.toUpperCase().replace(/\s/g, '')].map((c) => (isFace(c) ? c : '?')).join(''))}
        />
      </div>
      <div class="row">
        <button class="button" onclick={copy}>{copied ? 'Copied' : 'Copy letters'}</button>
        <button class="button" onclick={() => (painted = SOLVED)}>Solved</button>
        <button class="button" disabled={machine.cube === null} onclick={() => machine.cube && (painted = toUsual(machine.cube, app.scheme))}>Cube in the machine</button>
      </div>
      {#if machine.cube === null}<p class="muted small-text">The cube in the machine hasn't been read yet.</p>{/if}
    {:else}
      <ul class="patterns">
        {#each patterns as p (p.id)}
          <li>
            <button aria-pressed={pattern === p.id} onclick={() => (pattern = p.id)}>
              <Net cube={p.cube} label="" />
              {p.name}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <div class="stack">
    <div class="preview">
      <CubeView cube={result} label="The cube afterwards" />
    </div>
    <section class="stack plan" aria-label="Plan" aria-live="polite">
      {#if refused}
        <Trouble problem={refused} />
      {:else if plan}
        {#if plan.steps.length > 0}
          <p>
            <strong class="number">{plan.steps.flat().length} turns</strong>{#if plan.estimated_ms !== null}<span class="muted">, about {seconds(plan.estimated_ms)}</span>{/if}
          </p>
          <TurnList steps={plan.steps} label="Planned turns" />
          {#if app.scheme !== USUAL}<p class="muted small-text">These name the machine's own sides. The cube sits with {COLOR_NAMES[app.scheme.U].toLowerCase()} up and {COLOR_NAMES[app.scheme.F].toLowerCase()} in front.</p>{/if}
        {:else if plan.start !== null}
          <p>The cube already looks like this.</p>
        {:else}
          <p class="muted">The turns are worked out after the cube has been read.</p>
        {/if}
        {#if plan.note}<Trouble tone="note" problem={{ code: 'note', message: plan.note, fix: null }} />{/if}
      {:else if action}
        <p class="muted">Working out the turns.</p>
      {:else if way === 'type'}
        <p class="muted">Type a scramble to see the result.</p>
      {:else if way === 'pattern'}
        <p class="muted">Choose a pattern to see the turns.</p>
      {/if}
    </section>
    <button class="button main go" disabled={!app.canStart || action === null || refused !== null} aria-describedby="why-go" onclick={go}>Go</button>
    <p id="why-go" class="muted">
      {#if app.whyNot}
        {app.whyNot.message} {app.whyNot.fix ?? ''}
      {:else if action === null}
        {way === 'paint' ? 'Fix the cube first.' : way === 'pattern' ? 'Choose a pattern first.' : parsed.ok ? 'Type some turns first.' : 'Fix the marked mistake first.'}
      {:else if app.armedLeft === 0}
        You'll be asked to press Start on the machine.
      {/if}
    </p>
  </div>
</div>

<style>
  .cube {
    grid-template-columns: minmax(0, 1.05fr) minmax(0, 1fr);
    gap: 32px 64px;
  }
  .stack {
    gap: 22px;
  }
  .preview {
    height: clamp(300px, 46dvh, 480px);
  }
  .plan {
    min-height: 92px;
    gap: 10px;
  }
  .go {
    min-height: 60px;
    font-size: 1.25rem;
    font-weight: 700;
  }
  #why-go {
    margin-top: -12px;
    min-height: 1.45em;
  }
  .meaning {
    display: grid;
    gap: 14px;
  }
  .meaning label {
    display: flex;
    gap: 12px;
    cursor: pointer;
  }
  .meaning input {
    margin-top: 2px;
  }
  .palette {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .palette legend {
    margin-bottom: 8px;
    padding: 0;
    color: var(--muted);
  }
  .palette label {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 4px;
    cursor: pointer;
  }
  .swatch {
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    border-radius: 9px;
    font-weight: 700;
  }
  .palette .on .swatch {
    outline: 3px solid var(--ink);
    outline-offset: 2px;
  }
  .palette label:has(:focus-visible) .swatch {
    outline: 3px solid var(--ink);
    outline-offset: 5px;
  }
  .count {
    color: var(--muted);
    font-size: 0.9rem;
  }
  .count.off {
    color: var(--ink);
    font-weight: 700;
    text-decoration: underline;
  }
  .verdict {
    min-height: 3em;
  }
  .canvas {
    max-width: 540px;
  }
  .letters {
    margin-top: 6px;
    font-size: 1rem;
    letter-spacing: 0.03em;
  }
  .patterns {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 18px;
  }
  .patterns button {
    display: grid;
    gap: 8px;
    width: 100%;
    padding: 10px;
    border: 2px solid transparent;
    border-radius: var(--radius);
    background: none;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }
  .patterns button:hover {
    background: var(--raised);
  }
  .patterns button[aria-pressed='true'] {
    border-color: var(--accent);
  }
  @media (max-width: 980px) {
    .cube {
      grid-template-columns: minmax(0, 1fr);
    }
    .preview {
      height: 320px;
    }
  }
</style>
