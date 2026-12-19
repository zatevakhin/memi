import { useEffect, useReducer } from 'react';

export const WINDOW = 200;

/** The content-free change event the feed sends; its `data` is not shown. */
export type ChangeEvent = { seq: number; time: string; kind: string; scope: string | null; ids: string[]; data?: unknown };

export type Connection = 'connecting' | 'live' | 'reconnecting' | 'ended';
export type Gap = { after: number; oldest: number };

export type ActivityState = {
  /** Newest first, at most `WINDOW`, each sequence once. */
  events: ChangeEvent[];
  /** The last sequence this view has seen; the next change must be greater. */
  cursor?: number;
  connection: Connection;
  /** Set when a reconnect found its cursor expired. */
  gap?: Gap;
  /** Why the server ended the stream, when it did. */
  ended?: string;
};

export const initialActivity: ActivityState = { events: [], connection: 'connecting' };

export type ActivityAction =
  | { type: 'ready'; cursor: number }
  | { type: 'change'; event: ChangeEvent }
  | { type: 'dropped' }
  | { type: 'gap'; oldest: number }
  | { type: 'ended'; reason: string };

export function activity(state: ActivityState, action: ActivityAction): ActivityState {
  switch (action.type) {
    case 'ready':
      return { ...state, connection: 'live', cursor: action.cursor };
    case 'change': {
      const { event } = action;
      // Reconnects resume after the last ID, but never trust that: a sequence is shown once.
      if ((state.cursor !== undefined && event.seq <= state.cursor) || state.events.some((item) => item.seq === event.seq)) return state;
      return { ...state, connection: 'live', cursor: event.seq, events: [event, ...state.events].slice(0, WINDOW) };
    }
    case 'dropped':
      return state.connection === 'ended' ? state : { ...state, connection: 'reconnecting' };
    case 'gap':
      return { ...state, connection: 'connecting', gap: { after: state.cursor ?? action.oldest - 1, oldest: action.oldest }, cursor: undefined };
    case 'ended':
      return { ...state, connection: 'ended', ended: action.reason };
  }
}

export function connectionText(state: ActivityState) {
  switch (state.connection) {
    case 'connecting': return 'Connecting';
    case 'live': return 'Live';
    case 'reconnecting': return 'Disconnected, reconnecting';
    case 'ended': return `Stream ended: ${state.ended ?? 'unknown reason'}`;
  }
}

export function gapText(gap: Gap) {
  const first = gap.after + 1, last = gap.oldest - 1;
  return `Events ${first === last ? first : `${first} to ${last}`} are no longer retained. Showing changes from the current head.`;
}

type Source = {
  /** `2` (CLOSED) once the browser gave up, e.g. after a non-200 answer; it does not retry then. */
  readonly readyState?: number;
  addEventListener(type: string, listener: (event: MessageEvent) => void): void;
  close(): void;
};

/**
 * Follows the change feed. EventSource reconnects with `Last-Event-ID` by itself; an expired cursor
 * ends that stream, so a new one is opened, which starts at the head. Returns a function that closes it.
 */
export function follow(dispatch: (action: ActivityAction) => void, open: () => Source = () => new EventSource('/ui/api/events')) {
  let source: Source | undefined, closed = false;
  const parse = (event: MessageEvent) => { try { return JSON.parse(event.data); } catch { return undefined; } };
  const start = () => {
    const mine = open();
    source = mine;
    mine.addEventListener('ready', (event) => {
      const ready = parse(event);
      if (typeof ready?.next_since === 'number') dispatch({ type: 'ready', cursor: ready.next_since });
    });
    mine.addEventListener('message', (event) => {
      const change = parse(event);
      if (change && typeof change.seq === 'number') dispatch({ type: 'change', event: change });
    });
    mine.addEventListener('feed-error', (event) => {
      const oldest = parse(event)?.error?.details?.oldest_seq;
      mine.close();
      if (closed) return;
      if (typeof oldest === 'number') { dispatch({ type: 'gap', oldest }); start(); }
      else dispatch({ type: 'ended', reason: parse(event)?.error?.code ?? 'feed error' });
    });
    mine.addEventListener('done', (event) => {
      const reason = parse(event)?.reason;
      if (reason === 'server_stopping') { mine.close(); dispatch({ type: 'ended', reason }); }
    });
    mine.addEventListener('error', () => {
      if (closed || source !== mine) return;
      dispatch(mine.readyState === 2 ? { type: 'ended', reason: 'connection refused' } : { type: 'dropped' });
    });
  };
  start();
  return () => { closed = true; source?.close(); };
}

export function useActivity() {
  const [state, dispatch] = useReducer(activity, initialActivity);
  useEffect(() => follow(dispatch), []);
  return state;
}
