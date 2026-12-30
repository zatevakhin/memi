import { ApiError, ask } from '../api';
import { notCurrent } from '../filters';
import { byId, firstOf } from '../pages';
import type { ScopeRequest } from '../scopes';
import { identifies, keyName, named } from '../title';
import type { Entities, GraphEdge, GraphNode, GraphResult, Memory, MemoryDetails, Named, TypeDef } from '../types';
import type { Bunch } from './fan';

export type Neighbour = {
  id: string; sort: 'record' | 'entity';
  /** The type or kind that marks it; none when its target is gone. */
  mark?: string;
  record?: Named; label?: string; scope?: string; state?: string; similarity?: number;
  /** How many connections it has itself. */
  weight: number;
  /** Of a record that is not current: when it ran out, why it is not, and the record that replaced it. */
  until?: string; reason?: string; by?: string;
};
export type How = { name: string; direction: 'out' | 'in' | 'both' };
export type Ties = Bunch<Neighbour> & How & { style: 'named' | 'mention' | 'near' };
export type PastItem = Neighbour & { how: How };
/** The neighbours in one state that is not current. */
export type Past = { id: string; state: string; items: PastItem[]; /** Also those the answer did not hold. */ count: number; text: string };
export type MemberPicture = {
  /** The record itself, or the records that are what is known about the entity: those it identifies. */
  known: Memory[];
  /** Names of the entities around it. */
  called: Map<string, string | null>;
  middle: Neighbour & { scope?: string; description?: string; aliases: string[]; key?: string; uses?: number };
  bunches: Ties[]; beyond: number;
  past: Past[];
};

const typeOfKey = (key: string) => key.split(':')[0];

/** The fields of a record that hold this entity. */
const fieldsWith = (record: Memory | undefined, key: string, types: Map<string, TypeDef>) => Object.entries(record?.fields ?? {})
  .filter(([name, value]) => value === key && types.get(record?.type ?? '')?.fields[name]?.type === 'entity').map(([name]) => name);

type Tie = { name: string; out: boolean; style: Ties['style']; /** The type of the record whose field this is. */ of?: string };

