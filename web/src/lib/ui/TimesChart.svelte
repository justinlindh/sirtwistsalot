<script lang="ts">
  import type { RunSummary } from '../api/RunSummary';
  import { seconds, when } from '../state/describe.ts';
  import { ticks } from '../motion.ts';

  /** Finished solves, newest first. */
  let { runs }: { runs: readonly RunSummary[] } = $props();

  const points = $derived(runs.filter((r) => r.times.total_ms !== null).toReversed().map((r) => ({ r, ms: r.times.total_ms! })));
  const best = $derived(points.reduce((b, p) => (p.ms < b.ms ? p : b), points[0]!));
  const marks = $derived(ticks(Math.max(...points.map((p) => p.ms)) / 1000, 3));
  const top = $derived(marks.at(-1)! * 1000);

  let width = $state(600);
  const H = 200;
  const M = { left: 40, right: 16, top: 24, bottom: 28 };
  const x = (i: number) => M.left + (points.length < 2 ? 0.5 : i / (points.length - 1)) * (width - M.left - M.right);
  const y = (ms: number) => H - M.bottom - (ms / top) * (H - M.top - M.bottom);

  let at = $state<number | null>(null);
  const shown = $derived(at === null ? undefined : points[at]);
  function point(e: PointerEvent & { currentTarget: SVGElement }) {
    const px = e.clientX - e.currentTarget.getBoundingClientRect().left;
    const i = Math.round(((px - M.left) / (width - M.left - M.right)) * (points.length - 1));
    at = Math.min(points.length - 1, Math.max(0, i));
  }
  function keys(e: KeyboardEvent) {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (!by) return;
    e.preventDefault();
    at = Math.min(points.length - 1, Math.max(0, (at ?? points.length) + by));
  }
</script>

<figure bind:clientWidth={width}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <svg
    {width}
    height={H}
    role="img"
    tabindex="0"
    aria-label="Time of the last {points.length} finished solves. The best took {seconds(best.ms)}. Arrow keys read single ones."
    onpointermove={point}
    onpointerdown={point}
    onpointerleave={() => (at = null)}
    onkeydown={keys}
    onblur={() => (at = null)}
  >
    {#each marks as m (m)}
      <line x1={M.left} x2={width - M.right} y1={y(m * 1000)} y2={y(m * 1000)} />
      <text x={M.left - 8} y={y(m * 1000) + 4} text-anchor="end">{m}{m === marks.at(-1) ? ' s' : ''}</text>
    {/each}
    <text x={M.left} y={H - 6}>{when(points[0]!.r.started_at)}</text>
    {#if points.length > 1}<text x={width - M.right} y={H - 6} text-anchor="end">{when(points.at(-1)!.r.started_at)}</text>{/if}
    <polyline points={points.map((p, i) => `${x(i).toFixed(1)},${y(p.ms).toFixed(1)}`).join(' ')} />
    {#each points as p, i (p.r.id)}
      {#if p === best || i === at}<circle cx={x(i)} cy={y(p.ms)} r="5" />{/if}
    {/each}
    {#if shown && at !== null}<line class="cross" x1={x(at)} x2={x(at)} y1={M.top} y2={H - M.bottom} />{/if}
  </svg>
  <figcaption class="number" aria-live="polite">
    {#if shown}
      <strong>{seconds(shown.ms)}</strong> <span class="muted">{when(shown.r.started_at)}, {shown.r.turns} turns, {shown.r.profile}</span>
    {:else}
      <span class="muted">Time of each finished solve. The dot marks the best.</span>
    {/if}
  </figcaption>
</figure>

<style>
  svg {
    display: block;
    max-width: 100%;
    touch-action: pan-y;
  }
  line {
    stroke: var(--line);
  }
  .cross {
    stroke: var(--edge);
  }
  text {
    fill: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  polyline {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2;
    stroke-linejoin: round;
  }
  circle {
    fill: var(--accent);
    stroke: var(--ground);
    stroke-width: 2;
  }
  figcaption {
    margin-top: 6px;
    font-size: 0.92rem;
  }
</style>
