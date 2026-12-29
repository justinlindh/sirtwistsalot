<script lang="ts">
  import type { PracticeSet } from '../api/PracticeSet';
  import { type Arrow, drawingOf, fromAbove } from '../cube/cases.ts';
  import { COLORS } from '../cube/colors.ts';
  import type { Scheme } from '../cube/scheme.ts';

  interface Props {
    set: PracticeSet;
    /** 54 letters, with the last layer on top. */
    cube: string;
    /** The colors of its sides. */
    scheme: Scheme;
  }
  let { set, cube, scheme }: Props = $props();

  const drawing = $derived(drawingOf(set, cube));
  const HEAD = 0.34;

  /** A line between two pieces that stops short of their middles, and its heads. */
  function draw({ from, to, both }: Arrow) {
    const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
    const long = Math.hypot(dx, dy);
    const [ux, uy] = [dx / long, dy / long];
    const point = ([x, y]: [number, number], along: number, aside: number) =>
      `${(x + ux * along - uy * aside).toFixed(3)},${(y + uy * along + ux * aside).toFixed(3)}`;
    const head = (tip: [number, number], way: number) =>
      `${point(tip, 0.12 * way, 0)} ${point(tip, (0.12 - HEAD) * way, HEAD * 0.52)} ${point(tip, (0.12 - HEAD) * way, -HEAD * 0.52)}`;
    return {
      line: `M${point(from, both ? HEAD - 0.16 : 0, 0)} L${point(to, 0.16 - HEAD, 0)}`,
      heads: both ? [head(to, 1), head(from, -1)] : [head(to, 1)],
    };
  }
</script>

<svg viewBox={fromAbove(set) ? '-1.9 -1.9 3.800 3.800' : '-2.750 -3.150 5.500 6.300'} aria-hidden="true">
  {#each drawing.tiles as tile, i (i)}
    <polygon points={tile.points} fill={tile.face ? COLORS[scheme[tile.face]] : '#57524b'} />
  {/each}
  {#each drawing.arrows as arrow, i (i)}
    {const shape = $derived(draw(arrow))}
    <path d={shape.line} />
    {#each shape.heads as head (head)}<polygon class="head" points={head} />{/each}
  {/each}
</svg>

<style>
  svg {
    display: block;
    width: 100%;
    aspect-ratio: 1;
  }
  path {
    fill: none;
    stroke: #100f0e;
    stroke-width: 0.13;
  }
  .head {
    fill: #100f0e;
  }
</style>
