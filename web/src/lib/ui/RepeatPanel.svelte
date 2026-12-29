<script lang="ts">
  import type { RepeatPace } from '../api/RepeatPace';
  import { client } from '../client.ts';
  import { applyTurns, SOLVED } from '../cube/cube.ts';
  import { parseNotation } from '../cube/notation.ts';
  import { app } from '../state/app.svelte.ts';
  import { digits, readTime } from '../state/times.ts';

  let { onbeat }: { onbeat: () => void } = $props();

  let name = $state('');
  let scramble = $state('');
  let turns = $state('');
  let time = $state('');
  let pace = $state<RepeatPace>('real');
  const PACES: [RepeatPace, string][] = [['real', 'Real time'], ['quarter', 'Slow motion'], ['double', 'Twice as fast']];
  const id = $props.id();

  const ms = $derived(readTime(time));
  const both = $derived([parseNotation(scramble), parseNotation(turns)] as const);
  /** Why nothing can be done with this yet, or something about it that may be meant. */
  const said = $derived.by(() => {
    const [first, then] = both;
    if (!first.ok) return `Scramble: ${first.mistake.message}`;
    if (!then.ok) return `Turns: ${then.mistake.message}`;
    if (time.trim() !== '' && ms === null) return 'Write the time like 9.80 or 1:02.45.';
    if (turns.trim() === '') return '';
    const whole = parseNotation(`${scramble}\n${turns}`);
    return whole.ok && applyTurns(SOLVED, whole.turns) !== SOLVED ? "These turns don't end in a solved cube." : '';
  });
  const known = $derived(both[0].ok && scramble.trim() !== '');
  const whole = $derived(known && both[1].ok && turns.trim() !== '' && ms !== null);
  const who = $derived(name.trim() || 'A solve');

  const watch = () => app.run({ kind: 'repeat', name: who, scramble, turns, total_ms: ms, pace });
  const own = () => app.run({ kind: 'repeat', name: who, scramble, turns: null, total_ms: null, pace: 'real' });
  async function beat() {
    if (ms !== null && (await app.act(() => client.beat({ name: who, scramble, ms })))) onbeat();
  }
  function example() {
    [name, scramble, time] = ['An example', "R U2 F' L D2 B' R2 U' F L2", '9.80'];
    turns = "x2 L2 B' D M2 L2 x2 F U2 Rw' x B D2 R'";
  }
</script>

<label>Whose solve <input type="text" maxlength="60" autocomplete="off" bind:value={name} /></label>
<label>Scramble <input type="text" autocomplete="off" autocapitalize="off" spellcheck="false" aria-invalid={!both[0].ok} aria-describedby="{id}-said" bind:value={scramble} /></label>
<label>Turns <textarea rows="3" autocomplete="off" autocapitalize="off" spellcheck="false" aria-invalid={!both[1].ok} aria-describedby="{id}-said" bind:value={turns}></textarea></label>
<div class="row">
  <label class="time">Time <input type="text" class="number" inputmode="decimal" autocomplete="off" maxlength="12" bind:value={time} /></label>
  <label class="grow">Pace
    <select bind:value={pace}>
      {#each PACES as [value, label] (value)}<option {value}>{label}</option>{/each}
    </select>
  </label>
</div>
<p id="{id}-said" class="muted said" role="status">{said}</p>
<div class="buttons">
  <button class="button main" disabled={!whole || !app.canStart} onclick={watch}>Watch it</button>
  <button class="button" disabled={!known || !app.canStart} onclick={own}>The machine's way</button>
  <button class="button" disabled={!known || ms === null || !app.canStart} onclick={beat}>Beat {ms === null ? 'it' : digits(ms)}</button>
  {#if app.state?.mock}<button class="button" onclick={example}>Fill in an example</button>{/if}
</div>

<style>
  label {
    display: grid;
    gap: 4px;
    font-weight: 600;
  }
  textarea {
    width: 100%;
    resize: vertical;
  }
  .row {
    align-items: end;
  }
  .time {
    width: 110px;
  }
  .grow {
    flex: 1;
  }
  .said:empty {
    display: none;
  }
  .buttons {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
</style>
