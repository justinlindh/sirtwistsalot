<script lang="ts">
  import type { Settings } from '../api/Settings';
  import { client } from '../client.ts';
  import { app } from '../state/app.svelte.ts';

  interface Props {
    settings: Settings;
    disabled?: boolean;
    /** Before calibration, only the slowest profile may be used. */
    onlyFirst?: boolean;
  }
  let { settings, disabled = false, onlyFirst = false }: Props = $props();
  const FIRST = 'First run';

  const current = $derived(String(settings.values['motion.profile'] ?? ''));
  let saving = $state(false);
  async function pick(e: Event & { currentTarget: HTMLSelectElement }) {
    const select = e.currentTarget;
    saving = true;
    const ok = await app.try(() => client.saveSettings({ ...settings, values: { ...settings.values, 'motion.profile': select.value } }));
    if (!ok) select.value = current;
    saving = false;
  }
</script>

<label>
  <span>Speed</span>
  <select value={current} disabled={disabled || saving} onchange={pick}>
    {#each settings.profiles as p (p.name)}<option value={p.name} disabled={onlyFirst && p.name !== FIRST}>{p.name}</option>{/each}
  </select>
</label>

<style>
  label {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 12px;
  }
  span {
    color: var(--muted);
  }
</style>
