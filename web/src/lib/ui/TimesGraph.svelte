<script lang="ts">
  import type { TimePoint } from '../api/TimePoint';
  import { when } from '../state/describe.ts';
  import { digits, mark, scaleOf } from '../state/times.ts';

  /** Oldest first. */
  let { points }: { points: readonly TimePoint[] } = $props();

  const scale = $derived(scaleOf(points.flatMap((p) => p.ms ?? [])));
  const line = $derived(points.flatMap((p, i) => (p.average_of_12_ms === null ? [] : [{ i, ms: p.average_of_12_ms }])));

  let width = $state(600);
  const id = $props.id();
  const H = 210;
  const M = { left: 46, right: 12, top: 26, bottom: 14 };
  const x = (i: number) => M.left + (points.length < 2 ? 0.5 : i / (points.length - 1)) * (width - M.left - M.right);
  const y = (ms: number) => H - M.bottom - ((ms - scale.low) / (scale.high - scale.low)) * (H - M.top - M.bottom);

  /** Those that are far off, at the edge. As many as fit say how long they took. */
  const outside = $derived.by(() => {
    let free = 0;
    return points.flatMap((p, i) => {
      if (p.ms !== null && p.ms >= scale.low && p.ms <= scale.high) return [];
      const below = p.ms !== null && p.ms < scale.low;
      const text = p.ms === null ? 'DNF' : digits(p.ms);
      const from = Math.min(Math.max(x(i) - 24, M.left), width - 48);
      const said = !below && from >= free;
      if (said) free = from + 54;
      return [{ id: p.id, x: x(i), below, text: said ? text : null, from }];
    });
  });

  let chosen = $state<number | null>(null);
  const shown = $derived(chosen === null ? undefined : points[chosen]);
  const within = (i: number) => Math.min(points.length - 1, Math.max(0, i));
  function point(e: PointerEvent & { currentTarget: SVGElement }) {
    const px = e.clientX - e.currentTarget.getBoundingClientRect().left;
    chosen = within(Math.round(((px - M.left) / (width - M.left - M.right)) * (points.length - 1)));
  }
  function keys(e: KeyboardEvent) {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (!by) return;
    e.preventDefault();
    chosen = within((chosen ?? points.length) + by);
  }
</script>

<figure bind:clientWidth={width}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <svg
    {width}
    height={H}
    role="img"
    tabindex="0"
    aria-label="The last {points.length} times{line.length > 0 ? ' and the average of 12' : ''}. Arrow keys read single ones."
    onpointermove={point}
    onpointerdown={point}
    onpointerleave={() => (chosen = null)}
    onkeydown={keys}
    onblur={() => (chosen = null)}
  >
    <clipPath {id}><rect x="0" y={M.top - 2} {width} height={H - M.top - M.bottom + 4} /></clipPath>
    {#each scale.marks as m (m)}
      <line x1={M.left} x2={width - M.right} y1={y(m)} y2={y(m)} />
      <text x={M.left - 8} y={y(m) + 4} text-anchor="end">{mark(m)}</text>
    {/each}
    {#if shown && chosen !== null}<line class="cross" x1={x(chosen)} x2={x(chosen)} y1={M.top} y2={H - M.bottom} />{/if}
    {#each points as p, i (p.id)}
      {#if p.ms !== null && p.ms >= scale.low && p.ms <= scale.high}
        <circle cx={x(i)} cy={y(p.ms)} r={i === chosen ? 5 : 3} />
      {/if}
    {/each}
    {#each outside as o (o.id)}
      <path d={o.below ? `M${o.x - 5} ${H - 11}h10l-5 8z` : `M${o.x - 5} ${M.top - 5}h10l-5 -8z`} />
      {#if o.text}<text x={o.from} y={10}>{o.text}</text>{/if}
    {/each}
    <polyline clip-path="url(#{id})" points={line.map((p) => `${x(p.i).toFixed(1)},${y(p.ms).toFixed(1)}`).join(' ')} />
  </svg>
  <figcaption class="number" aria-live="polite">
    {#if shown}
      <strong>{shown.ms === null ? 'DNF' : digits(shown.ms)}</strong>
      <span class="muted">{when(shown.at)}{shown.average_of_12_ms === null ? '' : `, average of 12: ${digits(shown.average_of_12_ms)}`}</span>
    {:else}
      <span class="key"><i class="dot"></i>{points.length < 100 ? 'Each time' : 'The last 100 times'}</span>
      {#if line.length > 1}<span class="key"><i class="stroke"></i>Average of 12</span>{/if}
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
  circle,
  path {
    fill: var(--muted);
  }
  polyline {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2.5;
    stroke-linejoin: round;
  }
  figcaption {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 20px;
    min-height: 1.45em;
    margin-top: 6px;
    font-size: 0.92rem;
  }
  figcaption strong + span {
    margin-left: -12px;
  }
  .key {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--muted);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--muted);
  }
  .stroke {
    width: 18px;
    height: 3px;
    border-radius: 2px;
    background: var(--accent);
  }
</style>
