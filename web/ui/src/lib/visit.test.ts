import { describe, expect, it } from 'vitest';
import { continueVisit, parseVisit, VISIT_GAP } from './visit';

const at = (minutes: number) => new Date(Date.UTC(2030, 0, 1, 12, minutes));

describe('a visit', () => {
  it('starts without a past, keeps its start while in use and moves on after a break', () => {
    const first = continueVisit(undefined, at(0));
    expect(first).toEqual({ since: null, seen: at(0).toISOString() });
    const later = continueVisit(continueVisit(first, at(20)), at(45));
    expect(later.since).toBeNull();
    const second = continueVisit(later, new Date(at(45).getTime() + VISIT_GAP));
    expect(second.since).toBe(at(45).toISOString());
    expect(continueVisit(second, at(90)).since).toBe(at(45).toISOString());
  });

  it('ignores what it cannot read', () => {
    for (const text of [null, '', '{}', '{"since":1,"seen":"x"}', '[]']) expect(parseVisit(text)).toBeUndefined();
    const visit = { since: null, seen: at(0).toISOString() };
    expect(parseVisit(JSON.stringify(visit))).toEqual(visit);
  });
});
