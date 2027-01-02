/** Stagger starts and cap outstanding boot reads. Keep session checks, writes
 * and gameplay outside the queue. A failed read slows only subsequent starts. */
export class BootReads {
  private available = 3;
  private readonly waiting = new Set<() => void>();
  private nextStart = 0;
  private failures = 0;

  constructor(
    private readonly now = () => performance.now(),
    private readonly random = Math.random,
  ) {}

  /** Transfer a released slot directly to the oldest live waiter. */
  acquire(signal: AbortSignal): Promise<() => void> {
    const release = () => {
      const next = this.waiting.values().next().value;
      if (next) next();
      else this.available++;
    };
    return new Promise((resolve, reject) => {
      signal.throwIfAborted();
      if (this.available > 0) {
        this.available--;
        resolve(release);
        return;
      }
      const start = () => {
        this.waiting.delete(start);
        signal.removeEventListener("abort", abort);
        resolve(release);
      };
      const abort = () => {
        this.waiting.delete(start);
        reject(signal.reason);
      };
      signal.addEventListener("abort", abort, { once: true });
      this.waiting.add(start);
    });
  }

  reserve(path: string): number | null {
    if (
      !/^\/v1\/(account|decks|inventory|ranks|cosmetics|events|social\/status)(?:\?|$)/.test(
        path,
      )
    )
      return null;
    const now = this.now();
    const start = Math.max(now, this.nextStart);
    this.nextStart = start + 60 + Math.floor(this.random() * 100);
    return start - now;
  }

  complete(available: boolean) {
    if (available) {
      this.failures = 0;
      return;
    }
    const delay = Math.min(5_000, 500 * 2 ** Math.min(this.failures++, 4));
    this.nextStart = Math.max(
      this.nextStart,
      this.now() + delay * (1 + this.random()),
    );
  }
}

export function waitForStart(
  delay: number,
  signal: AbortSignal,
): Promise<void> {
  return new Promise((resolve, reject) => {
    signal.throwIfAborted();
    const abort = () => {
      clearTimeout(timer);
      reject(signal.reason);
    };
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", abort);
      resolve();
    }, delay);
    signal.addEventListener("abort", abort, { once: true });
  });
}
