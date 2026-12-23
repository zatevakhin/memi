import { valueText } from './title';
import type { Condition, FieldDef, TypeDef } from './types';

/** What a field of the chosen type is limited to. The control follows from the field's type. */
export type FieldFilter =
  | { any: string[] }
  | { is: string | boolean; /** The name of an entity. */ called?: string }
  | { from?: string; to?: string }
  | { missing: true };

/** The engine's states, in the order somebody would ask for them. */
export const states = ['live', 'expired', 'superseded', 'invalidated', 'inactive', 'forgotten'] as const;
export type State = (typeof states)[number];

/** How many records are in each state but live, as every page lists them: in that order, a state nobody knows last, no zeros. */
export function notCurrent(counts: Record<string, number>): { state: string; count: number; text: string }[] {
  return [...new Set([...states, ...Object.keys(counts)])].filter((state) => state !== 'live' && counts[state] > 0)
    .map((state) => ({ state, count: counts[state], text: `${counts[state]} ${state}` }));
}
export type Check = 'incomplete' | 'evidence' | 'near-duplicates' | 'embedding';
export const checks: Record<Check, string> = {
  incomplete: 'Incomplete', evidence: 'Changed evidence', 'near-duplicates': 'Near-duplicates', embedding: 'Not embedded',
};

/** `kind` stands for the records of a kind that have no type, as the lists of Home and Graph count them. */
export type Filters = {
  check?: Check; type?: string; kind?: string; state?: State; topic?: string;
  entity?: { key: string; name?: string };
  fields: Record<string, FieldFilter>;
};
export const noFilters: Filters = { fields: {} };

/** A day of the reader, as the moment it starts. */
const startOf = (day: string, plus = 0) => {
  const [year, month, date] = day.split('-').map(Number);
  return new Date(year, month - 1, date + plus).toISOString();
};

export function conditionsOf(fields: Filters['fields'], type?: TypeDef): Condition[] {
  return Object.entries(fields).flatMap(([field, filter]): Condition[] => {
    const kind = type?.fields[field]?.type;
    if ('missing' in filter) return [{ field, op: 'exists', value: false }];
    if ('any' in filter) return filter.any.length ? [{ field, op: 'in', value: filter.any }] : [];
    if ('is' in filter) return [{ field, op: 'eq', value: filter.is }];
    const { from, to } = filter;
    if (kind === 'datetime') {
      return [...(from ? [{ field, op: 'gte', value: startOf(from) }] : []), ...(to ? [{ field, op: 'lt', value: startOf(to, 1) }] : [])];
    }
    const value = (text: string) => (kind === 'date' ? text : Number(text));
    return [...(from ? [{ field, op: 'gte', value: value(from) }] : []), ...(to ? [{ field, op: 'lte', value: value(to) }] : [])];
  });
}

/** The same conditions for `query`, `search` and `tally`. */
export function requestOf(filters: Filters, type?: TypeDef) {
  const where = conditionsOf(filters.fields, type);
  return {
    ...(filters.type ? { type: filters.type } : {}),
    ...(filters.type && where.length ? { where } : {}),
    ...(filters.kind ? { kind: filters.kind } : {}),
    ...(filters.topic ? { topics: [filters.topic] } : {}),
    ...(filters.entity ? { entities: [filters.entity.key] } : {}),
  };
}

export function filterText(filter: FieldFilter, def?: FieldDef): string {
  if ('missing' in filter) return 'not set';
  if ('any' in filter) return filter.any.join(' or ');
  if ('is' in filter) return filter.called ?? valueText(filter.is, def);
  const { from, to } = filter;
  return from && to ? (from === to ? from : `${from} to ${to}`) : from ? `from ${from}` : `up to ${to}`;
}

export type Active = { key: string; label: string; value: string; without: Filters };

/** Every filter in effect, each with what is left without it. The type takes its fields along. */
export function activeOf(filters: Filters, type?: TypeDef): Active[] {
  const { fields, ...rest } = filters;
  const active: Active[] = [];
  const add = (key: keyof typeof rest, label: string, value?: string, without: Filters = { ...filters, [key]: undefined }) => {
    if (value) active.push({ key, label, value, without });
  };
  add('check', 'Check', filters.check && checks[filters.check]);
  add('type', 'Type', filters.type, { ...filters, type: undefined, fields: {} });
  add('kind', 'Kind', filters.kind);
  for (const [name, filter] of Object.entries(fields)) {
    const left = Object.fromEntries(Object.entries(fields).filter(([other]) => other !== name));
    active.push({ key: `field ${name}`, label: name, value: filterText(filter, type?.fields[name]), without: { ...filters, fields: left } });
  }
  add('entity', 'About', filters.entity && (filters.entity.name || valueText(filters.entity.key, { type: 'entity' })));
  add('topic', 'Topic', filters.topic);
  add('state', 'State', filters.state === 'live' ? undefined : filters.state);
  return active;
}

/** Sets one field, or takes its filter away when nothing is chosen. */
export function withField(filters: Filters, name: string, filter?: FieldFilter): Filters {
  const empty = !filter || ('any' in filter && !filter.any.length) || (!('any' in filter) && !('is' in filter) && !('missing' in filter) && !filter.from && !filter.to);
  const fields = { ...filters.fields };
  if (empty) delete fields[name]; else fields[name] = filter;
  return { ...filters, fields };
}

/** The fields worth a control or a column: those with a value somewhere, and the required ones. */
export function fieldsInUse(type: TypeDef | undefined, used: Record<string, number> | undefined): string[] {
  if (!type) return [];
  return Object.keys(type.fields).filter((name) => type.fields[name].required || (used?.[name] ?? 0) > 0);
}
