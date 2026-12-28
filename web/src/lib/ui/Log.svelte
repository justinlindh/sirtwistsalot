<script lang="ts">
  import type { LogLine } from '../api/LogLine';

  let { lines, label, follow = false }: { lines: readonly LogLine[]; label: string; follow?: boolean } = $props();

  let box: HTMLElement;
  let atEnd = true;
  // Stays at the newest line unless someone has scrolled up to read.
  $effect(() => {
    void lines.length;
    if (follow && atEnd) box.scrollTop = box.scrollHeight;
  });
  const time = (at: number) => new Date(at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit', hourCycle: 'h23' });
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div class={['log', { follow }]} role={follow ? 'log' : 'region'} aria-label={label} aria-live="off" tabindex="0" bind:this={box} onscroll={() => (atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < 30)}>
  {#each lines as l, i (i)}
    <p class={l.level}>
      <span class="number muted">{time(l.at)}</span>
      <span class="level">{l.level}</span>
      <span class="muted">{l.source}</span>
      <span class="text">{l.text}</span>
    </p>
  {:else}
    <p class="muted">Nothing here.</p>
  {/each}
</div>

<style>
  .log {
    padding: 12px 14px;
    border-radius: 4px;
    background: var(--base);
    font-size: 0.9rem;
    overflow-x: auto;
  }
  .follow {
    height: 340px;
    overflow-y: auto;
  }
  p {
    display: grid;
    grid-template-columns: 76px 46px 64px minmax(0, 1fr);
    gap: 10px;
    padding: 2px 0;
  }
  p:only-child:not([class*='info'], [class*='warn'], [class*='error'], [class*='debug']) {
    display: block;
  }
  .warn .level,
  .error .level {
    font-weight: 700;
  }
  .error .level {
    color: var(--ring-red);
  }
  .text {
    overflow-wrap: anywhere;
  }
  @media (max-width: 640px) {
    p {
      grid-template-columns: auto auto 1fr;
      gap: 0 10px;
      padding: 5px 0;
    }
    .text {
      grid-column: 1 / -1;
    }
  }
</style>
