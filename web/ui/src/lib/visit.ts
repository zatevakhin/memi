/** When somebody was last here. A visit ends when the UI was closed or hidden for half an hour. */
export type Visit = {
  /** The end of the visit before this one; null on the first. */
  since: string | null;
  /** The last time this visit was seen. */
  seen: string;
};

export const VISIT_GAP = 30 * 60_000;

export function continueVisit(stored: Visit | undefined, now: Date): Visit {
  const seen = now.toISOString();
  if (!stored) return { since: null, seen };
  const away = now.getTime() - Date.parse(stored.seen);
  return away >= VISIT_GAP ? { since: stored.seen, seen } : { since: stored.since, seen };
}

export function parseVisit(text: string | null): Visit | undefined {
  try {
    const value = JSON.parse(text ?? '') as Visit;
    const time = (at: unknown) => typeof at === 'string' && !Number.isNaN(Date.parse(at));
    return time(value.seen) && (value.since === null || time(value.since)) ? { since: value.since, seen: value.seen } : undefined;
  } catch { return undefined; }
}
