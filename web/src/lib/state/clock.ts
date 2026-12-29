const KEPT = 10;

/** Counts along with a clock that says only now and then how far it is. */
export class Follower {
  /** When the other clock was at zero, by each of the last few things it said. */
  private starts: number[] = [];
  private heard = 0;
  private shown = 0;

  /** The other clock runs, and showed `ms` a moment before `now`. */
  hear(ms: number, now: number): void {
    // It only runs forward, so this is another run.
    if (ms < this.heard) this.reset();
    this.heard = ms;
    this.starts = [...this.starts.slice(1 - KEPT), now - ms];
  }

  reset(): void {
    this.starts = [];
    this.heard = 0;
    this.shown = 0;
  }

  /** What it shows by now. What came with the least delay counts, and it never goes back. */
  at(now: number): number {
    if (this.starts.length === 0) return 0;
    this.shown = Math.max(this.shown, this.heard, now - Math.min(...this.starts));
    return this.shown;
  }
}

/** As on a mat: `7.123`, `1:02.345`, or without the last digit. */
export function clockText(ms: number, thousandths: boolean): string {
  const parts = thousandths ? 1000 : 100;
  const whole = Math.floor((ms * parts) / 1000);
  const seconds = Math.floor(whole / parts);
  const part = String(whole % parts).padStart(thousandths ? 3 : 2, '0');
  if (seconds < 60) return `${seconds}.${part}`;
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}.${part}`;
}
