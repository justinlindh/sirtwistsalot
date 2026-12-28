// Edits to the settings that haven't been saved yet.
import type { JsonValue } from '../api/serde_json/JsonValue';
import type { Profile } from '../api/Profile';
import type { SettingDef } from '../api/SettingDef';
import type { Settings } from '../api/Settings';

/** Keys whose value differs, plus `profiles` if any profile does. */
export function changes(saved: Settings, draft: Settings): string[] {
  const keys = new Set([...Object.keys(saved.values), ...Object.keys(draft.values)]);
  const out = [...keys].filter((k) => JSON.stringify(saved.values[k]) !== JSON.stringify(draft.values[k]));
  if (JSON.stringify(saved.profiles) !== JSON.stringify(draft.profiles)) out.push('profiles');
  return out;
}

/** What's wrong with a value, or `null`. */
export function invalid(def: SettingDef, value: JsonValue | undefined): string | null {
  if (def.kind.type !== 'number') return null;
  const { min, max } = def.kind;
  if (typeof value !== 'number' || !Number.isFinite(value)) return 'Enter a number.';
  if (value < min || value > max) return `Must be from ${min.toLocaleString('en')} to ${max.toLocaleString('en')}.`;
  return null;
}

/** Everything to confirm before saving these changes. */
export function toConfirm(defs: readonly SettingDef[], changed: readonly string[]): { label: string; reason: string }[] {
  return defs.flatMap((d) => (d.confirm !== null && changed.includes(d.key) ? [{ label: d.label, reason: d.confirm }] : []));
}

/** Names of the saved profiles that the fitted tips can't use. */
export function unusable(defs: readonly SettingDef[], saved: Settings): string[] {
  const kind = defs.find((d) => d.key === 'motion.profile')?.kind;
  if (kind?.type !== 'choice') return [];
  const usable = kind.options.map((o) => o.value);
  return saved.profiles.map((p) => p.name).filter((n) => !usable.includes(n) && n !== saved.values['motion.profile']);
}

/** A name that no profile has yet, such as `Careful 2`. */
export function freeName(profiles: readonly Profile[], base: string): string {
  const stem = base.replace(/ \d+$/, '');
  for (let n = 2; ; n++) {
    const name = `${stem} ${n}`;
    if (!profiles.some((p) => p.name === name)) return name;
  }
}

/** Takes the server's newer settings and puts the user's unsaved edits on top. */
export function rebase(before: Settings, draft: Settings, now: Settings): Settings {
  const mine = changes(before, draft);
  const values = { ...now.values };
  for (const k of mine) if (k !== 'profiles') values[k] = draft.values[k]!;
  return { version: now.version, values, profiles: mine.includes('profiles') ? draft.profiles : now.profiles };
}
