import { ApiError } from './api';
import { Burst } from './burst';
import { untrack } from 'svelte';
import { hidden, live } from './live.svelte';
import { privacy } from './privacy.svelte';
import type { Change } from './types';

type Options = {
  /** Which changes make the answer old; all by default. */
  when?: (change: Change) => boolean;
  /** Reads once more this long after the last change, for what the engine works out later. */
  settle?: number;
  /** How soon after a change, and how often at most, in ms: for an answer that costs more than others. */
  pace?: { delay: number; gap: number };
  /** While true, changes ask nothing, and an answer that is there stays. */
  paused?: () => boolean;
};

/**
 * One answer of the server, kept current while somebody shows it. It is read again soon after a change, at
 * most once every 2 seconds unless `pace` says otherwise. An equal answer changes nothing, and a failed one leaves the last value.
 */
export class Read<T> {
  #value = $state.raw<T>();
  #error = $state.raw<ApiError>();
  #revision = $state(-1);
  get value() { return this.#revision === privacy.revision ? this.#value : undefined; }
  set value(value: T | undefined) { this.#revision = privacy.revision; this.#value = value; }
  get error() { return this.#revision === privacy.revision ? this.#error : undefined; }
  #users = 0;
  #shown = '';
  #stop: (() => void) | undefined;
  #burst: Burst;
  #late: ReturnType<typeof setTimeout> | undefined;
  #missed = false;
  #turn = 0;

  constructor(private ask: () => Promise<T>, private options: Options = {}) {
    const { delay, gap } = options.pace ?? { delay: 400, gap: 2000 };
    this.#burst = new Burst(() => this.#read(), delay, gap);
  }

  /** Keeps the answer current for as long as the calling component lives. Another `question` asks at once. */
  use(question?: () => string) {
    $effect(() => {
      // Untracked: an answer must not start the read again.
      if (this.#users++ === 0) untrack(() => this.#start());
      return () => { if (--this.#users === 0) this.#end(); };
    });
    $effect(() => {
      if (privacy.revision !== this.#revision) void untrack(this.again);
    });
    if (question) {
      let last = untrack(question);
      $effect(() => {
        const now = question();
        if (now === last) return;
        last = now;
        void this.again();
      });
    }
    return this;
  }

  again = () => this.#burst.now();
  /** Asks again in its own pace. */
  soon = () => { if (hidden()) this.#missed = true; else this.#burst.poke(); };

  #start() {
    const shown = () => {
      if (document.hidden || !this.#missed) return;
      this.#missed = false;
      void this.#burst.now();
    };
    const stop = live.listen((change) => {
      if (this.options.paused?.()) return;
      if (change && this.options.when && !this.options.when(change)) return;
      // A page in a background tab reads once, when it is shown again.
      if (hidden()) { this.#missed = true; return; }
      this.#burst.poke();
      if (!this.options.settle) return;
      clearTimeout(this.#late);
      this.#late = setTimeout(() => this.#burst.poke(), this.options.settle);
    });
    document.addEventListener('visibilitychange', shown);
    this.#stop = () => { stop(); document.removeEventListener('visibilitychange', shown); };
    if (this.value === undefined || !this.options.paused?.()) void this.#burst.now();
  }

  #end() {
    this.#stop?.();
    this.#burst.stop();
    clearTimeout(this.#late);
  }

  async #read() {
    // A slow answer to an earlier question must not replace the one to a later question.
    const turn = ++this.#turn;
    const revision = privacy.revision;
    if (revision !== this.#revision) {
      this.#shown = '';
      this.#value = undefined;
      this.#error = undefined;
      this.#revision = revision;
    }
    try {
      const value = await this.ask();
      if (turn !== this.#turn || revision !== privacy.revision) return;
      const shown = JSON.stringify(value);
      if (shown !== this.#shown) { this.#shown = shown; this.value = value; }
      this.#error = undefined;
    } catch (error) {
      if (turn !== this.#turn || revision !== privacy.revision) return;
      this.#error = error instanceof ApiError ? error : new ApiError('error', String(error));
    }
  }
}
