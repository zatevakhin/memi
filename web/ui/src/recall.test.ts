import { describe, expect, it } from 'vitest';
import { ApiFailure } from './api';
import {
  contributions, failure, filterSummary, idleState, initialForm, rankCell, recallParams, scoreShare, settle, share, submit,
  type Explanation, type RecallMatch, type RecallResponse, type RecallState,
} from './recall';
import { selectAll, toggleGroup, toggleScope, type ScopeRow } from './scopes';

const explain = (patch: Partial<Explanation> = {}): Explanation => ({
  keyword: { rank: null, score: null }, semantic: { rank: null, score: null, similarity: null, chunk: null },
  topics: [], entities: [], fused: 0, importance: 0.1125, pinned: 0,
  activation: { value: 0, contribution: 0, uses: 0, last_use: '2026-01-01T00:00:00Z' },
  weights: { relevance: 0.7, importance: 0.15, activation: 0.1, pinned: 0.05 }, ...patch,
});
const match = (id: string): RecallMatch => ({ id, score: 0.5, snippet: '', matched_by: [], explain: explain() } as unknown as RecallMatch);
const response = (...ids: string[]): RecallResponse => ({ results: ids.map(match) });

describe('recall ranks', () => {
  it('renders null ranks, zero contributions and degraded reasons distinctly', () => {
    const missing = explain();
    const hit = explain({ keyword: { rank: 2, score: -3.1 } });
    expect(rankCell('keyword', hit, 'hybrid')).toMatchObject({ kind: 'rank', text: '2' });
    expect(rankCell('keyword', missing, 'hybrid')).toMatchObject({ kind: 'absent', text: 'absent' });
    expect(rankCell('keyword', missing, 'semantic')).toMatchObject({ kind: 'off', text: 'off' });
    expect(rankCell('semantic', missing, 'keyword')).toMatchObject({ kind: 'off' });
    const degraded = [{ signal: 'semantic', reason: 'endpoint_timeout' }];
    expect(rankCell('semantic', missing, 'hybrid', degraded)).toMatchObject({ kind: 'degraded', text: 'degraded', title: 'semantic: endpoint_timeout' });
    // A degraded semantic signal does not change the keyword signal.
    expect(rankCell('keyword', missing, 'hybrid', degraded)).toMatchObject({ kind: 'absent' });
    // A zero contribution is a number, never one of the absent states.
    const zero = contributions(missing);
    expect(zero.map((item) => item.value)).toEqual([0, 0.1125, 0, 0]);
    expect(zero[0]).toMatchObject({ label: 'Fused', value: 0 });
    expect(new Set(['rank', 'absent', 'off', 'degraded']).size).toBe(4);
  });

  it('keeps similarity and chunk of a semantic hit in its title', () => {
    const cell = rankCell('semantic', explain({ semantic: { rank: 1, score: 0.91, similarity: 0.91, chunk: 3 } }), 'semantic');
    expect(cell).toMatchObject({ kind: 'rank', text: '1' });
    expect(cell.title).toContain('similarity 0.910');
    expect(cell.title).toContain('chunk 3');
  });

  it('bounds bars to the weight that limits the contribution', () => {
    expect(share(0.075, 0.15)).toBe(0.5);
    expect(share(0.3, 0.15)).toBe(1);
    expect(share(-1, 0.15)).toBe(0);
    expect(share(0.1, 0)).toBe(0);
  });

  it('bounds the score meter by the sum of the weights', () => {
    expect(scoreShare(0.5, explain())).toBeCloseTo(0.5);
    expect(scoreShare(0.5, explain({ weights: { relevance: 0.35, importance: 0.075, activation: 0.05, pinned: 0.025 } }))).toBe(1);
    expect(scoreShare(0.25)).toBe(0.25);
  });
});

describe('recall filters summary', () => {
  it('says Filters alone while only defaults apply', () => {
    expect(filterSummary(initialForm)).toBe('Filters');
    // Query, scopes and mode are on the common row, not in the summary; an empty limit is the catalog default.
    expect(filterSummary({ ...initialForm, query: 'gpu', mode: 'keyword', scopes: selectAll(true), limit: ' ' })).toBe('Filters');
    expect(filterSummary({ ...initialForm, limit: '10', topics: ' , ' })).toBe('Filters');
  });

  it('names every active filter in form order', () => {
    expect(filterSummary({ ...initialForm, kind: 'fact', since: ' 2026-10-01 ', limit: '20' }))
      .toBe('Filters: kind fact, since 2026-10-01, limit 20');
    expect(filterSummary({
      ...initialForm, kind: 'note', pinned: 'no', minImportance: '0.4', since: '2026-01-01', until: '2026-02-01',
      topics: 'gpu, ,driver', entities: 'rig6', include: ['superseded', 'expired'], excludeInsights: true, limit: '5',
    })).toBe('Filters: kind note, not pinned, importance 0.4+, since 2026-01-01, until 2026-02-01, topics gpu, driver, '
      + 'entities rig6, also superseded, expired, no insights, limit 5');
    expect(filterSummary({ ...initialForm, pinned: 'yes' })).toBe('Filters: pinned');
  });
});

