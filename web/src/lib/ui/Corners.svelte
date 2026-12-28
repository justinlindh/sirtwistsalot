<script lang="ts">
  import type { CameraId } from '../api/CameraId';
  import { FACE_NAMES } from '../cube/colors.ts';
  import { FACES } from '../cube/cube.ts';
  import CameraPicture from './CameraPicture.svelte';

  type Quad = [[number, number], [number, number], [number, number], [number, number]];
  interface Props {
    corners: readonly Quad[];
    onchange: (corners: Quad[]) => void;
  }
  let { corners, onchange }: Props = $props();

  const SEEN: Record<CameraId, string> = { top: 'ULB', lower: 'DRF' };
  // While dragging, the local copy counts. The server's answer to an earlier move must not pull it back.
  let moving = $state.raw<Quad[] | null>(null);
  const shown = $derived(moving ?? corners);
  let grabbed: { face: number; corner: number; box: DOMRect } | null = null;

  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  function set(face: number, corner: number, x: number, y: number) {
    moving = shown.map((q, f) => (f === face ? (q.map((p, c) => (c === corner ? [clamp(x), clamp(y)] : p)) as Quad) : ([...q] as Quad)));
  }
  function down(e: PointerEvent & { currentTarget: HTMLElement }, face: number, corner: number) {
    grabbed = { face, corner, box: e.currentTarget.parentElement!.getBoundingClientRect() };
    e.currentTarget.setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!grabbed) return;
    const { face, corner, box } = grabbed;
    set(face, corner, (e.clientX - box.left) / box.width, (e.clientY - box.top) / box.height);
  }
  function up() {
    if (!grabbed) return;
    grabbed = null;
    send();
  }
  function send() {
    if (moving) onchange(moving);
  }
  function keys(e: KeyboardEvent, face: number, corner: number) {
    const by = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    if (!by) return;
    e.preventDefault();
    const step = e.shiftKey ? 0.01 : 0.002;
    const [x, y] = shown[face]![corner]!;
    set(face, corner, x + by[0]! * step, y + by[1]! * step);
    send();
  }
  $effect(() => {
    // Once the server has the same corners, give or take rounding, its copy counts again.
    const same = (a: number, b: number) => Math.abs(a - b) < 1e-5;
    if (moving && !grabbed && corners.every((q, f) => q.every((p, c) => p.every((v, i) => same(v, moving![f]![c]![i]!))))) moving = null;
  });
</script>

<div class="pictures">
  {#each ['top', 'lower'] as const as camera (camera)}
    <CameraPicture {camera}>
      <svg viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
        {#each FACES as f, i (f)}
          {#if SEEN[camera].includes(f)}<polygon points={shown[i]!.map((p) => p.join()).join(' ')} />{/if}
        {/each}
      </svg>
      <div class="handles">
        {#each FACES as f, i (f)}
          {#if SEEN[camera].includes(f)}
            {#each shown[i]! as [x, y], c (c)}
              {const cx = $derived(shown[i]!.reduce((s, p) => s + p[0], 0) / 4)}
              {const cy = $derived(shown[i]!.reduce((s, p) => s + p[1], 0) / 4)}
              <button
                class="handle"
                style:left="{x * 100}%"
                style:top="{y * 100}%"
                style:--inward-x={(cx - x) / Math.hypot(cx - x, cy - y || 1e-6)}
                style:--inward-y={(cy - y) / Math.hypot(cx - x, cy - y || 1e-6)}
                aria-label="{FACE_NAMES[f]}, corner {c + 1}. Arrow keys move it."
                onpointerdown={(e) => down(e, i, c)}
                onpointermove={move}
                onpointerup={up}
                onpointercancel={up}
                onkeydown={(e) => keys(e, i, c)}
              ></button>
            {/each}
          {/if}
        {/each}
      </div>
    </CameraPicture>
  {/each}
</div>

<style>
  .pictures {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
    gap: 20px;
  }
  svg,
  .handles {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  polygon {
    fill: none;
    stroke: #fff;
    stroke-width: 2px;
    vector-effect: non-scaling-stroke;
  }
  /* Three faces share a corner. Each handle leans into its own face, so none covers another. */
  .handle {
    position: absolute;
    width: 28px;
    height: 28px;
    margin: -14px;
    padding: 0;
    translate: calc(var(--inward-x) * 12px) calc(var(--inward-y) * 12px);
    border: 0;
    background: none;
    cursor: move;
    touch-action: none;
  }
  .handle::before {
    content: '';
    position: absolute;
    inset: 8px;
    border: 2px solid var(--base);
    border-radius: 50%;
    background: var(--accent);
  }
  .handle:focus-visible {
    border-radius: 50%;
  }
</style>
