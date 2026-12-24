import { describe, expect, it } from 'vitest';
import { readyMade } from './ready';

describe('the ready-made packages', () => {
  const at = (ref: string) => `https://github.com/zatevakhin/memi/tree/${ref}/docs/packages`;

  it('are those of the commit of the build', () => {
    expect(readyMade('abcd123')).toBe(at('abcd123'));
    expect(readyMade('abcd123-dirty')).toBe(at('abcd123'));
  });

  it('are the newest ones without a commit', () => {
    for (const build of ['unknown', '', undefined, 'v0.3.0', 'abcd123/../x', 'abc-dirty']) expect(readyMade(build)).toBe(at('main'));
  });
});
