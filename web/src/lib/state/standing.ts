import type { Mat } from '../api/Mat';

/** The mat's own time comes in within this. Any later change is about something else. */
const OWN_MS = 3000;
const NEWS_MS = 60_000;

/** Knows which times on the displays of mats are no news anymore, so that they can make room. */
export class Standing {
  private readonly times = new Map<number, { ms: number; since: number; old: boolean }>();

  /** What the mats show. `before` if it may have been there for a while. */
  hear(mats: readonly Mat[], now: number, before: boolean): void {
    const stopped = mats.filter((m) => m.phase === 'stopped');
    for (const jack of this.times.keys()) if (!stopped.some((m) => m.jack === jack)) this.times.delete(jack);
    for (const { jack, ms } of stopped) {
      if (this.times.get(jack)?.ms !== ms) this.times.set(jack, { ms, since: now, old: before });
    }
  }

  timesChanged(now: number): void {
    for (const time of this.times.values()) if (now - time.since > OWN_MS) time.old = true;
  }

  isOld(jack: number, now: number): boolean {
    const time = this.times.get(jack);
    return time !== undefined && (time.old || now - time.since >= NEWS_MS);
  }
}
