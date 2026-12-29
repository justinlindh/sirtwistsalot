<script lang="ts">
  import type { FamousSolve } from '../api/FamousSolve';
  import type { PlayHow } from '../api/PlayHow';
  import type { PlayTimes } from '../api/PlayTimes';
  import type { SolveSummary } from '../api/SolveSummary';
  import { client } from '../client.ts';
  import { USUAL } from '../cube/scheme.ts';
  import { app } from '../state/app.svelte.ts';
  import { whenInText } from '../state/describe.ts';
  import { days, hostOf, marks, spread, takes } from '../state/famous.ts';
  import { digits } from '../state/times.ts';
  import { pretty } from '../cube/notation.ts';
  import CubeView from './CubeView.svelte';
  import Replay from './Replay.svelte';
  import TurnList from './TurnList.svelte';

  interface Props {
    summary: SolveSummary;
    /** Whether it begins to play by itself. */
    playing?: boolean;
    ondelete: () => void;
  }
  let { summary: s, playing = false, ondelete }: Props = $props();

  let whole = $state.raw<FamousSolve | null>(null);
  $effect(() => {
    // A newer list may bring its turns.
    void app.famousRevision;
    const { id } = s;
    if (!app.live) return;
    void app.load(`solve ${id}`, async () => {
      whole = await client.famousSolve(id);
    });
  });

  const has = $derived(whole !== null && whole.turns.length > 0);
  let play = $state.raw<PlayTimes | null>(null);
  const tips = $derived(app.state?.machine.tips);
  const settings = $derived(app.state?.settings);
  const version = $derived(settings?.version);
  $effect(() => {
    // Other tips or another speed take another time.
    void [tips, version];
    const { id } = s;
    play = null;
    if (!app.live || !has) return;
    void app.load(`times ${id}`, async () => {
      const found = await client.playTimes(id);
      if (id === s.id) play = found;
    });
  });
  const long = $derived(play && tips && settings ? takes(play, tips, String(settings.values['motion.profile'])) : null);

  /** Everything that happens on the real cube is on the machine's page. */
  async function go(send: () => Promise<void>) {
    if (await app.act(send)) location.hash = '#/machine';
  }
  const show = (how: PlayHow) => go(() => client.playSolve(s.id, how));

  let at = $state(0);
  const times = $derived(whole ? spread(whole.turns, s.ms) : []);
  const clock = $derived(at >= times.length ? s.ms : (times[at - 1] ?? 0));
  const extremes = $derived(whole ? [Math.min(...whole.average_of), Math.max(...whole.average_of)] : []);
  /** In brackets, as cubers write the two that don't count. */
  const five = $derived.by(() => {
    const [best, worst] = [whole?.average_of.indexOf(extremes[0]!), whole?.average_of.lastIndexOf(extremes[1]!)];
    return whole?.average_of.map((ms, i) => (i === best || i === worst ? `(${digits(ms)})` : digits(ms))).join('  ');
  });
</script>

{#snippet link(href: string, text: string)}
  <a {href} target="_blank" rel="noopener noreferrer">{text}</a>
{/snippet}

<article aria-labelledby="solve">
  <div class="stack">
    <div>
      <h2 id="solve">{s.source === 'smart_cube' ? 'Your best with a smart cube' : s.player}</h2>
      {#if s.competition}<p>{s.competition}</p>{/if}
      <p class="muted">
        {#if s.date}
          {[days(s), whole?.round, whole?.attempt && `attempt ${whole.attempt}`].filter(Boolean).join(', ')}
        {:else if s.at !== null}
          {s.source === 'own' ? 'Added' : 'Solved'} {whenInText(s.at)}
        {/if}
      </p>
    </div>
    <p class="big number">{digits(s.ms)}</p>
    {#if marks(s).length > 0}
      <ul class="marks" aria-label="What it was">{#each marks(s) as mark (mark)}<li>{mark}</li>{/each}</ul>
    {/if}
    {#if whole?.why}<p>{whole.why}</p>{/if}
    {#if whole && whole.average_of.length > 0}<p class="number five">{five}</p>{/if}
    {#if whole && whole.part_of_average_ms !== null}<p class="muted">One of an average of {digits(whole.part_of_average_ms)}.</p>{/if}
    {#if s.turns !== null}
      <p>{s.turns} {s.turns === 1 ? 'turn' : 'turns'}, {((s.turns * 1000) / s.ms).toFixed(1)} a second{#if whole?.turns_by}. Turns by <strong>{whole.turns_by}</strong>{/if}</p>
    {:else if !s.average}
      <p class="muted">Turns not here yet.</p>
    {/if}
    {#if whole && (whole.link || whole.results)}
      <p class="links">
        {#if whole.link}{@render link(whole.link, `More at ${hostOf(whole.link)}`)}{/if}
        {#if whole.results}{@render link(whole.results, 'Results of the competition')}{/if}
      </p>
    {/if}
    <!-- What can be done with this solve. -->
    {#if long}<p id="long">{long}</p>{/if}
    <div class="row actions">
      {#if whole?.scramble}
        <button class="button main" disabled={!has || !app.canStart} aria-describedby={long ? 'long' : undefined} onclick={() => show('watch')}>Watch it</button>
        <button class="button" disabled={!has || !app.canStart} onclick={() => show('slow')}>Slow motion</button>
        <button class="button" disabled={!app.canStart} onclick={() => go(() => client.beatSolve(s.id))}>Beat it</button>
        <button class="button" disabled={!app.canStart} onclick={() => show('own')}>The machine's way</button>
      {/if}
      {#if s.source === 'own'}<button class="button" onclick={ondelete}>Delete</button>{/if}
    </div>
    {#if whole?.scramble && app.whyNot}<p class="muted">{app.whyNot.message} {app.whyNot.fix}</p>{/if}
  </div>

  {#if whole?.start}
    <div class="stack">
      {#if whole.turns.length > 0}
        <p class="clock number" role="timer" aria-label="Time in the solve">{digits(clock)}</p>
        <Replay start={whole.start} scheme={USUAL} steps={whole.turns.map((t) => t.turns)} holds={whole.turns.map((t) => t.hold)} {times} {playing} play="Play here" bind:at />
        <TurnList steps={whole.turns.map((t) => [t.name])} done={at} active />
      {:else}
        <div class="cube"><CubeView cube={whole.start} label="The cube after the scramble" /></div>
      {/if}
      <p class="scramble"><span class="muted">Scramble</span> {whole.scramble?.split(' ').map(pretty).join(' ')}</p>
    </div>
  {/if}
</article>

<style>
  article {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 320px), 1fr));
    align-items: start;
    gap: 24px 36px;
  }
  .stack {
    gap: 14px;
  }
  h2 {
    font-size: 1.6rem;
  }
  h2,
  p {
    overflow-wrap: anywhere;
  }
  .big {
    font-variation-settings: 'wdth' 115;
    font-size: 3.4rem;
    font-weight: 800;
    line-height: 1;
  }
  .marks {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .marks li {
    padding: 3px 10px;
    border: 1px solid var(--edge);
    border-radius: 99px;
    font-size: 0.9rem;
    font-weight: 600;
  }
  .five {
    white-space: pre-wrap;
  }
  .links {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 22px;
  }
  .links a {
    padding: 6px 0;
  }
  .actions:empty {
    display: none;
  }
  .clock {
    font-size: 2rem;
    font-weight: 700;
    line-height: 1;
    text-align: center;
  }
  .cube {
    height: clamp(260px, 40dvh, 380px);
  }
  .scramble {
    word-spacing: 0.2em;
  }
</style>
