// The stand-in's times of solves by hand. It counts averages the slow way, over and over.
import type { Session } from '../src/lib/api/Session';
import type { Time } from '../src/lib/api/Time';
import type { TimesOverview } from '../src/lib/api/TimesOverview';
import type { TimeSummary } from '../src/lib/api/TimeSummary';

type Kept = Time & { deleted: boolean };

const SCRAMBLE = "R2 F U' L2 D B' R U2 F' L D2 B R' U F2 L' D' B2";

function average(times: readonly number[]): number | null {
  if (times.length < 3) return null;
  const cut = Math.ceil(times.length / 20);
  const kept = times.map((t) => Math.floor(t / 10)).sort((a, b) => a - b).slice(cut, -cut);
  return Math.round(kept.reduce((a, b) => a + b, 0) / kept.length) * 10;
}
const least = (all: readonly (number | null)[]) => all.reduce((a, b) => (a === null || (b !== null && b < a) ? b : a), null);

export class Times {
  private readonly times: Kept[] = [];
  private readonly sessions = [{ id: 1, name: 'First times', renamed: false, deleted: false }];
  private chosen = 1;
  private readonly changed: () => void;

  constructor(changed: () => void, count: number) {
    this.changed = changed;
    let seed = 77;
    const random = () => (seed = (seed * 16_807) % 2_147_483_647) / 2_147_483_647;
    const now = Date.now();
    for (let i = 0; i < count; i++) {
      this.add({
        at: now - (count - i) * 90_000,
        ms: Math.round(24_000 - Math.min(i, 110) * 45 + (random() + random() - 1) * 4500),
        source: (['mat', 'smart_cube', 'touchscreen'] as const)[Math.floor(random() * 3)]!,
      });
    }
  }

  add(more: Partial<Time> & { ms: number }): number {
    const id = this.times.length + 1;
    const cube = more.source === 'smart_cube';
    this.times.push({
      id, at: Date.now(), session: this.chosen, source: 'mat', scramble: more.case ? null : SCRAMBLE, case: null,
      splits: cube ? ([['Cross', 0.13, 0.35], ['F2L', 0.51, 0.42], ['OLL', 0.16, 0.3], ['PLL', 0.2, 0.28]] as const).map(([name, part, look]) => ({
        name, ms: Math.round(more.ms * part), look_ms: Math.round(more.ms * part * look),
      })) : [],
      turns: cube ? ['B2', 'D', 'L', "F2", "U'", 'R'].map((turn, i) => ({ turn, ms: i * 300 })) : [],
      unsure_ms: 0, look_ms: null, penalty: null, player: null, machine_ms: null, ...more, deleted: false,
    });
    this.changed();
    return id;
  }

  one(id: number): Time | undefined {
    return this.times.find((t) => t.id === id && !t.deleted);
  }

  keep(id: number, keep: boolean): boolean {
    const time = this.times.find((t) => t.id === id);
    if (time) time.deleted = !keep;
    this.changed();
    return time !== undefined;
  }

  newSession(name = `Session ${this.sessions.length + 1}`): number {
    const id = this.sessions.length + 1;
    this.sessions.push({ id, name, renamed: false, deleted: false });
    this.choose(id);
    return id;
  }

  choose(id: number): boolean {
    const there = this.sessions.some((s) => s.id === id && !s.deleted);
    if (there) this.chosen = id;
    this.changed();
    return there;
  }

  keepSession(id: number, keep: boolean): boolean {
    const session = this.sessions.find((s) => s.id === id);
    if (!session) return false;
    session.deleted = !keep;
    if (keep) return this.choose(id);
    const [next] = this.overview(0).sessions;
    if (this.chosen === id) {
      if (next) this.choose(next.id);
      else this.newSession();
    }
    this.changed();
    return true;
  }

  rename(id: number, name: string): boolean {
    const session = this.sessions.find((s) => s.id === id);
    if (session) Object.assign(session, { name, renamed: true });
    this.changed();
    return session !== undefined;
  }

  ofCase(name: string, limit: number): TimeSummary[] {
    return this.times.filter((t) => !t.deleted && t.case === name).reverse().slice(0, limit);
  }

  overview(limit: number): TimesOverview {
    const kept = this.times.filter((t) => !t.deleted);
    const solves = (id: number) => kept.filter((t) => t.session === id && t.case === null);
    const mine = solves(this.chosen);
    const ms = mine.map((t) => t.ms);
    const upTo = (end: number, of: number) => (end < of ? null : average(ms.slice(end - of, end)));
    const first = Math.max(0, mine.length - 100);
    const cases = [...new Set(kept.flatMap((t) => t.case ?? []))].sort();
    const cut = (t: number) => Math.floor(t / 10) * 10;
    const sessions: Session[] = this.sessions
      .map((s) => ({ s, solves: solves(s.id) }))
      .filter(({ s }) => !s.deleted)
      .filter(({ s, solves }) => solves.length > 0 || s.renamed || s.id === this.chosen)
      .sort((a, b) => (b.solves.at(-1)?.id ?? Infinity) - (a.solves.at(-1)?.id ?? Infinity) || b.s.id - a.s.id)
      .map(({ s, solves }) => ({ id: s.id, name: s.name, solves: solves.length }));
    return {
      session: this.chosen,
      sessions,
      solves: mine.length,
      best_ms: ms.length > 0 ? cut(ms.reduce((a, b) => Math.min(a, b))) : null,
      averages: [5, 12, 50, 100].filter((of) => ms.length >= of).map((of) => ({
        of, now_ms: upTo(ms.length, of), best_ms: least(ms.map((_, i) => upTo(i + 1, of))),
      })),
      graph: mine.slice(first).map((t, i) => ({ id: t.id, at: t.at, ms: cut(t.ms), average_of_12_ms: upTo(first + i + 1, 12) })),
      times: mine.toReversed().slice(0, limit),
      practice: cases.map((name) => {
        const all = kept.filter((t) => t.case === name).map((t) => t.ms);
        const last = (of: number) => (all.length < of ? null : average(all.slice(-of)));
        return { case: name, solves: all.length, best_ms: cut(Math.min(...all)), average_of_5_ms: last(5), average_of_12_ms: last(12) };
      }),
    };
  }
}
