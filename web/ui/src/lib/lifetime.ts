import type { Memory, TypeDef } from './types';

/** What the settings of a type did to a record, in words. Everything here is read from the server's answer. */

const units: [RegExp, string][] = [
  [/^(s|secs?|seconds?)$/, 'second'], [/^(m|mins?|minutes?)$/, 'minute'], [/^(h|hrs?|hours?)$/, 'hour'], [/^(d|days?)$/, 'day'],
  [/^(w|weeks?)$/, 'week'], [/^(M|months?)$/, 'month'], [/^(y|years?)$/, 'year'],
];
/** `7d` as `7 days`. What is written in another way stays as it is. */
export function duration(text: string): string {
  const parts = [...(/^\d+$/.test(text) ? `${text}s` : text).matchAll(/(\d+)\s*([a-zA-Z]+)\s*/g)];
  const said = parts.map(([, count, unit]) => { const name = units.find(([is]) => is.test(unit))?.[1]; return name && `${count} ${name}${count === '1' ? '' : 's'}`; });
  return said.length && said.every(Boolean) ? said.join(' ') : text;
}

const by = { type: 'by its type', manual: 'manually' } as const;

/** The state of a record that is not live, and who forgot it. */
export const stateSays = ({ state, forgotten_by }: Pick<Memory, 'state' | 'forgotten_by'>) =>
  [state.replace(/_/g, ' '), state === 'forgotten' && forgotten_by ? by[forgotten_by] : ''].filter(Boolean).join(' ');

/** When a record ends and who said so; an end that was ruled out is said too. `exact` writes a time. */
export function expirySays({ expires_at, expires_at_source: source }: Pick<Memory, 'expires_at' | 'expires_at_source'>, exact: (at: string) => string): string | undefined {
  if (!expires_at && source !== 'manual') return undefined;
  return [expires_at ? exact(expires_at) : 'Never', source && `set ${by[source]}`].filter(Boolean).join(', ');
}

type Wait = Pick<Memory, 'forget_wait' | 'forget_wait_detail'>;
/** Only the server knows that a link is there but does not count. Nothing else the page has read may stand for it. */
export const tooPrivate = ({ forget_wait, forget_wait_detail }: Wait) => forget_wait === 'link' && forget_wait_detail === 'privacy';
const TOO_PRIVATE = 'Waiting for a lasting link: an existing link is more private than this record.';

/** Why an expired record is still there, in a few words for a list. */
const waits: Record<NonNullable<Memory['forget_wait']>, string> = { managed: 'managed outside memi', pinned: 'kept by its pin', delay: 'waiting to be forgotten', link: 'waiting for a lasting link' };
export const waitSays = (record: Wait) => (tooPrivate(record) ? TOO_PRIVATE : record.forget_wait && waits[record.forget_wait]);

/** The same in full, for the record itself. */
export function waitExplained(record: Wait, type?: TypeDef): string | undefined {
  const after = type?.forget?.after;
  if (tooPrivate(record)) return TOO_PRIVATE;
  switch (record.forget_wait) {
    case 'managed': return 'Kept: it is managed outside memi';
    case 'pinned': return 'Kept: it is pinned';
    case 'delay': return after ? `Waiting: its type forgets ${duration(after)} after expiry at the earliest` : 'Waiting: the time its type sets has not passed';
    case 'link': return 'Waiting for a lasting link: a live record without an end has to point to it';
  }
}

/** What there is to say about the embedding of a record; nothing when it is as expected. A failure has its own words. */
export function embeddingSays({ state, embedding }: Pick<Memory, 'state' | 'embedding'>): string | undefined {
  if (embedding.reason === 'type') return 'None: its type is not embedded, so search finds it by words only';
  if (state === 'forgotten') {
    if (embedding.state === 'embedded') return 'Still stored';
    if (embedding.reason === 'forgotten') return 'Not stored: its type drops it when a record is forgotten';
    return 'Not stored';
  }
  return state === 'live' && embedding.state === 'pending' ? 'Waiting to be made. Until then, search finds it by words only' : undefined;
}

export const restoreCommand = (id: string) => `memi maintenance restore ${id}`;