/** `a, b and c` */
export const listed = (names: string[]) => (names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`);

/** The names of several ties in one direction: `relates_to and visit, host and guest`. */
function nameOf(ties: Tie[]) {
  const relations = ties.filter((tie) => !tie.of).map((tie) => tie.name);
  const fields = new Map<string, string[]>();
  for (const { of, name } of ties) if (of) fields.set(of, [...(fields.get(of) ?? []), name]);
  return listed([...relations, ...[...fields].map(([of, names]) => `${of}, ${listed(names)}`)]);
}

/**
 * The current neighbours of a member, those that are tied to it in the same ways together. Each stands in one
 * bunch only. The others follow by themselves, each with what its bunch would have been called.
 */
export function bunchesOf(middle: string, edges: GraphEdge[], neighbours: Map<string, Neighbour>, records: Map<string, Memory>, keys: Map<string, string>, types: Map<string, TypeDef>): { bunches: Ties[]; past: PastItem[] } {
  const ties = new Map<string, { ties: Tie[]; similarity?: number }>();
  const add = (other: string, tie: Tie, similarity?: number) => {
    const all = ties.get(other) ?? { ties: [] };
    if (!all.ties.some((one) => one.name === tie.name && one.out === tie.out && one.of === tie.of)) all.ties.push(tie);
    all.similarity ??= similarity;
    ties.set(other, all);
  };
  const own = edges.filter((edge) => (edge.from === middle) !== (edge.to === middle));
  const named = own.filter((edge) => edge.relation !== 'mentions' && edge.relation !== 'near_duplicate');
  for (const edge of named) add(edge.from === middle ? edge.to : edge.from, { name: edge.relation, out: edge.from === middle, style: 'named' });
  for (const edge of own) {
    if (edge.relation !== 'mentions') continue;
    // `mentions` runs from a record to an entity. When a field holds the entity, the field says more.
    const out = edge.from === middle;
    const other = out ? edge.to : edge.from;
    const mark = neighbours.get(edge.from)?.mark ?? '';
    for (const name of fieldsWith(records.get(edge.from), keys.get(edge.to) ?? '', types)) add(other, { name, out, style: 'named', of: out ? undefined : mark });
    if (!ties.has(other)) add(other, { name: out ? 'mentions' : mark, out, style: 'mention' });
  }
  for (const edge of own) if (edge.relation === 'near_duplicate') add(edge.from === middle ? edge.to : edge.from, { name: 'near-duplicate', out: true, style: 'near' }, edge.similarity);

  const bunches = new Map<string, Ties>();
  const past = new Map<string, PastItem>();
  for (const [other, { ties: all, similarity }] of ties) {
    const id = all.map((tie) => `${tie.style} ${tie.out ? 'out' : 'in'} ${tie.of ?? ''} ${tie.name}`).sort().join('\n');
    const [to, from] = [all.filter((tie) => tie.out), all.filter((tie) => !tie.out)];
    const both = to.length > 0 && from.length > 0;
    const bunch: Ties = bunches.get(id) ?? {
      id, items: [], beyond: 0, style: all[0].style,
      name: both ? `\u2192 ${nameOf(to)}, \u2190 ${nameOf(from)}` : nameOf(all),
      direction: both || all[0].style === 'near' ? 'both' : to.length ? 'out' : 'in',
    };
    const item = { ...neighbours.get(other)!, similarity };
    if (item.state && item.state !== 'live') { past.set(other, { ...item, how: { name: bunch.name, direction: bunch.direction } }); continue; }
    bunch.items.push(item);
    bunches.set(id, bunch);
  }
  const rank = { named: 0, mention: 1, near: 2 };
  const text = (item: Neighbour) => item.label ?? item.record?.summary ?? item.id;
  for (const bunch of bunches.values()) bunch.items.sort((a, b) => (b.similarity ?? 0) - (a.similarity ?? 0) || b.weight - a.weight || (text(a) < text(b) ? -1 : 1));
  return {
    bunches: [...bunches.values()].sort((a, b) => rank[a.style] - rank[b.style] || b.items.length - a.items.length || (a.id < b.id ? -1 : 1)),
    past: [...neighbours.keys()].flatMap((id) => past.get(id) ?? []),
  };
}

const replacerOf = (record: MemoryDetails) => record.links.incoming.find((link) => link.relation === 'supersedes')?.from;

function describeRecord(record: MemoryDetails): Neighbour {
  const { id, state, links } = record;
  return {
    id, sort: 'record', mark: record.type ?? record.kind, record: named(record), scope: record.scope, state, weight: links.outgoing.length + links.incoming.length + record.entities.length,
    ...(state === 'expired' ? { until: record.expires_at ?? undefined } : state === 'invalidated' ? { reason: record.status_reason ?? undefined } : state === 'superseded' ? { by: replacerOf(record) } : {}),
  };
}

/** Only follow IDs already admitted by the selected walk or records page. */
async function selectedDetails(ids: string[], selection: ScopeRequest): Promise<MemoryDetails[]> {
  const records = await byId(ids, selection);
  const exact = new Set(selection.scopes.filter((scope) => !scope.endsWith('*') && !selection.exclude_scopes?.includes(scope)));
  if (!exact.size || !ids.length) return records;
  const admitted = new Map(records.map(({ id, scope }) => [id, scope]));
  const unique = [...new Set(ids)];
  const found = new Map<string, MemoryDetails>();
  // Get checks the tab level but loses links to explicitly selected higher scopes.
  // A graph root is a direct ID: keep it only if Get admitted it or its scope is explicit.
  for (let offset = 0; offset < unique.length; offset += 8) {
    await Promise.all(unique.slice(offset, offset + 8).map(async (node) => {
      try {
        const { memories } = await ask<GraphResult>('graph', { node, ...selection });
        const record = memories.find((record) => record.id === node && (exact.has(record.scope) || admitted.get(node) === record.scope));
        if (record) found.set(node, record);
      } catch (error) {
        if (!(error instanceof ApiError && error.code === 'not_found')) throw error;
      }
    }));
  }
  return unique.flatMap((id) => found.get(id) ?? []);
}

/** The records around a record that did not fit in the graph's answer. */
async function restOf(record: MemoryDetails, there: Set<string>, selection: ScopeRequest) {
  const edges: GraphEdge[] = [...record.links.outgoing, ...record.links.incoming, ...(record.near_duplicates ?? []).map(({ id, similarity }) => ({ from: record.id, to: id, relation: 'near_duplicate', similarity }))];
  const other = (edge: GraphEdge) => (edge.from === record.id ? edge.to : edge.from);
  const records = (await selectedDetails(edges.map(other).filter((id) => !there.has(id)), selection)).filter((one) => one.state !== 'forgotten');
  const ids = new Set(records.map((one) => one.id));
  return { records, edges: edges.filter((edge) => ids.has(other(edge))) };
}

export async function readMember(node: string, selection: ScopeRequest, types: Map<string, TypeDef>): Promise<MemberPicture> {
  const graph = await ask<GraphResult>('graph', { node, ...selection });
  const middle = graph.nodes[0];
  const ids = graph.nodes.filter((one) => one.kind === 'memory' && one.summary !== undefined).map((one) => one.id);
  const keys = new Map(graph.nodes.flatMap((one) => (one.key ? [[one.id, one.key] as const] : [])));
  const used = keys.size ? (await ask<Entities>('entities', { keys: [...keys.values()].slice(0, 100), ...selection, limit: 100 })).entities : [];
  const got = graph.memories;
  const self = middle.kind === 'memory' ? got.find(({ id }) => id === middle.id) : undefined;
  if (graph.truncated && self) {
    const rest = await restOf(self, new Set(ids), selection);
    got.push(...rest.records);
    graph.edges.push(...rest.edges);
    graph.nodes.push(...rest.records.map(({ id, scope, state, summary, kind }): GraphNode => ({ kind: 'memory', id, scope, state, summary, memory_kind: kind })));
  }
  const records = new Map(got.map((record) => [record.id, record]));
  const uses = new Map(used.map((entity) => [entity.id, entity.live]));
  const describe = (one: GraphNode): Neighbour => {
    if (one.kind === 'entity') return { id: one.key ?? one.id, sort: 'entity', mark: one.key ? typeOfKey(one.key) : undefined, label: one.name || (one.key ? keyName(one.key) : one.id), weight: uses.get(one.id) ?? 0 };
    const record = records.get(one.id);
    if (!record) return { id: one.id, sort: 'record', mark: one.memory_kind, label: one.summary, scope: one.scope, state: one.state, weight: 0 };
    return describeRecord(record);
  };
  const neighbours = new Map(graph.nodes.map((one) => [one.id, describe(one)]));
  for (const edge of graph.edges) for (const id of [edge.from, edge.to]) if (!neighbours.has(id)) neighbours.set(id, { id, sort: 'record', weight: 0 });
  const known = middle.kind === 'memory' ? got.filter((record) => record.id === middle.id)
    : got.filter((record) => record.state === 'live' && record.type && identifies(types.get(record.type), typeOfKey(middle.key ?? '')) && record.fields[types.get(record.type)!.identity![0]] === middle.key);
  const { bunches, past } = bunchesOf(middle.id, graph.edges, neighbours, records, keys, types);
  const mentions = new Set(graph.edges.flatMap((edge) => (edge.relation === 'mentions' && edge.to === middle.id ? [edge.from] : [])));
  const own = used.find((entity) => entity.id === middle.id);
  const shown = graph.nodes.filter((one) => mentions.has(one.id) && one.state === 'live').length;
  return {
    known, called: new Map(used.map((entity) => [entity.key, entity.name])),
    middle: { ...describe(middle), scope: middle.scope, description: middle.description ?? undefined, aliases: middle.aliases ?? [], key: middle.key, uses: middle.kind === 'entity' ? own?.live ?? 0 : undefined },
    bunches,
    beyond: graph.truncated && middle.kind === 'entity' ? Math.max(0, (own?.live ?? 0) - shown) : 0,
    past: pastOf(middle.key ?? middle.id, past, mentions, own?.not_live),
  };
}

/** The states around a member. `all` counts the records that mention an entity; others are tied to it too. */
export function pastOf(middle: string, items: PastItem[], mentions: Set<string>, all: Record<string, number> = {}): Past[] {
  const here = (state: string) => items.filter((item) => item.state === state);
  const counts = Object.fromEntries([...new Set([...Object.keys(all), ...items.map((item) => item.state!)])].map((state) => (
    [state, Math.max(here(state).length, (all[state] ?? 0) + here(state).filter((item) => !mentions.has(item.id)).length)])));
  return notCurrent(counts).map((one) => ({ ...one, id: `past ${middle} ${one.state}`, items: here(one.state) }));
}

export type Replacement = { id: string; scope: string; mark: string; record: Named; state: string };

/** The end of the chain of records that replaced each of these, by the ID of the replaced one. */
async function replacements(items: Neighbour[], selection: ScopeRequest): Promise<[string, Replacement][]> {
  const known = new Map<string, MemoryDetails>();
  const asked = new Set<string>();
  const next = (record: MemoryDetails) => (record.state === 'live' ? undefined : replacerOf(record));
  let ids = items.flatMap((item) => item.by ?? []);
  while (ids.length) {
    for (const id of ids) asked.add(id);
    const found = await selectedDetails(ids, selection);
    for (const record of found) known.set(record.id, record);
    ids = found.flatMap((record) => next(record) ?? []).filter((id) => !asked.has(id));
  }
  return items.flatMap(({ id, by }): [string, Replacement][] => {
    let end = known.get(by ?? '');
    for (const seen = new Set([id]); end && !seen.has(end.id);) { seen.add(end.id); end = known.get(next(end) ?? '') ?? end; }
    return end && end.state !== 'forgotten' ? [[id, { id: end.id, scope: end.scope, mark: end.type ?? end.kind, record: named(end), state: end.state }]] : [];
  });
}

/** What a list of records that are not current shows: `more` further ones about the entity in the middle, and what replaced them. */
export async function readPast({ middle }: MemberPicture, past: Past, selection: ScopeRequest, types: Map<string, TypeDef>, more: number) {
  const { key } = middle;
  const there = new Set(past.items.map((item) => item.id));
  let items = past.items;
  let left = past.count > items.length;
  if (key && more) {
    const page = await firstOf('records', { entities: [key], state: past.state, ...selection }, items.length + more);
    const records = new Map((await selectedDetails(page.items.map((record) => record.id).filter((id) => !there.has(id)), selection)).map((record) => [record.id, record]));
    const edges = [...records.values()].flatMap(({ id, relations }): GraphEdge[] => [
      ...(relations?.outgoing ?? []).filter((one) => one.entity.key === key).map(({ relation }) => ({ from: id, to: key, relation })),
      ...(relations?.incoming ?? []).filter((one) => one.entity.key === key).map(({ relation }) => ({ from: key, to: id, relation })),
      { from: id, to: key, relation: 'mentions' },
    ]);
    items = [...items, ...bunchesOf(key, edges, new Map([...records].map(([id, record]) => [id, describeRecord(record)])), records, new Map([[key, key]]), types).past];
    left = page.more;
  }
  return { items, left, replaced: await replacements(items, selection) };
}
