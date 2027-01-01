import { ApiError, ask } from './api';
import type { ScopeRequest } from './scopes';
import type { GetResult, GraphResult, Memory, MemoryDetails, QueryResult } from './types';

export type Page = { items: Memory[]; more: boolean; warnings?: QueryResult['warnings'] };

/** The first `shown` rows of a list, in as few requests as the server allows. */
export async function firstOf(operation: 'records' | 'query', request: object, shown: number): Promise<Page> {
  const items: Memory[] = [];
  let cursor: string | undefined;
  let warnings: QueryResult['warnings'];
  do {
    const page = await ask<QueryResult>(operation, { ...request, limit: Math.min(100, shown - items.length), ...(cursor ? { cursor } : {}) });
    if (!cursor) warnings = page.warnings;
    items.push(...page.items);
    cursor = page.next_cursor;
  } while (cursor && items.length < shown);
  return { items, more: Boolean(cursor), warnings };
}

/** Records by ID, as many as asked for; those that cannot be read are left out. */
export async function byId(ids: Iterable<string>, selection: { scopes: string[]; exclude_scopes?: string[] } = { scopes: ['*'] }): Promise<MemoryDetails[]> {
  const all = [...new Set(ids)];
  const chunks = Array.from({ length: Math.ceil(all.length / 100) }, (_, n) => all.slice(n * 100, n * 100 + 100));
  // `get` says which of several are missing, but fails when it is asked for a single one that is.
  const read = (ids: string[]) => ask<{ memories: MemoryDetails[] }>('get', { ids, ...selection }).then(({ memories }) => memories, (error) => { if (ids.length === 1 && error.code === 'not_found') return []; throw error; });
  return (await Promise.all(chunks.map(read))).flat();
}

/**
 * The record somebody opened, which may be a forgotten one. A selection limits what it is connected with and what
 * is told of that. Nothing when the selection leaves out the scope of the record itself.
 */
export async function openedRecord(id: string, selection?: ScopeRequest): Promise<MemoryDetails | undefined> {
  const { memories } = await ask<GetResult>('get', { ids: [id], include_forgotten: true, ...selection });
  if (memories.length || !selection) return memories[0];
  // Get opens only what the selection covers by itself. As the root of a graph a known ID opens too, within the same limits.
  try {
    return (await ask<GraphResult>('graph', { node: id, include_forgotten: true, ...selection })).memories.find((one) => one.id === id);
  } catch (error) {
    // Get has found the record, so it is the selection that denies it and not the server.
    if (error instanceof ApiError && error.code === 'permission_denied') return undefined;
    throw error;
  }
}

/** Only follow IDs already admitted by the selected walk or records page. */
export async function selectedDetails(ids: Iterable<string>, selection: ScopeRequest): Promise<MemoryDetails[]> {
  const unique = [...new Set(ids)];
  const records = await byId(unique, selection);
  const exact = new Set(selection.scopes.filter((scope) => !scope.endsWith('*') && !selection.exclude_scopes?.includes(scope)));
  if (!exact.size || !unique.length) return records;
  const admitted = new Map(records.map(({ id, scope }) => [id, scope]));
  const found = new Map<string, MemoryDetails>();
  // Get cannot opt into higher scopes. The graph supplies links under the original selection.
  // A graph root is a direct ID: keep it only if Get admitted it or its scope is explicit.
  for (let offset = 0; offset < unique.length; offset += 8) {
    await Promise.all(unique.slice(offset, offset + 8).map(async (node) => {
      try {
        const { memories } = await ask<GraphResult>('graph', { node, ...selection });
        const record = memories.find((one) => one.id === node && (exact.has(one.scope) || admitted.get(node) === one.scope));
        if (record) found.set(node, record);
      } catch (error) {
        if (!(error instanceof ApiError && error.code === 'not_found')) throw error;
      }
    }));
  }
  return unique.flatMap((id) => found.get(id) ?? []);
}
