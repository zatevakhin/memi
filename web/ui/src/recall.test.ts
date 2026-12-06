import { describe, expect, it } from 'vitest';
import { ApiFailure } from './api';
import {
  contributions, failure, idleState, initialForm, rankCell, recallParams, settle, share, submit,
  type Explanation, type RecallMatch, type RecallResponse, type RecallState,
} from './recall';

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
    expect(zero[0]).toMatchObject({ label: 'Fused', bar: 0 });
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
});

describe('recall request', () => {
  it('sends only the controls that are set and keeps scopes opaque', () => {
    expect(recallParams({ ...initialForm, query: 'replica' })).toEqual({ query: 'replica', mode: 'hybrid', limit: 10 });
    const params = recallParams({
      ...initialForm, query: ' q ', mode: 'keyword', scopes: ['Work // \u00e9quipe:%_', 'global'], limit: '5', kind: 'fact', pinned: 'no',
      minImportance: '0.4', since: ' 2026-01-01T00:00:00Z ', topics: 'a, b,,', entities: 'x', include: ['superseded'], excludeInsights: true,
    });
    expect(JSON.parse(JSON.stringify(params))).toEqual({
      query: ' q ', mode: 'keyword', scopes: ['Work // \u00e9quipe:%_', 'global'], kind: 'fact', pinned: false, topics: ['a', 'b'], entities: ['x'],
      since: '2026-01-01T00:00:00Z', include: ['superseded'], min_importance: 0.4, include_insights: false, limit: 5,
    });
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
