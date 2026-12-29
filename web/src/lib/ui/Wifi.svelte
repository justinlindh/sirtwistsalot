<!-- The machine's Wi-Fi: where it is, what else is near, and what it knows. Shows nothing where the Wi-Fi is
none of the machine's business. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { encode } from 'uqr';
  import type { Wifi } from '../api/Wifi';
  import type { WifiNetwork } from '../api/WifiNetwork';
  import { client, RequestError } from '../client.ts';
  import { app } from '../state/app.svelte.ts';
  import { view } from '../state/view.svelte.ts';
  import Trouble from './Trouble.svelte';

  /** `brief` leaves out what doesn't help to get the machine into a network. */
  let { brief = false }: { brief?: boolean } = $props();

  const LOOK_MS = 2000;
  const id = $props.id();

  let wifi = $state.raw<Wifi | null>(null);
  /** The row that is open. The one for a network that doesn't tell its name is called `OTHER`. */
  const OTHER = '\n';
  let open = $state<string | null>(null);
  let otherName = $state('');
  let password = $state('');
  let sending = $state(false);
  /** The failure that the page has reacted to, so that closing its row again works. */
  let seenFailure = '';

  const now = $derived(wifi?.now ?? { kind: 'missing' as const });
  const here = $derived(now.kind === 'joined' || now.kind === 'joining' ? now.name : null);
  const joining = $derived(now.kind === 'joining');
  const nearby = $derived(wifi?.nearby.filter((n) => n.name !== here) ?? []);
  const forgettable = $derived(wifi?.known.filter((n) => n !== here || (now.kind === 'joined' && wifi?.cable)) ?? []);

  /** The code as one path, a square for each dark spot. */
  const code = $derived.by(() => {
    if (!wifi?.own.code) return null;
    const { data, size } = encode(wifi.own.code, { border: 2 });
    return { size, path: data.flatMap((row, y) => row.flatMap((dark, x) => (dark ? `M${x} ${y}h1v1h-1z` : []))).join('') };
  });

  function show(next: Wifi): void {
    const failure = next.now.kind !== 'joining' && next.failed ? `${next.failed.name}\n${next.failed.problem.code}` : '';
    // The password is still there, so a slip of the finger is quickly mended.
    if (next.failed && failure && failure !== seenFailure && open === null && next.failed.name !== next.own.name) {
      const near = next.nearby.some((n) => n.name === next.failed!.name);
      open = near ? next.failed.name : OTHER;
      if (!near) otherName = next.failed.name;
    }
    seenFailure = failure;
    if (app.moving && next.now.kind !== 'joining' && (next.failed || (next.now.kind === 'joined' && next.now.name === app.moving.to) || next.own.chosen)) app.move(null);
    wifi = next;
  }

  onMount(() => {
    let timer: ReturnType<typeof setTimeout>;
    let ended = false;
    const look = async () => {
      if (!view.hidden) {
        try {
          show(await client.wifi());
        } catch (e) {
          // On a computer whose Wi-Fi is its owner's business, there is nothing to show, ever.
          if (e instanceof RequestError && e.problem.code === 'not_found') return;
        }
      }
      if (!ended) timer = setTimeout(look, LOOK_MS);
    };
    void look();
    return () => {
      ended = true;
      clearTimeout(timer);
    };
  });

  function toggle(row: string): void {
    open = open === row ? null : row;
    password = '';
  }

  async function join(name: string, needed: boolean): Promise<void> {
    if (sending || !wifi || !name) return;
    sending = true;
    const back = now.kind === 'joined' ? now.name : now.kind === 'own' ? wifi.own.name : null;
    const wish = { name, password: needed && password ? password : null, hidden: open === OTHER };
    seenFailure = '';
    if (await app.act(() => client.joinWifi(wish))) {
      wifi = { ...wifi, now: { kind: 'joining', name }, failed: null };
      if (!wifi.cable) app.move({ to: name, password: null, back, url: wifi.url });
      open = null;
    }
    sending = false;
  }

  async function useOwn(): Promise<void> {
    if (sending || !wifi) return;
    sending = true;
    const { own, cable, url } = wifi;
    seenFailure = '';
    if (await app.act(client.useOwnWifi)) {
      if (now.kind === 'own') wifi = { ...wifi, own: { ...own, chosen: true } };
      else {
        if (!cable) app.move({ to: own.name, password: own.password, back: now.kind === 'joined' ? now.name : null, url });
        wifi = { ...wifi, now: { kind: 'joining', name: own.name }, failed: null };
      }
      open = null;
    }
    sending = false;
  }

  async function forget(name: string): Promise<void> {
    if (await app.act(() => client.forgetWifi(name))) wifi = wifi && { ...wifi, known: wifi.known.filter((n) => n !== name) };
  }

  const knows = (n: WifiNetwork) => wifi?.known.includes(n.name) ?? false;
  /** Known ones need none, unless it has just turned out to be wrong. */
  const asks = (n: WifiNetwork) => n.lock === 'password' && (!knows(n) || wifi?.failed?.name === n.name);
