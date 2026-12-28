<script lang="ts">
  import { app } from '../state/app.svelte.ts';
  import { clock, volts } from '../state/describe.ts';
  import { PAGES, view } from '../state/view.svelte.ts';
  import Icon from './Icon.svelte';
  import Ring from './Ring.svelte';

  const machine = $derived(app.live ? app.state?.machine : undefined);
  // The Pico calls anything under 22 V too low to start.
  const powered = $derived((machine?.inputs.motor_mv ?? 0) >= 22_000);
  let sent = $state(false);
  async function stop() {
    sent = true;
    await app.stop();
    setTimeout(() => (sent = false), 600);
  }
</script>

<header>
  <div class="top">
    <a class="plate" href="#/machine" aria-label="Sir Twists-a-Lot, to the Machine page">
      <svg viewBox="0 0 26 20" width="24" height="18" aria-hidden="true">
        <path d="M2.500 14.500 1 3l6.500 4.300L13 0l5.500 7.300L25 3l-1.500 11.500zM2.700 16.500h20.600V20H2.700z" fill="var(--accent-deep)" />
      </svg>
      <span>Sir Twists-a-Lot</span>
    </a>

    <div class="status">
      <p class="state" role="status">
        <Ring ring={app.status.ring} size={16} />
        <strong>{app.status.label}</strong>
        {#if machine && app.armedLeft > 0 && !app.state?.run}
          <span class="muted number armed" aria-hidden="true">armed {clock(app.armedLeft)}</span>
        {/if}
      </p>
      {#if machine}
        <ul class="signs">
          <li class={{ bad: !machine.inputs.loop_closed }}>
            <span aria-hidden="true">{machine.inputs.loop_closed ? '✓' : '✕'}</span>
            <span>Lid, lever, heat<span class="sr">{machine.inputs.loop_closed ? ' closed' : ' open'}</span></span>
          </li>
          <li class={{ bad: !powered }}>
            <span aria-hidden="true">{powered ? '✓' : '✕'}</span>
            <span class="number">{volts(machine.inputs.motor_mv)}<span class="sr"> motor voltage</span></span>
          </li>
        </ul>
      {/if}
    </div>
    {#if app.state?.mode.mock_motion || app.state?.mode.mock_cameras}
      <button class="mock" aria-expanded={view.mockOpen} aria-controls="mock" onclick={() => (view.mockOpen = !view.mockOpen)}>MOCK</button>
    {/if}

    <div class="stopping">
      <p class="aside" id="stop-note">Not an emergency stop. <br />Use the red button.</p>
      <button class="stop" onclick={stop} aria-describedby="stop-note" aria-keyshortcuts="Escape">{sent ? 'STOPPING' : 'STOP'}</button>
    </div>
  </div>
  <nav aria-label="Pages">
    {#each PAGES as page (page.id)}
      <a href="#/{page.id}" aria-current={view.at.page === page.id ? 'page' : undefined}>
        <span class="icon"><Icon name={page.id} /></span>
        {page.name}
      </a>
    {/each}
  </nav>
</header>

<style>
  header {
    background: var(--base);
    border-bottom: 1px solid var(--line);
  }
  .top {
    display: flex;
    align-items: center;
    gap: 14px 28px;
    max-width: 1480px;
    margin: 0 auto;
    padding: 12px var(--gutter) 8px;
  }
  /* The name plate on the machine: white, with two screws. */
  .plate {
    --accent-deep: #c4500e;
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 9px;
    padding: 9px 22px;
    border-radius: 3px;
    background: var(--ink);
    color: #17130e;
    font-variation-settings: 'wdth' 122;
    font-size: 1.08rem;
    font-weight: 800;
    letter-spacing: -0.015em;
    line-height: 1.2;
    white-space: nowrap;
    text-decoration: none;
  }
  .plate:hover {
    color: #17130e;
  }
  .plate::before,
  .plate::after {
    content: '';
    position: absolute;
    top: 50%;
    width: 5px;
    height: 5px;
    margin-top: -2.5px;
    border-radius: 50%;
    background: #8b857a;
  }
  .plate::before {
    left: 8px;
  }
  .plate::after {
    right: 8px;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 6px 24px;
    min-width: 0;
  }
  .state {
    display: flex;
    align-items: center;
    gap: 9px;
    font-size: 1.1rem;
    white-space: nowrap;
  }
  .state strong {
    font-variation-settings: var(--wide);
  }
  .signs {
    display: flex;
    gap: 18px;
    color: var(--muted);
    font-size: 0.92rem;
    white-space: nowrap;
  }
  .signs li {
    display: flex;
    gap: 6px;
  }
  .bad {
    color: var(--ink);
    font-weight: 600;
  }
  .armed {
    font-size: 0.92rem;
  }
  .mock {
    min-height: 32px;
    padding: 2px 10px;
    border: 1.5px dashed var(--ink);
    border-radius: 4px;
    background: transparent;
    font-size: 0.8rem;
    font-weight: 700;
    letter-spacing: 0.04em;
    cursor: pointer;
  }
  .mock:hover,
  .mock[aria-expanded='true'] {
    background: var(--ink);
    color: var(--base);
  }
  .stopping {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-left: auto;
  }
  .aside {
    color: var(--muted);
    font-size: 0.82rem;
    line-height: 1.3;
    text-align: right;
  }
  .stop {
    min-width: 132px;
    min-height: 52px;
    padding: 6px 20px;
    border: 0;
    border-radius: var(--radius);
    background: var(--stop);
    color: #fff;
    font-variation-settings: var(--wide);
    font-size: 1.15rem;
    font-weight: 800;
    letter-spacing: 0.02em;
    cursor: pointer;
  }
  .stop:hover {
    background: var(--stop-hover);
  }
  nav {
    display: flex;
    gap: 28px;
    max-width: 1480px;
    margin: 0 auto;
    padding: 0 var(--gutter);
  }
  nav a {
    padding: 8px 0 10px;
    border-bottom: 3px solid transparent;
    color: var(--muted);
    font-weight: 600;
    text-decoration: none;
  }
  nav a:hover {
    color: var(--ink);
  }
  nav [aria-current] {
    border-color: var(--accent);
    color: var(--ink);
  }
  .icon {
    display: none;
  }

  @media (max-width: 1080px) {
    .armed {
      display: none;
    }
  }
  @media (max-width: 860px) {
    header {
      border-bottom: 0;
    }
    .top {
      display: grid;
      grid-template-columns: 1fr auto;
      padding-top: 10px;
      gap: 6px 12px;
    }
    .plate {
      justify-self: start;
      padding: 7px 18px;
      font-size: 0.92rem;
    }
    .plate svg {
      width: 20px;
    }
    .status {
      grid-row: 2;
      grid-column: 1 / -1;
      justify-content: space-between;
      min-height: 28px;
    }
    /* Its button and its note go to different rows. */
    .stopping {
      display: contents;
    }
    .aside {
      grid-row: 3;
      grid-column: 1;
      align-self: center;
      text-align: left;
    }
    .stop {
      grid-row: 1;
      grid-column: 2;
      min-width: 108px;
      min-height: 48px;
    }
    .signs {
      gap: 12px;
      font-size: 0.85rem;
    }
    .mock {
      grid-row: 3;
      grid-column: 2;
      justify-self: end;
    }
    nav {
      position: fixed;
      right: 0;
      bottom: 0;
      left: 0;
      z-index: 10;
      display: grid;
      grid-template-columns: repeat(7, 1fr);
      gap: 0;
      padding: 0 2px env(safe-area-inset-bottom);
      border-top: 1px solid var(--line);
      background: var(--base);
    }
    nav a {
      display: grid;
      justify-items: center;
      gap: 2px;
      padding: 8px 0 7px;
      border-top: 3px solid transparent;
      border-bottom: 0;
      font-size: 0.7rem;
    }
    nav a:focus-visible {
      outline-offset: -3px;
    }
    .icon {
      display: block;
      height: 22px;
    }
  }
</style>
