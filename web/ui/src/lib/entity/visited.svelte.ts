import { ask } from '../api';
import { linesOf } from '../changes';
import { namesIn } from '../entities';
import type { Check } from '../filters';
import { byId, firstOf } from '../pages';
import { Read } from '../read.svelte';
import { names } from '../store.svelte';
import { identifies } from '../title';
import type { Change, Entities, EntityRelations, Memory, QueryResult, Tally } from '../types';

export type About = { key: string; id: string; type: string; name: string | null; aliases: string[]; description?: string | null; live: number };
/** Records listed under each check. */
export const FEW = 3;
type Group = Tally['groups'][number];

/** The current records of one type that are about an entity, newest change first. */
export class Listed {
  shown = $state(5);
  constructor(private key: string, private group: Group, shown: number) { this.shown = shown; }
  read = new Read(async () => {
    const { key, group, shown: asked } = this;
    const { items } = await firstOf('records', { entities: [key], scopes: ['*'], ...(group.type ? { type: group.type } : { kind: group.kind, validation: 'untyped' }) }, asked);
    return { asked, items, called: await namesIn(items, names.types) };
  });
}

/** What the page of an entity has read, and how far its lists are open. `at` is the key in the address; it may be an alias. */
class Visited {
  shown = $state(10);
  limit = $state(20);
  #listed = new Map<string, Listed>();
  constructor(private at: string) {}

  // Everything that decides how the page is laid out comes in one answer; the long lists page by themselves.
  read = new Read(async () => {
    const { nodes } = await ask<{ nodes: { key?: string; id: string; name?: string | null; aliases?: string[]; description?: string | null }[] }>('graph', { node: this.at, scopes: ['*'], limit: 1 });
    const node = nodes[0];
    const key = node.key ?? this.at;
    const about = (check: object) => ask<QueryResult>('records', { entities: [key], scopes: ['*'], limit: FEW + 1, ...check }).then(({ items }) => items);
    const type = key.slice(0, key.indexOf(':'));
    // The records that are what is known about it: those of a type it identifies.
    const own = [...names.types.values()].filter((one) => identifies(one, type));
    const [{ entities }, tally, incomplete, evidence, near, known] = await Promise.all([
      ask<Entities>('entities', { keys: [key], limit: 1 }), ask<Tally>('tally', { entities: [key] }),
      about({ validation: 'incomplete' }), about({ needs_review: true }), about({ has_near_duplicates: true }),
      Promise.all(own.map((one) => ask<QueryResult>('query', { type: one.name, scopes: ['*'], limit: 5, where: [{ field: one.identity![0], op: 'eq', value: key }] }).then(({ items }) => items, () => []))),
    ]);
    const entity: About = { key, id: node.id, type, name: node.name ?? null, aliases: node.aliases ?? [], description: node.description, live: entities[0]?.live ?? tally.records };
    const others = await byId(evidence.flatMap((record) => (record.derived_from ?? []).map((source) => source.id)));
    const found: { check: Check; records: Memory[] }[] = [{ check: 'evidence' as const, records: evidence }, { check: 'incomplete' as const, records: incomplete }, { check: 'near-duplicates' as const, records: near }].filter(({ records }) => records.length);
    return { entity, groups: tally.groups, found, others, known: known.flat(), called: await namesIn(known.flat(), names.types) };
  }, { settle: 8000 });

  // Pages of events are read until enough lines are there: several events can be one line.
  changes = new Read(async () => {
    const asked = this.shown;
    const events: Change[] = [];
    let more = true;
    while (more && linesOf([...events].reverse()).length < asked) {
      const answer = await ask<{ events: Change[]; more: boolean }>('changes', { entity: this.at, limit: 100, ...(events.length ? { before: events.at(-1)!.seq } : {}) });
      events.push(...answer.events);
      more = answer.more && answer.events.length > 0;
    }
    const lines = linesOf(events.reverse());
    return { asked, lines: lines.slice(0, asked), more: more || lines.length > asked };
  });

  relations = new Read(async () => {
    const asked = this.limit;
    const first = await ask<EntityRelations>('relations', { entity: this.at, limit: Math.min(100, asked) });
    while (first.relations.length < Math.min(asked, first.total)) {
      const next = await ask<EntityRelations>('relations', { entity: this.at, limit: 100, offset: first.relations.length });
      if (!next.relations.length) break;
      first.relations.push(...next.relations);
    }
    const known = await byId(first.relations.flatMap((one) => (one.supported_by ?? []).slice(0, 3)));
    return { ...first, asked, known };
  });

  /** `shown` is only where the list starts. */
  listed(group: Group, key: string, shown: number) {
    const id = `${group.type} ${group.kind}`;
    const listed = this.#listed.get(id) ?? new Listed(key, group, shown);
    this.#listed.set(id, listed);
    return listed;
  }
}

/** The entities of this tab, so that Back finds each page as it was left. */
const all = new Map<string, Visited>();
export function visited(at: string) {
  const known = all.get(at) ?? new Visited(at);
  all.set(at, known);
  return known;
}
/** A link to an entity opens it afresh. */
export const forget = (at: string) => { all.delete(at); };
