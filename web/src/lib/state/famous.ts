// The library of famous solves: ways to look at it, and words for it.
import type { PlayTimes } from '../api/PlayTimes';
import type { RecordKind } from '../api/RecordKind';
import type { SolveSummary } from '../api/SolveSummary';
import type { Tips } from '../api/Tips';
import type { WrittenTurn } from '../api/WrittenTurn';

export const WAYS = [
  { value: 'records', label: 'Records' },
  { value: 'players', label: 'Players' },
  { value: 'competitions', label: 'Competitions' },
  { value: 'years', label: 'Years' },
  { value: 'yours', label: 'Yours' },
] as const;
export type Way = (typeof WAYS)[number]['value'];

export interface Group {
  name: string;
  count: number;
  isNew: boolean;
}

export interface Shelf {
  /** None if this way has only one list. */
  groups: Group[];
  /** The one that is open. */
  group: string | null;
  solves: SolveSummary[];
}

const year = (s: SolveSummary) => s.date?.slice(0, 4) ?? '';
const quickest = (a: SolveSummary, b: SolveSummary) => a.ms - b.ms;
const newest = (a: SolveSummary, b: SolveSummary) => (b.date ?? '').localeCompare(a.date ?? '') || a.ms - b.ms;
/** The best solve with a smart cube comes first. */
const ownFirst = (a: SolveSummary, b: SolveSummary) =>
  Number(b.source === 'smart_cube') - Number(a.source === 'smart_cube') || (b.at ?? 0) - (a.at ?? 0);

const GROUPED = {
  players: { key: (s: SolveSummary) => s.player, by: quickest },
  competitions: { key: (s: SolveSummary) => s.competition ?? '', by: newest },
  years: { key: year, by: quickest },
};

/** What to show for a way to look. `group` is the one that was picked, if any. */
export function shelfOf(all: readonly SolveSummary[], way: Way, group: string | null): Shelf {
  const famous = all.filter((s) => s.source === 'famous');
  const plain = (solves: SolveSummary[]): Shelf => ({ groups: [], group: null, solves });
  if (way === 'yours') return plain(all.filter((s) => s.source !== 'famous').sort(ownFirst));
  if (way === 'records') return plain(famous.filter((s) => s.record !== null).sort(newest));
  const { key, by } = GROUPED[way];
  const groups = new Map<string, SolveSummary[]>();
  for (const s of famous) groups.set(key(s), [...(groups.get(key(s)) ?? []), s]);
  const names = [...groups.keys()].sort((a, b) => a.localeCompare(b, 'en', { numeric: true }));
  if (way === 'years') names.reverse();
  const open = group !== null && groups.has(group) ? group : (names[0] ?? null);
  return {
    groups: names.map((name) => {
      const solves = groups.get(name)!;
      return { name, count: solves.length, isNew: solves.some((s) => s.is_new) };
    }),
    group: open,
    solves: (open === null ? [] : groups.get(open)!).toSorted(by),
  };
}

/** Which group a solve is in. */
export const groupOf = (solve: SolveSummary, way: Way): string | null =>
  way === 'records' || way === 'yours' || solve.source !== 'famous' ? null : GROUPED[way].key(solve);

/** Where a visit begins: at the newest record, or else at anything. */
export const firstOf = (all: readonly SolveSummary[]): SolveSummary | undefined =>
  shelfOf(all, 'records', null).solves[0] ?? all[0];

/** One with turns, and another than the last one. */
export function surprise(all: readonly SolveSummary[], last: string | null, random = Math.random): SolveSummary | undefined {
  const fitting = all.filter((s) => s.source === 'famous' && s.turns !== null);
  const others = fitting.filter((s) => s.id !== last);
  const from = others.length > 0 ? others : fitting;
  return from[Math.floor(random() * from.length)];
}

export const RECORDS: Readonly<Record<RecordKind, string>> = {
  world: 'World record',
  african: 'African record',
  asian: 'Asian record',
  european: 'European record',
  north_american: 'North American record',
  oceanian: 'Oceanian record',
  south_american: 'South American record',
  national: 'National record',
};

/** Small marks beside a solve, the ones that set it apart first. */
export function marks(s: SolveSummary, short = false): string[] {
  const out: string[] = [];
  if (s.first_under !== null) out.push(`First under ${s.first_under}${short ? '' : ' seconds'}`);
  // In a list, a world record is nothing special.
  if (s.record !== null && !(short && s.record === 'world')) out.push(RECORDS[s.record]);
  if (s.average) out.push('Average of 5');
  if (s.one_handed) out.push('One-handed');
  return out;
}

/** Such as `24 Nov 2018` or `5 – 6 Oct 2026`, in the order that is usual here. */
export function days(s: SolveSummary): string {
  if (s.date === null) return '';
  const words = new Intl.DateTimeFormat([], { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' });
  const day = (text: string) => new Date(`${text}T00:00:00Z`);
  return s.until === null ? words.format(day(s.date)) : words.formatRange(day(s.date), day(s.until));
}

/**
 * When each turn is done, in milliseconds. Pauses aren't known, so the turns share the time evenly, and the last
 * one ends with it. Turning the whole cube before the first turn takes no time, since the clock isn't running.
 */
export function spread(turns: readonly WrittenTurn[], ms: number): number[] {
  if (turns.every((t) => t.ms !== null)) return turns.map((t) => t.ms!);
  const real = turns.map((t) => t.turns.length > 0);
  const [first, last] = [real.indexOf(true), real.lastIndexOf(true)];
  return turns.map((_, i) => (i < first ? 0 : Math.round((ms * Math.min(i - first + 1, last - first + 1)) / (last - first + 1))));
}

/** Said before anybody taps, if the machine can't be as quick as the person was. */
export function takes({ watch, slow }: PlayTimes, tips: Tips, profile: string): string | null {
  if (!watch.limited) return null;
  const s = Math.round(watch.ms / 1000);
  const time = s < 60 ? `${s} s` : `${Math.floor(s / 60)} min ${s % 60} s`;
  const reason = tips === 'corner' ? 'with Standard tips' : `at the speed ${profile}`;
  return `Takes about ${time} ${reason}${slow.limited ? ', in slow motion too' : ''}.`;
}

/** The host of a link, without `www`. */
export const hostOf = (link: string): string => new URL(link).hostname.replace(/^www\./, '');
