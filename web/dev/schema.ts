// Settings as the server defines them, shortened where the full list adds nothing here.
import type { ChoiceOption } from '../src/lib/api/ChoiceOption';
import type { Profile } from '../src/lib/api/Profile';
import type { SettingDef } from '../src/lib/api/SettingDef';
import type { Settings } from '../src/lib/api/Settings';
import type { Slack } from '../src/lib/api/Slack';
import type { SettingKind } from '../src/lib/api/SettingKind';
import { correction, curve } from '../src/lib/motion.ts';
import type { JsonValue } from '../src/lib/api/serde_json/JsonValue';

export const CORNER = 'Corner tips';

export const PROFILES: Profile[] = [
  { name: 'First run', builtin: true, speed: 180, accel: 1000, settle_ms: 350, overshoot_deg: 0, return_deg: 0 },
  { name: 'Careful', builtin: true, speed: 720, accel: 8000, settle_ms: 60, overshoot_deg: 0, return_deg: 0 },
  { name: 'Fast', builtin: true, speed: 2400, accel: 60_000, settle_ms: 15, overshoot_deg: 0, return_deg: 0 },
  { name: 'Full', builtin: true, speed: 4500, accel: 220_000, settle_ms: 8, overshoot_deg: 0, return_deg: 0 },
  { name: CORNER, builtin: true, speed: 360, accel: 4000, settle_ms: 60, overshoot_deg: 0, return_deg: 0 },
];

const number = (min: number, max: number, step: number): SettingKind => ({ type: 'number', min, max, step });
const choice = (options: ChoiceOption[]): SettingKind => ({ type: 'choice', options });
const def = (
  key: string,
  group: string,
  label: string,
  kind: SettingKind,
  fallback: JsonValue,
  help: string,
  unit: string | null = null,
  confirm: string | null = null,
): SettingDef => ({ key, group, label, help, unit, kind, default: fallback, confirm });

const orientations: ChoiceOption[] = [];
const opposite: Record<string, string> = { white: 'yellow', yellow: 'white', red: 'orange', orange: 'red', green: 'blue', blue: 'green' };
for (const up of ['white', 'yellow', 'green', 'blue', 'red', 'orange']) {
  for (const front of ['green', 'red', 'blue', 'orange', 'white', 'yellow']) {
    if (front === up || opposite[up] === front) continue;
    orientations.push({ value: `${up}_${front}`, label: `${up[0]!.toUpperCase()}${up.slice(1)} up, ${front} in front` });
  }
}

export const SCHEMA: SettingDef[] = [
  def('load_orientation', 'Cube', 'How the cube is loaded', choice(orientations), 'white_green', 'Only matters if all the caps look alike. Otherwise the cameras see it.'),
  def('tips', 'Cube', 'Tips', choice([{ value: 'claw', label: 'Claw' }, { value: 'corner', label: 'Corner' }]), 'claw', 'The drive tips fitted to the motors.', null,
    'The wrong choice lets the motors turn faster than the fitted tips can hold. Changing it also clears the square and speed calibration.'),
  def('safety.arm_minutes', 'Safety', 'Web starts after a press', number(0, 30, 1), 5, 'How long one press of Start lets this page start runs. With 0, every run needs a press.', 'min'),
  def('button.hold_ms', 'Safety', 'Hold to scramble', number(500, 2000, 50), 1000, 'Hold Start this long to scramble.', 'ms'),
  def('button.stuck_ms', 'Safety', 'Stuck button', number(3000, 10_000, 100), 5000, 'A press longer than this is ignored.', 'ms'),
  def('motion.profile', 'Motion', 'Speed profile', choice(PROFILES.map((p) => ({ value: p.name, label: p.name }))), 'First run', 'How fast the faces turn.'),
  def('profile.speed', 'Motion', 'Top speed', number(45, 9000, 5), 180, 'The fastest a face turns.', '°/s'),
  def('profile.accel', 'Motion', 'Acceleration', number(200, 300_000, 100), 1000, 'How quickly it reaches that speed.', '°/s²'),
  def('profile.settle_ms', 'Motion', 'Settle', number(0, 1000, 1), 350, 'The wait after each turn.', 'ms'),
def('profile.overshoot_deg', 'Motion', 'Overshoot', number(0, 20, 0.1), 0, 'Turns this much too far. With 0 here and in the next, the values for the fitted tips are used.', '°'),
  def('profile.return_deg', 'Motion', 'Return', number(0, 20, 0.1), 0, 'Comes back by this much, so that the tip stands square.', '°'),
  def('motion.pair_opposite', 'Motion', 'Turn opposite faces together', { type: 'bool' }, false, 'Saves time when two opposite faces follow each other.', null,
    'Two motors pull current at once. Try it with a slow profile first.'),
  def('motion.microsteps', 'Motion', 'Microsteps', choice([1, 2, 4, 8, 16, 32].map((n) => ({ value: String(n), label: String(n) }))), '8', 'Steps the driver makes for each full step of the motor.', 'per step',
    'Every tip has to be square again after this change.'),
  def('solver.budget_ms', 'Solver', 'Search time', number(10, 5000, 10), 80, 'How long to look for a quicker solution.', 'ms'),
  def('vision.short_us', 'Vision', 'Short exposure', number(50, 200_000, 50), 4000, 'For bright faces.', 'µs'),
  def('vision.long_us', 'Vision', 'Long exposure', number(50, 200_000, 50), 32_000, 'For dark faces.', 'µs'),
  def('vision.gain', 'Vision', 'Sensor gain', number(1, 16, 0.1), 1, 'Brightens the picture and adds noise.'),
  def('vision.min_confidence', 'Vision', 'Least confidence', number(0, 1, 0.01), 0.6, 'Below this, the machine asks instead of guessing.'),
  def('run.retries', 'Runs', 'Retries', number(0, 5, 1), 2, 'Slower repeats after a wrong result.'),
  def('run.keep', 'Runs', 'Runs with pictures', number(10, 5000, 10), 200, 'Older runs lose their pictures.', 'runs'),
  def('endurance.rest_s', 'Runs', 'Rest', number(5, 600, 5), 10, 'The wait after each scramble and solve in an endurance run.', 's'),
];

/** The definitions as they are for these settings. */
export function schema(settings: Settings): SettingDef[] {
  const corner = settings.values['tips'] === 'corner';
  const usable = settings.profiles.filter((p) => (corner ? p.speed <= 360 : p.name !== CORNER));
  return SCHEMA.map((d) => {
    if (d.key === 'motion.profile') return { ...d, kind: choice(usable.map((p) => ({ value: p.name, label: p.name }))) };
    return d.key === 'profile.speed' && corner ? { ...d, kind: number(45, 360, 5) } : d;
  });
}

export const defaults = (): Record<string, JsonValue> =>
  Object.fromEntries(SCHEMA.filter((d) => !d.key.startsWith('profile.')).map((d) => [d.key, d.default]));

/** What a profile without its own overshoot and return uses. */
export const SLACK: Record<string, Slack> = {
  claw: { overshoot_deg: 3.5, return_deg: 3.5, measured: true },
  corner: { overshoot_deg: 8, return_deg: 11.5, measured: false },
};

export function turnMs(p: Profile, quarters: number, slower = 1, slack: Slack = SLACK['claw']!): number {
  const slow = { speed: p.speed / slower, accel: p.accel / slower };
  return curve(slow, quarters === 2 ? 180 : 90, correction(p, slack)).seconds * 1000 + p.settle_ms;
}
