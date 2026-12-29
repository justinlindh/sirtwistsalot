import { describe, expect, it } from 'vitest';
import { clockText, Follower } from '../src/lib/state/clock';

describe('a clock that follows another', () => {
  it('counts on between two messages, and never goes back', () => {
    const f = new Follower();
    let shown = 0;
    // The other one started at 1000. Its messages take 80 to 200 ms.
    for (let now = 1200; now < 20_000; now += 16) {
      if (now % 112 < 16) f.hear(now - 1000 - 80 - (now % 120), now);
      const next = f.at(now);
      expect(next).toBeGreaterThanOrEqual(shown);
      shown = next;
      if (next > 0) expect(Math.abs(now - 1000 - next)).toBeLessThan(200);
    }
  });

  it('keeps up when the other one runs a little faster or slower', () => {
    for (const pace of [0.99, 1.01]) {
      const f = new Follower();
      for (let now = 0; now < 60_000; now += 100) f.hear(now * pace, now);
      expect(Math.abs(f.at(60_000) - 60_000 * pace)).toBeLessThan(30);
    }
  });

  it('starts over with the next run', () => {
    const f = new Follower();
    f.hear(5000, 10_000);
    expect(f.at(10_100)).toBe(5100);
    f.hear(100, 20_000);
    expect(f.at(20_050)).toBe(150);
    f.reset();
    expect(f.at(30_000)).toBe(0);
  });
});

it('writes times as a mat shows them', () => {
  expect(clockText(0, true)).toBe('0.000');
  expect(clockText(7123, true)).toBe('7.123');
  expect(clockText(7129, false)).toBe('7.12');
  expect(clockText(59_999.9, true)).toBe('59.999');
  expect(clockText(62_045, true)).toBe('1:02.045');
  expect(clockText(599_990, false)).toBe('9:59.99');
  for (let ms = 0; ms < 60_000; ms++) expect(clockText(ms, true)).toBe((ms / 1000).toFixed(3));
});
