/*! The touchscreen of Sir Twists-a-Lot. Contains LVGL (MIT) and other works. Their notices are in licenses.txt. */

const WIDTH = 800;
const HEIGHT = 480;
/** Browsers draw nothing in a hidden tab, but the Pi still wants to hear from the screen. */
const HIDDEN_MS = 200;

let compiled;

async function compile() {
  const url = new URL('./screen.wasm', import.meta.url);
  const answer = await fetch(url);
  if (!answer.ok) throw new Error(`${url.pathname}: ${answer.status}`);
  return WebAssembly.compile(await answer.arrayBuffer());
}

/**
 * Runs the touchscreen on a canvas of any size on the page.
 *
 * @param {{ canvas: HTMLCanvasElement, send: (bytes: Uint8Array) => void, small?: number }} options `send` gets the bytes
 *   for the Pi. `small` is the size of the smallest letters, to try another one.
 * @returns {Promise<{ receive(bytes: Uint8Array): void, destroy(): void, tight(): string }>} `receive` takes
 *   the bytes from the Pi, in pieces of any size. `tight` says which text on the page is cut off or covers
 *   something, for tests.
 */
export default async function createScreen({ canvas, send, small = 0 }) {
  compiled ??= compile().catch((error) => {
    // The next try may have more luck.
    compiled = undefined;
    throw error;
  });
  // It needs nothing from here. If it runs into trouble, the call below throws.
  const { exports: c } = await WebAssembly.instantiate(await compiled, {});

  canvas.width = WIDTH;
  canvas.height = HEIGHT;
  const context = canvas.getContext('2d', { alpha: false });
  const before = { touchAction: canvas.style.touchAction, filter: canvas.style.filter };
  canvas.style.touchAction = 'none';

  let alive = true;
  let frame = 0;
  let last = 0;
  /** The pointers that are down, in the order in which they came. */
  const fingers = [null, null];

  /** Calls into the program, and passes on what it has to say. */
  function call(work) {
    if (!alive) return;
    try {
      work(performance.now());
      for (let n; (n = c.web_send()) > 0; ) send(new Uint8Array(c.memory.buffer, c.web_out(), n).slice());
    } catch (error) {
      destroy();
      throw error;
    }
  }

  function run() {
    call((now) => {
      last = now;
      c.web_run(now);
      const changed = new Int32Array(c.memory.buffer, c.web_changed(), 4);
      if (changed[2] > 0) {
        const pixels = new Uint8ClampedArray(c.memory.buffer, c.web_picture(), WIDTH * HEIGHT * 4);
        context.putImageData(new ImageData(pixels, WIDTH, HEIGHT), 0, 0, ...changed);
        changed.fill(0);
      }
      const light = c.web_light();
      canvas.style.filter = light < 100 ? `brightness(${light / 100})` : before.filter;
    });
  }

  function draw() {
    run();
    if (alive) frame = requestAnimationFrame(draw);
  }

  const listeners = new AbortController();
  function listen(name, work) {
    canvas.addEventListener(name, work, { signal: listeners.signal });
  }
  function touch(event, n, down) {
    const at = canvas.getBoundingClientRect();
    const x = ((event.clientX - at.left) / at.width) * WIDTH;
    const y = ((event.clientY - at.top) / at.height) * HEIGHT;
    call((now) => c.web_touch(now, n, down, x, y));
  }
  /** Which of the fingers this is, or -1. */
  const fingerOf = (event) => fingers.indexOf(event.pointerId);
  listen('pointerdown', (event) => {
    const n = fingers.indexOf(null);
    if (n < 0 || event.button !== 0) return;
    fingers[n] = event.pointerId;
    canvas.setPointerCapture(event.pointerId);
    touch(event, n, true);
  });
  listen('pointermove', (event) => {
    if (fingerOf(event) >= 0) touch(event, fingerOf(event), true);
  });
  listen('pointerup', (event) => {
    const n = fingerOf(event);
    if (n < 0) return;
    fingers[n] = null;
    touch(event, n, false);
  });
  listen('pointercancel', (event) => {
    if (fingerOf(event) < 0) return;
    fingers.fill(null);
    call((now) => c.web_touch_lost(now));
  });

  const timer = setInterval(() => {
    if (performance.now() - last >= HIDDEN_MS) run();
  }, HIDDEN_MS);

  function destroy() {
    alive = false;
    cancelAnimationFrame(frame);
    clearInterval(timer);
    listeners.abort();
    Object.assign(canvas.style, before);
  }

  c._initialize?.();
  call((now) => c.web_start(now, small));
  draw();

  return {
    receive(bytes) {
      const room = c.web_in_size();
      for (let i = 0; i < bytes.length; i += room) {
        const part = bytes.subarray(i, i + room);
        call((now) => {
          new Uint8Array(c.memory.buffer, c.web_in(), room).set(part);
          c.web_receive(now, part.length);
        });
      }
    },
    destroy,
    tight() {
      const at = c.web_tight();
      const bytes = new Uint8Array(c.memory.buffer, at);
      return new TextDecoder().decode(bytes.slice(0, bytes.indexOf(0)));
    },
  };
}
