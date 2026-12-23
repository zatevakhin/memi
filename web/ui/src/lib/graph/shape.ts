import type { GroupSort } from '../address';
import type { GroupRef, Member, Overview, Via } from '../types';

/** One badge of the store's picture: a type, kind, entity type, topic or scope. */
export type Group = {
  id: string; sort: GroupSort; name: string; count: number;
  /** The entity type a record type stands for; both are this one badge. `count` is that of the records. */
  stands?: string;
  /** Of the entity type that is this badge or shares it. */
  entities?: number;
  members: Member[]; membersAre: 'record' | 'entity';
};
export type Connection = { from: string; to: string; name: string; via: Via | 'shared'; count: number };
/** Everything between two groups, drawn as one line. Named connections come first, the strongest first. */
export type Line = { id: string; a: string; b: string; named: Connection[]; weak: Connection[]; count: number; /** Of the named ones. */ strength: number };
export type Shape = { groups: Group[]; lines: Line[]; total: number; /** Whether there are more connections than the lines have. */ cut?: boolean };
export type Mode = 'types' | 'topics' | 'scopes';

const byName = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
const idOf = (sort: GroupSort, name: string) => `${sort}/${name}`;
const ranked = (groups: Group[]) => groups.sort((a, b) => b.count - a.count || byName(a.id, b.id));

/** Stores without entities start with topics, stores without topics with scopes. */
export function startMode(overview: Overview): Mode {
  if (overview.entity_types.total || overview.connections.total) return 'types';
  return overview.topics.total ? 'topics' : 'scopes';
}

function linesOf(connections: Connection[]): Line[] {
  const lines = new Map<string, Line>();
  for (const connection of connections) {
    const [a, b] = [connection.from, connection.to].sort(byName);
    const id = `${a}\n${b}`;
    const line = lines.get(id) ?? { id, a, b, named: [], weak: [], count: 0, strength: 0 };
    const named = connection.via !== 'mention' && connection.via !== 'shared';
    (named ? line.named : line.weak).push(connection);
    line.count += connection.count;
    if (named) line.strength += connection.count;
    lines.set(id, line);
  }
  const strongest = (a: Connection, b: Connection) => b.count - a.count || byName(a.name, b.name) || byName(a.from, b.from);
  const all = [...lines.values()];
  for (const line of all) { line.named.sort(strongest); line.weak.sort(strongest); }
  return all.sort((a, b) => b.strength - a.strength || b.count - a.count || byName(a.id, b.id));
}

