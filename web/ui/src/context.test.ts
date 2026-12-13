import { describe, expect, it } from 'vitest';
import { ApiFailure } from './api';
import {
  citedIds, contextParams, editContext, idleContext, initialContextForm, outcome, parseBudget, settleContext, submitContext,
  type ContextResponse, type ContextState,
} from './context';
import { failure } from './recall';
import { selectAll } from './scopes';

const response = (patch: Partial<ContextResponse> = {}): ContextResponse => ({
  items: [], text: '', used_chars: 0, truncated: false, searched_scopes: ['work:a'], warnings: [], ...patch,
});
const item = { section: 'recall', id: '01940000-0000-7000-8000-000000000001', scope: 'work:a', kind: 'fact', summary: 's' } as const;

describe('context request', () => {
  it('omits what the user left at the defaults', () => {
    expect(contextParams({ ...initialContextForm, budget: '' })).toEqual({ scopes: undefined, query: undefined, budget: undefined });
    expect(contextParams({ query: 'rollout', scopes: selectAll(true), budget: '250' })).toEqual({ scopes: ['*'], query: 'rollout', budget: 250 });
    // A blank query is standing memories, as the CLI treats it.
    expect(contextParams({ ...initialContextForm, query: '   ' }).query).toBeUndefined();
  });

  it('accepts whole numbers of characters only', () => {
    expect(parseBudget('')).toEqual({ value: undefined });
    expect(parseBudget(' 1 ')).toEqual({ value: 1 });
    for (const bad of ['-1', '1.5', 'abc', '99999999999']) expect(parseBudget(bad)).toHaveProperty('error');
  });
});

describe('context outcomes', () => {
  it('tells no candidates from no fitting candidates', () => {
    expect(outcome(response())).toBe('no_match');
    expect(outcome(response({ truncated: true }))).toBe('no_fit');
    expect(outcome(response({ items: [item], truncated: true }))).toBe('briefing');
  });

  it('cites the records a warning names', () => {
    const id = '01940000-0000-7000-8000-0000000000aa';
    expect(citedIds({ code: 'insight_excluded', message: `excluded insight ${id}: needs_review` })).toEqual([id]);
    expect(citedIds({ code: 'x', message: 'no ids here' })).toEqual([]);
    expect(citedIds({ code: 'x', message: id, from: id, to: item.id })).toEqual([id, item.id]);
    expect(citedIds({ code: 'default_scopes_empty', message: `scopes (${id}) hold no live memory` })).toEqual([]);
  });
});

describe('context submissions', () => {
  const filled = (): ContextState => editContext(idleContext, { ...initialContextForm, query: 'q' });

  it('never lets a late answer replace the latest state', () => {
    const first = submitContext(filled());
    const second = submitContext({ ...first, form: first.form });
    expect(second.token).toBe(first.token + 1);
    // The first answer arrives after the second request started, and again after the second one failed.
    expect(settleContext(second, first.token, { response: response({ items: [item] }) })).toBe(second);
    const failed = settleContext(second, second.token, { error: { code: 'timeout', message: 'late' } });
    expect(failed.status).toBe('error');
    expect(settleContext(failed, first.token, { response: response() })).toBe(failed);
    expect(settleContext(failed, second.token, { response: response() })).toBe(failed);
  });

  it('keeps the submitted inputs while the form is edited', () => {
    const sent = submitContext(filled());
    const edited = editContext(settleContext(sent, sent.token, { response: response() }), { ...sent.form, query: 'other' });
    expect(edited.submitted?.query).toBe('q');
    expect(edited.response).toBeDefined();
  });

  it('starts nothing for a budget that cannot be sent', () => {
    const state = editContext(idleContext, { ...initialContextForm, budget: 'x' });
    const next = submitContext(state);
    expect(next.status).toBe('idle');
    expect(next.token).toBe(0);
    expect(next.invalid).toBeDefined();
    expect(editContext(next, { ...next.form, budget: '10' }).invalid).toBeUndefined();
  });

  it('reports a failure with its code', () => {
    expect(failure(new ApiFailure('denied', 'permission_denied'))).toEqual({ code: 'permission_denied', message: 'denied' });
  });
});
