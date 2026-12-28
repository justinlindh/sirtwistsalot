<script lang="ts">
  import type { JsonValue } from '../lib/api/serde_json/JsonValue';
  import type { Profile } from '../lib/api/Profile';
  import type { SettingDef } from '../lib/api/SettingDef';
  import type { Settings } from '../lib/api/Settings';
  import type { SettingsVersion } from '../lib/api/SettingsVersion';
  import type { State } from '../lib/api/State';
  import { client } from '../lib/client.ts';
  import { app } from '../lib/state/app.svelte.ts';
  import { TIPS, tipsOf, when } from '../lib/state/describe.ts';
  import { changes, freeName, invalid, rebase, toConfirm, unusable } from '../lib/state/draft.ts';
  import SpeedGraph from '../lib/ui/SpeedGraph.svelte';
  import Trouble from '../lib/ui/Trouble.svelte';

  let { state: machine }: { state: State } = $props();

  const defs = $derived(app.schema);
  let versions = $state.raw<SettingsVersion[]>([]);
  // svelte-ignore state_referenced_locally
  let base = $state.raw<Settings>(machine.settings);
  // svelte-ignore state_referenced_locally
  let draft = $state<Settings>(structuredClone(machine.settings));
  let confirming = $state(false);
  let saving = $state(false);
  let saved = $state(false);

  const changed = $derived(changes(base, draft));
  const newTips = $derived(changed.includes('tips') ? TIPS[tipsOf(draft)] : null);
  const confirms = $derived([
    ...(newTips
      ? [{ label: `Fit the ${newTips.name.toLowerCase()} as well`, reason: `This only tells the program. Swap the real tips on all six motors before the next run. ${newTips.name} are ${newTips.use}.` }]
      : []),
    ...toConfirm(defs, changed),
  ]);
  const profile = $derived(draft.profiles.find((p) => p.name === draft.values['motion.profile']));
  const hidden = $derived(unusable(defs, base));
  const profileDefs = $derived(defs.filter((d) => d.key.startsWith('profile.')));
  const groups = $derived.by(() => {
    const out = new Map<string, SettingDef[]>();
    for (const d of defs) {
      if (d.key.startsWith('profile.') || d.key === 'motion.profile') continue;
      out.set(d.group, [...(out.get(d.group) ?? []), d]);
    }
    return [...out];
  });
  const field = (d: SettingDef) => d.key.slice('profile.'.length) as 'speed' | 'accel' | 'settle_ms' | 'overshoot_deg' | 'return_deg';
  const nameWrong = $derived.by(() => {
    const names = draft.profiles.map((p) => p.name.trim());
    if (names.includes('')) return 'A profile needs a name.';
    return new Set(names).size < names.length ? 'Two profiles have the same name.' : null;
  });
  const wrong = $derived(
    nameWrong !== null ||
      defs.some((d) =>
        d.key.startsWith('profile.')
          ? draft.profiles.some((p) => !p.builtin && invalid(d, p[field(d)]) !== null)
          : invalid(d, draft.values[d.key]) !== null,
      ),
  );
  const nameOf = (key: string) => (key === 'profiles' ? 'List of profiles' : (defs.find((d) => d.key === key)?.label ?? key));

  // Taking the risky change back leaves nothing to confirm.
  $effect(() => {
    if (confirms.length === 0) confirming = false;
  });

  async function load() {
    await app.load('versions', async () => {
      versions = await client.settingsVersions();
    });
  }
  $effect(() => {
    if (app.live) void load();
  });
  // Someone else may save while this page is open. Unsaved edits here stay.
  $effect(() => {
    const now = machine.settings;
    if (now.version === base.version) return;
    remind(base, now);
    draft = structuredClone(rebase(base, $state.snapshot(draft), now));
    base = now;
    void load();
  });

  // Stays until it's dismissed, since the machine can't see which tips are on the motors.
  let swap = $state(false);
  function remind(before: Settings, after: Settings) {
    if (tipsOf(before) !== tipsOf(after)) swap = true;
  }

  async function save(): Promise<boolean> {
    if (wrong || saving) return false;
    if (confirms.length > 0 && !confirming) {
      confirming = true;
      return false;
    }
    saving = true;
    const ok = await app.act(async () => {
      const now = await client.saveSettings($state.snapshot(draft) as Settings);
      remind(base, now);
      base = now;
      draft = structuredClone(now);
    });
    saving = false;
    confirming = false;
    if (ok) {
      saved = true;
      setTimeout(() => (saved = false), 2000);
      void load();
    }
    return ok;
  }
  function discard() {
    draft = structuredClone(base);
    confirming = false;
  }
  async function restore(version: number) {
    if (await app.act(() => client.restoreSettings(version))) confirming = false;
  }

  function copy() {
    if (!profile) return;
    const name = freeName(draft.profiles, profile.name);
    draft.profiles.push({ ...$state.snapshot(profile), name, builtin: false });
    draft.values['motion.profile'] = name;
  }
  function remove(p: Profile) {
    draft.profiles = draft.profiles.filter((q) => q !== p);
    draft.values['motion.profile'] = draft.profiles[0]!.name;
  }
  function rename(p: Profile, name: string) {
    p.name = name;
    draft.values['motion.profile'] = name;
  }
  const number = (text: string): JsonValue => (text.trim() === '' ? null : Number(text));

  async function test(text: string) {
    if (changed.length === 0 || (await save())) await app.run({ kind: 'turns', text });
  }
