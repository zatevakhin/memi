import { describe, expect, it } from 'vitest';
import { initialCriteria, listParams, paging, startPaging, type Criteria } from './memories';

const scope = ' Work // \u00e9quipe:%_ ';
const criteria = initialCriteria(scope);

describe('memory queries', () => {
  it('passes opaque scope, cursor, and literal text through to the catalog', () => {
    const filtered: Criteria = {
      ...criteria, kind: 'fact', state: 'superseded', pinned: 'no', order: 'last_used',
      stale: ' 7d ', nearDuplicates: true, text: ' A_B% ',
    };
    const next = paging(startPaging(filtered), { type: 'next', cursor: 'opaque|cursor' });
    expect(listParams(next)).toEqual({
      scope, filters: { kind: 'fact', pinned: false }, state: 'superseded', order: 'last_used',
      stale: '7d', has_near_duplicates: true, text_contains: ' A_B% ', cursor: 'opaque|cursor',
    });
    expect(listParams(paging(next, { type: 'previous' })).cursor).toBeUndefined();
  });

  it('omits predicates that are not enabled', () => {
    expect(JSON.parse(JSON.stringify(listParams(startPaging(criteria))))).toEqual({
      scope, filters: {}, state: 'live', order: 'newest',
    });
  });

  it.each<Partial<Criteria>>([
    { order: 'oldest' }, { scope: 'different' }, { kind: 'note' }, { state: 'expired' },
    { pinned: 'yes' }, { stale: '30d' }, { nearDuplicates: true }, { text: 'replica' },
  ])('restarts on applying %o', (change) => {
    const next = paging(startPaging(criteria), { type: 'next', cursor: 'previous' });
    const updated = paging(next, { type: 'apply', criteria: { ...criteria, ...change } });
    expect(updated.cursors).toEqual([undefined]);
    expect(updated.criteria).toEqual({ ...criteria, ...change });
  });
});
