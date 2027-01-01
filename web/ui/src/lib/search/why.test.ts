import { describe, expect, it } from 'vitest';
import type { Match } from '../types';
import { excerptOf, piecesOf, reasonsOf } from './why';

const match = (more: object = {}, parts: object = {}): Match => ({
  importance: 0.5, pinned: false, score: 0.5,
  parts: { keyword: 0.4, semantic: 0.1, structured: 0, importance: 0.07, activation: 0, pinned: 0, ...parts },
  explain: { keyword: { rank: 2, score: -3.21 }, semantic: { rank: 11, similarity: 0.713 }, topics: [], entities: [], activation: { uses: 1, value: 0 }, weights: { importance: 0.15, activation: 0.1, pinned: 0.05 }, ...more },
} as unknown as Match);
const by = (reasons: ReturnType<typeof reasonsOf>) => Object.fromEntries(reasons.map((reason) => [reason.name, reason]));

describe('why a result ranks here', () => {
  it('names each signal, the largest part first', () => {
    const reasons = reasonsOf(match());
    expect(reasons[0]).toEqual({ name: 'Words', says: 'Your words are in it, 2nd best match', part: 0.4, numbers: 'rank 2, score -3.21' });
    expect(by(reasons).Meaning.says).toBe('71 % alike, 11th closest');
  });

  it('tells an absent signal from a part of zero', () => {
    const reasons = by(reasonsOf(match({ keyword: { rank: null }, semantic: { rank: null } }), ['semantic']));
    expect([reasons.Words.part, reasons.Words.says]).toEqual([null, 'Your words are not in it']);
    expect([reasons.Meaning.part, reasons.Meaning.says]).toEqual([null, 'Not compared']);
    expect([reasons.Use.part, reasons.Use.says]).toEqual([0, 'Used once']);
  });

  it('tells a type without embeddings from an embedding that is still to come', () => {
    const says = (embedding: object, without: string[] = []) => by(reasonsOf({ ...match({ semantic: { rank: null } }), embedding } as Match, without)).Meaning.says;
    expect(says({ state: 'disabled', reason: 'type' })).toBe('Not compared: its type is not embedded');
    expect(says({ state: 'disabled', reason: 'type' }, ['semantic'])).toBe('Not compared: its type is not embedded');
    expect(says({ state: 'pending' })).toBe('Not compared yet: it waits for its embedding');
    expect(says({ state: 'embedded' })).toBe('Not among the closest in meaning');
  });

  it('names what the words name', () => {
    expect(by(reasonsOf(match({ topics: ['bread'], entities: ['person:ada', 'site:mill'] }, { structured: 0.2 }))).Names.says).toBe('Your words name the topic bread, ada and mill');
  });
});

describe('words of a query', () => {
  it('are marked where they start a word, short ones only when there are no others', () => {
    expect(piecesOf('Ovens in the coven', 'the oven').filter((piece) => piece.hit).map((piece) => piece.text)).toEqual(['Ovens']);
    expect(piecesOf('a.b (c)', '.*').every((piece) => !piece.hit)).toBe(true);
  });

  it('are found in a long text', () => {
    const text = `${'filler '.repeat(40)}the kiln is cold`;
    expect(excerptOf(text, 'kiln')).toMatch(/^\u2026 .*the kiln is cold$/);
    expect(excerptOf(text, 'boat')).toBeUndefined();
  });
});
