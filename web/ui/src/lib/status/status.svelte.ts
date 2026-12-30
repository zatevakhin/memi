import { untrack } from 'svelte';
import { ApiError, ask } from '../api';
import { privacy } from '../privacy.svelte';
import { live } from '../live.svelte';
import { clock } from '../time.svelte';
import type { ServerStatus } from '../types';
import { embeddingLine, serverLine, sign } from './says';

const EVERY = 15_000;
const PATIENCE = 10_000;

/**
 * The status of the server, which no event reports. One reader for the whole tab: every page has the header.
 * It asks every 15 seconds and at once after a reconnect, never while the tab is hidden.
 */
class Status {
  value = $state.raw<ServerStatus>();
  error = $state.raw<ApiError>();
  /** When `value` was the server's answer. */
  at = $state(0);
  #asked = 0;
  #turn = 0;
  #shown = '';

  /** Whether the server is away. The stream notices it first. */
  away = $derived(live.status === 'down' || this.error?.code === 'unreachable');
  /** Since when the values are old. */
  old = $derived(this.away || this.error ? this.at : undefined);
  ready = $derived(Boolean(this.value || this.error));

  #now = $derived(Math.max(clock.now, this.at));
  server = $derived(serverLine(this.value, this.#now, this.old, this.away ? undefined : this.error?.message));
  embeddings = $derived(this.value && embeddingLine(this.value.embedding, this.#now));
  sign = $derived(sign(this.value));

  usePrivacy() {
    $effect(() => {
      if (!privacy.revision) return;
      untrack(() => {
        this.#turn++;
        this.value = undefined;
        this.error = undefined;
        this.#shown = '';
        this.#asked = 0;
        if (!document.hidden) void this.#read();
      });
    });
  }

  start() {
    const read = () => { if (!document.hidden) void this.#read(); };
    const shown = () => { if (Date.now() - this.#asked >= EVERY) read(); };
    const timer = setInterval(read, EVERY);
    const stop = live.listen((change) => { if (!change) read(); });
    document.addEventListener('visibilitychange', shown);
    read();
    return () => { clearInterval(timer); stop(); document.removeEventListener('visibilitychange', shown); };
  }

  async #read() {
    const turn = ++this.#turn;
    this.#asked = Date.now();
    const late = AbortSignal.timeout(PATIENCE);
    try {
      const value = await ask<ServerStatus>('server.status', {}, late);
      if (turn !== this.#turn) return;
      const shown = JSON.stringify(value);
      if (shown !== this.#shown) { this.#shown = shown; this.value = value; }
      this.at = Date.now();
      this.error = undefined;
    } catch (error) {
      if (turn === this.#turn) this.error = error instanceof ApiError ? error : new ApiError('unreachable', 'memi does not answer');
    }
  }
}
export const status = new Status();
