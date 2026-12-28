<script lang="ts">
  import type { Ring } from '../api/Ring';

  let { ring, size = 14 }: { ring: Ring | null; size?: number } = $props();

  const color = $derived(ring === null ? 'dark' : ring.replace('_blink', ''));
</script>

<span class={['ring', { blink: ring?.endsWith('_blink') }]} style:--color="var(--ring-{color})" style:--size="{size}px" data-ring={ring ?? 'unknown'}></span>

<style>
  .ring {
    display: inline-block;
    flex: none;
    width: var(--size);
    height: var(--size);
    border: calc(var(--size) * 0.28) solid var(--color);
    border-radius: 50%;
  }
  .blink {
    animation: blink 1s steps(2, jump-none) infinite;
  }
  @keyframes blink {
    to {
      opacity: 0.25;
    }
  }
</style>
