<script lang="ts">
  import { app } from './lib/state/app.svelte.ts';
  import { PAGES, view } from './lib/state/view.svelte.ts';
  import Bar from './lib/ui/Bar.svelte';
  import MatClock from './lib/ui/MatClock.svelte';
  import MockPanel from './lib/ui/MockPanel.svelte';
  import Trouble from './lib/ui/Trouble.svelte';
  import Calibrate from './pages/Calibrate.svelte';
  import Cameras from './pages/Cameras.svelte';
  import Cube from './pages/Cube.svelte';
  import Famous from './pages/Famous.svelte';
  import History from './pages/History.svelte';
  import Machine from './pages/Machine.svelte';
  import Practice from './pages/Practice.svelte';
  import Run from './pages/Run.svelte';
  import System from './pages/System.svelte';
  import Times from './pages/Times.svelte';
  import Tune from './pages/Tune.svelte';
  import Wifi from './pages/Wifi.svelte';

  const page = $derived(view.at.page);
  const run = $derived(page === 'history' && view.at.rest !== null ? Number(view.at.rest) : null);
  const lost = $derived(app.link === 'lost');

  /** Whatever the user does next takes the last message away, before it is carried out. */
  function did(e: Event) {
    const on = e.target instanceof Element ? e.target.closest('button, a, input, select, textarea, summary, label') : null;
    if (on && !on.hasAttribute('data-keeps-message')) app.clear();
  }

  function keys(e: KeyboardEvent) {
    if (e.key !== 'Escape' || e.repeat) return;
    void app.stop();
  }
</script>

<svelte:head>
  <title>{app.status.label} · {PAGES.find((p) => p.id === page)?.name ?? 'Wi-Fi'} · Sir Twists-a-Lot</title>
</svelte:head>
<svelte:window onkeydowncapture={keys} onclickcapture={did} oninputcapture={did} onhashchange={() => app.clear()} />

<div class="head">
  <Bar />
  {#if lost && app.moving}
    <div class="lost" role="alert">
      <p>
        <strong>The machine is changing its Wi-Fi.</strong> Put this device on "{app.moving.to}" too{#if app.moving.password}, with the password <strong>{app.moving.password}</strong>{/if}, then open <a href={app.moving.url}>{app.moving.url}</a>.
        {#if app.moving.back}If that doesn't work, the machine is back on "{app.moving.back}" within a minute.{/if}
      </p>
    </div>
  {:else if lost && page !== 'wifi'}
    <div class="lost" role="alert">
      <p><strong>No connection to the machine.</strong> It may still be moving. If you need to stop it, press Start on the machine or lift the lid. Trying to connect again.</p>
    </div>
  {/if}

  {#if app.live && app.state && !view.timing && (page === 'machine' || page === 'times')}<MatClock mats={app.state.mats} />{/if}

  {#if app.notice}
    <div class="notice" role={app.notice.tone === 'wrong' ? 'alert' : 'status'}>
      <Trouble problem={app.notice.problem} tone={app.notice.tone} ondismiss={() => app.clear()} />
    </div>
  {/if}
</div>

<main class={{ old: page !== 'wifi' && !app.live && app.state !== null }} inert={page !== 'wifi' && !app.live}>
  {#if page === 'wifi'}
    <Wifi />
  {:else if app.state === null}
    <div class="empty">
      <h1>{lost ? "Can't reach the machine" : 'Connecting to the machine'}</h1>
      <p class="muted">{lost ? 'Check that it has power and that you are on the same network.' : 'This takes a moment.'}</p>
    </div>
  {:else if page === 'machine'}
    <Machine state={app.state} />
  {:else if page === 'times'}
    <Times />
  {:else if page === 'practice'}
    <Practice state={app.state} />
  {:else if page === 'famous'}
    <Famous />
  {:else if page === 'cameras'}
    <Cameras state={app.state} />
  {:else if page === 'cube'}
    <Cube state={app.state} />
  {:else if page === 'tune'}
    <Tune state={app.state} />
  {:else if page === 'calibrate'}
    <Calibrate state={app.state} />
  {:else if page === 'history' && run !== null}
    {#key run}<Run id={run} />{/key}
  {:else if page === 'history'}
    <History state={app.state} />
  {:else}
    <System state={app.state} />
  {/if}
</main>

{#if app.live && app.state?.mock && view.mockOpen}
  <MockPanel mock={app.state.mock} />
{/if}
<div class={['under', { mock: view.mockOpen }]} style:--mock-height={view.mockHeight === null ? null : `${view.mockHeight}px`}></div>

<style>
  main {
    transition: opacity 0.2s;
  }
  /* Stays in view, so a problem is seen wherever the page is scrolled to. */
  .head {
    position: sticky;
    top: 0;
    z-index: 10;
  }
  main.old {
    filter: grayscale(1);
    opacity: 0.45;
  }
  .lost p,
  .notice > :global(*) {
    max-width: 1480px;
    margin: 0 auto;
  }
  .lost {
    padding: 12px var(--gutter);
    background: var(--ink);
    color: #17130e;
  }
  .notice {
    padding: 12px var(--gutter);
    border-bottom: 1px solid var(--line);
    background: var(--base);
  }
  .empty {
    display: grid;
    align-content: center;
    justify-items: center;
    gap: 10px;
    min-height: 60dvh;
    padding: var(--gutter);
    text-align: center;
  }
  /* Room for what is fixed to the bottom on phones. */
  @media (max-width: 860px) {
    .under {
      height: calc(70px + env(safe-area-inset-bottom));
    }
    .under.mock {
      height: calc(70px + var(--mock-height, 50dvh));
    }
  }
</style>
