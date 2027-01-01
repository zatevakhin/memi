import { keyName } from '../title';
import type { Match } from '../types';

export type Reason = {
  name: string; says: string;
  /** What it adds to the score; null when the signal did not find this record at all. */
  part: number | null;
  numbers?: string;
};

const place = (rank: number) => {
  const last = rank % 100 > 10 && rank % 100 < 14 ? 0 : rank % 10;
  return `${rank}${['th', 'st', 'nd', 'rd'][last] ?? 'th'}`;
};
const list = (names: string[]) => (names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`);
const short = (value: number) => String(Math.round(value * 1000) / 1000);

/** Why the meaning of a record was not compared. */
function withoutMeaning({ embedding }: Match, all: boolean) {
  if (embedding?.reason === 'type') return 'Not compared: its type is not embedded';
  if (all) return 'Not compared';
  return embedding?.state === 'pending' ? 'Not compared yet: it waits for its embedding' : 'Not among the closest in meaning';
}

/**
 * Why a record ranks where it does, in words, largest part first. `without` names signals that took no part
 * in the whole search, which is something else than a signal that did not find this record.
 */
export function reasonsOf(match: Match, without: string[] = []): Reason[] {
  const { explain, parts } = match;
  const { keyword, semantic, activation, weights } = explain;
  const found = [...explain.topics.map((topic) => `the topic ${topic}`), ...explain.entities.map(keyName)];
  const reasons: Reason[] = [
    keyword.rank === null
      ? { name: 'Words', says: without.includes('keyword') ? 'Not compared' : 'Your words are not in it', part: null }
      : { name: 'Words', says: `Your words are in it, ${place(keyword.rank)} best match`, part: parts.keyword, numbers: `rank ${keyword.rank}, score ${short(keyword.score ?? 0)}` },
    semantic.rank === null
      ? { name: 'Meaning', says: withoutMeaning(match, without.includes('semantic')), part: null }
      : { name: 'Meaning', says: `${Math.round((semantic.similarity ?? 0) * 100)} % alike, ${place(semantic.rank)} closest`, part: parts.semantic, numbers: `rank ${semantic.rank}, similarity ${short(semantic.similarity ?? 0)}` },
    found.length
      ? { name: 'Names', says: `Your words name ${list(found)}`, part: parts.structured }
      : { name: 'Names', says: 'Your words name none of its topics or entities', part: null },
    { name: 'Importance', says: `Its importance is ${short(match.importance)} of 1`, part: parts.importance, numbers: `weight ${short(weights.importance)}` },
    { name: 'Use', says: activation.uses === 1 ? 'Used once' : `Used ${activation.uses} times`, part: parts.activation, numbers: `activation ${short(activation.value)}, weight ${short(weights.activation)}` },
    { name: 'Pinned', says: match.pinned ? 'It is pinned' : 'It is not pinned', part: parts.pinned, numbers: `weight ${short(weights.pinned)}` },
  ];
  return reasons.sort((a, b) => (b.part ?? -1) - (a.part ?? -1));
}

/** The words of a query worth pointing out: the short ones stand everywhere. */
function wordsOf(query: string) {
  const all = [...new Set(query.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [])].sort((a, b) => b.length - a.length);
  const long = all.filter((word) => word.length > 3);
  return long.length ? long : all;
}
const finderOf = (query: string) => {
  const words = wordsOf(query);
  return words.length ? new RegExp(`(?<![\\p{L}\\p{N}])(${words.join('|')})[\\p{L}\\p{N}]*`, 'giu') : undefined;
};

/** The place in a text where the query's words stand, for a line of a list; undefined when they do not. */
export function excerptOf(text: string, query: string): string | undefined {
  const flat = text.replace(/\s+/g, ' ').trim();
  const at = finderOf(query)?.exec(flat)?.index;
  if (at === undefined) return undefined;
  if (at < 60) return flat.slice(0, 300);
  const start = flat.indexOf(' ', at - 40) + 1;
  return `\u2026 ${flat.slice(start, start + 300)}`;
}

export type Piece = { text: string; hit: boolean };

/** A text cut where a word of the query, or the start of a longer one, stands. */
export function piecesOf(text: string, query: string): Piece[] {
  const finder = finderOf(query);
  if (!finder) return [{ text, hit: false }];
  const pieces: Piece[] = [];
  let at = 0;
  for (const found of text.matchAll(finder)) {
    if (found.index > at) pieces.push({ text: text.slice(at, found.index), hit: false });
    pieces.push({ text: found[0], hit: true });
    at = found.index + found[0].length;
  }
  if (at < text.length) pieces.push({ text: text.slice(at), hit: false });
  return pieces;
}
