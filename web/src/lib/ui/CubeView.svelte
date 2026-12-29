<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Rotation } from '../cube3d/held.ts';
  import type { CubeScene } from '../cube3d/scene.ts';
  import { TurnPlayer } from '../cube3d/player.ts';
  import { type Held, type Scheme, UPRIGHT, USUAL } from '../cube/scheme.ts';
  import { prefs } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import Net from './Net.svelte';

  interface Props {
    /** What to show. With a `player` from outside, that decides instead. */
    cube?: string | null;
    player?: TurnPlayer;
    /** How the cube is held. White up and green in front if left out. */
    scheme?: Scheme;
    /** Which of its sides are on top and in front. A change tips it over, unless it comes with other colors. */
    held?: Held;
    label: string;
    /** Called once drawing works, with a function that asks for a new picture. */
    onready?: (draw: () => void) => void;
    /** Only the cube, without anything to press. */
    bare?: boolean;
    /** How a smart cube is turned in the hand, if that is known. */
    rotation?: Rotation | null;
    /** For tests. */
    name?: string;
  }
  let { cube = null, player, scheme = USUAL, held = UPRIGHT, label, onready, bare = false, rotation = null, name = 'cube' }: Props = $props();

  const own = new TurnPlayer();
  let heldWith: Scheme | null = null;
  let host = $state<HTMLDivElement>();
  let scene = $state.raw<CubeScene | null>(null);
  let flat = $state(false);
  let back = $state(false);
  let letters = $derived(prefs.letters);
  let shownFlat = $state.raw<string | null>(null);

  onMount(() => {
    let gone = false;
    let made: CubeScene | null = null;
    void (async () => {
      try {
        const [{ CubeScene }] = await Promise.all([import('../cube3d/scene.ts'), document.fonts?.ready]);
        if (gone || !host) return;
        made = new CubeScene(host, player ?? own);
        scene = made;
        onready?.(() => made?.draw());
      } catch {
        // No WebGL. The unfolded cube shows the same thing without movement.
        flat = true;
        onready?.(() => (shownFlat = (player ?? own).latest));
      }
    })();
    return () => {
      gone = true;
      made?.dispose();
    };
  });

  $effect(() => {
    (player ?? own).still = view.still;
  });
  $effect(() => {
    if (player) return;
    own.set(cube);
    untrack(() => scene)?.draw();
    shownFlat = cube;
  });
  $effect(() => {
    scene?.setLook({ scheme, letters });
  });
  $effect(() => scene?.setRotation(rotation));

  $effect(() => {
    if (!scene) return;
    // Other colors mean another cube, or the same one lying another way, which didn't get there by tipping.
    const tips = heldWith === scheme && !view.still;
    heldWith = scheme;
    scene.hold(held.up, held.front, tips ? performance.now() : null);
  });

  // One finger or the mouse turns the view. Outside the cube itself, touch still scrolls the page.
  let dragging = $state(false);
  let last = { x: 0, y: 0 };
  function down(e: PointerEvent & { currentTarget: HTMLElement }) {
    if (e.button !== 0 || !e.isPrimary) return;
    dragging = true;
    last = { x: e.clientX, y: e.clientY };
    e.currentTarget.setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!dragging || !e.isPrimary) return;
    const speed = 5.2 / Math.max(200, host?.clientHeight ?? 0);
    scene?.turnView((e.clientX - last.x) * speed, (e.clientY - last.y) * speed);
    last = { x: e.clientX, y: e.clientY };
  }
  function keys(e: KeyboardEvent) {
    const by = { ArrowLeft: [-0.2, 0], ArrowRight: [0.2, 0], ArrowUp: [0, -0.2], ArrowDown: [0, 0.2] }[e.key];
    if (!by) return;
    e.preventDefault();
    scene?.turnView(by[0]!, by[1]!);
  }
  function flip() {
    back = !back;
    scene?.setView(back ? 'back' : 'front');
  }
</script>

<div class={['view', { flat, bare }]}>
  {#if flat}
    <div class="net"><Net cube={shownFlat} {scheme} {label} /></div>
  {:else}
    <div class={['host', { ready: scene }]} bind:this={host} data-testid={name}></div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class={['grab', { dragging }]}
      role="group"
      tabindex="0"
      aria-label="{label}. Arrow keys look around."
      onpointerdown={down}
      onpointermove={move}
      onpointerup={() => (dragging = false)}
      onpointercancel={() => (dragging = false)}
      onkeydown={keys}
    ></div>
  {/if}
  {#if !bare}
    <div class="tools">
      {#if !flat}
        <button class="button small" onclick={flip}>{back ? 'Front view' : 'Back view'}</button>
      {/if}
      <label class="check small-text">
        <input type="checkbox" checked={prefs.letters} onchange={(e) => prefs.setLetters(e.currentTarget.checked)} />
        Letters
      </label>
    </div>
  {/if}
</div>

<style>
  .view {
    position: relative;
    display: grid;
    grid-template-rows: 1fr auto;
    height: 100%;
    min-height: 0;
  }
  .host {
    position: relative;
    min-height: 0;
    overflow: hidden;
    opacity: 0;
    transition: opacity 0.25s;
  }
  .host.ready {
    opacity: 1;
  }
  .host :global(canvas) {
    position: absolute;
    inset: 0;
    display: block;
  }
  .grab {
    position: absolute;
    top: 0;
    bottom: 44px;
    left: 50%;
    aspect-ratio: 1;
    max-width: 100%;
    translate: -50% 0;
    border-radius: 50%;
    touch-action: none;
    cursor: grab;
  }
  .grab:focus-visible {
    border-radius: 50%;
    outline-offset: -4px;
  }
  .grab.dragging {
    cursor: grabbing;
  }
  .bare {
    grid-template-rows: 1fr;
  }
  .bare .grab {
    bottom: 0;
  }
  .tools {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 20px;
    min-height: 44px;
  }
  .net {
    align-self: center;
    justify-self: center;
    width: min(100%, 480px);
  }
</style>
