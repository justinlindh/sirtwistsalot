<script lang="ts">
  import { onMount } from 'svelte';
  import { feed } from '../cube3d/feed.ts';
  import { TurnPlayer } from '../cube3d/player.ts';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import CubeView from './CubeView.svelte';

  const player = new TurnPlayer();
  player.set(app.state?.cube ?? null);
  let draw = () => {};

  onMount(() => {
    const stop = app.listen((event) => {
      if (feed(player, event, app.state, performance.now(), document.hidden)) draw();
    });
    return stop;
  });
  // Nothing moves on a hidden page, so it comes back showing where the cube is now.
  $effect(() => {
    if (view.hidden) player.finish();
    else draw();
  });
</script>

<CubeView {player} scheme={app.scheme} label={app.state?.cube ? 'The cube, live' : 'The cube, not read yet'} onready={(f) => { draw = f; f(); }} />