describe('recall request', () => {
  it('sends only the controls that are set and keeps scopes opaque', () => {
    expect(recallParams({ ...initialForm, query: 'replica' })).toEqual({ query: 'replica', mode: 'hybrid', limit: 10 });
    const params = recallParams({
      ...initialForm, query: ' q ', mode: 'keyword', scopes: { all: false, groups: [], scopes: ['Work // \u00e9quipe:%_', 'global'] }, limit: '5', kind: 'fact', pinned: 'no',
      minImportance: '0.4', since: ' 2026-01-01T00:00:00Z ', topics: 'a, b,,', entities: 'x', include: ['superseded'], excludeInsights: true,
    });
    expect(JSON.parse(JSON.stringify(params))).toEqual({
      query: ' q ', mode: 'keyword', scopes: ['Work // \u00e9quipe:%_', 'global'], kind: 'fact', pinned: false, topics: ['a', 'b'], entities: ['x'],
      since: '2026-01-01T00:00:00Z', include: ['superseded'], min_importance: 0.4, include_insights: false, limit: 5,
    });
  });

  it('sends the picker selection as scope patterns', () => {
    const rows: ScopeRow[] = ['fleet:node1', 'fleet:node2', 'fleet:rig6', 'fleet', 'global'].map((scope) => ({ scope, live: 1 }));
    const scopes = (selection: typeof initialForm.scopes) => recallParams({ ...initialForm, scopes: selection }).scopes;
    // Nothing selected: omitted, so the server default and `global` apply.
    expect(scopes(initialForm.scopes)).toBeUndefined();
    expect('scopes' in JSON.parse(JSON.stringify(recallParams(initialForm)))).toBe(false);
    expect(scopes(selectAll(true))).toEqual(['*']);
    // A group is one pattern; its members are not sent separately. A bare `fleet` is not in `fleet:`.
    const group = toggleScope(toggleGroup(initialForm.scopes, 'fleet:', true, rows), 'global', true, rows);
    expect(scopes(group)).toEqual(['fleet:*', 'global']);
    expect(scopes(toggleScope(group, 'fleet:rig6', true, rows))).toEqual(['fleet:*', 'global']);
    // Unchecking one member sends the remaining names instead of the pattern.
    expect(scopes(toggleScope(group, 'fleet:node2', false, rows))).toEqual(['fleet:node1', 'fleet:rig6', 'global']);
    // Narrowing `All scopes` sends every group pattern and ungrouped name but the unchecked one.
    expect(scopes(toggleScope(selectAll(true), 'global', false, rows))).toEqual(['fleet:*', 'fleet']);
  });

  it('reports the reason of a refused semantic search', () => {
    const error = new ApiFailure('no vector', 'embedding_unavailable', { reason: 'endpoint_timeout' });
    expect(failure(error)).toEqual({ code: 'embedding_unavailable', message: 'no vector (endpoint_timeout)' });
    expect(failure(new Error('HTTP 500'))).toEqual({ message: 'HTTP 500' });
  });
});

describe('latest submission', () => {
  const filled = (): RecallState => {
    let state = submit({ ...idleState, form: { ...initialForm, query: 'first', mode: 'hybrid' } });
    state = settle(state, state.token, { response: { ...response('a', 'b'), degraded: [{ signal: 'semantic', reason: 'circuit_open' }] } });
    return state;
  };

  it('keeps the query, mode and result IDs of the latest result set', () => {
    expect(filled().latest).toEqual({
      query: 'first', mode: 'hybrid', ids: ['a', 'b'], degraded: [{ signal: 'semantic', reason: 'circuit_open' }],
    });
  });

  it('drops stale results as soon as a new submission starts', () => {
    const next = submit({ ...filled(), form: { ...initialForm, query: 'second' } });
    expect(next.status).toBe('loading');
    expect(next.response).toBeUndefined();
    expect(next.latest).toBeUndefined();
    expect(next.submitted).toEqual({ query: 'second', mode: 'hybrid' });
  });

  it('ignores an answer to a superseded submission', () => {
    const first = submit({ ...idleState, form: { ...initialForm, query: 'one' } });
    const second = submit({ ...first, form: { ...initialForm, query: 'two' } });
    const late = settle(second, first.token, { response: response('old') });
    expect(late).toBe(second);
    const done = settle(late, second.token, { response: response('new') });
    expect(done.latest).toMatchObject({ query: 'two', ids: ['new'] });
    // An answer after its submission settled changes nothing.
    expect(settle(done, second.token, { response: response('again') })).toBe(done);
  });

  it('keeps no overlay set after a failed submission', () => {
    const loading = submit(filled());
    const failed = settle(loading, loading.token, { error: { code: 'embedding_unavailable', message: 'down' } });
    expect(failed).toMatchObject({ status: 'error', error: { code: 'embedding_unavailable' } });
    expect(failed.latest).toBeUndefined();
    expect(failed.response).toBeUndefined();
  });
});
