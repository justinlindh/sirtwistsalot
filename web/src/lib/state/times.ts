// Words and numbers for times of solves by hand.
import type { Penalty } from '../api/Penalty';
import type { TimedTurn } from '../api/TimedTurn';
import type { TimeSource } from '../api/TimeSource';

export const SOURCES: Readonly<Record<TimeSource, string>> = {
  page: 'Web page',
  touchscreen: 'Touchscreen',
  mat: 'Mat',
  smart_cube: 'Smart cube',
  typed: 'Typed',
};

/** Such as `24.31` or `1:02.45`. Cut and not rounded, as at competitions. */
export function digits(ms: number): string {
  const seconds = Math.floor(ms / 1000);
  const hundredths = String(Math.floor((ms % 1000) / 10)).padStart(2, '0');
  if (seconds < 60) return `${seconds}.${hundredths}`;
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}.${hundredths}`;
}

/** Reads a typed time, such as `20.33`, `20,33` or `1:02.45`, in milliseconds. `null` if it isn't one. */
export function readTime(text: string): number | null {
  const found = /^(?:(\d{1,2}):(?=[0-5]?\d(?:\D|$)))?(\d{1,4})(?:[.,](\d{0,3}))?$/.exec(text.trim());
  if (!found) return null;
  const [, minutes = '0', seconds, fraction = ''] = found;
  const ms = (Number(minutes) * 60 + Number(seconds)) * 1000 + Number(fraction.padEnd(3, '0'));
  return ms > 0 && ms <= 3_600_000 ? ms : null;
}

/** Such as `~18.4`, with only the digits that anybody can know. */
export function nearly(ms: number, unsure: number): string {
  if (unsure < 10) return digits(ms);
  return `~${digits(ms).slice(0, unsure < 1000 ? -1 : -3)}`;
}

/** What a list shows for a time. A penalty of two seconds is in it, and marked. */
export function result(time: { ms: number; unsure_ms: number; penalty: Penalty | null }): string {
  if (time.penalty === 'dnf') return 'DNF';
  return time.penalty === 'plus_two' ? `${nearly(time.ms + 2000, time.unsure_ms)}+` : nearly(time.ms, time.unsure_ms);
}

/** A smart cube tells of a half turn as two quarter turns. A person made one. */
export function turnsMade(turns: readonly TimedTurn[]): TimedTurn[] {
  const made: TimedTurn[] = [];
  let half = false;
  for (const { turn, ms } of turns) {
    half = !half && turn === made.at(-1)?.turn;
    if (half) made[made.length - 1] = { turn: `${turn[0]}2`, ms };
    else made.push({ turn, ms });
  }
  return made;
}

export interface Scale {
  low: number;
  high: number;
  /** Round values from `low` to `high`. */
  marks: number[];
}

const at = (sorted: readonly number[], part: number) => sorted[Math.floor(part * (sorted.length - 1))]!;
const inOrder = (values: readonly number[]) => values.toSorted((a, b) => a - b);

/**
 * An axis for times, in milliseconds. A few that are far off don't squash the rest: they lie outside.
 * With fewer than four values nobody can say what is usual, so all are shown.
 */
export function scaleOf(values: readonly number[], count = 3): Scale {
  const middle = at(inOrder(values), 0.5);
  const off = inOrder(values.map((v) => Math.abs(v - middle)));
  const reach = values.length < 4 ? Infinity : Math.max(6 * at(off, 0.5), at(off, 0.9), middle * 0.1);
  const inside = values.filter((v) => Math.abs(v - middle) <= reach);
  const [least, most] = [Math.min(...inside), Math.max(...inside)];
  const rough = Math.max(most - least, middle * 0.05, 100) / count;
  const size = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((n) => n * size).find((s) => s >= rough)!;
  const first = Math.floor(least / step);
  const last = Math.max(first + 1, Math.ceil(most / step));
  const marks = Array.from({ length: last - first + 1 }, (_, i) => (first + i) * step);
  return { low: first * step, high: last * step, marks };
}

/** For the axis, such as `20`, `20.5` or `1:30`. */
export function mark(ms: number): string {
  if (ms < 60_000) return String(Number((ms / 1000).toFixed(2)));
  return digits(ms).replace(/\.00$/, '');
}
