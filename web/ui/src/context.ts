import { useSyncExternalStore } from 'react';
import { failure, type Degraded, type Warning } from './recall';
import type { Kind } from './memories';
import { noSelection, selectionPatterns, type Selection } from './scopes';

/** The default character budget of the context operation (`ContextRequest::budget`). */
export const DEFAULT_BUDGET = 4000;

export type ContextForm = { query: string; scopes: Selection; budget: string };
export const initialContextForm: ContextForm = { query: '', scopes: noSelection, budget: String(DEFAULT_BUDGET) };

export type ContextItem = { section: string; id: string; scope: string; kind: Kind; summary: string };
export type ContextWarning = Warning;
export type ContextResponse = {
  items: ContextItem[]; text: string; used_chars: number; truncated: boolean;
  degraded?: Degraded[]; searched_scopes: string[]; warnings: ContextWarning[];
};

/** A budget is a whole number of characters; an empty field means the server default. */
export function parseBudget(text: string): { value: number | undefined } | { error: string } {
  const trimmed = text.trim();
  if (!trimmed) return { value: undefined };
  if (!/^\d+$/.test(trimmed) || Number(trimmed) > 4_294_967_295) return { error: 'The budget is a whole number of characters.' };
  return { value: Number(trimmed) };
}

/**
 * The `context` request: the picker's patterns (omitted when nothing is selected, so the server default applies),
 * the query only when it has text and the budget only when set.
 */
export function contextParams(form: ContextForm) {
  const scopes = selectionPatterns(form.scopes);
  const budget = parseBudget(form.budget);
  return {
    scopes: scopes.length ? scopes : undefined,
    query: form.query.trim() ? form.query : undefined,
    budget: 'value' in budget ? budget.value : undefined,
  };
}

/** The budget the request was sent with, for `used of available` text. */
export const effectiveBudget = (form: ContextForm) => {
  const budget = parseBudget(form.budget);
  return 'value' in budget && budget.value !== undefined ? budget.value : DEFAULT_BUDGET;
};

/**
 * What a response means: items in the briefing, matches that did not fit any line of the budget, or no
 * candidates at all. A request failure is a different state, never one of these.
 */
export type Outcome = 'briefing' | 'no_fit' | 'no_match';
export function outcome(response: ContextResponse): Outcome {
  if (response.items.length) return 'briefing';
  return response.truncated ? 'no_fit' : 'no_match';
}

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;

/**
 * Memory IDs a warning cites: its structured relation ends, then, for an insight warning (`insight <id>: <status>`,
 * which has no structured field), the UUIDs in its message; in order and unique.
 */
export function citedIds(warning: ContextWarning): string[] {
  const named = warning.code.startsWith('insight_') ? warning.message.match(UUID) ?? [] : [];
  return [...new Set([warning.from, warning.to, ...named].filter((id): id is string => !!id && /^[0-9a-f-]{36}$/.test(id)))];
}

export type ContextState = {
  form: ContextForm; token: number;
  status: 'idle' | 'loading' | 'done' | 'error';
  /** The form as submitted: what the displayed result answers, whatever was typed since. */
  submitted?: ContextForm;
  response?: ContextResponse; error?: { code?: string; message: string };
  /** Set while the budget field cannot be sent. */
  invalid?: string;
};

export const idleContext: ContextState = { form: initialContextForm, token: 0, status: 'idle' };

export const editContext = (state: ContextState, form: ContextForm): ContextState => ({ ...state, form, invalid: undefined });

/** Starting a submission discards the previous result before the answer arrives. A bad budget starts nothing. */
export function submitContext(state: ContextState): ContextState {
  const budget = parseBudget(state.form.budget);
  if ('error' in budget) return { ...state, invalid: budget.error };
  return { form: state.form, token: state.token + 1, status: 'loading', submitted: state.form };
}

/** Applies an answer only while its submission is still the latest one. */
export function settleContext(state: ContextState, token: number, result: { response: ContextResponse } | { error: { code?: string; message: string } }): ContextState {
  if (token !== state.token || state.status !== 'loading' || !state.submitted) return state;
  if ('error' in result) return { ...state, status: 'error', error: result.error };
  return { ...state, status: 'done', response: result.response };
}

let current = idleContext;
let controller: AbortController | undefined;
const listeners = new Set<() => void>();
const set = (next: ContextState) => { current = next; listeners.forEach((notify) => notify()); };

export const contextState = () => current;
export const editContextForm = (form: ContextForm) => set(editContext(current, form));
export const resetContext = () => { controller?.abort(); set(idleContext); };

/** Carries the query and scope selection over from or to another view; the budget stays. */
export const shareInputs = (inputs: { query: string; scopes: Selection }) => set(editContext(current, { ...current.form, ...inputs }));

export async function submitContextRequest(run: (params: ReturnType<typeof contextParams>, signal: AbortSignal) => Promise<ContextResponse>) {
  const next = submitContext(current);
  if (next.status !== 'loading') { set(next); return; }
  controller?.abort();
  const mine = new AbortController();
  controller = mine;
  set(next);
  const token = current.token;
  try {
    set(settleContext(current, token, { response: await run(contextParams(current.form), mine.signal) }));
  } catch (error) {
    if (!mine.signal.aborted) set(settleContext(current, token, { error: failure(error) }));
  }
}

export function useBriefing() {
  return useSyncExternalStore((notify) => { listeners.add(notify); return () => { listeners.delete(notify); }; }, contextState);
}
