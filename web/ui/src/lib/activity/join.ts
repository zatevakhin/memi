import type { Change, Recent } from '../types';

/** Changes, oldest first, and the time since which none is missing; null when none ever was. */
export type Known = { events: Change[]; coversFrom: string | null };

/**
 * Resume after the server's cursor, which can be ahead of the last visible event.
 * Do not retain old enrichment when the server reports a privacy reset.
 */
export function join(known: Known, { events, covers_from, expired, reset }: Recent): Known & { gap?: string } {
  if (expired || reset) return { events, coversFrom: covers_from, gap: expired ? known.events.at(-1)?.time : undefined };
  return { events: [...known.events, ...events], coversFrom: known.events.length ? known.coversFrom : covers_from };
}
