<script lang="ts">
  import { client } from '../client.ts';
  import { app } from '../state/app.svelte.ts';

  let names = $state<[string, string]>(['', '']);
  const start = () => {
    const players = names.some((n) => n.trim() !== '') ? names : null;
    return app.act(() => client.duel({ players }));
  };
</script>

<!-- From then on, the duel has a page of its own. -->
<p class="muted">Two people, a cube each, the same scramble. A speed mat or a smart cube starts and stops by itself. Without one, tap on the page.</p>
<form
  autocomplete="off"
  onsubmit={(e) => {
    e.preventDefault();
    void start();
  }}
>
  {#each [0, 1] as const as n (n)}
    <input type="text" aria-label="Name of player {n + 1}" placeholder="Player {n + 1}" maxlength="30" bind:value={names[n]} />
  {/each}
  <button class="button main" disabled={!app.canStart}>Duel</button>
</form>

<style>
  form {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }
  .button {
    grid-column: 1 / -1;
  }
</style>
