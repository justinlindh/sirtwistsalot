<script lang="ts">
  import { view } from '../state/view.svelte.ts';

  /** The upper edge of a panel at the bottom of the page. Dragging it changes the panel's height. */
  let { panel }: { panel: HTMLElement | undefined } = $props();

  const LEAST = 120;
  const STEP = 40;
  /** What stays free above the panel, so that the edge never goes under the top bar. */
  const FREE = 130;
  let most = $state(window.innerHeight - FREE);
  let grabbed: { y: number; height: number } | null = null;

  const height = () => panel?.getBoundingClientRect().height ?? LEAST;
  const set = (to: number) => (view.mockHeight = Math.round(Math.max(LEAST, Math.min(most, to))));

  function grab(e: PointerEvent) {
    if (e.button !== 0) return;
    grabbed = { y: e.clientY, height: height() };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (grabbed) set(grabbed.height + grabbed.y - e.clientY);
  }
  function keys(e: KeyboardEvent) {
    const by = { ArrowUp: STEP, ArrowDown: -STEP }[e.key];
    if (by === undefined) return;
    e.preventDefault();
    set(height() + by);
  }
</script>

<svelte:window onresize={() => (most = window.innerHeight - FREE)} />

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="edge"
  role="separator"
  aria-orientation="horizontal"
  aria-label="Height of the mock panel"
  aria-valuemin={LEAST}
  aria-valuemax={most}
  aria-valuenow={view.mockHeight ?? undefined}
  tabindex="0"
  title="Drag to resize. Double-click for the usual height."
  onpointerdown={grab}
  onpointermove={move}
  onpointerup={() => (grabbed = null)}
  onpointercancel={() => (grabbed = null)}
  ondblclick={() => (view.mockHeight = null)}
  onkeydown={keys}
></div>

<style>
  .edge {
    flex: none;
    display: grid;
    place-items: center;
    height: 16px;
    cursor: ns-resize;
    touch-action: none;
  }
  .edge::after {
    content: '';
    width: 44px;
    height: 4px;
    border-radius: 2px;
    background: var(--muted);
  }
  .edge:hover::after {
    background: var(--ink);
  }
</style>
