import { describe, expect, it } from 'vitest';
import type { ContextResult } from '../types';
import { briefingOf, namedIn } from './briefing';

const answer = (records: [string, string, string][]): ContextResult => {
  const lines = records.map(([, id, summary]) => `- [note] ${summary} (${id})\n`);
  return { items: records.map(([section, id, summary]) => ({ section, id, scope: 's', kind: 'note', summary })), text: lines.join(''), used_chars: Array.from(lines.join('')).length, truncated: false, searched_scopes: ['s'], warnings: [] };
};

describe('a briefing', () => {
  it('says what did not fit and which size would hold it', () => {
    const all = answer([['pinned', 'a', 'Ärger 🙂'], ['pinned', 'b', 'a long one'], ['pinned', 'c', 'x'], ['recent', 'd', 'news']]);
    const { lines, missing, pinned, needs } = briefingOf(answer([['pinned', 'a', 'Ärger 🙂'], ['pinned', 'c', 'x']]), all);
    expect(lines.map((line) => line.text)).toEqual(['- [note] Ärger 🙂 (a)', '- [note] x (c)']);
    expect(lines[0].characters).toBe(21);
    expect(missing.map(({ item }) => item.id)).toEqual(['b', 'd']);
    expect(pinned).toEqual({ total: 3, missing: 1, needs: 21 + 24 + 15 });
    expect(needs).toBe(all.used_chars);
  });

  it('knows the records a warning speaks of', () => {
    const id = '01a2a035-2dad-7633-945e-14a0e705b46c';
    const warnings = [{ code: 'insight_excluded', message: `excluded insight ${id}: needs_review` }, { code: 'other', message: id }];
    expect(namedIn(warnings, 'insight_excluded')).toEqual([id]);
  });
});
