<script lang="ts">
  import { app } from './lib/state/app.svelte.ts';
  import type { Part } from './lib/state/windows.svelte.ts';
  import MockPanel from './lib/ui/MockPanel.svelte';
  import Touchscreen from './lib/ui/Touchscreen.svelte';
  import Trouble from './lib/ui/Trouble.svelte';

  /** A window that holds one part of the mock panel. */
  let { part }: { part: Part } = $props();

  const mock = $derived(app.state?.mock ?? null);
</script>

<svelte:head><title>{part === 'mock' ? 'Mock machine' : 'Touchscreen'} · Sir Twists-a-Lot</title></svelte:head>
<svelte:window onkeydowncapture={(e) => { if (e.key === 'Escape' && !e.repeat) void app.stop(); }} />

{#if mock && part === 'screen'}
  <!-- It stays while the connection is lost, like a real one. -->
  <Touchscreen {mock} own />
{:else if mock && app.live}
  {#if app.notice}
    <div class="notice" role={app.notice.tone === 'wrong' ? 'alert' : 'status'}>
      <Trouble problem={app.notice.problem} tone={app.notice.tone} ondismiss={() => app.clear()} />
    </div>
  {/if}
  <MockPanel {mock} own />
{:else}
  <p class="empty muted">{app.state && !mock ? 'This machine is real, so it has no mock panel.' : 'Connecting to the machine.'}</p>
{/if}

<style>
  .notice {
    padding: 12px var(--gutter);
    border-bottom: 1px solid var(--line);
    background: var(--base);
  }
  .empty {
    display: grid;
    place-items: center;
    min-height: 100dvh;
    padding: var(--gutter);
    text-align: center;
  }
</style>
