import type { ApiError } from './api';

export const kinds: readonly string[] = ['note', 'fact', 'preference', 'procedure', 'event', 'insight'];
export const states = ['live', 'superseded', 'invalidated', 'inactive', 'forgotten', 'expired'] as const;
/** Kinds are open: packages add them, so the six built-in names are only the fallback. */
export type Kind = string;
export type Validation = '' | 'untyped' | 'complete' | 'incomplete';
export const validations = ['untyped', 'complete', 'incomplete'] as const;
export type State = typeof states[number];
export type Order = 'newest' | 'oldest' | 'last_used';

export type Criteria = {
  scope: string; kind: Kind; type: string; validation: Validation; state: State; pinned: '' | 'yes' | 'no';
  stale: string; nearDuplicates: boolean; needsReview: boolean; text: string; order: Order;
};

export const initialCriteria = (scope: string): Criteria => ({
  scope, kind: '', type: '', validation: '', state: 'live', pinned: '', stale: '', nearDuplicates: false, needsReview: false, text: '', order: 'newest',
});

export type Paging = { criteria: Criteria; cursors: (string | undefined)[] };
export type Action = { type: 'apply'; criteria: Criteria } | { type: 'next'; cursor: string } | { type: 'previous' };

export const startPaging = (criteria: Criteria): Paging => ({ criteria, cursors: [undefined] });

export function paging(state: Paging, action: Action): Paging {
  switch (action.type) {
    case 'apply': return startPaging(action.criteria);
    case 'next': return { ...state, cursors: [...state.cursors, action.cursor] };
    case 'previous': return state.cursors.length > 1 ? { ...state, cursors: state.cursors.slice(0, -1) } : state;
  }
}

/** The `query` request. Kind and pinned are top-level arguments (the catalog flattens its filters). */
export function listParams({ criteria: c, cursors }: Paging) {
  return {
    scopes: [c.scope],
    kind: c.kind || undefined, type: c.type || undefined, validation: c.validation || undefined, pinned: c.pinned ? c.pinned === 'yes' : undefined,
    state: c.state, order: c.order, stale: c.stale.trim() || undefined,
    has_near_duplicates: c.nearDuplicates || undefined,
    needs_review: c.needsReview || undefined,
    text_contains: c.text || undefined,
    cursor: cursors.at(-1),
  };
}

/** The closed Filters summary: the active non-default filters, e.g. `Filters: kind fact, near duplicates`. */
export function filterSummary(c: Criteria) {
  const active = [
    c.kind && `kind ${c.kind}`,
    c.type && `type ${c.type}`,
    c.validation && `validation ${c.validation}`,
    c.state !== 'live' && `state ${c.state}`,
    c.pinned && (c.pinned === 'yes' ? 'pinned' : 'not pinned'),
    c.stale.trim() && `stale ${c.stale.trim()}`,
    c.nearDuplicates && 'near duplicates',
    c.needsReview && 'needs review',
  ].filter(Boolean);
  return active.length ? `Filters: ${active.join(', ')}` : 'Filters';
}

/**
 * Memories opened with criteria from a link, e.g. Overview's `#memories?scope=*&near_duplicates=1`. Only the
 * scope, kind, type, validation and the near-duplicate and review filters are taken; anything else in the
 * query is ignored.
 */
export function presetCriteria(query: string | undefined, fallback: Criteria): Criteria | undefined {
  if (!query) return undefined;
  const params = new URLSearchParams(query);
  const scope = params.get('scope');
  const near = params.get('near_duplicates');
  const review = params.get('needs_review');
  const kind = params.get('kind');
  const type = params.get('type');
  const validation = params.get('validation');
  if (!scope && near === null && review === null && !kind && !type && !validation) return undefined;
  return {
    ...fallback, scope: scope || fallback.scope, nearDuplicates: near === '1', needsReview: review === '1',
    kind: kind ?? '', type: type ?? '', validation: (validations as readonly string[]).includes(validation ?? '') ? validation as Validation : '',
  };
}