</script>

<div class="page">
  <h1>Tune</h1>
  {#if swap && machine.mock?.tips !== tipsOf(base)}
    <Trouble
      tone="note"
      problem={{ code: 'swap_tips', message: `The program now expects ${TIPS[tipsOf(base)].name.toLowerCase()}, ${TIPS[tipsOf(base)].use}.`, fix: 'Fit them to all six motors before the next run.' }}
      ondismiss={() => (swap = false)}
    />
  {/if}

  <section class="motion" aria-labelledby="profiles">
    <div class="stack">
      <h2 id="profiles">Speed profile</h2>
      <div class="row picker">
        <select aria-label="Speed profile in use" bind:value={draft.values['motion.profile']}>
          {#each draft.profiles as p, i (i)}{#if !hidden.includes(p.name)}<option value={p.name}>{p.name}{p.builtin ? '' : ' (yours)'}</option>{/if}{/each}
        </select>
        <button class="button" onclick={copy}>Copy</button>
        {#if profile && !profile.builtin}<button class="button" onclick={() => remove(profile)}>Delete</button>{/if}
      </div>
      {#if profile}
        {#if profile.builtin}
          <p class="muted">Built in, so it can't change. Copy it to make your own.</p>
        {:else}
          <div>
            <label for="profile-name">Name</label>
            <input id="profile-name" type="text" value={profile.name} oninput={(e) => rename(profile, e.currentTarget.value)} />
            {#if nameWrong}<p class="wrong">{nameWrong}</p>{/if}
          </div>
        {/if}
        <div class="fields">
          {#each profileDefs as d (d.key)}
            {const problem = $derived(profile.builtin ? null : invalid(d, profile[field(d)]))}
            <div>
              <label for={d.key}>{d.label}{#if d.unit}<span class="muted">, {d.unit}</span>{/if}</label>
              <input
                id={d.key}
                type="number"
                inputmode="decimal"
                step="any"
                value={profile[field(d)]}
                disabled={profile.builtin}
                aria-invalid={problem !== null}
                aria-describedby="{d.key}-help"
                oninput={(e) => (profile[field(d)] = number(e.currentTarget.value) as number)}
              />
              <p id="{d.key}-help" class={['small-text', { muted: !problem, wrong: problem }]}>
                {#if problem}{problem}{:else}{d.help}{/if}
              </p>
            </div>
          {/each}
        </div>
      {/if}
    </div>
    <div class="stack">
      {#if profile}<SpeedGraph {profile} slack={machine.calibration.slack} />{/if}
      <div class="stack try">
        <h3>Try it</h3>
        <p class="muted">Turns the faces and then checks that every tip is square.{changed.length > 0 ? ' Saves your changes first.' : ''}</p>
        <div class="row">
          <button class="button" disabled={!app.canStart || wrong} onclick={() => test("R R'")}>One face</button>
          <button class="button" disabled={!app.canStart || wrong} onclick={() => test("U U' R R' F F' D D' L L' B B'")}>All six</button>
        </div>
        {#if app.whyNot}<p class="muted">{app.whyNot.message} {app.whyNot.fix ?? ''}</p>{/if}
      </div>
    </div>
  </section>

  {#each groups as [group, list] (group)}
    <section aria-labelledby="group-{group}" class="group">
      <h2 id="group-{group}">{group}</h2>
      <div class="settings">
        {#each list as d (d.key)}
          {const problem = $derived(invalid(d, draft.values[d.key]))}
          <div class={['setting', { changed: changed.includes(d.key) }]}>
            {#if d.kind.type === 'bool'}
              <label class="check">
                <input type="checkbox" checked={draft.values[d.key] === true} aria-describedby="{d.key}-help" onchange={(e) => (draft.values[d.key] = e.currentTarget.checked)} />
                <span>{d.label}</span>
              </label>
            {:else}
              <label for={d.key}>{d.label}{#if d.unit}<span class="muted">, {d.unit}</span>{/if}</label>
              {#if d.kind.type === 'choice'}
                <select id={d.key} bind:value={draft.values[d.key]} aria-describedby="{d.key}-help">
                  {#each d.kind.options as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
                </select>
              {:else}
                <input
                  id={d.key}
                  type="number"
                  inputmode="decimal"
                  step="any"
                  value={draft.values[d.key]}
                  aria-invalid={problem !== null}
                  aria-describedby="{d.key}-help"
                  oninput={(e) => (draft.values[d.key] = number(e.currentTarget.value))}
                />
              {/if}
            {/if}
            <p id="{d.key}-help" class={['small-text', { muted: !problem, wrong: problem }]}>
              {#if problem}
                {problem}
              {:else}
                {d.help}
                {#if d.kind.type === 'number'}
                  <span class="number">{d.kind.min.toLocaleString('en')} to {d.kind.max.toLocaleString('en')}, normally {Number(d.default).toLocaleString('en')}.</span>
                {:else if d.kind.type === 'choice'}
                  Normally {(d.kind.options.find((o) => o.value === d.default)?.label ?? String(d.default)).toLowerCase()}.
                {:else}
                  Normally {d.default ? 'on' : 'off'}.
                {/if}
              {/if}
            </p>
          </div>
        {/each}
      </div>
    </section>
  {/each}

  <section class="group" aria-labelledby="current">
    <h2 id="current">Motor current</h2>
    <p>Set by hand on each driver, to <strong>0.75 V</strong>. Nothing on this page changes it.</p>
  </section>

  <section class="group" aria-labelledby="earlier">
    <h2 id="earlier">Earlier versions</h2>
    <ul class="versions">
      {#each versions as v (v.version)}
        <li>
          <span class="number">{when(v.saved_at)}</span>
          <span class="muted">{v.changed.length > 0 ? v.changed.map(nameOf).join(', ') : 'First version'}</span>
          {#if v.version === machine.settings.version}
            <span class="muted now">In use</span>
          {:else}
            <button class="button small" aria-label="Restore the version from {when(v.saved_at)}" onclick={() => restore(v.version)}>Restore</button>
          {/if}
        </li>
      {/each}
    </ul>
  </section>
</div>

{#if changed.length > 0 || saved}
  <div class="bar" role="region" aria-label="Unsaved changes">
    <div class="inner">
      {#if changed.length === 0}
        <p role="status"><strong>Saved.</strong></p>
      {:else if confirming}
        <div class="stack confirm">
          {#each confirms as c (c.label)}<Trouble title={c.label} problem={{ code: 'confirm', message: c.reason, fix: null }} />{/each}
        </div>
        <button class="button" onclick={() => (confirming = false)}>Go back</button>
        <button class="button main" disabled={saving} onclick={save}>Save anyway</button>
      {:else}
        <p><strong>{changed.length === 1 ? 'One unsaved change' : `${changed.length} unsaved changes`}</strong><span class="muted list">: {changed.map(nameOf).join(', ')}</span></p>
        {#if wrong}<p class="wrong">Fix the marked values first.</p>{/if}
        <button class="button" onclick={discard}>Discard</button>
        <button class="button main" disabled={wrong || saving} onclick={save}>Save</button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .motion {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.1fr);
    gap: 32px 64px;
  }
  .picker {
    flex-wrap: nowrap;
  }
  .picker select {
    flex: 1;
  }
  .fields,
  .settings {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 260px), 1fr));
    gap: 22px 40px;
  }
  .fields {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 18px 24px;
  }
  .group {
    display: grid;
    grid-template-columns: 180px minmax(0, 1fr);
    gap: 16px 32px;
    padding-top: 26px;
    border-top: 1px solid var(--line);
  }
  label:not(.check) {
    display: block;
    margin-bottom: 6px;
    font-weight: 600;
  }
  label .muted {
    font-weight: 400;
  }
  .check {
    font-weight: 600;
  }
  .small-text {
    margin-top: 6px;
  }
  .wrong {
    color: var(--ring-red);
    font-weight: 600;
  }
  input[aria-invalid='true'] {
    border-color: var(--ring-red);
  }
  .setting {
    position: relative;
  }
  .changed::before {
    content: '';
    position: absolute;
    inset: 2px auto 2px -14px;
    width: 4px;
    border-radius: 2px;
    background: var(--accent);
  }
  .try {
    gap: 10px;
    margin-top: 8px;
  }
  .versions li {
    display: grid;
    grid-template-columns: 130px minmax(0, 1fr) auto;
    align-items: center;
    gap: 6px 20px;
    min-height: 48px;
    border-bottom: 1px solid var(--line);
  }
  .bar {
    position: sticky;
    bottom: 0;
    z-index: 8;
    border-top: 1px solid var(--line);
    background: var(--base);
  }
  .inner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 12px;
    max-width: 1480px;
    min-height: 68px;
    margin: 0 auto;
    padding: 12px var(--gutter);
  }
  .inner > :first-child {
    flex: 1 1 240px;
  }
  @media (max-width: 980px) {
    .motion,
    .group {
      grid-template-columns: minmax(0, 1fr);
    }
    .versions li {
      grid-template-columns: minmax(0, 1fr) auto;
      padding: 8px 0;
    }
    .versions .muted:not(.now) {
      grid-row: 2;
      grid-column: 1;
      font-size: 0.9rem;
    }
    .versions :is(button, .now) {
      grid-row: 1 / 3;
      grid-column: 2;
    }
  }
  @media (max-width: 860px) {
    .bar {
      bottom: calc(61px + env(safe-area-inset-bottom));
    }
    .list {
      display: none;
    }
    .inner > :first-child {
      flex-basis: 120px;
    }
    .inner > .confirm {
      flex-basis: 100%;
    }
  }
</style>
