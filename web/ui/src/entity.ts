import type { ListedMemory, MemoryDetails } from './memories';

/** Rows per page of the entity reading view. */
export const ENTITY_PAGE_SIZE = 20;

/** The `query` request for one page of live memories that mention the canonical entity, newest first. */
export const entityListParams = (key: string, cursor?: string) => ({
  scopes: ['*'], entities: [key], state: 'live', order: 'newest', limit: ENTITY_PAGE_SIZE, cursor,
});

/** An event is a historical occurrence, not necessarily a current fact; everything else is a current record. */
export type Occurrence = 'event' | 'current';
export const occurrence = (kind: string): Occurrence => (kind === 'event' ? 'event' : 'current');

/**
 * How a record is tied to the entity: a direct mention, and each explicit relation it has with the thing
 * (`about`, `depends_on`, ...), outgoing as `relation` and incoming as `relation (incoming)`.
 */
export function ties(memory: Pick<MemoryDetails, 'entities' | 'relations'>, key: string): string[] {
  const same = (other: string) => other.toLowerCase() === key.toLowerCase();
  const found: string[] = [];
  if (memory.entities.some(same)) found.push('mentions');
  for (const relation of memory.relations?.outgoing ?? []) if (same(relation.entity.key)) found.push(relation.relation);
  for (const relation of memory.relations?.incoming ?? []) if (same(relation.entity.key)) found.push(`${relation.relation} (incoming)`);
  return [...new Set(found)];
}

export type PageScope = { scope: string; description: string | null; count: number };

/** The scopes of one page with how many rows each holds and its description when it has one. */
export function pageScopes(memories: Pick<ListedMemory, 'scope'>[], scopes: { scope: string; description?: string | null }[]): PageScope[] {
  const counts = new Map<string, number>();
  for (const memory of memories) counts.set(memory.scope, (counts.get(memory.scope) ?? 0) + 1);
  return [...counts].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([scope, count]) => ({ scope, count, description: scopes.find((row) => row.scope === scope)?.description ?? null }));
}

export type EntityPaging = { key: string; cursors: (string | undefined)[] };
export const startEntityPaging = (key: string): EntityPaging => ({ key, cursors: [undefined] });
export const nextPage = (state: EntityPaging, cursor: string): EntityPaging => ({ ...state, cursors: [...state.cursors, cursor] });
export const previousPage = (state: EntityPaging): EntityPaging => state.cursors.length > 1 ? { ...state, cursors: state.cursors.slice(0, -1) } : state;
