/**
 * Sends values one at a time and always ends with the newest one. Values that were replaced while
 * an earlier one was on its way are skipped.
 */
export class Latest<T> {
  private next: { value: T } | null = null;
  private sending: Promise<void> | null = null;
  private readonly send: (value: T) => Promise<unknown>;

  constructor(send: (value: T) => Promise<unknown>) {
    this.send = send;
  }

  /** Resolves when nothing is left to send. */
  push(value: T): Promise<void> {
    this.next = { value };
    this.sending ??= this.run();
    return this.sending;
  }

  settled(): Promise<void> {
    return this.sending ?? Promise.resolve();
  }

  private async run(): Promise<void> {
    // Lets `push` store this promise first, even if there is nothing to wait for below.
    await Promise.resolve();
    while (this.next) {
      const { value } = this.next;
      this.next = null;
      await this.send(value);
    }
    this.sending = null;
  }
}