export function shapeOf(overview: Overview, mode: Mode): Shape {
  if (mode === 'topics') {
    const groups = overview.topics.items.map(({ topic, records }): Group => ({ id: idOf('topic', topic), sort: 'topic', name: topic, count: records, members: [], membersAre: 'record' }));
    const known = new Set(groups.map((group) => group.id));
    const connections = overview.topic_connections.items.map(({ topics: [a, b], records }): Connection => ({ from: idOf('topic', a), to: idOf('topic', b), name: '', via: 'shared', count: records }));
    return { groups: ranked(groups), lines: linesOf(connections.filter(({ from, to }) => known.has(from) && known.has(to))), total: overview.topics.total, cut: overview.topic_connections.total > connections.length };
  }
  if (mode === 'scopes') {
    const groups = overview.scopes.items.map(({ scope, records }): Group => ({ id: idOf('scope', scope), sort: 'scope', name: scope, count: records, members: [], membersAre: 'record' }));
    return { groups: ranked(groups), lines: [], total: overview.scopes.total };
  }

  // The type definition says which entity type a type stands for: the one its identity field leads to.
  const stands = new Map<string, string>();
  for (const type of overview.record_types.items) {
    if (!type.type || !type.identity_field) continue;
    const own = overview.connections.items.find(({ from, to, via, name }) => 'type' in from && from.type === type.type && 'entity_type' in to && via === 'field' && name === type.identity_field);
    if (own && 'entity_type' in own.to && ![...stands.values()].includes(own.to.entity_type)) stands.set(type.type, own.to.entity_type);
  }
  const typeOf = new Map([...stands].map(([type, entity]) => [entity, type]));
  const groups: Group[] = overview.record_types.items.map((type) => {
    const entity = overview.entity_types.items.find((group) => type.type && group.type === stands.get(type.type));
    return {
      id: type.type ? idOf('type', type.type) : idOf('kind', type.kind), sort: type.type ? 'type' : 'kind', name: type.type ?? type.kind,
      count: type.records, stands: entity?.type, entities: entity?.entities, members: entity?.members ?? type.members, membersAre: entity ? 'entity' : 'record',
    };
  });
  for (const entity of overview.entity_types.items) {
    if (!typeOf.has(entity.type)) groups.push({ id: idOf('entity-type', entity.type), sort: 'entity-type', name: entity.type, count: entity.entities, entities: entity.entities, members: entity.members, membersAre: 'entity' });
  }
  const ref = (group: GroupRef) => 'type' in group ? idOf('type', group.type) : 'kind' in group ? idOf('kind', group.kind)
    : typeOf.has(group.entity_type) ? idOf('type', typeOf.get(group.entity_type)!) : idOf('entity-type', group.entity_type);
  const known = new Set(groups.map((group) => group.id));
  const connections = overview.connections.items.flatMap(({ from, to, via, name = '', count }): Connection[] => {
    const connection = { from: ref(from), to: ref(to), name, via, count };
    // A record of a type names the entity it stands for; that is no connection to another one.
    const itself = connection.from === connection.to && 'type' in from && 'entity_type' in to;
    return itself || !known.has(connection.from) || !known.has(connection.to) ? [] : [connection];
  });
  return { groups: ranked(groups), lines: linesOf(connections), total: groups.length };
}

/** The badge an address leads to. An entity type that shares its badge is found there, by its own name too. */
export const groupAt = (shape: Shape, sort: string, name: string) =>
  shape.groups.find((group) => group.id === `${sort}/${name}`) ?? (sort === 'entity-type' ? shape.groups.find((group) => group.stands === name) : undefined);

/** How many groups a picture of this size starts with. */
export const roomFor = (width: number, height: number) => Math.max(5, Math.min(12, Math.round(Math.sqrt(width * height) / 78)));

/**
 * The groups a picture with this much room opens with, after those in `kept`. The strongest named connections
 * bring in both their ends, the largest other groups fill the rest. A group whose connections all lead to
 * folded ones stays folded too, because alone it would look unconnected.
 */
export function openingOf(shape: Shape, room: number, kept: string[] = []): string[] {
  const open = new Set(kept);
  const between = shape.lines.filter((line) => line.a !== line.b);
  const bring = (line: Line) => {
    const missing = [line.a, line.b].filter((id) => !open.has(id));
    if (open.size + missing.length <= room) for (const id of missing) open.add(id);
  };
  // A connection far weaker than the strongest one says less than a large group does.
  const strong = Math.max(0, ...between.map((line) => line.strength)) / 10;
  const named = between.filter((line) => line.strength > 0);
  for (const line of named) if (line.strength >= strong) bring(line);
  const tied = (id: string) => between.filter((line) => line.a === id || line.b === id);
  for (let before = -1; before !== open.size && open.size < room;) {
    before = open.size;
    for (const { id } of shape.groups) {
      if (open.size >= room || open.has(id)) continue;
      const ties = tied(id);
      if (!ties.length || ties.some((line) => open.has(line.a === id ? line.b : line.a))) open.add(id);
      else if (!open.size) bring(ties[0]);
    }
  }
  for (const line of between) bring(line);
  return [...open].filter((id) => !kept.includes(id));
}

/** The name on a line: the strongest one and how many more. */
export const lineName = (line: Line) => (line.named.length ? line.named[0].name + (line.named.length > 1 ? ` +${line.named.length - 1}` : '') : '');
