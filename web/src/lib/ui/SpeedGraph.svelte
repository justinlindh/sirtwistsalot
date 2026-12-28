<script lang="ts">
  import type { Profile } from '../api/Profile';
  import type { Slack } from '../api/Slack';
  import { correction, curve, speedAt, ticks } from '../motion.ts';

  let { profile, slack }: { profile: Profile; slack: Slack } = $props();

  const used = $derived(correction(profile, slack));
  const quarter = $derived(curve(profile, 90, used));
  const half = $derived(curve(profile, 180, used));
  const source = $derived(used !== slack ? 'from this profile' : slack.measured ? 'as measured for the fitted tips' : 'usual for the fitted tips, not measured yet');
  const times = $derived(ticks(half.seconds));
  const speeds = $derived(ticks(Math.max(...half.points.map((p) => p[1]), 1), 3));
  const right = $derived(times.at(-1)!);
  const top = $derived(speeds.at(-1)!);

  let width = $state(480);
  const H = 210;
  const M = { left: 52, right: 14, top: 12, bottom: 30 };
  const x = (t: number) => M.left + (t / right) * (width - M.left - M.right);
  const y = (v: number) => H - M.bottom - (v / top) * (H - M.top - M.bottom);
  const line = (points: [number, number][]) => points.map(([t, v]) => `${x(t).toFixed(1)},${y(v).toFixed(1)}`).join(' ');
  const ms = (s: number) => `${Math.round(s * 1000)} ms`;

  let at = $state<number | null>(null);
  function point(e: PointerEvent & { currentTarget: SVGElement }) {
    const box = e.currentTarget.getBoundingClientRect();
    const t = ((e.clientX - box.left - M.left) / (width - M.left - M.right)) * right;
    at = Math.min(right, Math.max(0, t));
  }
</script>

<figure bind:clientWidth={width}>
  <figcaption>
    <span><i class="quarter"></i>Quarter turn <b class="number">{ms(quarter.seconds)}</b></span>
    <span><i class="half"></i>Half turn <b class="number">{ms(half.seconds)}</b></span>
    <span class="muted">plus {profile.settle_ms} ms to settle</span>
  </figcaption>
  <svg {width} height={H} role="img" aria-label="Speed over time. A quarter turn takes {ms(quarter.seconds)}, a half turn {ms(half.seconds)}." onpointermove={point} onpointerdown={point} onpointerleave={() => (at = null)}>
    {#each speeds as v (v)}
      <line class="grid" x1={M.left} x2={width - M.right} y1={y(v)} y2={y(v)} />
      <text x={M.left - 8} y={y(v) + 4} text-anchor="end">{v.toLocaleString('en')}</text>
    {/each}
    {#each times as t, i (t)}
      <text x={x(t)} y={H - 10} text-anchor={i === times.length - 1 ? 'end' : 'middle'}>{Math.round(t * 1000)}{i === times.length - 1 ? ' ms' : ''}</text>
    {/each}
    <polyline class="half" points={line(half.points)} />
    <polyline class="quarter" points={line(quarter.points)} />
    {#if at !== null}
      <line class="cross" x1={x(at)} x2={x(at)} y1={M.top} y2={H - M.bottom} />
    {/if}
  </svg>
  {#if used.overshoot_deg > 0 || used.return_deg > 0}
    <p class="read number">With an overshoot of {used.overshoot_deg}° and a return of {Math.max(used.overshoot_deg, used.return_deg)}°, {source}.</p>
  {/if}
  <p class="read number">
    {#if at !== null}
      At {ms(at)}: quarter {Math.round(speedAt(quarter, at)).toLocaleString('en')} °/s, half {Math.round(speedAt(half, at)).toLocaleString('en')} °/s
    {:else}
      Speed in °/s
    {/if}
  </p>
</figure>

<style>
  figcaption {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 22px;
    margin-bottom: 8px;
  }
  i {
    display: inline-block;
    width: 18px;
    height: 0;
    margin-right: 8px;
    border-top: 3px solid;
    vertical-align: 4px;
  }
  i.quarter {
    border-color: var(--accent);
  }
  i.half {
    border-color: var(--ink);
  }
  svg {
    display: block;
    max-width: 100%;
    touch-action: pan-y;
  }
  .grid {
    stroke: var(--line);
  }
  text {
    fill: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  polyline {
    fill: none;
    stroke-width: 2;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  polyline.quarter {
    stroke: var(--accent);
    stroke-width: 2.5;
  }
  polyline.half {
    stroke: var(--ink);
  }
  .cross {
    stroke: var(--edge);
  }
  .read {
    color: var(--muted);
    font-size: 0.85rem;
  }
</style>
