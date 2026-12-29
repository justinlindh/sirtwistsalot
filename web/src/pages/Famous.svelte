<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import type { Library } from '../lib/api/Library';
  import type { SolveSummary } from '../lib/api/SolveSummary';
  import { client } from '../lib/client.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { digits } from '../lib/state/times.ts';
  import { firstOf, groupOf, marks, shelfOf, surprise, type Way, WAYS } from '../lib/state/famous.ts';
  import { view } from '../lib/state/view.svelte.ts';
  import Choice from '../lib/ui/Choice.svelte';
  import FamousSolve from '../lib/ui/FamousSolve.svelte';
  import OwnSolve from '../lib/ui/OwnSolve.svelte';
  import UndoBar from '../lib/ui/UndoBar.svelte';

  const UNDO_MS = 10_000;
  /** In the address, this opens the form. No solve has it as its id. */
  const NEW = 'yours-new';
  const KEPT = 'famous';

  /** With little room, either the list or one solve is there. */
  const narrow = new MediaQuery('max-width: 860px');

  let library = $state.raw<Library | null>(null);
  $effect(() => {
    void app.famousRevision;
    // The best solve with a smart cube is one of the times.
    void app.timesRevision;
    if (!app.live) return;
    void app.load('famous', async () => {
      library = await client.famous();
    });
  });
  const all = $derived(library?.solves ?? []);

  /** Where the last visit ended. */
  function kept(): { way: Way; id: string | null } {
    try {
      const { way, id } = JSON.parse(localStorage.getItem(KEPT) ?? '{}');
      return { way: WAYS.some((w) => w.value === way) ? way : 'records', id: typeof id === 'string' ? id : null };
    } catch {
      return { way: 'records', id: null };
    }
  }
  let { way, id: picked } = $state(kept());
  $effect(() => {
    try {
      localStorage.setItem(KEPT, JSON.stringify({ way, id: picked }));
    } catch {
      // Private windows may refuse to store.
    }
  });

  const rest = $derived(view.at.rest === null ? null : decodeURIComponent(view.at.rest));
  $effect(() => {
    if (rest !== null && rest !== NEW) picked = rest;
  });
  const chosen = $derived(all.find((s) => s.id === picked) ?? (rest === null ? firstOf(all) : undefined));
  const shelf = $derived(shelfOf(all, way, chosen ? groupOf(chosen, way) : null));
  const adding = $derived(rest === NEW || (way === 'yours' && shelf.solves.length === 0 && !narrow.current));
  /** The solve that begins to play by itself. */
  let surprised = $state<string | null>(null);

  const address = (id: string) => `#/famous/${encodeURIComponent(id)}`;
  /** Chooses one without leaving the list. */
  function pick(solve: SolveSummary | undefined) {
    if (!solve) return;
    picked = solve.id;
    if (rest !== null) location.replace(address(solve.id));
  }
  /** Keeps the solve, if it has a place there. */
  function look() {
    const list = shelfOf(all, way, chosen ? groupOf(chosen, way) : null).solves;
    if (!list.some((s) => s.id === chosen?.id)) pick(list[0]);
  }
  function surpriseMe() {
    const solve = surprise(all, picked);
    if (!solve) return;
    if (way === 'yours' || (way === 'records' && solve.record === null)) way = 'players';
    surprised = solve.id;
    location.hash = address(solve.id);
    picked = solve.id;
  }

  // Coming back from a solve, the list is where it was.
  let list = $state<HTMLElement>();
  let left = false;
  $effect(() => {
    if (rest !== null) left = true;
    else if (left && list && narrow.current) {
      left = false;
      void tick().then(() => list?.querySelector('[aria-current]')?.scrollIntoView({ block: 'center' }));
    }
  });

  /** On a wide screen each list scrolls by itself, and shows what is chosen in it. */
  const showing = (_: unknown) => (box: HTMLElement) => {
    const on = box.querySelector<HTMLElement>('[aria-current], [aria-pressed="true"]');
    if (!on || narrow.current) return;
    const [top, height] = [on.getBoundingClientRect().top - box.getBoundingClientRect().top, on.offsetHeight];
    if (top < 0 || top + height > box.clientHeight) box.scrollTop += top - (box.clientHeight - height) / 2;
  };

  let deleted = $state.raw<SolveSummary[]>([]);
  let timer: ReturnType<typeof setTimeout> | undefined;
  async function remove(solve: SolveSummary) {
    if (!(await app.act(() => client.deleteSolve(solve.id)))) return;
    deleted = [...deleted, solve];
    if (rest !== null) location.replace('#/famous');
    clearTimeout(timer);
    timer = setTimeout(() => (deleted = []), UNDO_MS);
  }
  async function undo() {
    const back = deleted;
    deleted = [];
    await app.act(async () => {
      for (const solve of back) await client.restoreSolve(solve.id);
    });
  }
  onDestroy(() => clearTimeout(timer));

  /** What a line says besides the time. The group has said the rest. */
  const about = (s: SolveSummary) => (way === 'players' ? s.competition : s.player);
</script>

