// The touchscreen of the mock machine: the real screen's program on a canvas, and its wire to the Pi.
const PROGRAM = '/screen/screen.js';
const WIRE = '/api/mock/screen';
const RETRY_MS = 1000;
/** The server's word that another page has taken the wire. */
const REPLACED = 4000;

interface Screen {
  receive(bytes: Uint8Array): void;
  destroy(): void;
}
type CreateScreen = (options: { canvas: HTMLCanvasElement; send: (bytes: Uint8Array) => void }) => Promise<Screen>;

/** `missing` has no program to run, and `replaced` lost its wire to another page. */
export type Wire = 'off' | 'starting' | 'in' | 'out' | 'replaced' | 'missing' | 'broken';

export class Touchscreen {
  wire = $state<Wire>('off');
  /** The program runs, so there is something to see. */
  shown = $state(false);
  private screen: Screen | null = null;
  private socket: WebSocket | null = null;
  private retry: ReturnType<typeof setTimeout> | undefined;
  private gone = false;

  /** The first time, this also starts the program. */
  async plugIn(canvas: HTMLCanvasElement): Promise<void> {
    if (this.wire === 'starting' || this.wire === 'in') return;
    if (!this.screen) {
      this.wire = 'starting';
      try {
        const program = await load();
        const screen = program && !this.gone ? await program({ canvas, send: (bytes) => this.send(bytes) }) : null;
        if (this.gone) return screen?.destroy();
        this.screen = screen;
      } catch (e) {
        console.error(e);
        this.wire = 'broken';
        return;
      }
      if (!this.screen) {
        this.wire = 'missing';
        return;
      }
      this.shown = true;
    }
    this.wire = 'in';
    this.connect();
  }

  /** Cuts the wire. The program goes on, and notices. */
  unplug(): void {
    this.cut();
    this.wire = 'out';
  }

  destroy(): void {
    this.gone = true;
    this.cut();
    this.screen?.destroy();
    this.screen = null;
  }

  private send(bytes: Uint8Array): void {
    // As on a real wire, what is said while it's unplugged is lost. The program may use its memory again.
    if (this.socket?.readyState === WebSocket.OPEN) this.socket.send(bytes.slice());
  }

  private connect(): void {
    const address = new URL(WIRE, location.href);
    address.protocol = address.protocol === 'https:' ? 'wss:' : 'ws:';
    const socket = new WebSocket(address);
    socket.binaryType = 'arraybuffer';
    socket.onmessage = (e) => {
      if (e.data instanceof ArrayBuffer) this.screen?.receive(new Uint8Array(e.data));
    };
    socket.onclose = (e) => {
      if (this.socket !== socket) return;
      this.socket = null;
      if (e.code === REPLACED) this.wire = 'replaced';
      else this.retry = setTimeout(() => this.connect(), RETRY_MS);
    };
    this.socket = socket;
  }

  private cut(): void {
    clearTimeout(this.retry);
    const socket = this.socket;
    this.socket = null;
    socket?.close();
  }
}

/** `null` if it hasn't been built. */
async function load(): Promise<CreateScreen | null> {
  // A whole address, so that Vite leaves the import alone.
  const address = new URL(PROGRAM, location.href).href;
  const answer = await fetch(address, { method: 'HEAD' });
  if (!answer.ok || !answer.headers.get('content-type')?.includes('javascript')) return null;
  const module = (await import(/* @vite-ignore */ address)) as { default: CreateScreen };
  return module.default;
}
