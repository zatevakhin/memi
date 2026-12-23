import { ask } from './api';
import type { Memory, MemoryDetails, QueryResult } from './types';

export type Page = { items: Memory[]; more: boolean };

/** The first `shown` rows of a list, in as few requests as the server allows. */
export async function firstOf(operation: 'records' | 'query', request: object, shown: number): Promise<Page> {
  const items: Memory[] = [];
  let cursor: string | undefined;
  do {
    const page = await ask<QueryResult>(operation, { ...request, limit: Math.min(100, shown - items.length), ...(cursor ? { cursor } : {}) });
    items.push(...page.items);
    cursor = page.next_cursor;
  } while (cursor && items.length < shown);
  return { items, more: Boolean(cursor) };
}

/** Records by ID, as many as asked for; those that cannot be read are left out. */
export async function byId(ids: Iterable<string>): Promise<MemoryDetails[]> {
  const all = [...new Set(ids)];
  const chunks = Array.from({ length: Math.ceil(all.length / 100) }, (_, n) => all.slice(n * 100, n * 100 + 100));
  // `get` says which of several are missing, but fails when it is asked for a single one that is.
  const read = (ids: string[]) => ask<{ memories: MemoryDetails[] }>('get', { ids }).then(({ memories }) => memories, (error) => { if (ids.length === 1 && error.code === 'not_found') return []; throw error; });
  return (await Promise.all(chunks.map(read))).flat();
}
