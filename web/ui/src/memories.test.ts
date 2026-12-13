import { describe, expect, it } from 'vitest';
import { filterSummary, initialCriteria, listParams, paging, presetCriteria, startPaging, type Criteria } from './memories';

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
      scopes: [scope], kind: 'fact', pinned: false, state: 'superseded', order: 'last_used',
      stale: '7d', has_near_duplicates: true, text_contains: ' A_B% ', cursor: 'opaque|cursor',
    });
    expect(listParams(paging(next, { type: 'previous' })).cursor).toBeUndefined();
  });

  it('omits predicates that are not enabled', () => {
    expect(JSON.parse(JSON.stringify(listParams(startPaging(criteria))))).toEqual({
      scopes: [scope], state: 'live', order: 'newest',
    });
  });

  it.each(['fleet:*', '*'])('sends the pattern %s unchanged as the list scope', (pattern) => {
    const next = paging(startPaging({ ...criteria, scope: pattern }), { type: 'next', cursor: 'c2' });
    expect(listParams(next)).toMatchObject({ scopes: [pattern], cursor: 'c2' });
  });

  it('restarts paging when the scope changes from a name to a pattern and back', () => {
    let pages = paging(startPaging(criteria), { type: 'next', cursor: 'c2' });
    pages = paging(pages, { type: 'apply', criteria: { ...criteria, scope: 'fleet:*' } });
    expect(pages.cursors).toEqual([undefined]);
    pages = paging(paging(pages, { type: 'next', cursor: 'p2' }), { type: 'next', cursor: 'p3' });
    expect(listParams(pages)).toMatchObject({ scopes: ['fleet:*'], cursor: 'p3' });
    pages = paging(pages, { type: 'apply', criteria: { ...criteria, scope: '*' } });
    expect(listParams(pages)).toMatchObject({ scopes: ['*'], cursor: undefined });
  });

  it('summarises the active non-default filters', () => {
    expect(filterSummary(criteria)).toBe('Filters');
    expect(filterSummary({ ...criteria, text: 'x', order: 'oldest', scope: '*' })).toBe('Filters');
    expect(filterSummary({ ...criteria, kind: 'fact', state: 'superseded', pinned: 'no', stale: ' 30d ', nearDuplicates: true }))
      .toBe('Filters: kind fact, state superseded, not pinned, stale 30d, near duplicates');
    expect(filterSummary({ ...criteria, pinned: 'yes' })).toBe('Filters: pinned');
  });

  it('takes the scope and near-duplicate filter from a link', () => {
    expect(presetCriteria(undefined, criteria)).toBeUndefined();
    expect(presetCriteria('other=1', criteria)).toBeUndefined();
    expect(presetCriteria('scope=*&near_duplicates=1', criteria)).toEqual({ ...criteria, scope: '*', nearDuplicates: true });
    expect(presetCriteria('scope=fleet%3A*', criteria)).toEqual({ ...criteria, scope: 'fleet:*' });
    expect(presetCriteria('scope=*&needs_review=1', criteria)).toEqual({ ...criteria, scope: '*', needsReview: true });
    expect(listParams(startPaging({ ...criteria, needsReview: true }))).toMatchObject({ needs_review: true });
    expect(filterSummary({ ...criteria, needsReview: true })).toBe('Filters: needs review');
  });

  it.each<Partial<Criteria>>([
    { order: 'oldest' }, { scope: 'different' }, { kind: 'note' }, { state: 'expired' },
    { pinned: 'yes' }, { stale: '30d' }, { nearDuplicates: true }, { needsReview: true }, { text: 'replica' },
  ])('restarts on applying %o', (change) => {
    const next = paging(startPaging(criteria), { type: 'next', cursor: 'previous' });
    const updated = paging(next, { type: 'apply', criteria: { ...criteria, ...change } });
    expect(updated.cursors).toEqual([undefined]);
    expect(updated.criteria).toEqual({ ...criteria, ...change });
  });
});
