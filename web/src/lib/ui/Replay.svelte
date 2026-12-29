<script lang="ts">
  import { applyTurns, readSteps } from '../cube/cube.ts';
  import type { Held, Scheme } from '../cube/scheme.ts';
  import { TurnPlayer } from '../cube3d/player.ts';
  import { view } from '../state/view.svelte.ts';
  import CubeView from './CubeView.svelte';

  interface Props {
    /** Relative to the machine, like the steps. */
    start: string;
    scheme: Scheme;
    steps: readonly (readonly string[])[];
    /** When each step finished, in milliseconds from the first movement. */
    times: readonly number[];
    at?: number;
    /** How a person holds the cube after each step. Left out, it stays as it is. */
    holds?: readonly Held[];
    playing?: boolean;
    /** What the button says that plays it. */
    play?: string;
  }
  let { start, scheme, steps, times, at = $bindable(0), holds, playing = $bindable(false), play = 'Replay' }: Props = $props();

  const player = new TurnPlayer();
  let draw = () => {};
  const turns = $derived(readSteps(steps));
  const cubes = $derived.by(() => {
    const out = [start];
    for (const t of turns) out.push(applyTurns(out.at(-1)!, t));
    return out;
  });
  const heldAt = (step: number) => holds?.[step - 1];
  // svelte-ignore state_referenced_locally
  player.set(cubes[at]!, heldAt(at));

  let slow = $state(false);
  /** When the last turn was due. The next one counts from there, so that small delays don't add up. */
  let last: number | null = null;
  $effect(() => {
    if (!playing || view.hidden) {
      last = null;
      return;
    }
    if (at >= steps.length) {
      playing = false;
      return;
    }
    const took = (times[at] ?? 0) - (at > 0 ? (times[at - 1] ?? 0) : 0);
    const now = performance.now();
    last ??= now;
    const due = last + took * (slow ? 4 : 1);
    const timer = setTimeout(() => {
      last = due;
      turn();
    }, due - now);
    return () => clearTimeout(timer);
  });
  function go(to: number) {
    playing = false;
    at = Math.min(steps.length, Math.max(0, to));
    player.set(cubes[at]!, heldAt(at));
    draw();
  }
  function turn() {
    player.push(turns[at]!, cubes[at + 1]!, performance.now(), heldAt(at + 1));
    at++;
    draw();
  }
  function step() {
    if (at >= steps.length) return;
    playing = false;
    turn();
  }
  function toggle() {
    if (at >= steps.length) go(0);
    playing = !playing;
  }
</script>

<div class="replay">
  <div class="cube"><CubeView {player} {scheme} label="Replay" onready={(f) => { draw = f; f(); }} /></div>
  <input type="range" min="0" max={steps.length} value={at} aria-label="Place in the run" aria-valuetext="{at} of {steps.length} turns" oninput={(e) => go(Number(e.currentTarget.value))} />
  <div class="row">
    <button class="button main" onclick={toggle}>{playing ? 'Pause' : play}</button>
    <button class="button" disabled={at === 0} onclick={() => go(at - 1)}>Back</button>
    <button class="button" disabled={at >= steps.length} onclick={step}>Next</button>
    <label class="check"><input type="checkbox" bind:checked={slow} />Slowly</label>
  </div>
</div>

<style>
  .replay {
    display: grid;
    gap: 12px;
  }
  .cube {
    height: clamp(300px, 48dvh, 460px);
  }
  input[type='range'] {
    width: 100%;
    height: 32px;
    margin: 0;
    accent-color: var(--accent);
  }
  .row {
    justify-content: center;
  }
</style>
