<script lang="ts">
  import { onMount } from 'svelte';
  import { feed } from '../cube3d/feed.ts';
  import type { Event } from '../api/Event';
  import { holdAtStart, holdsAfter } from '../cube3d/hands.ts';
  import { TurnPlayer } from '../cube3d/player.ts';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import CubeView from './CubeView.svelte';

  const player = new TurnPlayer();
  player.set(app.state?.cube ?? null);
  let draw = () => {};

  let timers: ReturnType<typeof setTimeout>[] = [];
  function hold(held: Parameters<TurnPlayer['push']>[3]) {
    if (player.latest === null) return;
    player.push([], player.latest, performance.now(), held);
    draw();
  }
  /** Turns the whole cube where the person did, in the pause before the machine's next step. */
  function handle(event: Event) {
    const plan = app.state?.run?.plan;
    if (!plan || plan.written.length === 0 || document.hidden) return;
    if (event.event === 'run' && event.data.countdown === 3) hold(holdAtStart(plan, app.scheme));
    if (event.event !== 'step_done') return;
    timers.forEach(clearTimeout);
    const [, ...then] = holdsAfter(plan, event.data.step, app.scheme);
    const pause = Math.max(0, (plan.timing?.starts_ms[event.data.step] ?? 0) - app.sinceFirstTurn());
    timers = then.map((held, i) => setTimeout(() => hold(held), (pause * i) / then.length));
  }

  onMount(() => {
    const stop = app.listen((event) => {
      if (feed(player, event, app.state, performance.now(), document.hidden, app.scheme)) draw();
      handle(event);
    });
    return () => {
      stop();
      timers.forEach(clearTimeout);
    };
  });
  // Nothing moves on a hidden page, so it comes back showing where the cube is now.
  $effect(() => {
    if (view.hidden) player.finish();
    else draw();
  });
</script>

<CubeView {player} scheme={app.scheme} label={app.state?.cube ? 'The cube, live' : 'The cube, not read yet'} onready={(f) => { draw = f; f(); }} />
