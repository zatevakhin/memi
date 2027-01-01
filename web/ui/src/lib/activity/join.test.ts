import { describe, expect, it } from 'vitest';
import type { Change } from '../types';
import { join } from './join';

const events = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, n) => ({ seq: from + n, time: `2030-01-01T00:00:${String(from + n).padStart(2, '0')}Z` }) as Change);
const seqs = (known: { events: Change[] }) => known.events.map((event) => event.seq);

describe('a new connection', () => {
  it('goes on where the last one stopped, each change once', () => {
    const joined = join({ events: events(1, 5), coversFrom: null }, { events: events(7, 8), covers_from: null, expired: false });
    expect(seqs(joined)).toEqual([1, 2, 3, 4, 5, 7, 8]);
    expect(joined).toMatchObject({ coversFrom: null });
    expect(joined.gap).toBeUndefined();
  });

  it('replaces the list and says so when changes in between may be missing', () => {
    const joined = join({ events: events(1, 5), coversFrom: null }, { events: events(20, 25), covers_from: '2030-01-01T00:00:20Z', expired: true });
    expect(seqs(joined)).toEqual([20, 21, 22, 23, 24, 25]);
    expect(joined).toMatchObject({ coversFrom: '2030-01-01T00:00:20Z', gap: '2030-01-01T00:00:05Z' });
  });

  it('starts again with another store, and has no gap where nothing was known', () => {
    expect(join({ events: events(8, 9), coversFrom: null }, { events: events(1, 2), covers_from: null, expired: true })).toMatchObject({ events: events(1, 2), gap: '2030-01-01T00:00:09Z' });
    expect(join({ events: [], coversFrom: null }, { events: events(3, 4), covers_from: '2030-01-01T00:00:03Z', expired: false }).gap).toBeUndefined();
  });

  it('keeps visible rows across an empty resume, but drops stale rows on reset', () => {
    const known = { events: events(1, 5), coversFrom: null };
    const recent = { events: [], covers_from: null, expired: false };
    expect(join(known, recent)).toEqual(known);
    expect(seqs(join(known, { ...recent, reset: true }))).toEqual([]);
  });
});
