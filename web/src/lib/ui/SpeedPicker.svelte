<script lang="ts">
  import type { Settings } from '../api/Settings';
  import { client } from '../client.ts';
  import { app } from '../state/app.svelte.ts';
  import { unusable } from '../state/draft.ts';

  interface Props {
    settings: Settings;
    disabled?: boolean;
    /** Before calibration, only the slowest profile may be used. */
    onlyFirst?: boolean;
  }
  let { settings, disabled = false, onlyFirst = false }: Props = $props();
  const FIRST = 'First run';

  const current = $derived(String(settings.values['motion.profile'] ?? ''));
  const hidden = $derived(unusable(app.schema, settings));
  const profiles = $derived(settings.profiles.filter((p) => !hidden.includes(p.name)));
  // Corner tips have a slow profile of their own.
  const slowest = $derived(onlyFirst && profiles.some((p) => p.name === FIRST));
  const id = $props.id();
  let saving = $state(false);
  async function pick(e: Event & { currentTarget: HTMLSelectElement }) {
    const select = e.currentTarget;
    saving = true;
    const ok = await app.act(() => client.saveSettings({ ...settings, values: { ...settings.values, 'motion.profile': select.value } }));
    if (!ok) select.value = current;
    saving = false;
  }
</script>

<div>
  <label for={id}>Speed</label>
  <select {id} value={current} disabled={disabled || saving} onchange={pick}>
    {#each profiles as p (p.name)}<option value={p.name} disabled={slowest && p.name !== FIRST}>{p.name}</option>{/each}
  </select>
</div>

<style>
  div {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 12px;
  }
  label {
    color: var(--muted);
  }
</style>
