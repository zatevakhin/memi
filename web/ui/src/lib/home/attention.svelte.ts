import { ask } from '../api';
import { Read } from '../read.svelte';
import { embeddings } from '../store.svelte';
import type { QueryResult } from '../types';

export type Check = 'incomplete' | 'evidence' | 'near-duplicates' | 'embedding';
const LIMIT = 100;

/** How many records a check finds; `more` when it stopped counting. */
const counted = (condition: object, limit: number) => async () => {
  const { items, next_cursor } = await ask<QueryResult>('query', { ...condition, scopes: ['*'], limit });
  return { count: items.length, more: Boolean(next_cursor) };
};
// The engine compares records after it has embedded them, so near-duplicates come a little later.
const incomplete = new Read(counted({ validation: 'incomplete' }, LIMIT));
const evidence = new Read(counted({ needs_review: true }, LIMIT));
const near = new Read(counted({ has_near_duplicates: true }, LIMIT), { settle: 8000 });

export class Attention {
  constructor() { for (const read of [incomplete, evidence, near, embeddings]) read.use(); }
  #reads = [incomplete, evidence, near, embeddings] as Read<unknown>[];

  ready = $derived(this.#reads.every((read) => read.value !== undefined || read.error));
  /** A check that cannot be read must not look like one that found nothing. */
  failed = $derived(this.#reads.find((read) => read.error && read.value === undefined));
  found = $derived.by(() => {
    const some = (check: Check, read: typeof near, one: string, many: string) => {
      const { count = 0, more = false } = read.value ?? {};
      return count ? [{ check, tone: check === 'near-duplicates' ? 'quiet' as const : 'warn' as const, count: more ? `${count}+` : String(count), text: count === 1 ? one : many, detail: '' }] : [];
    };
    const failed = embeddings.value?.failed ?? 0;
    return [
      ...(failed ? [{ check: 'embedding' as const, tone: 'bad' as const, count: String(failed), text: failed === 1 ? 'record not embedded' : 'records not embedded', detail: embeddings.value?.last_error?.message ?? '' }] : []),
      ...some('evidence', evidence, 'record with changed evidence', 'records with changed evidence'),
      ...some('incomplete', incomplete, 'incomplete record', 'incomplete records'),
      ...(embeddings.value?.provider !== 'disabled' ? some('near-duplicates', near, 'record with near-duplicates', 'records with near-duplicates') : []),
    ];
  });
}
