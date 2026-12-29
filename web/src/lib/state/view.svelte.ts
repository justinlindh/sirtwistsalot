// The page's own state: which page is open, and whether anyone can see it.
export const PAGES = [
  { id: 'machine', name: 'Machine' },
  { id: 'times', name: 'Times' },
  { id: 'cameras', name: 'Cameras' },
  { id: 'cube', name: 'Cube' },
  { id: 'tune', name: 'Tune' },
  { id: 'calibrate', name: 'Calibrate' },
  { id: 'history', name: 'History' },
  { id: 'system', name: 'System' },
] as const;

export type PageId = (typeof PAGES)[number]['id'];

/** Reads an address such as `#/history/12`. */
export function route(hash: string): { page: PageId; rest: string | null } {
  const [name, rest] = hash.replace(/^#\/?/, '').split('/');
  const page = PAGES.find((p) => p.id === name)?.id ?? 'machine';
  return { page, rest: rest ? rest : null };
}

class View {
  at = $state.raw(route(location.hash));
  hidden = $state(document.hidden);
  still = $state(false);
  mockOpen = $state(false);
  /** The mock touchscreen plugs itself in again whenever the panel comes back. */
  screenPlugged = $state(false);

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
