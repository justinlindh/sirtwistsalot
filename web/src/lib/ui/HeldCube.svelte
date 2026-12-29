<script lang="ts">
  import { onMount } from 'svelte';
  import type { Orientation } from '../api/Orientation';
  import { feed } from '../cube3d/feed.ts';
  import { TurnPlayer } from '../cube3d/player.ts';
  import { FACES } from '../cube/cube.ts';
  import { schemeOf, sideOf, toMachine, UPRIGHT } from '../cube/scheme.ts';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import CubeView from './CubeView.svelte';

  /**
   * The cube in the machine while it turns. Once a run has made something for a person to take out, the cube
   * tips over to the way it should be held, and stays like that until the next run has read a cube.
   */
  interface Props {
    /** What the last run made, the usual way, and how to hold it. `null` if it was for something else. */
    made: { run: number; cube: string; hold: Orientation } | null;
    label: string;
  }
  let { made, label }: Props = $props();

  const player = new TurnPlayer();
  let draw = () => {};
  let live = true;
  let scheme = $state.raw(app.scheme);
  let held = $state.raw(UPRIGHT);
  player.set(app.state?.cube ?? null);

  function follow() {
    live = true;
    // The same colors stay the same object, so that the cube tips back instead of jumping.
    if (FACES.some((f) => scheme[f] !== app.scheme[f])) scheme = app.scheme;
    held = UPRIGHT;
    player.set(app.state?.cube ?? null);
  }

  $effect(() => {
    if (!made || app.state?.run) return;
    if (live) {
      const { up, front } = made.hold;
      if (toMachine(made.cube, scheme) === player.latest) {
        held = { up: sideOf(scheme, up), front: sideOf(scheme, front) };
      } else {
        // Nobody watched it here, or the cube has been taken out since.
        scheme = schemeOf(made.hold);
        held = UPRIGHT;
        player.set(toMachine(made.cube, scheme));
        draw();
      }
    }
    live = false;
  });

  onMount(() =>
    app.listen((event) => {
      if (!live) {
        if (!app.state?.run || app.state.cube === null) return;
        follow();
        draw();
      } else {
        if (event.event === 'orientation') scheme = app.scheme;
        if (feed(player, event, app.state, performance.now(), document.hidden)) draw();
      }
    }),
  );
  $effect(() => {
    if (view.hidden) player.finish();
    else draw();
  });
</script>

<CubeView {player} {scheme} {held} {label} onready={(f) => { draw = f; f(); }} />
