import { describe, expect, it, vi } from 'vitest';
import { noFilters } from '../filters';
import { baseOf, searches } from './searches.svelte';

describe('searches', () => {
  it('start with what their address says', () => {
    expect(baseOf('/search/type/a~2Fb')).toEqual({ by: 'type', name: 'a/b' });
    expect(baseOf('/views/type/glim')).toEqual({ by: 'type', name: 'glim' });
    expect([baseOf('/search'), baseOf('/search/else/x')]).toEqual([undefined, undefined]);
    expect(searches.at('/search/entity/person:ada').filters.entity).toEqual({ key: 'person:ada' });
    expect(searches.at('/search/scope/attic').patterns).toEqual(['attic']);
    expect(searches.at('/search/state/expired').filters).toEqual({ ...noFilters, state: 'expired' });
  });

  it('move to the address that says what they are limited to, and leave the old one as it was', () => {
    const search = searches.at('/search');
    search.query = 'oven';
    expect(searches.change('/search', { filters: { ...noFilters, type: 'glim' } })).toBe('/search/type/glim');
    expect(searches.at('/search/type/glim')).toBe(search);
    expect([searches.at('/search').query, searches.at('/search').filters]).toEqual(['oven', noFilters]);
    // One more filter keeps the address.
    expect(searches.change('/search/type/glim', { filters: { ...search.filters, topic: 't' } })).toBeUndefined();
    expect(searches.change('/search/type/glim', { filters: { ...noFilters, topic: 't' } })).toBe('/search');
    expect(searches.change('/search', { filters: { ...noFilters, kind: 'note' } })).toBe('/search/kind/note');
    expect(searches.change('/search/kind/note', { filters: noFilters })).toBe('/search');
    expect(searches.change('/search', { filters: { ...noFilters, state: 'expired' } })).toBe('/search/state/expired');
    expect(searches.change('/search/state/expired', { filters: { ...noFilters, state: 'superseded' } })).toBe('/search/state/superseded');
    expect(searches.change('/search/state/superseded', { filters: noFilters })).toBe('/search');
  });

  it('tell the Map only the answer to the last question', async () => {
    const answers: ((id: string) => void)[] = [];
    vi.stubGlobal('fetch', () => new Promise((done) => { answers.push((id) => done(new Response(JSON.stringify({ results: [{ id, fields: {} }], warnings: [] })))); }));
    const [first, second] = ['/search/topic/a', '/search/topic/b'].map((path) => searches.at(path));
    first.query = 'orla';
    const slow = first.found.again();
    second.query = 'kitchen';
    const quick = second.found.again();
    answers[1]('new');
    await quick;
    answers[0]('old');
    await slow;
    vi.unstubAllGlobals();
    expect(searches.latest).toMatchObject({ query: 'kitchen', ids: ['new'] });
  });

  it('are new when a link leads to them, unless the page before has filled them in', () => {
    searches.at('/search/kind/note').query = 'old';
    searches.arrive('/search/kind/note');
    expect(searches.at('/search/kind/note').query).toBe('');
    searches.give('/search/kind/note', { query: 'given' });
    searches.arrive('/search/kind/note');
    expect(searches.at('/search/kind/note').text).toBe('given');
  });
});
