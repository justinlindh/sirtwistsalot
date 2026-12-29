<script lang="ts">
  import { clockText, Follower } from '../state/clock.ts';

  interface Props {
    /** What the clock said last. While it runs, this counts on from there. */
    ms: number;
    running: boolean;
    thousandths: boolean;
  }
  let { ms, running, thousandths }: Props = $props();

  const follower = new Follower();
  // Hears only what is new, not every change around it.
  const said = $derived(ms);
  const runs = $derived(running);
  let counted = $state(0);

  $effect(() => {
    if (runs) follower.hear(said, performance.now());
    else follower.reset();
  });
  $effect(() => {
    if (!runs) return;
    counted = 0;
    let frame = requestAnimationFrame(function next() {
      counted = follower.at(performance.now());
      frame = requestAnimationFrame(next);
    });
    return () => cancelAnimationFrame(frame);
  });
</script>

{clockText(running ? Math.max(counted, ms) : ms, thousandths)}
