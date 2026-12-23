import { describe, expect, it } from 'vitest';
import type { Overview } from '../types';
import { groupAt, lineName, openingOf, shapeOf, startMode, type Shape } from './shape';

const list = <T>(items: T[]) => ({ items, total: items.length });
const store = (more: Partial<Overview> = {}): Overview => ({
  records: 0, scopes: list([]), kinds: list([]), record_types: list([]), entity_types: list([]), topics: list([]), connections: list([]), topic_connections: list([]), ...more,
});
const member = { id: 'm', label: 'M', connections: 1 };

describe('the shape of a store', () => {
  const overview = store({
    record_types: list([
      { type: 'glim', kind: 'state', records: 5, identity_field: 'self', members: [] },
      { type: 'zorp', kind: 'state', records: 9, members: [member] },
      { kind: 'note', records: 2, members: [] },
    ]),
    entity_types: list([{ type: 'glimmer', entities: 6, records: 8, members: [member] }, { type: 'site', entities: 3, records: 3, members: [] }]),
    connections: list([
      { from: { type: 'glim' }, to: { entity_type: 'glimmer' }, via: 'field', name: 'self', count: 5 },
      { from: { type: 'zorp' }, to: { entity_type: 'glimmer' }, via: 'field', name: 'of', count: 4 },
      { from: { entity_type: 'glimmer' }, to: { type: 'zorp' }, via: 'relation', name: 'feeds', count: 7 },
      { from: { type: 'zorp' }, to: { entity_type: 'glimmer' }, via: 'mention', count: 50 },
      { from: { entity_type: 'glimmer' }, to: { entity_type: 'glimmer' }, via: 'relation', name: 'near', count: 1 },
      { from: { kind: 'note' }, to: { entity_type: 'site' }, via: 'mention', count: 60 },
    ]),
  });
  const shape = shapeOf(overview, 'types');

  it('draws a type and the entity type it stands for as one', () => {
    expect(shape.groups.map((group) => [group.id, group.count])).toEqual([['type/zorp', 9], ['type/glim', 5], ['entity-type/site', 3], ['kind/note', 2]]);
    expect(shape.groups[1]).toMatchObject({ stands: 'glimmer', entities: 6, membersAre: 'entity', members: [member] });
  });

  it('finds the badge of an address, also by the entity type that shares it', () => {
    expect(groupAt(shape, 'type', 'glim')?.id).toBe('type/glim');
    expect(groupAt(shape, 'entity-type', 'glimmer')?.id).toBe('type/glim');
    expect(groupAt(shape, 'entity-type', 'site')?.id).toBe('entity-type/site');
    expect(groupAt(shape, 'type', 'glimmer')).toBeUndefined();
    expect(groupAt(shape, 'entity-type', 'glim')).toBeUndefined();
  });

  it('draws one line between two groups, named after the strongest, mentions last', () => {
    expect(shape.lines.map((line) => [line.a, line.b, lineName(line), line.weak.length])).toEqual([
      ['type/glim', 'type/zorp', 'feeds +1', 1],
      ['type/glim', 'type/glim', 'near', 0],
      ['entity-type/site', 'kind/note', '', 1],
    ]);
  });

  it('starts with topics or scopes when there are no entities', () => {
    expect(startMode(overview)).toBe('types');
    const topics = store({ topics: list([{ topic: 'a', records: 2 }, { topic: 'b', records: 3 }]), topic_connections: list([{ topics: ['a', 'b'], records: 1 }]) });
    expect(startMode(topics)).toBe('topics');
    expect(shapeOf(topics, 'topics')).toMatchObject({ lines: [{ count: 1 }], cut: false });
    expect(shapeOf({ ...topics, topic_connections: { ...topics.topic_connections, total: 9 } }, 'topics').cut).toBe(true);
    expect(startMode(store({ scopes: list([{ scope: 's', records: 1 }]) }))).toBe('scopes');
  });
});

describe('the groups a picture opens with', () => {
  const line = (a: string, b: string, strength: number) => ({ a, b, strength, count: strength, named: [], other: 0 });
  const shape = (ids: string[], lines: ReturnType<typeof line>[]) => ({ groups: ids.map((id) => ({ id })), lines, total: ids.length }) as unknown as Shape;

  it('bring both ends of the strongest connections, then the largest others', () => {
    const store = shape(['big', 'mid', 'small', 'tiny'], [line('small', 'tiny', 90), line('big', 'mid', 2)]);
    expect(openingOf(store, 3).slice(0, 2).sort()).toEqual(['small', 'tiny']);
    expect(openingOf(store, 4)).toHaveLength(4);
  });

  it('never show a group alone that is connected to a folded one', () => {
    const store = shape(['big', 'mid', 'far'], [line('big', 'mid', 50), line('far', 'gone', 1)]);
    expect(openingOf(store, 3).sort()).toEqual(['big', 'mid']);
  });

  it('add to those that are kept', () => {
    const store = shape(['a', 'b', 'c'], [line('a', 'b', 5), line('b', 'c', 5)]);
    expect(openingOf(store, 2, ['c'])).toEqual(['b']);
  });
});
