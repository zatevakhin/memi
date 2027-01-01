import { to, type DefinitionSort } from '../address';
import { settingsOf } from './settings';
import type { CatalogResult, EntityTypeDef, FieldDef, KindDef, Overview, RelationDef, TypeDef, ViewDef } from '../types';

export type Definition =
  | { sort: 'kind'; name: string; def: KindDef } | { sort: 'type'; name: string; def: TypeDef } | { sort: 'entity'; name: string; def: EntityTypeDef }
  | { sort: 'relation'; name: string; def: RelationDef } | { sort: 'view' | 'operation'; name: string; def: ViewDef };

export const sorts: Record<DefinitionSort, string> = { kind: 'Kinds', type: 'Types', entity: 'Entity types', relation: 'Relations', view: 'Views', operation: 'Operations' };

/** What a package defines, in the order a reader of the package needs it. Views of a scope belong to none. */
export function definitionsOf(catalog: CatalogResult, pkg: string): Definition[] {
  const own = <T extends { package: string | null }>(all: T[] | undefined) => (all ?? []).filter((one) => one.package === pkg);
  return [
    ...own(catalog.kinds).map((def): Definition => ({ sort: 'kind', name: def.name, def })),
    ...own(catalog.types).map((def): Definition => ({ sort: 'type', name: def.name, def })),
    ...own(catalog.entities).map((def): Definition => ({ sort: 'entity', name: def.name, def })),
    ...own(catalog.relations).map((def): Definition => ({ sort: 'relation', name: def.name, def })),
    ...own(catalog.views).map((def): Definition => ({ sort: 'view', name: def.name, def })),
    ...own(catalog.operations).map((def): Definition => ({ sort: 'operation', name: def.name, def })),
  ];
}

const fieldText = (fields: Record<string, FieldDef>) => Object.entries(fields).flatMap(([name, field]) => [name, field.type, field.description, ...(field.values ?? []), ...(field.accepts ?? [])]);

/** Everything of a definition the filter looks at: names, descriptions, accepted values and settings. */
export function textOf({ name, def, sort }: Definition): string {
  const more = sort === 'type' ? [...fieldText(def.fields), ...settingsOf(def).flatMap(({ key, value }) => [key, value])] : sort === 'view' || sort === 'operation' ? fieldText(def.parameters) : sort === 'relation' ? [def.inverse, ...(def.roles ?? [])] : sort === 'entity' ? def.examples ?? [] : [];
  return [name, def.description, ...more].filter(Boolean).join('\n').toLowerCase();
}

export const matches = (definition: Definition, words: string[]) => { const text = textOf(definition); return words.every((word) => text.includes(word)); };

/** Whether the words are found only in what an entry shows when it is opened. */
export const inDetails = (definition: Definition, words: string[]) => {
  const line = `${definition.name}\n${definition.def.description}`.toLowerCase();
  return words.length > 0 && matches(definition, words) && !words.every((word) => line.includes(word));
};

/** Whether there is more to a definition than its line. */
export const hasDetails = ({ sort, def }: Definition, use?: Use) => sort === 'type' || sort === 'view' || sort === 'operation' || Boolean(use?.types?.length)
  || (sort === 'entity' && Boolean(def.case || def.pattern || def.examples?.length)) || (sort === 'relation' && Boolean(def.inverse || def.roles?.length));

/** The engine's words for the ends of a relation; everything else there is the name of an entity type. */
const engine: Record<string, string> = { memory: 'a record', entity: 'any entity' };
const order = (name: string) => (name === 'memory' ? '0' : name === 'entity' ? '1' : `2${name}`);
const inOrder = (names: string[] = []) => [...names].sort((a, b) => (order(a) < order(b) ? -1 : 1));
const said = (names: string[]) => {
  const all = names.map((name) => engine[name] ?? name);
  return all.length > 1 ? `${all.slice(0, -1).join(', ')} or ${all.at(-1)}` : all[0] ?? 'anything';
};

type Relation = Definition & { sort: 'relation' };
/** Relations by what they connect, those of records first. */
export function byEnds(relations: Relation[]): { from: string; to: string; relations: Relation[] }[] {
  const groups = new Map<string, { from: string; to: string; relations: Relation[] }>();
  for (const relation of relations) {
    const [from, to] = [inOrder(relation.def.from), inOrder(relation.def.to)];
    const key = [from, to].map((names) => names.map(order).join(' ')).join('\n');
    const group = groups.get(key) ?? { from: said(from), to: said(to), relations: [] };
    group.relations.push(relation);
    groups.set(key, group);
  }
  return [...groups].sort(([a], [b]) => (a < b ? -1 : 1)).map(([, group]) => group);
}

/** What the store has of a kind, type or entity type, and where that is listed. */
export type Use = { /** As many as the list has; unknown when the overview left it out. */ count?: number; href: string; /** Records of a kind that have a type; the tables of these types list them. */ typed?: number; types?: { name: string; count: number; href: string }[] };
export function useOf({ sort, name }: Definition, overview: Overview): Use | undefined {
  // The overview cuts its lists: what is missing in a cut one may still be there.
  const count = <T>(list: { items: T[]; total: number }, is: (one: T) => boolean, of: (one: T) => number) => {
    const found = list.items.find(is);
    return found ? of(found) : list.total > list.items.length ? undefined : 0;
  };
  const { record_types: groups, kinds, entity_types: entities } = overview;
  if (sort === 'type') return { count: count(groups, (one) => one.type === name, (one) => one.records), href: to.table(name) };
  if (sort === 'entity') return { count: count(entities, (one) => one.type === name, (one) => one.entities), href: to.group('entity-type', name) };
  if (sort !== 'kind') return undefined;
  const [all, untyped] = [count(kinds, (one) => one.kind === name, (one) => one.records), count(groups, (one) => !one.type && one.kind === name, (one) => one.records)];
  const types = groups.items.flatMap((one) => (one.type && one.kind === name ? [{ name: one.type, count: one.records, href: to.table(one.type) }] : []));
  return { count: untyped, href: to.list('kind', name), typed: all !== undefined && untyped !== undefined && all > untyped ? all - untyped : undefined, types };
}
