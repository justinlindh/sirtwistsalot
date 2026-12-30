<script lang="ts">
  import { onMount } from 'svelte';
  import type { LogLine } from '../lib/api/LogLine';
  import type { ScreenInfo } from '../lib/api/ScreenInfo';
  import type { State } from '../lib/api/State';
  import type { SystemInfo } from '../lib/api/SystemInfo';
  import { BACKUP_URL, client, REPORT_URL } from '../lib/client.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { view } from '../lib/state/view.svelte.ts';
  import Choice from '../lib/ui/Choice.svelte';
  import Log from '../lib/ui/Log.svelte';
  import SmartCubeList from '../lib/ui/SmartCubeList.svelte';
  import Trouble from '../lib/ui/Trouble.svelte';
  import Wifi from '../lib/ui/Wifi.svelte';

  let { state: machine }: { state: State } = $props();

  let info = $state.raw<SystemInfo | null>(null);
  let earlier = $state.raw<LogLine[]>([]);
  // The live log begins when the page was opened. What came before is asked for once.
  type Level = 'debug' | 'info' | 'warn' | 'error';
  const LEVELS: Level[] = ['debug', 'info', 'warn', 'error'];
  let level = $state<Level>('info');
  const lines = $derived(
    merge(earlier, app.log).filter((l) => LEVELS.indexOf(l.level as Level) >= LEVELS.indexOf(level)),
  );

  function merge(old: readonly LogLine[], live: readonly LogLine[]): LogLine[] {
    const key = (l: LogLine) => `${l.at} ${l.source} ${l.text}`;
    const seen = new Set(old.map(key));
    return [...old, ...live.filter((l) => !seen.has(key(l)))].sort((a, b) => a.at - b.at);
  }

  $effect(() => {
    if (app.live) void app.load('log', async () => (earlier = await client.log()));
  });
  onMount(() => {
    const load = () => client.system().then((i) => (info = i), () => {});
    void load();
    const timer = setInterval(() => {
      if (!view.hidden && app.live) void load();
    }, 5000);
    return () => clearInterval(timer);
  });

  const uptime = (s: number) => {
    const [d, h, m] = [Math.floor(s / 86_400), Math.floor(s / 3600) % 24, Math.floor(s / 60) % 60];
    return d > 0 ? `${d} d ${h} h` : h > 0 ? `${h} h ${m} min` : `${m} min`;
  };

  function touchscreen(screen: ScreenInfo | null): string {
    if (screen === null) return 'not connected';
    if (screen.updating !== null) return `getting a new version, ${Math.floor(screen.updating * 100)} %`;
    return screen.matches ? screen.version : `${screen.version}, doesn't match this version`;
  }

  /** Once its program works, the Pico needs no word here. */
  const PICO_TROUBLE = ['flashing', 'firmware_mismatch', 'pico_unreachable', 'pico_wires', 'pico_refuses', 'pico_deaf', 'no_openocd'];

  type Job = 'restart' | 'reboot' | 'shutdown' | 'flash' | 'restore';
  const JOBS: Record<Job, { button: string; ask: string; go: string; done: string }> = {
    restart: { button: 'Restart program', ask: 'The page is gone for a few seconds.', go: 'Restart', done: 'Restarting the program.' },
    reboot: { button: 'Restart Pi', ask: 'The page is gone for about a minute.', go: 'Restart the Pi', done: 'Restarting the Pi.' },
    shutdown: { button: 'Shut down Pi', ask: 'To start it again, switch the machine off and on.', go: 'Shut down', done: 'Shutting down.' },
    flash: { button: 'Flash the Pico', ask: "The machine does this by itself when it's needed. It takes a few seconds, and the motors stay off meanwhile.", go: 'Flash it', done: 'The Pico runs the right program.' },
    restore: { button: 'Restore a backup', ask: 'Replaces all settings and the calibration.', go: 'Restore', done: 'Backup restored.' },
  };
  let asking = $state<Job | null>(null);
  let busy = $state(false);
  let file = $state.raw<File | null>(null);
  let input: HTMLInputElement;

  async function run(job: Job) {
    if (busy) return;
    busy = true;
    const ok = await app.act(() => (job === 'restore' ? client.restoreBackup(file!) : client.systemDo(job)));
    busy = false;
    asking = null;
    if (ok) app.tell(JOBS[job].done);
    file = null;
    input.value = '';
  }
</script>

