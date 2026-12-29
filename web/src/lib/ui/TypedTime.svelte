<script lang="ts">
  import { client } from '../client.ts';
  import { parseNotation } from '../cube/notation.ts';
  import { app } from '../state/app.svelte.ts';
  import { digits, readTime } from '../state/times.ts';

  let time = $state('');
  let scramble = $state('');
  let field = $state<HTMLInputElement>();
  const ms = $derived(readTime(time));
  const typed = $derived(time.trim() !== '');
  const mistake = $derived.by(() => {
    if (scramble.trim() === '') return null;
    const parsed = parseNotation(scramble);
    return parsed.ok ? null : parsed.mistake.message;
  });
  const id = $props.id();

  async function add() {
    if (ms === null || mistake !== null) return;
    const [took, turns] = [ms, scramble.trim()];
    if (!(await app.act(() => client.typeTime(took, turns || null)))) return;
    // Ready for the next one.
    [time, scramble] = ['', ''];
    field?.focus();
  }
</script>

<form
  onsubmit={(e) => {
    e.preventDefault();
    void add();
  }}
>
  <input type="text" class="time number" autocomplete="off" placeholder="Type in a time" aria-label="Type in a time" maxlength="12" bind:this={field} bind:value={time} />
  {#if typed}
    <input type="text" class="scramble" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="Scramble, if you like" aria-label="Scramble" maxlength="500" aria-invalid={mistake !== null} aria-describedby="{id}-help" bind:value={scramble} />
    <button class="button main" disabled={ms === null || mistake !== null}>{ms === null ? 'Add' : `Add ${digits(ms)}`}</button>
    <p id="{id}-help" class="muted small-text" role="status">{ms === null ? 'Write it like 20.33 or 1:02.45.' : (mistake ?? '')}</p>
  {/if}
</form>

<style>
  form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }
  .time {
    width: 160px;
  }
  .scramble {
    flex: 1 1 220px;
    width: auto;
    min-width: 0;
  }
  p {
    flex-basis: 100%;
  }
  p:empty {
    display: none;
  }
</style>
