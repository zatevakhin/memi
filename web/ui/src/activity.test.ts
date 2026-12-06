import { describe, expect, it } from 'vitest';
import { activity, connectionText, follow, gapText, initialActivity, WINDOW, type ActivityAction, type ActivityState, type ChangeEvent } from './activity';

const change = (seq: number): ChangeEvent => ({ seq, time: '2026-01-01T00:00:00Z', kind: 'memory.updated', scope: 'work:test', ids: [`m${seq}`] });
const run = (actions: ActivityAction[], from: ActivityState = initialActivity) => actions.reduce(activity, from);

describe('activity window', () => {
  it('starts connecting, goes live at the head cursor and shows events newest first', () => {
    expect(connectionText(initialActivity)).toBe('Connecting');
    const state = run([{ type: 'ready', cursor: 7 }, { type: 'change', event: change(8) }, { type: 'change', event: change(9) }]);
    expect(state.connection).toBe('live');
    expect(state.events.map((event) => event.seq)).toEqual([9, 8]);
    expect(state.cursor).toBe(9);
  });

  it('prunes to the latest 200 events', () => {
    const state = run(Array.from({ length: WINDOW + 25 }, (_, index) => ({ type: 'change', event: change(index + 1) }) as const));
    expect(state.events).toHaveLength(WINDOW);
    expect(state.events[0].seq).toBe(WINDOW + 25);
    expect(state.events.at(-1)!.seq).toBe(26);
    expect(state.cursor).toBe(WINDOW + 25);
  });

  it('shows each sequence once when a reconnect repeats events', () => {
    const state = run([{ type: 'ready', cursor: 0 }, { type: 'change', event: change(1) }, { type: 'change', event: change(2) }]);
    expect(connectionText(activity(state, { type: 'dropped' }))).toBe('Disconnected, reconnecting');
    const again = run([
      { type: 'dropped' }, { type: 'ready', cursor: 2 }, { type: 'change', event: change(2) }, { type: 'change', event: change(1) }, { type: 'change', event: change(3) },
    ], state);
    expect(again.events.map((event) => event.seq)).toEqual([3, 2, 1]);
    expect(again.connection).toBe('live');
  });

  it('updates the cursor with each event and from the ready frame', () => {
    let state = run([{ type: 'ready', cursor: 4 }]);
    expect(state.cursor).toBe(4);
    state = run([{ type: 'change', event: change(5) }], state);
    expect(state.cursor).toBe(5);
    expect(run([{ type: 'change', event: change(3) }], state).events.map((event) => event.seq)).toEqual([5]);
  });

  it('states a retention gap and resumes at the new head', () => {
    const state = run([{ type: 'ready', cursor: 10 }, { type: 'change', event: change(11) }, { type: 'gap', oldest: 40 }]);
    expect(state.gap).toEqual({ after: 11, oldest: 40 });
    expect(gapText(state.gap!)).toBe('Events 12 to 39 are no longer retained. Showing changes from the current head.');
    expect(state.connection).toBe('connecting');
    expect(state.cursor).toBeUndefined();
    const live = run([{ type: 'ready', cursor: 60 }, { type: 'change', event: change(61) }], state);
    expect(live.events.map((event) => event.seq)).toEqual([61, 11]);
    expect(live.gap).toEqual(state.gap);
    expect(gapText({ after: 4, oldest: 6 })).toContain('Events 5 are');
  });

  it('reports a stream the server ended', () => {
    const state = run([{ type: 'ended', reason: 'server_stopping' }, { type: 'dropped' }]);
    expect(state.connection).toBe('ended');
    expect(connectionText(state)).toBe('Stream ended: server_stopping');
  });
});

class FakeSource {
  static all: FakeSource[] = [];
  closed = false;
  readyState = 0;
  handlers = new Map<string, (event: MessageEvent) => void>();
  constructor() { FakeSource.all.push(this); }
  addEventListener(type: string, listener: (event: MessageEvent) => void) { this.handlers.set(type, listener); }
  close() { this.closed = true; }
  send(type: string, data: unknown) { this.handlers.get(type)?.({ data: JSON.stringify(data) } as MessageEvent); }
}

describe('following the feed', () => {
  it('opens a new stream after an expired cursor and closes on leaving', () => {
    FakeSource.all = [];
    const actions: ActivityAction[] = [];
    const stop = follow((action) => actions.push(action), () => new FakeSource());
    const first = FakeSource.all[0];
    first.send('ready', { next_since: 3 });
    first.send('message', change(4));
    first.send('feed-error', { error: { code: 'cursor_expired', details: { oldest_seq: 9 } } });
    expect(first.closed).toBe(true);
    expect(FakeSource.all).toHaveLength(2);
    FakeSource.all[1].send('ready', { next_since: 20 });
    FakeSource.all[1].send('done', { reason: 'server_stopping' });
    expect(actions.map((action) => action.type)).toEqual(['ready', 'change', 'gap', 'ready', 'ended']);
    stop();
    expect(FakeSource.all[1].closed).toBe(true);
  });

  it('reports a stream the browser stopped retrying as ended, not reconnecting', () => {
    FakeSource.all = [];
    const actions: ActivityAction[] = [];
    const stop = follow((action) => actions.push(action), () => new FakeSource());
    const source = FakeSource.all[0];
    source.send('error', {});
    source.readyState = 2;
    source.send('error', {});
    expect(actions).toEqual([{ type: 'dropped' }, { type: 'ended', reason: 'connection refused' }]);
    stop();
  });
});
