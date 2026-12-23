import { expect, it } from 'vitest';
import type { GraphEdge, Memory, TypeDef } from '../types';
import { bunchesOf, pastOf, type Neighbour } from './member';

const neighbour = (id: string, sort: Neighbour['sort'], mark: string): [string, Neighbour] => [id, { id, sort, mark, weight: 1 }];
const edge = (from: string, to: string, relation: string): GraphEdge => ({ from, to, relation });

it('each neighbour stands in one bunch, named after everything that ties it', () => {
  const types = new Map([['visit', { fields: { host: { type: 'entity' }, guest: { type: 'entity' } } } as unknown as TypeDef]]);
  const records = new Map([['r1', { type: 'visit', fields: { host: 'person:ada', guest: 'person:ada' } }], ['r2', { type: null, fields: {} }]] as unknown as [string, Memory][]);
  const neighbours = new Map([neighbour('r1', 'record', 'visit'), neighbour('r2', 'record', 'note'), neighbour('e2', 'entity', 'site')]);
  const edges = [edge('r1', 'ada', 'mentions'), edge('r1', 'ada', 'about'), edge('r2', 'ada', 'mentions'), edge('ada', 'e2', 'lives_in'), edge('e2', 'ada', 'lives_in')];
  const { bunches } = bunchesOf('ada', edges, neighbours, records, new Map([['ada', 'person:ada']]), types);
  const all = bunches.flatMap((bunch) => bunch.items.map((item) => `${bunch.name}: ${item.id}`));
  expect(all).toHaveLength(3);
  expect(all.find((one) => one.endsWith('r1'))).toBe('about and visit, host and guest: r1');
  expect(bunches.find((bunch) => bunch.items.some((item) => item.id === 'e2'))).toMatchObject({ direction: 'both', style: 'named' });
  expect(bunches.find((bunch) => bunch.items.some((item) => item.id === 'r2'))).toMatchObject({ style: 'mention' });
});

it('what is not current stands in no bunch, but says how it is connected', () => {
  const types = new Map([['visit', { fields: { host: { type: 'entity' } } } as unknown as TypeDef]]);
  const records = new Map(['r1', 'r2', 'r3'].map((id) => [id, { type: 'visit', fields: { host: 'person:ada' } }] as unknown as [string, Memory]));
  const [r1, r2, r3, r4] = [neighbour('r1', 'record', 'visit'), neighbour('r2', 'record', 'visit'), neighbour('r3', 'record', 'visit'), neighbour('r4', 'record', 'note')];
  Object.assign(r1[1], { state: 'live' });
  Object.assign(r2[1], { state: 'expired' });
  Object.assign(r3[1], { state: 'odd' });
  Object.assign(r4[1], { state: 'expired' });
  const edges = [...['r1', 'r2', 'r3'].map((id) => edge(id, 'ada', 'mentions')), edge('ada', 'r4', 'wrote')];
  const { bunches, past } = bunchesOf('ada', edges, new Map([r1, r2, r3, r4]), records, new Map([['ada', 'person:ada']]), types);
  expect(bunches.map((bunch) => [bunch.name, bunch.items.map((item) => item.id)])).toEqual([['visit, host', ['r1']]]);
  expect(past.map((item) => [item.id, item.how])).toEqual([['r2', { name: 'visit, host', direction: 'in' }], ['r3', { name: 'visit, host', direction: 'in' }], ['r4', { name: 'wrote', direction: 'out' }]]);
  // The store has more that mention it than the answer held; `r4` does not mention it. A state nobody knows comes last.
  const states = pastOf('person:ada', past, new Set(['r1', 'r2', 'r3']), { expired: 120, superseded: 7, odd: 1 });
  expect(states.map(({ state, count, items }) => [state, count, items.length])).toEqual([['expired', 121, 2], ['superseded', 7, 0], ['odd', 1, 1]]);
  expect(pastOf('person:ada', past, new Set(['r2']))).toMatchObject([{ state: 'expired', count: 2 }, { state: 'odd', count: 1 }]);
});
