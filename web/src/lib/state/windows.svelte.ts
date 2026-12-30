// Parts of the mock panel that stand in a window of their own. All windows of this browser tell each other.
import { view } from './view.svelte.ts';

/** The whole panel, or only its touchscreen. */
export type Part = 'mock' | 'screen';
type Word = { part: Part; says: 'here' | 'gone' | 'come back' } | 'who is there?';

/** `popup` leaves out the browser's bars. The touchscreen is as large as the real one. */
const SHAPES: Record<Part, string> = {
  mock: 'popup,width=1000,height=900',
  screen: 'popup,width=800,height=480',
};
/** A window that is only loading anew is back sooner than this. */
const BACK_MS = 1500;

/** Which part this window is for, if it isn't the page itself. */
export function partOf(search: string): Part | null {
  const part = new URLSearchParams(search).get('window');
  return part === 'mock' || part === 'screen' ? part : null;
}

class Windows {
  /** Which parts have a window, as far as this one knows. */
  open = $state<Record<Part, boolean>>({ mock: false, screen: false });
  private readonly own = partOf(location.search);
  private readonly channel = new BroadcastChannel('twist-windows');
  private readonly closing: Partial<Record<Part, ReturnType<typeof setTimeout>>> = {};

  constructor() {
    const own = this.own;
    this.channel.onmessage = (e: MessageEvent<Word>) => {
      const word = e.data;
      if (word === 'who is there?') {
        if (own) this.say({ part: own, says: 'here' });
      } else if (word.says === 'come back') {
        this.takeBack(word.part);
      } else {
        clearTimeout(this.closing[word.part]);
        if (word.says === 'here') this.open[word.part] = true;
        else this.closing[word.part] = setTimeout(() => (this.open[word.part] = false), BACK_MS);
      }
    };
    if (own) {
      this.say({ part: own, says: 'here' });
      window.addEventListener('pagehide', () => this.say({ part: own, says: 'gone' }));
    }
    this.say('who is there?');
  }

  /** Call it from a click, or the browser may refuse. */
  detach(part: Part): void {
    // The panel takes a plugged-in touchscreen along.
    const more = part === 'mock' && view.screenPlugged ? '&screen' : '';
    if (!window.open(`/?window=${part}${more}`, `twist-${part}`, SHAPES[part])) return;
    clearTimeout(this.closing[part]);
    this.open[part] = true;
    if (part === 'mock') view.mockOpen = false;
    // It was in use, so it's plugged in again when it comes back.
    else view.screenPlugged = true;
  }

  /** Works too if that window is gone without a word. */
  bringBack(part: Part): void {
    this.say({ part, says: 'come back' });
    this.takeBack(part);
  }

  private takeBack(part: Part): void {
    if (part === this.own) return window.close();
    clearTimeout(this.closing[part]);
    this.open[part] = false;
    if (part === 'mock') view.mockOpen = true;
  }

  private say(word: Word): void {
    this.channel.postMessage(word);
  }
}

export const windows = new Windows();