{#snippet row(label: string, value: string, bad = false)}
  <div class={{ bad }}><dt>{label}</dt><dd class="number">{value}</dd></div>
{/snippet}

{#snippet job(name: Job)}
  <button class="button" disabled={busy || (machine.run !== null)} onclick={() => { asking = name;}}>{JOBS[name].button}</button>
{/snippet}

{#snippet confirm(jobs: Job[])}
  {#if asking && jobs.includes(asking)}
    <div class="ask" role="alert">
      <p>{asking === 'restore' && file ? `${file.name}. ` : ''}{JOBS[asking].ask}</p>
      <div class="row">
        <button class="button main" disabled={busy} onclick={() => run(asking!)}>{JOBS[asking].go}</button>
        <button class="button" disabled={busy} onclick={() => (asking = null)}>Cancel</button>
      </div>
    </div>
  {/if}
{/snippet}

<div class="page">
  <h1>System</h1>
  {#if machine.machine.blocked && PICO_TROUBLE.includes(machine.machine.blocked.code)}
    <Trouble problem={machine.machine.blocked} />
  {/if}
  {#if info?.power_warning}
    <Trouble problem={{ code: 'power', message: "The Pi isn't getting enough power.", fix: 'Check its supply and cable.' }} />
  {/if}

  {#if machine.machine.notice?.code.startsWith('data_')}
    <Trouble problem={machine.machine.notice} />
  {/if}

  <div class="layout">
    <div class="stack column">
      <Wifi />
      <section class="stack" aria-labelledby="health">
      <h2 id="health">Health</h2>
      <dl>
        {@render row('Version', info?.version ?? machine.mode.version)}
        {@render row('Pico', info ? (info.firmware ?? 'not answering') : '–', info !== null && !info.firmware_matches)}
        {@render row('Running for', info ? uptime(info.uptime_s) : '–')}
        {@render row('Pi temperature', info?.temperature_c != null ? `${info.temperature_c.toFixed(0)} °C` : '–')}
        {@render row('Free space', info ? `${(info.free_bytes / 1e9).toFixed(1)} GB` : '–')}
        {@render row('Pico link', !machine.machine.link_up ? 'down' : info ? `up, ${info.link_errors} errors` : 'up', !machine.machine.link_up)}
        {@render row('Top camera', machine.machine.top_camera_up ? 'up' : 'down', !machine.machine.top_camera_up)}
        {@render row('Lower camera', machine.machine.lower_camera_up ? 'up' : 'down', !machine.machine.lower_camera_up)}
        {@render row('Camera restarts', info ? String(info.camera_restarts) : '–')}
        {@render row('Touchscreen', info ? touchscreen(info.screen) : '–', info?.screen?.matches === false)}
        {#each info?.receivers ?? [] as { name, trouble } (name)}{@render row(name, trouble ?? 'ready')}{/each}
      </dl>
      </section>
    </div>

    <section class="stack" aria-labelledby="power">
      {#if machine.run}<p>A run is going. The buttons here work again when it has ended.</p>{/if}
      <h2 id="power">Power</h2>
      {#if info?.power_safe}
        <p class="muted">You can switch the machine off at any moment. Its memory card is protected.</p>
      {:else if info?.power_safe === false}
        <p>The memory card isn't protected now. Shut down before you switch the machine off.</p>
      {/if}
      <div class="row">{@render job('shutdown')}{@render job('reboot')}{@render job('restart')}</div>
      {@render confirm(['shutdown', 'reboot', 'restart'])}

      <h2>Pico</h2>
      <div class="row">{@render job('flash')}</div>
      {@render confirm(['flash'])}

      <h2>Settings and calibration</h2>
      <div class="row">
        <a class="button" href={BACKUP_URL} download>Save a backup</a>
        <button class="button" disabled={busy || machine.run !== null} onclick={() => input.click()}>Restore a backup</button>
        <input
          type="file"
          class="sr"
          tabindex="-1"
          aria-label="Backup file"
          bind:this={input}
          onchange={() => {
            file = input.files?.[0] ?? null;
            asking = file ? 'restore' : null;
          }}
        />
      </div>
      {@render confirm(['restore'])}

      <h2>Smart cubes</h2>
      <SmartCubeList cubes={machine.smart_cubes} />
    </section>
  </div>

  <section class="stack" aria-labelledby="log">
    <div class="loghead">
      <h2 id="log">Log</h2>
      <Choice label="Show" bind:value={level} options={[{ value: 'debug', label: 'All' }, { value: 'info', label: 'Info' }, { value: 'warn', label: 'Warnings' }, { value: 'error', label: 'Errors' }]} />
      <a class="button" href={REPORT_URL} download>Download a bug report</a>
    </div>
    <Log {lines} label="Log" follow />
  </section>
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr);
    gap: 40px 72px;
  }
  .column {
    gap: 40px;
  }
  .layout h2:not(:first-child) {
    margin-top: 16px;
  }
  dl div {
    display: flex;
    justify-content: space-between;
    gap: 20px;
    padding: 9px 0;
    border-bottom: 1px solid var(--line);
  }
  dt {
    color: var(--muted);
  }
  dd {
    font-weight: 600;
  }
  .bad dd::before {
    content: '✕ ';
    color: var(--ring-red);
  }
  .ask {
    display: grid;
    gap: 12px;
    padding: 4px 0 4px 16px;
    border-left: 4px solid var(--accent);
  }
  .loghead {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 14px 28px;
  }
  .loghead h2 {
    align-self: center;
  }
  .loghead a {
    margin-left: auto;
  }
  @media (max-width: 980px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
    }
    .loghead a {
      margin-left: 0;
    }
  }
</style>
