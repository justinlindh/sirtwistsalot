// Keeps one WebSocket open, and notices when the machine is gone.
import type { Event } from '../api/Event';

export type Link = 'connecting' | 'live' | 'lost';

export interface Socket {
  onmessage: ((e: { data: unknown }) => void) | null;
  onclose: (() => void) | null;
  onerror: (() => void) | null;
  close(): void;
}

export interface Surroundings {
  open(): Socket;
  /** Resolves if the server answers, and rejects if it doesn't within a few seconds. */
  probe(): Promise<unknown>;
  hidden(): boolean;
}

const RETRY_MS = [300, 700, 1500, 3000, 5000];
/** Without news for this long, ask whether the server is still there. */
const QUIET_MS = 4000;
/** A new socket that hasn't sent the full state by then is given up. */
const OPEN_MS = 6000;

export class Connection {
  private socket: Socket | null = null;
  private retry: ReturnType<typeof setTimeout> | undefined;
  private quiet: ReturnType<typeof setTimeout> | undefined;
  private failures = 0;
  private link: Link = 'connecting';
  private stopped = false;
  private readonly around: Surroundings;
  private readonly onEvent: (event: Event) => void;
  private readonly onLink: (link: Link) => void;

  constructor(around: Surroundings, onEvent: (event: Event) => void, onLink: (link: Link) => void) {
    this.around = around;
    this.onEvent = onEvent;
    this.onLink = onLink;
  }

  start(): void {
    this.stopped = false;
    this.connect();
  }

  stop(): void {
    this.stopped = true;
    this.drop();
  }

  /** Call when the page comes back into view or the network returns. */
  wake(): void {
    if (this.stopped) return;
    if (this.link === 'live') {
      void this.ask();
    } else {
      this.failures = 0;
      this.connect();
    }
  }

  private setLink(link: Link): void {
    if (this.link === link) return;
    this.link = link;
    this.onLink(link);
  }

  private connect(): void {
    this.drop();
    let socket: Socket;
    try {
      socket = this.around.open();
    } catch {
      this.lose();
      return;
    }
    this.socket = socket;
    // An old socket can still speak after it was replaced. It is ignored.
    const current = (f: () => void) => () => {
      if (this.socket === socket) f();
    };
    socket.onmessage = (e) => current(() => this.receive(e.data))();
    socket.onclose = current(() => this.lose());
    socket.onerror = current(() => this.lose());
    this.quiet = setTimeout(current(() => this.lose()), OPEN_MS);
  }

  private receive(data: unknown): void {
    if (typeof data !== 'string') return;
    let event: Event;
    try {
      event = JSON.parse(data) as Event;
    } catch {
      return;
    }
    this.onEvent(event);
    if (event.event === 'state') {
      this.failures = 0;
      this.setLink('live');
    }
    if (this.link === 'live') this.listenForQuiet();
  }

  private listenForQuiet(): void {
    clearTimeout(this.quiet);
    this.quiet = setTimeout(() => {
      // Browsers slow down hidden pages, so a late answer there says nothing.
      if (this.around.hidden()) this.listenForQuiet();
      else void this.ask();
    }, QUIET_MS);
  }

  private async ask(): Promise<void> {
    clearTimeout(this.quiet);
    const socket = this.socket;
    const answered = await this.around.probe().then(
      () => true,
      () => false,
    );
    if (this.socket !== socket || socket === null) return;
    if (answered) this.listenForQuiet();
    else this.lose();
  }

  private lose(): void {
    this.drop();
    if (this.stopped) return;
    // The first tries after loading still count as connecting.
    if (this.link === 'live' || this.failures >= 2) this.setLink('lost');
    const wait = RETRY_MS[Math.min(this.failures, RETRY_MS.length - 1)]!;
    this.failures++;
    this.retry = setTimeout(() => this.connect(), wait);
  }

  private drop(): void {
    clearTimeout(this.retry);
    clearTimeout(this.quiet);
    const old = this.socket;
    this.socket = null;
    old?.close();
  }
}
