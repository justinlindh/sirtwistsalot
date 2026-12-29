// The touchscreen of the mock machine: the real screen's program on a canvas, and its wire to the Pi.
const PROGRAM = '/screen/screen.js';
const WIRE = '/api/mock/screen';
const RETRY_MS = 1000;
/** From the screen's power to its first picture. */
const OWN_START_MS = 1500;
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
  private ownStart: ReturnType<typeof setTimeout> | undefined;
  private canvas: HTMLCanvasElement | null = null;
  private gone = false;
  private powered: boolean;

  constructor(powered: boolean) {
    this.powered = powered;
  }

  /** The screen gets its power from the machine. With it, its program begins afresh. */
  setPower(on: boolean): void {
    if (on === this.powered) return;
    this.powered = on;
    clearTimeout(this.ownStart);
    if (on) {
      if (this.canvas) this.ownStart = setTimeout(() => void this.switchOn(), OWN_START_MS);
      return;
    }
    this.cut();
    this.screen?.destroy();
    this.screen = null;
    this.canvas?.getContext('2d')?.clearRect(0, 0, this.canvas.width, this.canvas.height);
  }

  private async switchOn(): Promise<void> {
    if (!(await this.start())) return;
    if (this.wire === 'in' && !this.socket) this.connect();
  }

  /** The first time, this also starts the program. */
  async plugIn(canvas: HTMLCanvasElement): Promise<void> {
    if (this.wire === 'starting' || this.wire === 'in') return;
    this.canvas = canvas;
    if (this.powered && !this.screen) {
      this.wire = 'starting';
      if (!(await this.start())) return;
    }
    this.wire = 'in';
    if (this.powered && !this.socket) this.connect();
  }

  /** Runs the program, unless it does already. Without one, `wire` says why. */
  private async start(): Promise<boolean> {
    if (this.screen) return true;
    const canvas = this.canvas!;
    try {
      const program = await load();
      if (this.gone) return false;
      if (!program) {
        this.wire = 'missing';
        return false;
      }
      const screen = await program({ canvas, send: (bytes) => this.send(bytes) });
      if (this.gone || this.screen || !this.powered) {
        screen.destroy();
        return !this.gone;
      }
      this.screen = screen;
    } catch (e) {
      console.error(e);
      this.wire = 'broken';
      return false;
    }
    this.shown = true;
    return true;
  }

  /** Cuts the wire. The program goes on, and notices. */
  unplug(): void {
    this.cut();
    this.wire = 'out';
  }

  destroy(): void {
    this.gone = true;
    clearTimeout(this.ownStart);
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
