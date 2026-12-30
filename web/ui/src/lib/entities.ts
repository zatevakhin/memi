import { ask, askMore } from './api';
import type { ScopeRequest } from './scopes';
import type { Entities, Entity, Memory, TypeDef } from './types';

/** The most used entities of these types whose key, name or alias contains the text, and how many there are. */
export const findEntities = (type: string[], match: string, selection?: ScopeRequest, limit = 30) =>
  ask<Entities>('entities', { type, match: match || undefined, ...selection, limit });

/** The first `shown` entities of a type in the order of the overview's members, each once. */
export async function mostConnected(type: string, scopes: string[], shown: number, exclude_scopes?: string[]): Promise<{ entities: Entity[]; total: number }> {
  const entities = new Map<string, Entity>();
  let cursor: string | null = null;
  for (;;) {
    const page: Entities = await askMore<Entities>('entities', { type: [type], scopes, exclude_scopes, limit: 100, ...(cursor ? { cursor } : {}) }, { order: 'connections' });
    for (const entity of page.entities) if (!entities.has(entity.id)) entities.set(entity.id, entity);
    cursor = page.next_cursor;
    if (!cursor || entities.size >= shown) return { entities: [...entities.values()].slice(0, shown), total: page.total };
  }
}

/** Names of the entities the fields of some records hold. */
export const namesIn = (records: Memory[], types: Map<string, TypeDef>) => namesOf(records.flatMap((record) => Object.entries(record.fields)
  .filter(([name, value]) => typeof value === 'string' && types.get(record.type ?? '')?.fields[name]?.type === 'entity').map(([, value]) => value as string)));

/** Names of entities by key, in as many requests as it takes. */
export async function namesOf(keys: Iterable<string>): Promise<[string, string | null][]> {
  const all = [...new Set(keys)];
  const chunks = Array.from({ length: Math.ceil(all.length / 100) }, (_, n) => all.slice(n * 100, n * 100 + 100));
  const found = await Promise.all(chunks.map((keys) => ask<Entities>('entities', { keys, limit: 100 })));
  return found.flatMap(({ entities }) => entities.map((entity): [string, string | null] => [entity.key, entity.name]));
}
