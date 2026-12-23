import { describe, expect, it } from 'vitest';
import { part, readAddress, to, unpart, withRecord, withServer } from './address';

describe('addresses', () => {
  it('carry any name through the router', () => {
    for (const name of ['person:alex', 'a/b?c#d', '100% ~done~', 'Zoë 🌱', '%41']) {
      expect(part(name)).toMatch(/^[\w.!'()*:~-]+$/);
      expect(unpart(part(name))).toBe(name);
    }
    expect(unpart('~ZZ')).toBe('~ZZ');
  });

  it('name the open record next to the page', () => {
    const hash = withRecord('/graph/type/x', '01J-a');
    expect(hash).toBe('#/graph/type/x?record=01J-a');
    expect(readAddress(hash)).toEqual({ path: '/graph/type/x', record: '01J-a', server: false });
    expect(readAddress('')).toEqual({ path: '/', record: null, server: false });
    expect(readAddress(withServer('/map'))).toEqual({ path: '/map', record: null, server: true });
    expect(to.list('type', 'a b')).toBe('#/search/type/a~20b');
  });
});
