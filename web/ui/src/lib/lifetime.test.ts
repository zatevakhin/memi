import { expect, it } from 'vitest';
import { duration, embeddingSays, expirySays, restoreCommand, stateSays, waitExplained, waitSays } from './lifetime';
import type { TypeDef } from './types';

const exact = (at: string) => `<${at}>`;

it('durations are written out, and others stay as they are', () => {
  expect(['7d', '1d', '36h', '1h 30m', '2weeks', '90', 'soon', '5x'].map(duration)).toEqual(['7 days', '1 day', '36 hours', '1 hour 30 minutes', '2 weeks', '90 seconds', 'soon', '5x']);
});

it('an end says who set it, also an end that was ruled out', () => {
  expect(expirySays({ expires_at: 't', expires_at_source: 'type' }, exact)).toBe('<t>, set by its type');
  expect(expirySays({ expires_at: 't', expires_at_source: 'manual' }, exact)).toBe('<t>, set manually');
  expect(expirySays({ expires_at: null, expires_at_source: 'manual' }, exact)).toBe('Never, set manually');
  // An earlier server does not say who.
  expect(expirySays({ expires_at: 't' }, exact)).toBe('<t>');
  expect(expirySays({ expires_at: null }, exact)).toBeUndefined();
});

it('a state says who forgot, and a wait why nothing was forgotten', () => {
  expect([stateSays({ state: 'forgotten', forgotten_by: 'type' }), stateSays({ state: 'forgotten', forgotten_by: 'manual' }), stateSays({ state: 'forgotten' }), stateSays({ state: 'expired' })]).toEqual(['forgotten by its type', 'forgotten manually', 'forgotten', 'expired']);
  const all = (['managed', 'pinned', 'delay', 'link'] as const).map((forget_wait) => ({ forget_wait }));
  expect(new Set(all.map(waitSays)).size).toBe(4);
  expect(waitExplained(all[2], { forget: { after: '30d' } } as TypeDef)).toBe('Waiting: its type forgets 30 days after expiry at the earliest');
  expect(waitExplained(all[3])).toMatch(/^Waiting for a lasting link/);
  expect([waitSays({}), waitExplained({})]).toEqual([undefined, undefined]);
});

it('a link that is too private is told only when the server says so', () => {
  const said = 'Waiting for a lasting link: an existing link is more private than this record.';
  const both = (record: object) => [waitSays(record), waitExplained(record)];
  expect(both({ forget_wait: 'link', forget_wait_detail: 'privacy' })).toEqual([said, said]);
  const generic = both({ forget_wait: 'link' });
  expect(generic).toEqual(['waiting for a lasting link', 'Waiting for a lasting link: a live record without an end has to point to it']);
  // Links, scopes and levels the page happens to know are no reason to say it.
  const known = { privacy: 'private', scope: 'drawer', links: { incoming: [{ from: 'a', to: 'b', relation: 'elaborates' }], outgoing: [] } };
  for (const more of [known, { forget_wait_detail: undefined }, { forget_wait_detail: null }, { forget_wait_detail: 'something_new' }]) expect(both({ forget_wait: 'link', ...more })).toEqual(generic);
  // It belongs to no other reason, and to no record that waits for nothing.
  for (const forget_wait of ['managed', 'pinned', 'delay']) expect(both({ forget_wait, forget_wait_detail: 'privacy' })).toEqual(both({ forget_wait }));
  expect(both({ forget_wait_detail: 'privacy' })).toEqual([undefined, undefined]);
});

it('an embedding is left out, awaited, stored or dropped', () => {
  const says = (state: string, embedding: { state: string; reason?: 'type' | 'forgotten' }) => embeddingSays({ state, embedding });
  expect(says('live', { state: 'disabled', reason: 'type' })).toMatch(/^None: its type is not embedded/);
  expect(says('live', { state: 'pending' })).toMatch(/^Waiting/);
  expect([says('live', { state: 'embedded' }), says('live', { state: 'disabled' })]).toEqual([undefined, undefined]);
  expect(says('forgotten', { state: 'embedded' })).toBe('Still stored');
  expect(says('forgotten', { state: 'disabled', reason: 'forgotten' })).toMatch(/^Not stored: its type drops it/);
  // The type comes first: there was nothing to drop.
  expect(says('forgotten', { state: 'disabled', reason: 'type' })).toMatch(/^None: its type/);
  expect(says('forgotten', { state: 'pending' })).toBe('Not stored');
  // Forgotten before it was made, or with embeddings switched off: the server tells no reason.
  expect(says('forgotten', { state: 'disabled' })).toBe('Not stored');
  expect(says('expired', { state: 'pending' })).toBeUndefined();
  expect(restoreCommand('abc')).toBe('memi maintenance restore abc');
});
