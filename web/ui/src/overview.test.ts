import { describe, expect, it } from 'vitest';
import { groupedScopes, nearDuplicateText, shortTime, sumCounts, type Counts, type Stats } from './overview';

const counts = (live: number, rest: Partial<Counts> = {}): Counts => ({
  total: live, states: { live, superseded: 0 }, kinds: {}, unconsolidated: 0, insights: 0, pinned: 0, never_used: 0,
  latest_memory_at: null, ...rest,
});

const stats: Stats = {
  ...counts(0),
  scopes: {
    'fleet:rig6': counts(27, { unconsolidated: 3, pinned: 1, insights: 2, never_used: 10, latest_memory_at: '2026-10-25T09:30:00Z' }),
    'fleet:node4': counts(18, { unconsolidated: 9, pinned: 0, insights: 0, never_used: 4, latest_memory_at: '2026-11-02T10:00:00Z' }),
    fleet: counts(21, { unconsolidated: 5, pinned: 2, insights: 1, never_used: 8, latest_memory_at: '2026-11-08T00:00:00Z' }),
    'project:legacy': counts(0, { states: { live: 0, superseded: 3 }, total: 3, latest_memory_at: '2026-10-02T09:30:00Z' }),
    global: counts(13),
  },
};

describe('overview scope groups', () => {
  it('sums the counts of a group and keeps its newest memory', () => {
    const { entries, folded } = groupedScopes(stats);
    const fleet = entries[0];
    expect(fleet.kind === 'group' && fleet.prefix).toBe('fleet:');
    expect(fleet.kind === 'group' && fleet.live).toBe(45);
    expect(fleet.kind === 'group' && sumCounts(fleet.members)).toEqual({
      live: 45, unconsolidated: 12, pinned: 1, insights: 2, never_used: 14, latest: '2026-11-02T10:00:00Z',
    });
    // The bare `fleet` is its own row; the zero-live scope is folded.
    expect(entries.slice(1).map((entry) => entry.kind === 'scope' && entry.row.scope)).toEqual(['fleet', 'global']);
    expect(folded.map((row) => row.scope)).toEqual(['project:legacy']);
    expect(sumCounts([])).toEqual({ live: 0, unconsolidated: 0, pinned: 0, insights: 0, never_used: 0, latest: null });
  });
});

describe('near-duplicate count', () => {
  const page = (n: number, cursor?: string) => ({ memories: Array.from({ length: n }), next_cursor: cursor });
  it('shows 50+ only when the bounded read returned a cursor', () => {
    expect(nearDuplicateText(page(0))).toBe('0');
    expect(nearDuplicateText(page(16))).toBe('16');
    expect(nearDuplicateText(page(50))).toBe('50');
    expect(nearDuplicateText(page(50, 'next'))).toBe('50+');
  });
});

it('formats the newest memory time', () => {
  expect(shortTime('2026-12-06T04:57:31Z')).toBe('12-06 04:57');
});

import { reasonLabel, replacements, reviewText } from './overview';

describe('what needs attention', () => {
  it('splits a bounded review list by cause and shows overflow', () => {
    const page = { memories: [{ id: 'a', support: 'unsupported' }, { id: 'b', support: 'needs_review' }, { id: 'c', support: 'needs_review' }], next_cursor: 'x' };
    expect(reviewText(page)).toEqual({ total: '3+', detail: '1 unsupported, 2 with changed sources' });
    expect(reviewText({ memories: [] })).toEqual({ total: '0', detail: '' });
  });

  it('keeps only records that replace another and labels reasons as reported', () => {
    const sample: { id: string; neighbours?: { counts: { out: Record<string, number> } } }[] = [
      { id: 'fact', neighbours: { counts: { out: {} } } },
      { id: 'new', neighbours: { counts: { out: { supersedes: 1 } } } },
      { id: 'plain' },
    ];
    expect(replacements(sample).map((item) => item.id)).toEqual(['new']);
    expect(reasonLabel('correction')).toBe('Reported correction');
    expect(reasonLabel('changed')).toBe('Reported change');
    expect(reasonLabel(undefined)).toBe('No reason recorded');
  });
});
