import type { Change, Recent } from '../types';

/** Changes, oldest first, and the time since which none is missing; null when none ever was. */
export type Known = { events: Change[]; coversFrom: string | null };

/**
 * What a new connection says, put after what the page knows. When the two do not meet, the new events take the
 * place of the old ones, and `gap` is the time after which some may be missing.
 */
export function join(known: Known, { events, covers_from }: Recent): Known & { gap?: string } {
  const last = known.events.at(-1);
  const next = { events, coversFrom: covers_from };
  if (!last) return next;
  const newest = events.at(-1);
  const meet = covers_from === null || covers_from < last.time || events[0]?.seq <= last.seq;
  // A lower number than the last one is of another store.
  if (!meet || (newest ? newest.seq < last.seq : covers_from === null)) return { ...next, gap: last.time };
  return { events: [...known.events, ...events.filter((event) => event.seq > last.seq)], coversFrom: known.coversFrom };
}
