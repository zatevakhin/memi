import { expect, it } from 'vitest';
import { sourceSays } from './findings';

it('a source that only ran out by its type is no finding', () => {
  expect([sourceSays({ state: 'live' }), sourceSays({ state: 'expired' }), sourceSays({ state: 'forgotten' })]).toEqual(['', '', '']);
  expect(['expired', 'superseded', 'purged'].map((state) => sourceSays({ state, reason: 'unavailable' }))).toEqual(['expired', 'superseded', 'purged']);
  expect(sourceSays({ state: 'unavailable', reason: 'unavailable' })).toBe('no longer available');
  // What is wrong is said, not the state that is no fault.
  expect(sourceSays({ state: 'expired', reason: 'evidence_edited' })).toBe('edited since');
});
