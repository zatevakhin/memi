import { browser } from '$app/env';
import { join } from './activity/join';
import { privacy } from './privacy.svelte';
import type { ActivityPrivacy, Change, Recent, Warning } from './types';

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
  warnings = $state.raw<Warning[]>();
  // Activity may be holding an older presentation of events while the reader is on a row.
  reset = $state(0);
  #cursor = '';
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
    const stopPrivacy = privacy.onLevelChange(() => {
      this.#close();
      this.#cursor = '';
      this.#clear();
      this.warnings = undefined;
      this.status = 'waiting';
      if (!document.hidden) this.#open();
    });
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
      stopPrivacy();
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

  #clear() {
    clearTimeout(this.#flush);
    this.#flush = undefined;
    this.#held = [];
    this.#keep([], null);
    this.gap = undefined;
    this.reset++;
  }

  #privacy(result: ActivityPrivacy) {
    if (result.reset) this.#clear();
    this.warnings = result.warnings;
  }

  #open() {
    this.#close();
    const query = new URLSearchParams(this.query);
    query.set('privacy', privacy.level);
    if (this.#cursor) query.set('resume', this.#cursor);
    const source = new EventSource(`/ui/api/activity?${query}`);
    this.#source = source;
    source.addEventListener('recent', (event) => {
      if (this.#source !== source) return;
      this.#cursor = event.lastEventId;
      const recent = JSON.parse(event.data) as Recent;
      const first = this.status === 'waiting';
      const next = join({ events: [...this.events, ...this.#held], coversFrom: this.coversFrom }, recent);
      this.#privacy(recent);
      this.#held = [];
      this.#keep(next.events, next.coversFrom);
      this.gap = next.gap ?? this.gap;
      this.status = 'up';
      if (!first) {
        if (this === live) privacy.refresh();
        this.#tell(null);
      }
    });
    source.addEventListener('ready', () => { if (this.#source === source) this.status = 'up'; });
    source.addEventListener('checkpoint', (event) => {
      if (this.#source === source) this.#cursor = event.lastEventId;
    });
    source.addEventListener('privacy', (event) => {
      if (this.#source !== source) return;
      const update = JSON.parse(event.data) as ActivityPrivacy;
      this.#privacy(update);
      if (this === live) privacy.refresh();
      this.#tell(null);
    });
    source.onmessage = (event) => {
      if (this.#source !== source) return;
      this.#cursor = event.lastEventId;
      const change = JSON.parse(event.data) as Change;
      if (this === live && change.kind === 'scope.updated') privacy.refresh();
      this.#held.push(change);
      this.#flush ??= setTimeout(() => {
        this.#flush = undefined;
        const all = [...this.events, ...this.#held];
        this.#held = [];
        this.#keep(all, this.coversFrom);
      }, 1000);
      this.#tell(change);
    };
    const retry = () => { if (this.#source === source) this.#retry(); };
    source.addEventListener('done', retry);
    source.addEventListener('feed-error', retry);
    // The browser would retry by itself, but not after an HTTP error such as a proxy's 502.
    source.onerror = retry;
  }
}

/** The one stream all pages share. Only a filtered Activity opens another. */
export const live = new Stream();
export const hidden = () => browser && document.hidden;
