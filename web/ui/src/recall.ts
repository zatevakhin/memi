import { useSyncExternalStore } from 'react';
import { ApiFailure } from './api';
import type { Memory } from './memories';
import { kinds, type Kind } from './memories';
import { noSelection, selectionPatterns, type Selection } from './scopes';

export const modes = ['keyword', 'semantic', 'hybrid'] as const;
export type Mode = typeof modes[number];
export const includeStates = ['superseded', 'invalidated', 'inactive', 'expired'] as const;
export { kinds };

export type Form = {
  query: string; mode: Mode; scopes: Selection; limit: string; kind: Kind | ''; pinned: '' | 'yes' | 'no';
  minImportance: string; since: string; until: string; topics: string; entities: string;
  include: string[]; excludeInsights: boolean; related: boolean;
};

export const initialForm: Form = {
  query: '', mode: 'hybrid', scopes: noSelection, limit: '10', kind: '', pinned: '', minImportance: '', since: '', until: '',
  topics: '', entities: '', include: [], excludeInsights: false, related: false,
};

const list = (text: string) => text.split(',').map((item) => item.trim()).filter(Boolean);

/**
 * Builds the catalog request. Unset filters are omitted so catalog defaults apply. Scopes are the picker's
 * patterns (`*`, `p:*`, exact names); with nothing selected they are omitted (server default and `global`).
 */
export function recallParams(form: Form) {
  const limit = form.limit.trim(), importance = form.minImportance.trim();
  const scopes = selectionPatterns(form.scopes);
  return {
    query: form.query, mode: form.mode,
    scopes: scopes.length ? scopes : undefined,
    kind: form.kind || undefined, pinned: form.pinned ? form.pinned === 'yes' : undefined,
    topics: list(form.topics).length ? list(form.topics) : undefined,
    entities: list(form.entities).length ? list(form.entities) : undefined,
    since: form.since.trim() || undefined, until: form.until.trim() || undefined,
    include: form.include.length ? form.include : undefined,
    min_importance: importance ? Number(importance) : undefined,
    include_insights: form.excludeInsights ? false : undefined,
    related: form.related || undefined,
    limit: limit ? Number(limit) : undefined,
  };
}

/**
 * The closed Filters summary (D4.6): the active non-default filters as text, e.g.
 * `Filters: kind fact, since 2026-10-01, limit 20`, or `Filters` alone. Query, scopes and mode are on the
 * common row and are not repeated here.
 */
export function filterSummary(form: Form) {
  const limit = form.limit.trim(), importance = form.minImportance.trim();
  const active = [
    form.kind && `kind ${form.kind}`,
    form.pinned && (form.pinned === 'yes' ? 'pinned' : 'not pinned'),
    importance && `importance ${importance}+`,
    form.since.trim() && `since ${form.since.trim()}`,
    form.until.trim() && `until ${form.until.trim()}`,
    list(form.topics).length && `topics ${list(form.topics).join(', ')}`,
    list(form.entities).length && `entities ${list(form.entities).join(', ')}`,
    form.include.length && `also ${form.include.join(', ')}`,
    form.excludeInsights && 'no insights',
    form.related && 'related leads',
    limit && limit !== initialForm.limit && `limit ${limit}`,
  ].filter(Boolean);
  return active.length ? `Filters: ${active.join(', ')}` : 'Filters';
}

export type Rank = { rank: number | null; score: number | null };
export type SemanticRank = Rank & { similarity: number | null; chunk: number | null };
export type Explanation = {
  keyword: Rank; semantic: SemanticRank; topics: string[]; entities: string[]; fused: number; importance: number;
  activation: { value: number; contribution: number; uses: number; last_use: string }; pinned: number;
  weights: { relevance: number; importance: number; activation: number; pinned: number };
};
export type Lead = { id: string; scope: string; via: 'relation' | 'entity'; relation?: string; direction?: string; entity?: string };
/** A non-fatal note on a read: insight support, a partial qualification, an empty default scope. */
export type Warning = { code: string; message: string; from?: string; to?: string; relation?: string };
export type RecallMatch = Memory & {
  snippet: string; score: number; matched_by: string[]; explain?: Explanation;
  support?: 'supported' | 'needs_review' | 'unsupported'; leads?: Lead[]; leads_truncated?: boolean;
};
export type Degraded = { signal: string; reason: string };
export type RecallResponse = { results: RecallMatch[]; degraded?: Degraded[]; warnings?: Warning[] };

export type RankCell =
  | { kind: 'rank'; text: string; title: string }
  | { kind: 'absent' | 'off' | 'degraded'; text: string; title: string };

/**
 * A rank is `null` when the signal produced no hit. That is different from a zero contribution, from a
 * signal the mode does not use, and from a signal that failed (its degraded reason is shown instead).
 */
