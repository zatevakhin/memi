/** Collects a burst of changes into few runs: one soon after the first, then at most one per `gap`. */
export type BurstClock = { now: () => number; set: (run: () => void, ms: number) => unknown; clear: (timer: unknown) => void };

const real: BurstClock = {
  now: () => performance.now(),
  set: (run, ms) => setTimeout(run, ms),
  clear: (timer) => clearTimeout(timer as number),
};

export class Burst {
  #timer: unknown;
  #last = -Infinity;
  #running = false;
  #again = false;

  /** `gap` counts from the start of one run to the start of the next; runs never overlap. */
  constructor(private run: () => unknown, private delay: number, private gap: number, private clock: BurstClock = real) {}

  /** Something changed. */
  poke() {
    if (this.#timer !== undefined) return;
    if (this.#running) { this.#again = true; return; }
    const wait = Math.max(this.delay, this.#last + this.gap - this.clock.now());
    this.#timer = this.clock.set(() => { this.#timer = undefined; void this.now(); }, wait);
  }

  /** Runs at once, for a reader who is waiting. */
  async now() {
    this.stop();
    this.#last = this.clock.now();
    this.#running = true;
    try { await this.run(); } finally {
      this.#running = false;
      if (this.#again) { this.#again = false; this.poke(); }
    }
  }

  stop() {
    if (this.#timer !== undefined) this.clock.clear(this.#timer);
    this.#timer = undefined;
    this.#again = false;
  }
}
