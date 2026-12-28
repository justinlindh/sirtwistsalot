<script lang="ts" module>
  import { SvelteMap } from 'svelte/reactivity';

  /** Width over height of the last picture from each camera, to hold its place while none is there. */
  const shapes = new SvelteMap<string, number>();
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { CameraId } from '../api/CameraId';
  import { lastUrl, streamUrl } from '../client.ts';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';

  export type Source = 'live' | 'short' | 'long' | 'merged';
  interface Props {
    camera: CameraId;
    source?: Source;
    children?: Snippet;
  }
  let { camera, source = 'live', children }: Props = $props();

  const name = $derived(camera === 'top' ? 'Top camera' : 'Lower camera');
  const up = $derived(camera === 'top' ? app.state?.machine.top_camera_up : app.state?.machine.lower_camera_up);
  const reading = $derived(app.state?.reading?.id ?? null);
  let attempt = $state(0);
  let failed = $state(false);

  // A hidden page needs no pictures, and an open stream would keep the camera busy.
  const src = $derived.by(() => {
    if (!app.live || view.hidden) return null;
    if (source !== 'live') return reading === null ? null : lastUrl(camera, source, reading);
    return up ? `${streamUrl(camera)}?n=${attempt}` : null;
  });
  const missing = $derived.by(() => {
    if (!app.live) return 'No connection';
    if (source === 'live' && !up) return `${name} isn't answering. Check its cable.`;
    if (source !== 'live' && reading === null) return 'Nothing has been read yet.';
    return failed ? 'No picture. Trying again.' : null;
  });

  function loaded(e: Event) {
    failed = false;
    const { naturalWidth: w, naturalHeight: h } = e.currentTarget as HTMLImageElement;
    if (w > 0 && h > 0) shapes.set(camera, w / h);
  }
  let retry: ReturnType<typeof setTimeout> | undefined;
  function broke() {
    failed = true;
    clearTimeout(retry);
    retry = setTimeout(() => attempt++, 2000);
  }
  // Taking the address away is what ends a stream in every browser.
  function closing(img: HTMLImageElement) {
    return () => {
      clearTimeout(retry);
      img.src = 'data:,';
    };
  }
</script>

<figure>
  <div class="frame" style:aspect-ratio={missing ? (shapes.get(camera) ?? 16 / 9) : null}>
    {#if src}
      {#key src}
        <img {src} alt="{name}, {source === 'live' ? 'live' : 'from the last reading'}" onload={loaded} onerror={broke} {@attach closing} />
      {/key}
    {/if}
    {#if missing}
      <p class="missing">{missing}</p>
    {:else}
      {@render children?.()}
    {/if}
  </div>
  <figcaption>{name}</figcaption>
</figure>

<style>
  .frame {
    position: relative;
    overflow: hidden;
    min-height: 90px;
    border-radius: 4px;
    background: var(--base);
  }
  img {
    display: block;
    width: 100%;
    min-height: 40px;
  }
  .missing {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 12px;
    background: var(--base);
    color: var(--muted);
    font-size: 0.9rem;
    text-align: center;
  }
  figcaption {
    margin-top: 6px;
    color: var(--muted);
    font-size: 0.9rem;
  }
</style>