/** A link to Memories for one type, in one scope or in all of them. */
export const typeHref = (type: string, scope = '*') => `#memories?${new URLSearchParams({ scope, type })}`;
export const incompleteHref = '#memories?scope=*&validation=incomplete';

export type Reference = { locator: string; description?: string };
export type ChangeReason = 'changed' | 'correction' | 'refinement';
export type Origin = 'user' | 'observed' | 'inferred' | 'imported';
export type SupportStatus = 'supported' | 'needs_review' | 'unsupported';
export type SupportReason = 'unavailable' | 'unknown_baseline' | 'evidence_edited' | 'affected_insight' | 'cycle';
/** One source of an insight: its state and, when it cannot back the insight as captured, why. */
export type InsightSource = { id: string; state: string; captured_version?: number; reason?: SupportReason };

export type Memory = {
  id: string; scope: string; kind: Kind; summary: string; text?: string; source: string;
  recorded_by?: string; origin?: Origin; observed_at?: string; change_reason?: ChangeReason; references?: Reference[];
  entities: string[]; topics: string[]; connections: string[]; importance: number; pinned: boolean;
  state: State; status_reason: string | null; version: number; metadata: unknown;
  managed: { source: string; layer: string | null; key: string | null } | null;
  embedding: { state: string; chunks?: number; truncated?: boolean; attempts?: number; error?: ApiError };
  usage: {
    access_count: number; last_accessed_at: string | null; use_count: number; last_used_at: string | null;
    recall_count: number; last_recalled_at: string | null;
  };
  created_at: string; updated_at: string; consolidated_at: string | null;
  expires_at: string | null; invalidated_at: string | null; forgotten_at: string | null;
  /** The memory type; null for an ordinary record. */
  type?: string | null;
  /** The valid typed values by field name. A rejected input is not here but in `validation.issues`. */
  fields?: Record<string, unknown>;
  validation?: { status: 'untyped' | 'complete' | 'incomplete'; issues?: ValidationIssue[] };
  /** The fields and the authored text rendered together; derived, not authored. */
  rendered_text?: string | null;
  definition_revision?: number;
  authority?: 'local' | 'external';
  authority_locator?: string;
};
export type ValidationIssue = { field: string; code: 'missing_required' | 'invalid_value' | 'unresolved_entity' | string; reason: string; rejected?: unknown };

/** A listed record: insights carry their computed support, and every record its neighbour counts. */
export type ListedMemory = Memory & { support?: SupportStatus; derived_from?: InsightSource[]; neighbours?: { total: number; counts: { out: Record<string, number>; in: Record<string, number> } } };
export type MemoryList = { items: ListedMemory[]; next_cursor?: string };
export type Link = { from: string; to: string; relation: string; created_at: string };
/** A relation between a memory and a thing (`get`'s `relations`, src/ops/relation.rs). */
export type ThingRelation = {
  from: string; to: string; relation: string; role?: string; since?: string; until?: string; evidence?: string;
  created_at: string; entity: { id: string; key: string; name?: string | null };
};
export type MemoryDetails = Memory & {
  links: { incoming: Link[]; outgoing: Link[] };
  /** Omitted when the memory has no relation to a thing. */
  relations?: { incoming: ThingRelation[]; outgoing: ThingRelation[] };
  near_duplicates?: { id: string; similarity: number }[];
  /** Insights only: the computed support and every source with the reason it cannot back the insight. */
  support?: SupportStatus;
  derived_from?: InsightSource[] | null;
  /** Relations projected from typed records; each lists the records that support it. */
  derived_relations?: DerivedRelation[];
};
export type DerivedRelation = { relation: string; from: string; to: string; scope: string; supported_by: string[] };
export type MemoryGet = { memories: MemoryDetails[]; missing: string[] };
export type History = { id: string; versions: { version: number; replaced_at: string; snapshot: Memory }[] };
