import { describe, expect, it } from 'vitest';
import { SLOTS, assignMarks, looseMark, slotOf } from './marks';

const invented = Array.from({ length: 40 }, (_, n) => `${'abcde'[n % 5]}${'xyz'[n % 3]}-${n}`);

describe('marks', () => {
  it('depend on the names alone, not on their order', () => {
    expect([...assignMarks(invented)]).toEqual([...assignMarks([...invented].reverse())]);
  });

  it('prefer the slot of the hash and share colours evenly', () => {
    const marks = assignMarks(invented);
    const uses = Array.from({ length: SLOTS }, (_, slot) => [...marks.values()].filter((mark) => mark.slot === slot).length);
    expect(Math.max(...uses) - Math.min(...uses)).toBeLessThanOrEqual(1);
    expect(assignMarks(['solo']).get('solo')).toEqual({ slot: slotOf('solo'), letter: 'S' });
  });

  it('give each kind and type its own colour before entity types get one', () => {
    const [records, entities] = [invented.slice(0, SLOTS), invented.slice(SLOTS)];
    const marks = assignMarks(records, entities);
    expect(new Set(records.map((name) => marks.get(name)!.slot)).size).toBe(SLOTS);
    for (const name of records) expect(marks.get(name)!.slot).toBe(assignMarks(records).get(name)!.slot);
    expect(assignMarks(['same'], ['same']).size).toBe(1);
  });

  it('tell names of one colour apart by their letters', () => {
    const same = Array.from({ length: 60 }, (_, n) => `aa${n % 7}${n}`);
    for (const names of [invented, same]) {
      const seen = [...assignMarks(names).values()].map((mark) => `${mark.slot}${mark.letter}`);
      expect(new Set(seen).size).toBe(names.length);
    }
  });

  it('have a letter for names without one', () => {
    expect(looseMark('--').letter).toBe('?');
    expect(looseMark('élan').letter).toBe('É');
  });
});
