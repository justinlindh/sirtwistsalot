/**
 * Lets one request through at a time. A second click, a held key or a slow network can't send the
 * same action again before the machine has reacted to the first.
 */
export class Once {
  private busy = false;
  private release: (() => void) | null = null;
  private readonly onChange: (busy: boolean) => void;
  private readonly graceMs: number;

  constructor(onChange: (busy: boolean) => void, graceMs = 1500) {
    this.onChange = onChange;
    this.graceMs = graceMs;
  }

  /** Returns false without calling `send` if an earlier request is still open. */
  async run(send: () => Promise<void>): Promise<boolean> {
    if (this.busy) return false;
    this.busy = true;
    this.onChange(true);
    // The answer and the event that shows its effect arrive in either order.
    const reacted = new Promise<void>((resolve) => (this.release = resolve));
    try {
      await send();
      let timer: ReturnType<typeof setTimeout> | undefined;
      await Promise.race([reacted, new Promise<void>((resolve) => (timer = setTimeout(resolve, this.graceMs)))]);
      clearTimeout(timer);
    } finally {
      this.busy = false;
      this.release = null;
      this.onChange(false);
    }
    return true;
  }

  /** Call when the machine shows that it has reacted. */
  reacted(): void {
    this.release?.();
  }
}
