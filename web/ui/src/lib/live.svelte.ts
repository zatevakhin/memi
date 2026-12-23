import { browser } from '$app/env';
import { join } from './activity/join';
import type { Change, Recent } from './types';

/** A hidden tab gives its connection back after this long: browsers allow six per host. */
const HIDDEN_FOR = 60_000;
const RETRY = 3000;
/** More than a stream opens with, so that new changes do not push the last ones out at once. */
const KEPT = 500;

type Listener = (change: Change | null) => void;

/** A stream of changes that comes back by itself. */
export class Stream {
  /** `waiting` until the first answer. */
  status = $state<'waiting' | 'up' | 'down'>('waiting');
  /** The last changes, oldest first. */
  events = $state.raw<Change[]>([]);
  coversFrom = $state<string | null>(null);
  /** Changes after this time and before the first of `events` may be missing. */
  gap = $state<string>();
  #source: EventSource | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #listeners = new Set<Listener>();
  #held: Change[] = [];
  #flush: ReturnType<typeof setTimeout> | undefined;

  /** `query` limits the changes (`GET /ui/api/activity`). */
  constructor(private query = '') {}

  /** `listener` gets each change, and null when anything may have changed. */
  listen(listener: Listener) {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  }

  start() {
    this.#open();
    const visibility = () => {
      clearTimeout(this.#timer);
      if (document.hidden) this.#timer = setTimeout(() => this.#close(), HIDDEN_FOR);
      else if (!this.#source) this.#open();
    };
    // A page kept for the Back button must not keep its connection either.
    const hide = () => this.#close();
    document.addEventListener('visibilitychange', visibility);
    addEventListener('pagehide', hide);
    addEventListener('pageshow', visibility);
    // A tab opened in the background never becomes hidden, it starts so.
    visibility();
    return () => {
      document.removeEventListener('visibilitychange', visibility);
      removeEventListener('pagehide', hide);
      removeEventListener('pageshow', visibility);
      this.#close();
    };
  }

  #close() {
    clearTimeout(this.#timer);
    this.#source?.close();
    this.#source = undefined;
  }

  #retry() {
    this.status = 'down';
    this.#close();
    if (!document.hidden) this.#timer = setTimeout(() => this.#open(), RETRY);
  }

  #keep(events: Change[], coversFrom: string | null) {
    // What falls out of the list moves the time since which it is complete.
    this.coversFrom = events.length > KEPT ? events[events.length - KEPT].time : coversFrom;
    this.events = events.slice(-KEPT);
  }

  #tell(change: Change | null) { for (const listener of this.#listeners) listener(change); }

  #open() {
    this.#close();
    const source = new EventSource(`/ui/api/activity${this.query && `?${this.query}`}`);
    this.#source = source;
    source.addEventListener('recent', (event) => {
      const recent = JSON.parse(event.data) as Recent;
      const first = this.status === 'waiting';
      const known = join({ events: [...this.events, ...this.#held], coversFrom: this.coversFrom }, recent);
      this.#held = [];
      this.#keep(known.events, known.coversFrom);
      this.gap = known.gap ?? this.gap;
      this.status = 'up';
      if (!first) this.#tell(null);
    });
    source.addEventListener('ready', () => { this.status = 'up'; });
    source.onmessage = (event) => {
      const change = JSON.parse(event.data) as Change;
      this.#held.push(change);
      this.#flush ??= setTimeout(() => {
        this.#flush = undefined;
        const all = [...this.events, ...this.#held];
        this.#held = [];
        this.#keep(all, this.coversFrom);
      }, 1000);
      this.#tell(change);
    };
    source.addEventListener('done', () => this.#retry());
    source.addEventListener('feed-error', () => this.#retry());
    // The browser would retry by itself, but not after an HTTP error such as a proxy's 502.
    source.onerror = () => this.#retry();
  }
}

/** The one stream all pages share. Only a filtered Activity opens another. */
export const live = new Stream();
export const hidden = () => browser && document.hidden;
