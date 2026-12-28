<script lang="ts">
  import { client } from '../client.ts';
  import { app } from '../state/app.svelte.ts';

  let { on = false }: { on?: boolean } = $props();
  let busy = $state(false);
  async function light() {
    busy = true;
    await app.act(() => client.lights(30));
    busy = false;
  }
</script>

<button class="button" disabled={on || busy} onclick={light}>{on ? 'Lights are on' : 'Lights on for 30 s'}</button>
