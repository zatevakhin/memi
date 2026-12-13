import { groupScopes, type Grouped } from './scopes';

/** `stats` counts; with part B they exclude forgotten records except `states.forgotten`. */
export type Counts = {
  total: number; states: Record<string, number>; kinds: Record<string, number>;
  unconsolidated: number; insights: number; pinned: number; never_used: number;
  latest_memory_at?: string | null;
};
export type Stats = Counts & { scopes: Record<string, Counts> };

/** One row of the Overview scope table (D4.3). */
export type ScopeCounts = {
  scope: string; live: number; unconsolidated: number; pinned: number; insights: number; never_used: number;
  latest: string | null;
};

export const columns: [string, keyof Omit<ScopeCounts, 'scope' | 'latest'>][] = [
  ['Live', 'live'], ['Unconsolidated', 'unconsolidated'], ['Pinned', 'pinned'], ['Insights', 'insights'], ['Never used', 'never_used'],
];

export function scopeCounts(stats: Stats): ScopeCounts[] {
  return Object.entries(stats.scopes).map(([scope, counts]) => ({
    scope, live: counts.states.live ?? 0, unconsolidated: counts.unconsolidated, pinned: counts.pinned,
    insights: counts.insights, never_used: counts.never_used, latest: counts.latest_memory_at ?? null,
  }));
}

/** Sums of a group's scopes; the latest memory is the newest of theirs. */
export function sumCounts(rows: ScopeCounts[]): Omit<ScopeCounts, 'scope'> {
  const sum = { live: 0, unconsolidated: 0, pinned: 0, insights: 0, never_used: 0, latest: null as string | null };
  for (const row of rows) {
    for (const [, key] of columns) sum[key] += row[key];
    if (row.latest && (!sum.latest || row.latest > sum.latest)) sum.latest = row.latest;
  }
  return sum;
}

/** Groups, ungrouped scopes and the folded zero-live scopes, as in the picker (D4.2). */
export const groupedScopes = (stats: Stats): Grouped<ScopeCounts> => groupScopes(scopeCounts(stats));

/** The limit of the bounded near-duplicate read. */
export const NEAR_DUPLICATE_LIMIT = 50;

/** The near-duplicate count from one `list` page of at most 50: `50+` when the server returned a cursor. */
export function nearDuplicateText(page: { memories: unknown[]; next_cursor?: string }) {
  return page.next_cursor ? `${page.memories.length}+` : String(page.memories.length);
}

/** Server order for states and kinds, then any key the catalog adds later. */
export const ordered = (canonical: readonly string[], present: Record<string, number>) =>
  [...canonical, ...Object.keys(present).filter((key) => !canonical.includes(key))];

/** `12-06 04:57` from an RFC 3339 UTC timestamp, for the newest memories. */
export const shortTime = (stamp: string) => `${stamp.slice(5, 10)} ${stamp.slice(11, 16)}`;

/** The limit of the bounded review read, as for near-duplicates. */
export const REVIEW_LIMIT = 50;

/** How many of the newest live memories are searched for replacements, and how many replacements are shown. */
export const REPLACEMENT_SAMPLE = 50;
export const REPLACEMENT_SHOWN = 8;

type Listed = { id: string; support?: string; neighbours?: { counts: { out: Record<string, number> } } };

/** The insights a review list holds, split by why they need review: `3 unsupported, 1 with changed sources`. */
export function reviewText(page: { memories: Listed[]; next_cursor?: string }) {
  const total = page.next_cursor ? `${page.memories.length}+` : String(page.memories.length);
  const unsupported = page.memories.filter((item) => item.support === 'unsupported').length;
  const changed = page.memories.filter((item) => item.support === 'needs_review').length;
  const parts = [unsupported && `${unsupported} unsupported`, changed && `${changed} with changed sources`].filter(Boolean);
  return { total, detail: parts.join(', ') };
}

/**
 * The newest live records that replace an earlier one (an outgoing `supersedes` relation), within the sample
 * the caller read. A record superseded later is no longer live and is not in a live sample.
 */
export function replacements<T extends Listed>(sample: T[]): T[] {
  return sample.filter((item) => (item.neighbours?.counts.out.supersedes ?? 0) > 0).slice(0, REPLACEMENT_SHOWN);
}

/** What a recorded change reason claims; it reports a correction and does not prove the new statement. */
export function reasonLabel(reason: string | undefined) {
  switch (reason) {
    case 'correction': return 'Reported correction';
    case 'changed': return 'Reported change';
    case 'refinement': return 'Reported refinement';
    default: return 'No reason recorded';
  }
}