</script>

{#snippet bars(strength: number)}
  <svg class="bars" viewBox="0 0 20 16" width="20" height="16" role="img" aria-label="{strength} %">
    {#each [0, 1, 2, 3] as i (i)}
      <rect x={i * 5 + 0.5} y={12 - i * 4} width="4" height={4 + i * 4} rx="1" class={{ on: strength >= i * 25 }} />
    {/each}
  </svg>
{/snippet}

{#snippet form(name: string, needsPassword: boolean)}
  <form
    class="stack join"
    onsubmit={(e) => {
      e.preventDefault();
      void join(name.trim(), needsPassword);
    }}
  >
    {#if open === OTHER}
      <div>
        <label for="{id}-name">Name</label>
        <input id="{id}-name" type="text" maxlength="32" autocapitalize="none" autocomplete="off" autocorrect="off" spellcheck="false" bind:value={otherName} />
      </div>
    {/if}
    {#if needsPassword}
      <div>
        <label for="{id}-password">Password{open === OTHER ? ', if it has one' : ''}</label>
        <!-- In plain sight, since a typing mistake costs a minute. -->
        <!-- svelte-ignore a11y_autofocus -->
        <input id="{id}-password" type="text" autofocus={open !== OTHER} autocapitalize="none" autocomplete="off" autocorrect="off" spellcheck="false" bind:value={password} />
      </div>
    {/if}
    {#if wifi?.cable}
      <p class="muted small-text">The machine stays on its cable as well, so this page stays.</p>
    {:else if now.kind === 'joined' || now.kind === 'own'}
      <p class="muted small-text">
        This page may lose the machine then. Put this device on {name ? `"${name}"` : 'the same network'} too, and open <strong>{wifi?.url}</strong>. If the machine can't get in, it goes back by itself.
      </p>
    {/if}
    <div class="row">
      <button class="button main" disabled={sending || joining || !name.trim() || (needsPassword && open !== OTHER && !password)}>Connect</button>
      <button type="button" class="button" onclick={() => (open = null)}>Cancel</button>
    </div>
  </form>
{/snippet}

{#if wifi}
  <section class="stack" aria-labelledby="{id}-title">
    <h2 id="{id}-title" class={{ sr: brief }}>Wi-Fi</h2>
    <div class="now" role="status">
      {#if now.kind === 'joined'}
        <p>{@render bars(now.strength)} Connected to <strong>{now.name}</strong></p>
        <p class="muted small-text">Find the machine at {wifi.url}{wifi.ip ? ` or http://${wifi.ip}` : ''}</p>
      {:else if now.kind === 'joining'}
        <p>{now.name === wifi.own.name ? 'Opening' : 'Connecting to'} <strong>{now.name}</strong>…</p>
      {:else if now.kind === 'own'}
        {#if wifi.own.chosen}
          <p>The machine uses its own network, <strong>{wifi.own.name}</strong>, until you choose another one.</p>
        {:else}
          <p>The machine knows no network here, so it has opened its own, <strong>{wifi.own.name}</strong>. Choose the one that it should join.</p>
        {/if}
      {:else if now.kind === 'alone'}
        <p>{wifi.cable ? 'Not connected to any Wi-Fi.' : 'Looking for a network that the machine knows.'}</p>
      {:else}
        <p>The machine's Wi-Fi doesn't answer.</p>
      {/if}
      {#if wifi.cable}<p class="muted small-text">A network cable connects the machine{wifi.ip && now.kind !== 'joined' ? `. Find it at ${wifi.url} or http://${wifi.ip}` : '.'}</p>{/if}
    </div>
    {#if wifi.failed && !joining}<Trouble problem={wifi.failed.problem} />{/if}

    {#if now.kind !== 'missing'}
      <div>
        <h3>Networks nearby</h3>
        <ul>
          {#each nearby as n (n.name)}
            <li class={{ open: open === n.name }}>
              <button class="line" disabled={n.lock === 'other' || joining} aria-expanded={open === n.name} onclick={() => toggle(n.name)}>
                {@render bars(n.strength)}
                <span class="name">{n.name}</span>
                {#if knows(n)}<span class="muted small-text">known</span>{/if}
                {#if n.lock === 'other'}<span class="small-text">needs a user name</span>{/if}
                {#if n.lock !== 'open'}
                  <svg class="lock" viewBox="0 0 16 16" width="16" height="16" role="img" aria-label="Password needed">
                    <path d="M3 7h10v7H3zM5 7V5a3 3 0 0 1 6 0v2" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round" />
                  </svg>
                {/if}
              </button>
              {#if open === n.name}{@render form(n.name, asks(n))}{/if}
            </li>
          {:else}
            <li class="muted none">None found yet.</li>
          {/each}
          <li class={{ open: open === OTHER }}>
            <button class="line" disabled={joining} aria-expanded={open === OTHER} onclick={() => toggle(OTHER)}>
              <span class="name">Another network, by its name</span>
            </button>
            {#if open === OTHER}{@render form(otherName, true)}{/if}
          </li>
        </ul>
      </div>

      <div class="stack own">
        <h3>Its own network</h3>
        {#if !brief && code}
          <div class="ticket">
            <svg class="code" viewBox="0 0 {code.size} {code.size}" role="img" aria-label="Code for joining {wifi.own.name}" shape-rendering="crispEdges">
              <path d={code.path} />
            </svg>
            <dl>
              <dt>Name</dt>
              <dd>{wifi.own.name}</dd>
              <dt>Password</dt>
              <dd class="password">{wifi.own.password}</dd>
            </dl>
          </div>
        {/if}
        {#if !wifi.own.chosen}
          <p class="muted small-text">
            Good where the Wi-Fi wants a login page, or keeps devices from seeing each other. {now.kind === 'own' ? 'It then stays' : 'It opens at once, and stays'} until you choose another one, also after switching off and on.
          </p>
          <div><button class="button" disabled={sending || joining} onclick={useOwn}>Use its own network here</button></div>
        {/if}
      </div>

      {#if forgettable.length > 0 && !brief}
        <div>
          <h3>Known networks</h3>
          <ul>
            {#each forgettable as name (name)}
              <li class="line">
                <span class="name">{name}</span>
                <button class="button small" disabled={joining} onclick={() => forget(name)}>Forget<span class="sr"> {name}</span></button>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    {/if}
  </section>
{/if}

<style>
  .now {
    display: grid;
    gap: 4px;
    overflow-wrap: anywhere;
  }
  ul {
    margin-top: 8px;
    border-top: 1px solid var(--line);
  }
  li {
    border-bottom: 1px solid var(--line);
  }
  .none {
    padding: 11px 4px;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 48px;
    padding: 6px 4px;
    text-align: left;
  }
  button.line {
    border: 0;
    background: none;
    cursor: pointer;
  }
  button.line:hover:not(:disabled) {
    background: var(--raised);
  }
  button.line:disabled {
    color: #918a7e;
    cursor: not-allowed;
  }
  .name {
    flex: 1;
    min-width: 0;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .open {
    background: var(--base);
  }
  .join {
    gap: 12px;
    padding: 4px 12px 16px;
  }
  .join label {
    display: block;
    margin-bottom: 4px;
    font-weight: 600;
  }
  .join p {
    overflow-wrap: anywhere;
  }
  .own {
    gap: 12px;
  }
  .ticket {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 16px 20px;
  }
  /* Phones want it dark on light. */
  .code {
    flex: none;
    width: 148px;
    height: 148px;
    border-radius: var(--radius);
    background: #fff;
  }
  .code path {
    fill: #000;
  }
  dt {
    color: var(--muted);
    font-size: 0.9rem;
  }
  dd {
    font-weight: 600;
  }
  dd + dt {
    margin-top: 8px;
  }
  .password {
    font-size: 1.15rem;
    letter-spacing: 0.04em;
    user-select: all;
  }
  .bars {
    flex: none;
    vertical-align: -2px;
    margin-right: 4px;
  }
  rect {
    fill: var(--line);
  }
  .on {
    fill: var(--ink);
  }
  .lock {
    flex: none;
    color: var(--muted);
  }
</style>