{#snippet playable()}<svg class="playable" viewBox="0 0 10 12" role="img" aria-label="Can be played"><path d="M1 1v10l8-5z" /></svg>{/snippet}
{#snippet dot()}<span class="dot"><span class="sr">New</span></span>{/snippet}

<div class="page">
  {#if narrow.current && rest !== null}
    <p><a href="#/famous">All solves</a></p>
  {:else}
    <div class="head">
      <h1>Famous solves</h1>
      <div class="row">
        {#if all.some((s) => s.source === 'famous' && s.turns !== null)}<button class="button" onclick={surpriseMe}>Surprise me</button>{/if}
        <a class="button" href={address(NEW)} onclick={() => (way = 'yours')}>Add your own</a>
      </div>
      {#if library && library.new > 0}<p class="news">{@render dot()} {library.new} new since last week</p>{/if}
    </div>
  {/if}

  {#if library}
    <div class={['places', { grouped: shelf.groups.length > 0 }]}>
      {#if !narrow.current || rest === null}
        <div class="ways"><Choice label="Look by" hideLabel options={WAYS} bind:value={way} onchange={look} /></div>
        {#if shelf.groups.length > 0}
          {const named = $derived(WAYS.find((w) => w.value === way)!.label)}
          {#if narrow.current}
            <select aria-label={named} value={shelf.group} onchange={(e) => pick(shelfOf(all, way, e.currentTarget.value).solves[0])}>
              {#each shelf.groups as g (g.name)}<option value={g.name}>{g.name} ({g.count})</option>{/each}
            </select>
          {:else}
            <ul class="groups" aria-label={named} {@attach showing([way, shelf.group])}>
              {#each shelf.groups as g (g.name)}
                <li>
                  <button aria-pressed={g.name === shelf.group} onclick={() => pick(shelfOf(all, way, g.name).solves[0])}>
                    <span class="name">{g.name}</span>
                    <span class="muted small-text">{g.count} {g.count === 1 ? 'solve' : 'solves'}{#if g.isNew}{@render dot()}{/if}</span>
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
        <div class="list" bind:this={list} {@attach showing([way, chosen?.id])}>
          {#if shelf.solves.length > 0}
            <ul aria-label="Solves">
              {#each shelf.solves as s (s.id)}
                <li>
                  <a href={address(s.id)} aria-current={s.id === chosen?.id && !adding ? 'true' : undefined}>
                    <span class="time number">{digits(s.ms)}</span>
                    <span class="what">
                      <span class="name">{s.source === 'smart_cube' ? 'Your best with a smart cube' : about(s)}</span>
                      <span class="muted small-text">{marks(s, true).join(' · ')}</span>
                    </span>
                    <span class="muted number year">{#if s.is_new}{@render dot()}{/if}{#if s.turns !== null}{@render playable()}{/if}{s.date?.slice(0, 4) ?? ''}</span>
                  </a>
                </li>
              {/each}
            </ul>
          {:else if way === 'yours'}
            <p class="muted">Nothing here yet. Add a solve with its scramble and turns: one of your own, or one that you found.</p>
          {:else}
            <p class="muted">There are no famous solves here.</p>
          {/if}
        </div>
      {/if}
      {#if !narrow.current || rest !== null}
        <div class="one">
          {#if adding}
            <OwnSolve
              onadded={(id) => {
                way = 'yours';
                picked = id;
                location.replace(address(id));
              }}
            />
          {:else if chosen}
            {#key chosen.id}
              <FamousSolve summary={chosen} playing={surprised === chosen.id} ondelete={() => remove(chosen)} />
            {/key}
          {:else if rest !== null}
            <p>This solve isn't here any more.</p>
          {/if}
        </div>
      {/if}
    </div>
    {#if all.some((s) => s.source === 'famous')}<p class="muted small-text notice">{library.notice}</p>{/if}
  {/if}
</div>

{#if deleted.length > 0}
  <UndoBar text={deleted.length === 1 ? `${digits(deleted[0]!.ms)} by ${deleted[0]!.player} deleted` : `${deleted.length} solves deleted`} onundo={undo} />
{/if}

<style>
  .page {
    gap: 22px;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 14px 32px;
  }
  .news {
    flex-basis: 100%;
  }
  .dot::before {
    display: inline-block;
    width: 9px;
    height: 9px;
    margin: 0 6px 1px;
    border-radius: 50%;
    background: var(--accent);
    content: '';
  }
  .news .dot::before {
    margin-left: 0;
  }
  .playable {
    width: 10px;
    height: 12px;
    margin-right: 8px;
    vertical-align: -1px;
    fill: var(--ink);
    stroke: var(--ink);
    stroke-linejoin: round;
  }
  .places {
    display: grid;
    grid-template-columns: minmax(280px, 380px) minmax(0, 1fr);
    align-items: start;
    gap: 22px 36px;
  }
  .grouped {
    grid-template-columns: minmax(180px, 250px) minmax(250px, 330px) minmax(0, 1fr);
  }
  .ways {
    grid-column: 1 / -1;
  }
  .groups,
  .list {
    max-height: max(420px, 100dvh - 330px);
    overflow-y: auto;
    /* Room for the frame around what has the focus. */
    padding: 4px;
    margin: -4px;
  }
  .list a,
  .groups button {
    display: grid;
    align-items: center;
    width: 100%;
    min-height: 56px;
    padding: 7px 12px;
    border: 0;
    border-bottom: 1px solid var(--line);
    background: transparent;
    text-align: left;
    text-decoration: none;
    cursor: pointer;
  }
  .list a {
    grid-template-columns: 4.4em minmax(0, 1fr) auto;
    gap: 10px;
  }
  .list a:hover,
  .groups button:hover {
    background: var(--raised);
    color: var(--ink);
  }
  .list [aria-current],
  .groups [aria-pressed='true'] {
    background: var(--pressed);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .time {
    font-size: 1.25rem;
    font-weight: 700;
  }
  .name {
    overflow-wrap: anywhere;
    font-weight: 600;
    line-height: 1.25;
  }
  .what {
    display: grid;
  }
  .year {
    white-space: nowrap;
  }
  .notice {
    max-width: 70ch;
    overflow-wrap: anywhere;
  }
  @media (max-width: 860px) {
    .places,
    .grouped {
      grid-template-columns: minmax(0, 1fr);
    }
    .groups,
    .list {
      max-height: none;
      overflow: visible;
    }
  }
</style>
