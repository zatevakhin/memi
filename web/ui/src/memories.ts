import type { ApiError } from './api';

export const kinds = ['note', 'fact', 'preference', 'procedure', 'event', 'insight'] as const;
export const states = ['live', 'superseded', 'invalidated', 'inactive', 'forgotten', 'expired'] as const;
export type Kind = typeof kinds[number];
export type State = typeof states[number];
export type Order = 'newest' | 'oldest' | 'last_used';

export type Criteria = {
  scope: string; kind: Kind | ''; state: State; pinned: '' | 'yes' | 'no';
  stale: string; nearDuplicates: boolean; text: string; order: Order;
};

export const initialCriteria = (scope: string): Criteria => ({
  scope, kind: '', state: 'live', pinned: '', stale: '', nearDuplicates: false, text: '', order: 'newest',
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

export function listParams({ criteria: c, cursors }: Paging) {
  return {
    scope: c.scope,
    filters: { kind: c.kind || undefined, pinned: c.pinned ? c.pinned === 'yes' : undefined },
    state: c.state, order: c.order, stale: c.stale.trim() || undefined,
    has_near_duplicates: c.nearDuplicates || undefined,
    text_contains: c.text || undefined,
    cursor: cursors.at(-1),
  };
}

export type Memory = {
  id: string; scope: string; kind: Kind; summary: string; text?: string; source: string;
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
};

export type MemoryList = { memories: Memory[]; next_cursor?: string };
export type Link = { from: string; to: string; relation: string; created_at: string };
export type MemoryDetails = Memory & {
  links: { incoming: Link[]; outgoing: Link[] };
  near_duplicates?: { id: string; similarity: number }[];
  derived_from?: { id: string; state: string }[] | null;
};
export type MemoryGet = { memories: MemoryDetails[]; missing: string[] };
export type History = { id: string; versions: { version: number; replaced_at: string; snapshot: Memory }[] };
