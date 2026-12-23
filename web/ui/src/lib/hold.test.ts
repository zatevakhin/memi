import { expect, it } from 'vitest';
import { changesBetween } from './hold.svelte';

it('count what came and went, not the row a list that is cut off pushes out or pulls in', () => {
  const count = (shown: string, next: string) => changesBetween([...shown], [...next]);
  expect([count('abc', 'abc'), count('abc', 'xabc'), count('abc', 'ab')]).toEqual([0, 1, 1]);
  expect([count('abc', 'xab'), count('abc', 'axb'), count('abcd', 'xyab')]).toEqual([1, 1, 2]);
  // One went from the middle, and the next one moved up.
  expect(count('abc', 'acd')).toBe(1);
  expect([count('abc', 'xbd'), count('a', 'b')]).toEqual([2, 1]);
  expect(count('abc', 'cab')).toBe(1);
});
