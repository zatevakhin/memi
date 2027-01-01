import { expect, it } from 'vitest';
import type { CatalogResult, Overview } from '../types';
import { byEnds, definitionsOf, hasDetails, inDetails, matches, useOf, type Definition } from './definitions';

const catalog = {
  kinds: [{ name: 'k', package: 'p', description: 'A kind' }],
  types: [{ name: 'glim', package: 'p', kind: 'k', description: 'Seen at night', expire: { after: '7d' }, embed: false, fields: { level: { type: 'enum', values: ['low', 'high'] } } }, { name: 'other', package: 'q', fields: {} }],
  relations: [{ name: 'feeds', package: 'p', description: '', inverse: 'fed_by', roles: ['cook'] }],
  views: [{ name: 'local.mine', package: null, scope: 'home', description: '', parameters: {} }],
} as unknown as CatalogResult;

it('definitions belong to their package and are found by description, value and inverse', () => {
  const all = definitionsOf(catalog, 'p');
  expect(all.map(({ sort, name }) => `${sort} ${name}`)).toEqual(['kind k', 'type glim', 'relation feeds']);
  const found = (...words: string[]) => all.filter((definition) => matches(definition, words)).map(({ name }) => name);
  expect([found('high'), found('night', 'low'), found('fed_by'), found('cook'), found('expire'), found('nowhere')]).toEqual([['glim'], ['glim'], ['feeds'], ['feeds'], ['glim'], []]);
  // Found in the line itself, an entry need not open.
  expect([['high'], ['night'], ['night', 'low'], []].map((words) => inDetails(all[1], words))).toEqual([true, false, true, false]);
  expect(all.map((one) => hasDetails(one))).toEqual([false, true, true]);
});

it('relations are grouped by what they connect, those of records first, in any order of the names', () => {
  const relation = (name: string, from: string[], to: string[]) => ({ sort: 'relation', name, def: { from, to } }) as unknown as Definition & { sort: 'relation' };
  const groups = byEnds([relation('a', ['silo'], ['barn']), relation('b', ['silo', 'memory'], ['entity']), relation('c', ['memory'], ['memory']), relation('d', ['memory', 'silo'], ['entity'])]);
  expect(groups.map(({ from, to, relations }) => [from, to, relations.map(({ name }) => name).join()])).toEqual([
    ['a record', 'a record', 'c'], ['a record or silo', 'any entity', 'b,d'], ['silo', 'barn', 'a'],
  ]);
});

it('an entry says how much of it the store has and where that is listed', () => {
  const list = <T>(items: T[], total = items.length) => ({ items, total });
  const overview = {
    record_types: list([{ type: 'glim', kind: 'k', records: 4 }, { kind: 'k', records: 2 }]), kinds: list([{ kind: 'k', records: 6 }]), entity_types: list([{ type: 'silo', entities: 3 }], 9),
  } as unknown as Overview;
  const use = (sort: string, name: string) => useOf({ sort, name } as Definition, overview);
  expect(use('type', 'glim')).toEqual({ count: 4, href: '#/views/type/glim' });
  expect(use('type', 'other')?.count).toBe(0);
  expect(use('kind', 'k')).toEqual({ count: 2, href: '#/search/kind/k', typed: 4, types: [{ name: 'glim', count: 4, href: '#/views/type/glim' }] });
  expect(use('entity', 'silo')).toEqual({ count: 3, href: '#/graph/entity-type/silo' });
  // Not in a list that was cut: unknown, not none.
  expect(use('entity', 'barn')?.count).toBeUndefined();
  expect(use('relation', 'feeds')).toBeUndefined();
});
