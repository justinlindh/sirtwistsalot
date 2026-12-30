// The page's own state: which page is open, and whether anyone can see it.
/** What's used most comes first. */
export const PAGES = [
  { id: 'machine', name: 'Machine' },
  { id: 'times', name: 'Times' },
  { id: 'practice', name: 'Practice' },
  { id: 'cube', name: 'Cube' },
  { id: 'history', name: 'History' },
  { id: 'famous', name: 'Famous solves' },
  { id: 'cameras', name: 'Cameras' },
  { id: 'tune', name: 'Tune' },
  { id: 'calibrate', name: 'Calibrate' },
  { id: 'system', name: 'System' },
] as const;
/** So many of them have a place of their own on a phone. The others are behind More. */
export const AT_HAND = 4;

export type TabId = (typeof PAGES)[number]['id'];
/** The Wi-Fi page is only for phones in the machine's own network. Everybody else finds it under System. */
export type PageId = TabId | 'wifi';

/** Reads an address such as `#/history/12`. */
export function route(hash: string): { page: PageId; rest: string | null } {
  const [name, rest] = hash.replace(/^#\/?/, '').split('/');
  const page = name === 'wifi' ? name : (PAGES.find((p) => p.id === name)?.id ?? 'machine');
  return { page, rest: rest ? rest : null };
}

const HEIGHT_KEY = 'mock-height';

class View {
  at = $state.raw(route(location.hash));
  hidden = $state(document.hidden);
  still = $state(false);
  mockOpen = $state(false);
  private height = $state(Number(localStorage.getItem(HEIGHT_KEY)) || null);
  /** The page shows a clock for each person, so the mats' own would only be the same times again. */
  timing = $state(false);
  /** The mock touchscreen plugs itself in again whenever the panel comes back. */
  screenPlugged = $state(new URLSearchParams(location.search).has('screen'));

  /** How high somebody made the mock panel, in pixels. `null` leaves it to the panel. */
  get mockHeight(): number | null {
    return this.height;
  }
  set mockHeight(to: number | null) {
    this.height = to;
    if (to === null) localStorage.removeItem(HEIGHT_KEY);
    else localStorage.setItem(HEIGHT_KEY, String(to));
  }

  constructor() {
    window.addEventListener('hashchange', () => {
      this.at = route(location.hash);
      window.scrollTo(0, 0);
    });
    document.addEventListener('visibilitychange', () => (this.hidden = document.hidden));
    const motion = matchMedia('(prefers-reduced-motion: reduce)');
    this.still = motion.matches;
    motion.addEventListener('change', () => (this.still = motion.matches));
  }
}

export const view = new View();
