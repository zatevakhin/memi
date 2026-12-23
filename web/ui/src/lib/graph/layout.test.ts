import { describe, expect, it } from 'vitest';
import { fan, MIDDLE, ROW } from './fan';
import { GAP, layout, overlap, placeNames, placeOne, rectOf, type Box, type Named, type Tie } from './layout';

/** Numbers that look random and are the same in every run. */
function numbers(seed: number) {
  let state = seed;
  return () => { state = Math.imul(state ^ (state >>> 15), 0x2c1b3c6d) + 0x6d2b79f5 | 0; return ((state ^ (state >>> 13)) >>> 0) / 2 ** 32; };
}

function store(seed: number, size: number) {
  const next = numbers(seed);
  const boxes: Box[] = Array.from({ length: size }, (_, n) => ({ id: `g${n}`, w: 60 + Math.floor(next() * 190), h: 30, loop: next() < 0.2 }));
  const ties: Tie[] = Array.from({ length: size * 2 }, () => ({ a: `g${Math.floor(next() * size)}`, b: `g${Math.floor(next() * size)}`, weight: next() }));
  const lines: Named[] = ties.map((tie, n) => ({ id: `l${n}`, a: tie.a, b: tie.b, w: 40 + Math.floor(next() * 120), h: 18 }));
  return { boxes, ties, lines };
}

const pairs = <T>(items: T[]) => items.flatMap((a, n) => items.slice(n + 1).map((b) => [a, b] as const));
const views = [[1100, 850], [700, 700], [366, 430]];

describe('the picture of a store', () => {
  it('has no overlapping badges or names, at any size, with long names', () => {
    for (const [width, height] of views) for (let seed = 1; seed <= 25; seed++) {
      const { boxes, ties, lines } = store(seed, width < 400 ? 5 + (seed % 3) : 6 + (seed % 14));
      const at = layout(boxes, ties, width, height);
      const badges = boxes.map((box) => rectOf(box, at.get(box.id)!));
      const names = placeNames(lines, boxes, at);
      const labels = lines.flatMap((line) => { const p = names.get(line.id); return p ? [{ x0: p.x - line.w / 2, x1: p.x + line.w / 2, y0: p.y - 9, y1: p.y + 9 }] : []; });
      expect(pairs(badges).filter(([a, b]) => overlap(a, b, GAP - 0.1)), `${width}, seed ${seed}`).toEqual([]);
      expect(pairs([...badges, ...labels]).filter(([a, b]) => overlap(a, b)), `${width}, seed ${seed}`).toEqual([]);
    }
  });

  it('is the same every time, whatever order the server answers in', () => {
    const { boxes, ties } = store(7, 14);
    const once = layout(boxes, ties, 1100, 850);
    expect([...layout(boxes, ties, 1100, 850)]).toEqual([...once]);
    const again = layout([...boxes].reverse(), ties, 1100, 850);
    for (const [id, point] of once) expect(again.get(id)).toEqual(point);
  });

  it('stays inside when there is room', () => {
    const { boxes, ties } = store(3, 12);
    for (const [id, point] of layout(boxes, ties, 1100, 850)) {
      const rect = rectOf(boxes.find((box) => box.id === id)!, point);
      expect(rect.x0 >= 0 && rect.y0 >= 0 && rect.x1 <= 1100 && rect.y1 <= 850).toBe(true);
    }
  });

  it('takes one more badge without moving the others', () => {
    const { boxes, ties } = store(5, 12);
    const at = layout(boxes, ties, 1100, 850);
    const before = JSON.stringify([...at]);
    const more: Box = { id: 'new', w: 180, h: 30 };
    const point = placeOne(more, boxes, at, [{ a: 'new', b: 'g1', weight: 1 }], 1100, 850);
    expect(JSON.stringify([...at])).toBe(before);
    expect(boxes.some((box) => overlap(rectOf(more, point), rectOf(box, at.get(box.id)!)))).toBe(false);
  });
});

describe('the neighbours of a member', () => {
  it('each have a row of their own, and what does not fit is counted', () => {
    for (const [width, height] of views) for (const sizes of [[1], [100], [3, 1, 40, 2], Array.from({ length: 30 }, (_, n) => n + 1)]) {
      const bunches = sizes.map((size, n) => ({ id: `b${n}`, items: Array.from({ length: size }, (_, item) => `${n}-${item}`), beyond: n % 2 }));
      const picture = fan(bunches, width, height);
      for (const [a, b] of pairs(picture.rows)) if (a.side === b.side) expect(Math.abs(a.at.y - b.at.y)).toBeGreaterThanOrEqual(ROW);
      // Both columns stay inside and clear of the middle.
      if (width >= 620) for (const row of picture.rows) {
        const [x0, x1] = [row.at.x, row.at.x + picture.room];
        expect(x0 >= 0 && x1 <= width && (row.side === 1 ? x0 > width / 2 + MIDDLE / 2 : x1 < width / 2 - MIDDLE / 2)).toBe(true);
      }
      bunches.forEach((bunch) => {
        const rows = picture.rows.filter((row) => row.bunch === bunch.id);
        const more = rows.reduce((sum, row) => sum + (row.kind === 'more' ? row.count : 0), 0);
        expect(rows.filter((row) => row.kind === 'item').length + more).toBe(bunch.items.length + bunch.beyond);
        expect(rows.some((row) => row.kind === 'item')).toBe(true);
      });
      expect(fan(bunches, width, height)).toEqual(picture);
      // Four more nodes move no column, and have a place of their own.
      const more = fan(bunches, width, height, 4);
      if (width >= 620) expect(more.rows.map((row) => row.at.x)).toEqual(picture.rows.map((row) => row.at.x));
      for (const [a, b] of pairs(more.single)) expect(Math.abs(a.y - b.y)).toBeGreaterThanOrEqual(ROW);
      for (const { x, y } of more.single) {
        expect(y > more.middle.y + ROW && y + ROW / 2 <= more.height).toBe(true);
        if (width >= 620) expect(x).toBe(width / 2);
        else expect(more.rows.every((row) => row.at.y + ROW <= y)).toBe(true);
      }
    }
  });
});