export function rankCell(signal: 'keyword' | 'semantic', explain: Explanation | undefined, mode: Mode, degraded: Degraded[] = []): RankCell {
  const failed = degraded.find((item) => item.signal === signal);
  const rank = explain?.[signal].rank;
  if (rank != null) {
    const found = explain![signal];
    const detail = signal === 'semantic' && explain!.semantic.similarity != null
      ? `, similarity ${explain!.semantic.similarity.toFixed(3)}, chunk ${explain!.semantic.chunk}` : '';
    return { kind: 'rank', text: String(rank), title: `score ${found.score?.toFixed(3) ?? 'none'}${detail}` };
  }
  if ((signal === 'keyword' && mode === 'semantic') || (signal === 'semantic' && mode === 'keyword')) {
    return { kind: 'off', text: 'off', title: `The ${mode} mode does not use the ${signal} signal` };
  }
  if (failed) return { kind: 'degraded', text: 'degraded', title: `${failed.signal}: ${failed.reason}` };
  return { kind: 'absent', text: 'absent', title: `No ${signal} match` };
}

/** Fixed-width number for a score or contribution; zero stays `0.000`. */
export const fixed = (value: number) => value.toFixed(3);

/** Share of a weighted contribution against the weight that bounds it, clamped to 0..1 for the bar. */
export function share(value: number, weight: number) {
  return weight > 0 && Number.isFinite(value) ? Math.min(1, Math.max(0, value / weight)) : 0;
}

/** The final score against the sum of the weights that bound it, for the Score meter. */
export function scoreShare(score: number, explain?: Explanation) {
  const { weights } = explain ?? {};
  const total = weights ? weights.relevance + weights.importance + weights.activation + weights.pinned : 1;
  return share(score, total);
}

export type Contribution = { label: 'Fused' | 'Importance' | 'Activation' | 'Pinned'; value: number; title: string };

export function contributions(explain: Explanation): Contribution[] {
  const { weights } = explain;
  return [
    { label: 'Fused', value: explain.fused, title: `Normalized RRF; relevance weight ${weights.relevance}` },
    { label: 'Importance', value: explain.importance, title: `Weight ${weights.importance}` },
    { label: 'Activation', value: explain.activation.contribution,
      title: `Activation ${explain.activation.value.toFixed(3)}, ${explain.activation.uses} uses, last ${explain.activation.last_use}; weight ${weights.activation}` },
    { label: 'Pinned', value: explain.pinned, title: `Weight ${weights.pinned}` },
  ];
}

/** What a failed submission looks like to the user. */
export function failure(error: unknown): { code?: string; message: string } {
  if (error instanceof ApiFailure) {
    const reason = (error.details as { reason?: string } | undefined)?.reason;
    return { code: error.code, message: reason ? `${error.message} (${reason})` : error.message };
  }
  return { message: error instanceof Error ? error.message : String(error) };
}

/** The latest submitted result set, kept in memory for the Map overlay. Never holds older submissions. */
export type Latest = { query: string; mode: Mode; ids: string[]; degraded: Degraded[] };

export type RecallState = {
  form: Form; token: number;
  status: 'idle' | 'loading' | 'done' | 'error';
  submitted?: { query: string; mode: Mode };
  response?: RecallResponse; error?: { code?: string; message: string };
  latest?: Latest;
};

export const idleState: RecallState = { form: initialForm, token: 0, status: 'idle' };

export function edit(state: RecallState, form: Form): RecallState {
  return { ...state, form };
}

/** Starting a submission discards the previous results and overlay set before the answer arrives. */
export function submit(state: RecallState): RecallState {
  return {
    form: state.form, token: state.token + 1, status: 'loading',
    submitted: { query: state.form.query, mode: state.form.mode },
  };
}

/** Applies an answer only while its submission is still the latest one. */
export function settle(state: RecallState, token: number, outcome: { response: RecallResponse } | { error: { code?: string; message: string } }): RecallState {
  if (token !== state.token || state.status !== 'loading' || !state.submitted) return state;
  if ('error' in outcome) return { ...state, status: 'error', error: outcome.error };
  return {
    ...state, status: 'done', response: outcome.response,
    latest: { ...state.submitted, ids: outcome.response.results.map((item) => item.id), degraded: outcome.response.degraded ?? [] },
  };
}

let current = idleState;
const listeners = new Set<() => void>();
const set = (next: RecallState) => { current = next; listeners.forEach((notify) => notify()); };

export const recallState = () => current;
/** Latest submitted query and result IDs for the Map; `undefined` while a submission is pending or failed. */
export const latestRecall = () => current.latest;
export const editForm = (form: Form) => set(edit(current, form));
export const resetRecall = () => set(idleState);

export async function submitRecall(run: (params: ReturnType<typeof recallParams>, signal: AbortSignal) => Promise<RecallResponse>) {
  controller?.abort();
  const mine = new AbortController();
  controller = mine;
  set(submit(current));
  const token = current.token;
  try {
    set(settle(current, token, { response: await run(recallParams(current.form), mine.signal) }));
  } catch (error) {
    if (!mine.signal.aborted) set(settle(current, token, { error: failure(error) }));
  }
}
let controller: AbortController | undefined;

export function useRecall() {
  return useSyncExternalStore((notify) => { listeners.add(notify); return () => { listeners.delete(notify); }; }, recallState);
}
