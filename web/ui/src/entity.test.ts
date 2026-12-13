import { describe, expect, it } from 'vitest';
import { entityListParams, nextPage, occurrence, pageScopes, previousPage, startEntityPaging, ties } from './entity';

const relation = (key: string, name: string) => ({ relation: name, entity: { key } }) as never;

describe('entity reading view', () => {
  it('asks for one live page of the canonical entity, newest first', () => {
    expect(entityListParams('host:node1')).toEqual({ scopes: ['*'], entities: ['host:node1'], state: 'live', order: 'newest', limit: 20, cursor: undefined });
    expect(entityListParams('host:node1', 'c2').cursor).toBe('c2');
  });

  it('tells events from current records', () => {
    expect([occurrence('event'), occurrence('fact'), occurrence('insight')]).toEqual(['event', 'current', 'current']);
  });

  it('tells a mention from each explicit relation', () => {
    const memory = { entities: ['Host:Node1'], relations: { outgoing: [relation('host:node1', 'about'), relation('person:alex', 'about')], incoming: [relation('host:node1', 'depends_on')] } };
    expect(ties(memory, 'host:node1')).toEqual(['mentions', 'about', 'depends_on (incoming)']);
    expect(ties({ entities: [], relations: undefined }, 'host:node1')).toEqual([]);
  });

  it('names the scopes of a page with the descriptions that exist', () => {
    const rows = [{ scope: 'work:b' }, { scope: 'work:a' }, { scope: 'work:b' }];
    expect(pageScopes(rows, [{ scope: 'work:a', description: 'Alpha' }, { scope: 'work:b', description: null }])).toEqual([
      { scope: 'work:a', count: 1, description: 'Alpha' }, { scope: 'work:b', count: 2, description: null },
    ]);
  });

  it('pages forwards and back without leaving the first page', () => {
    let state = startEntityPaging('host:node1');
    expect(previousPage(state)).toBe(state);
    state = nextPage(nextPage(state, 'c2'), 'c3');
    expect(state.cursors).toEqual([undefined, 'c2', 'c3']);
    expect(previousPage(state).cursors).toEqual([undefined, 'c2']);
  });
});
