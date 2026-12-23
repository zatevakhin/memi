import type { ContextItem, ContextResult } from '../types';

/** What the server takes when nobody says how much (`ContextRequest::budget`), and more than any store needs. */
export const DEFAULT = 4000;
export const EVERYTHING = 4_294_967_295;

/** One record and its line of the text, exactly as an agent reads it. */
export type Line = { item: ContextItem; text: string; characters: number };
export type Briefing = {
  lines: Line[];
  /** What would follow if there were room, in that order. */
  missing: Line[];
  /** The characters that hold every pinned record, and those that hold everything. */
  pinned: { total: number; missing: number; needs: number };
  needs: number;
};

const linesOf = ({ items, text }: ContextResult): Line[] => {
  const lines = text.split('\n');
  return items.map((item, n) => ({ item, text: lines[n], characters: Array.from(lines[n]).length + 1 }));
};

/** `all` is the answer to the same question with room for everything. */
export function briefingOf(answer: ContextResult, all: ContextResult): Briefing {
  const there = new Set(answer.items.map((item) => item.id));
  const every = linesOf(all);
  // Pinned records come first, so their lines are all that has to fit.
  const pinned = every.filter(({ item }) => item.section === 'pinned');
  return {
    lines: linesOf(answer), missing: every.filter(({ item }) => !there.has(item.id)), needs: all.used_chars,
    pinned: { total: pinned.length, missing: pinned.filter(({ item }) => !there.has(item.id)).length, needs: pinned.reduce((sum, line) => sum + line.characters, 0) },
  };
}

const UUID = /[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/g;
/** The records the warnings of one code speak of. */
export const namedIn = (warnings: ContextResult['warnings'], code: string) => [...new Set(warnings.filter((one) => one.code === code).flatMap((one) => one.message.match(UUID) ?? []))];
