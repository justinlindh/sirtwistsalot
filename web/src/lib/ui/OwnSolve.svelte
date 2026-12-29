<script lang="ts">
  import type { SolveCheck } from '../api/SolveCheck';
  import { client, type TypedSolve } from '../client.ts';
  import { parseNotation } from '../cube/notation.ts';
  import { app } from '../state/app.svelte.ts';
  import { readTime } from '../state/times.ts';
  import ScrambleBox from './ScrambleBox.svelte';

  let { onadded }: { onadded: (id: string) => void } = $props();

  const PAUSE_MS = 200;
  let [player, time, by, scramble, turns] = $state(['', '', '', '', '']);
  const ms = $derived(readTime(time));
  const typed = $derived<TypedSolve>({ player, ms, scramble, turns, turns_by: by });

  // The machine checks it, a moment after the last key. A slow old answer is dropped.
  let check = $state.raw<SolveCheck | null>(null);
  $effect(() => {
    const solve = { ...typed };
    if (!app.live) return;
    let old = false;
    const timer = setTimeout(async () => {
      const said = await client.checkSolve(solve).catch(() => null);
      if (!old) check = said;
    }, PAUSE_MS);
    return () => {
      old = true;
      clearTimeout(timer);
      // What was right before may not be any more.
      if (check?.solved) check = null;
    };
  });
  const parsed = $derived([parseNotation(scramble), parseNotation(turns)] as const);
  const readable = $derived(parsed.every((p) => p.ok));
  const mistyped = $derived(time.trim() !== '' && ms === null);
  const ready = $derived(check?.solved === true && ms !== null);

  let adding = $state(false);
  async function add() {
    if (!ready || adding) return;
    adding = true;
    const solve = { ...typed };
    await app.act(async () => onadded(await client.addSolve(solve)));
    adding = false;
  }
  const id = $props.id();
</script>

<form
  autocomplete="off"
  onsubmit={(e) => {
    e.preventDefault();
    void add();
  }}
>
  <h2>Add a solve</h2>
  <p class="muted">One of your own, or one that you found. It stays on this machine.</p>
  <ScrambleBox label="Scramble" parsed={parsed[0]} bind:value={scramble} />
  <ScrambleBox label="Turns" byHand parsed={parsed[1]} bind:value={turns} />
  <div class="two">
    <label>Time<input type="text" class="number" inputmode="decimal" placeholder="21.70" maxlength="12" aria-invalid={mistyped} aria-describedby="{id}-said" bind:value={time} /></label>
    <label>Solved by<input type="text" placeholder="You" maxlength="80" bind:value={player} /></label>
    <label>Turns worked out by<input type="text" placeholder="If it's somebody else's work" maxlength="80" bind:value={by} /></label>
  </div>
  <p id="{id}-said" class={{ good: ready }} role="status">
    {#if !readable}
      Correct the marked place first.
    {:else if mistyped}
      Write the time like 20.33 or 1:02.45.
    {:else}
      {check?.message ?? ''}
    {/if}
  </p>
  <div class="row"><button class="button main" disabled={!ready || adding}>Add it</button></div>
</form>

<style>
  form {
    display: grid;
    gap: 16px;
    max-width: 640px;
  }
  .two {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 180px), 1fr));
    gap: 14px;
  }
  label {
    display: grid;
    align-content: start;
    gap: 6px;
    font-weight: 600;
  }
  input {
    font-weight: 400;
  }
  [role='status'] {
    min-height: 1.45em;
    font-weight: 600;
  }
  .good {
    color: var(--ring-green);
  }
</style>
