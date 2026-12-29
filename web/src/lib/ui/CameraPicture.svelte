<script lang="ts" module>
  import { SvelteMap } from 'svelte/reactivity';

  /** Width over height of the last picture from each camera, so that a frame keeps its size without one. */
  const shapes = new SvelteMap<string, number>();
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { CameraId } from '../api/CameraId';
  import { lastUrl, streamUrl } from '../client.ts';
  import { app } from '../state/app.svelte.ts';
  import { asleep } from '../state/describe.ts';
  import { view } from '../state/view.svelte.ts';
  import LightsButton from './LightsButton.svelte';

  export type Source = 'live' | 'short' | 'long' | 'merged';
  interface Props {
    camera: CameraId;
    source?: Source;
    children?: Snippet;
  }
  let { camera, source = 'live', children }: Props = $props();

  const name = $derived(camera === 'top' ? 'Top camera' : 'Lower camera');
  const up = $derived(camera === 'top' ? app.state?.machine.top_camera_up : app.state?.machine.lower_camera_up);
  const lit = $derived(app.state?.machine.lights_on ?? false);
  const reading = $derived(app.state?.reading?.id ?? null);

  let attempt = $state(0);
  let failed = $state(false);
  let broken = $state<string | null>(null);
  let liveReady = $state(false);
  let photoReady = $state(false);

  // Live pictures are black without the lights, so the last photo stands in for them. It waits
  // underneath while the video runs, and is there at once when the lights go off.
  const photo = $derived.by(() => {
    if (!app.live || reading === null || (source === 'live' && !up)) return null;
    const src = lastUrl(camera, source === 'live' ? 'merged' : source, reading);
    return src === broken ? null : src;
  });
  // Nobody watches a hidden page, and an open stream keeps the camera busy.
  const video = $derived(
    app.live && source === 'live' && up && lit && !view.hidden ? `${streamUrl(camera)}?n=${attempt}` : null,
  );

  // What failed before may work now: a photo after a new connection, and video once there is some again.
  $effect(() => {
    if (app.live) broken = null;
  });
  $effect(() => {
    if (!video) failed = false;
  });

  const missing = $derived.by(() => {
    if (!app.live) return 'No connection';
    if (source === 'live' && asleep(app.state)) return `${name} is off.`;
    if (source === 'live' && !up) return `${name} isn't answering. Check its cable.`;
    if (source !== 'live' && reading === null) return 'Nothing has been read yet.';
    if (source !== 'live' && photo === null) return 'This picture is gone. Read the cube again.';
    return source === 'live' && lit && failed && photo === null ? 'No picture. Trying again.' : null;
  });
  const dark = $derived(missing === null && source === 'live' && !lit && photo === null);

  function measure(img: HTMLImageElement) {
    if (img.naturalWidth > 0) shapes.set(camera, img.naturalWidth / img.naturalHeight);
  }

  function playing(img: HTMLImageElement) {
    const off = new AbortController();
    let retry: ReturnType<typeof setTimeout> | undefined;
    const ready = () => {
      if (img.naturalWidth === 0) return;
      clearInterval(look);
      measure(img);
      failed = false;
      liveReady = true;
    };
    // Browsers disagree on whether a stream ever counts as loaded, but its size is known with the first picture.
    const look = setInterval(ready, 60);
    img.addEventListener('load', ready, { signal: off.signal });
    img.addEventListener(
      'error',
      () => {
        clearInterval(look);
        failed = true;
        liveReady = false;
        retry = setTimeout(() => attempt++, 2000);
      },
      { signal: off.signal },
    );
    return () => {
      off.abort();
      clearInterval(look);
      clearTimeout(retry);
      liveReady = false;
      // Taking the address away is what ends a stream in every browser.
      img.src = 'data:,';
    };
  }

  function still(img: HTMLImageElement) {
    return () => {
      photoReady = false;
      img.removeAttribute('src');
    };
  }
</script>

<figure>
  <div class="frame" style:aspect-ratio={shapes.get(camera) ?? 16 / 9}>
    {#if photo}
      <!-- One element for every photo: the old one stays until the next has loaded. -->
      <img
        src={photo}
        alt={liveReady ? '' : `${name}, last photo`}
        class={{ ready: photoReady }}
        onload={(e) => {
          measure(e.currentTarget as HTMLImageElement);
          photoReady = true;
        }}
        onerror={() => (broken = photo)}
        {@attach still}
      />
    {/if}
    {#if video}
      {#key video}
        <img src={video} alt={liveReady ? `${name}, live` : ''} class={{ ready: liveReady }} {@attach playing} />
      {/key}
    {/if}
    {#if missing}
      <p class="missing">{missing}</p>
    {:else if dark}
      <div class="missing">
        <p>The lights are off.</p>
        <LightsButton />
      </div>
    {:else}
      {@render children?.()}
      {#if source === 'live' && photoReady && !liveReady}<span class="tag">Last photo</span>{/if}
    {/if}
  </div>
  <figcaption>{name}</figcaption>
</figure>

<style>
  .frame {
    position: relative;
    container-type: inline-size;
    overflow: hidden;
    border-radius: 4px;
    background: var(--base);
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    visibility: hidden;
  }
  img.ready {
    visibility: visible;
  }
  .missing {
    position: absolute;
    inset: 0;
    display: grid;
    align-content: center;
    justify-items: center;
    gap: 8px;
    padding: 8px;
    background: var(--base);
    color: var(--muted);
    font-size: 0.9rem;
    text-align: center;
  }
  @container (max-width: 260px) {
    .missing :global(.button) {
      min-height: 36px;
      padding: 4px 10px;
      font-size: 0.85rem;
    }
  }
  .tag {
    position: absolute;
    right: 6px;
    bottom: 6px;
    padding: 1px 7px;
    border-radius: 3px;
    background: #100f0ed9;
    color: var(--ink);
    font-size: 0.78rem;
  }
  figcaption {
    margin-top: 6px;
    color: var(--muted);
    font-size: 0.9rem;
  }
</style>
