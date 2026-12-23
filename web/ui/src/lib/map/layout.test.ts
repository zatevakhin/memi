import { describe, expect, it } from 'vitest';
import { carry, into, layOut } from './layout';
import type { Projection } from './projection';

/** Records with an embedding of two numbers, which are also their PCA. */
function projection(points: [string, number, number][]): Projection {
  const rows = points.map(([id]) => ({ id, scope: 's', kind: 'k', type: null, state: 'live', summary: id }));
  return {
    rows, dim: 2, components: Float32Array.from(points.flatMap(([, a, b]) => [a, b])), x: Float32Array.from(points, ([, a]) => a), y: Float32Array.from(points, ([, , b]) => b),
    terms: [], rowTerms: new Uint32Array(), rowTermStarts: new Uint32Array(points.length + 1),
  };
}
const left = Array.from({ length: 6 }, (_, n): [string, number, number] => [`l${n}`, -10 + n / 10, n / 10]);
const right = Array.from({ length: 6 }, (_, n): [string, number, number] => [`r${n}`, 10 + n / 10, n / 10]);
const none = new Set<string>();
const before = projection([...left, ...right]);
/** Not the PCA itself, as with UMAP: left is above, right below. */
const layout = layOut(before, { x: before.y, y: before.x.map((x) => -x) });
const at = (from: typeof layout, id: string) => { const row = from.rows.findIndex((one) => one.id === id); return [from.x[row], from.y[row]]; };

it('has a place for every record, and regions and names of the current ones only', () => {
  const cloud = (at: number, word: number, state: string) => Array.from({ length: 40 }, (_, n) => ({ x: at + Math.sin(n * 12.9898) * 0.6, y: Math.cos(n * 78.233) * 0.6, word, state }));
  const all = [...cloud(0, 0, 'live'), ...cloud(10, 1, 'live'), ...cloud(20, 2, 'expired')];
  const from: Projection = {
    ...projection(all.map(({ x, y }, n) => [String(n), x, y])),
    terms: ['kiln', 'rowing', 'tax'], rowTerms: Uint32Array.from(all, ({ word }) => word), rowTermStarts: Uint32Array.from({ length: all.length + 1 }, (_, n) => n),
  };
  from.rows.forEach((row, n) => { row.state = all[n].state; });
  const made = layOut(from);
  expect([made.rows.length, made.x.length]).toEqual([120, 120]);
  expect(made.all.x1).toBeGreaterThan(19);
  expect([...new Set(made.regions.map(({ text }) => text))].sort()).toEqual(['kiln', 'rowing']);
  expect(made.shades.flat().every((polygon) => polygon.every((value, n) => n % 2 || value < 15))).toBe(true);
});

describe('a layout with later records', () => {
  it('puts a new one beside its neighbours and moves no other', () => {
    // The axes have turned round, as they may with every new record.
    const next = projection([['new', -9.8, 0.2], ...[...right, ...left]].map(([id, a, b]) => [id as string, -(a as number), b as number]));
    const after = carry(layout, before, next, none, none);
    for (const { id } of before.rows) expect(at(after, id)).toEqual(at(layout, id));
    expect(Math.abs(at(after, 'new')[1] - 10)).toBeLessThan(1.5);
    expect(after.added).toBe(1);
    expect(after.bulk).toEqual(layout.bulk);
  });

  it('moves a changed one only when it has other neighbours', () => {
    const same = carry(layout, before, projection([...left, ...right]), new Set(['l1']), none);
    expect(at(same, 'l1')).toEqual(at(layout, 'l1'));
    const moved = carry(layout, before, projection([left[0], ['l1', 10.2, 0.2], ...left.slice(2), ...right]), new Set(['l1']), none);
    expect(at(moved, 'l1')[1]).toBeLessThan(-8);
    expect(moved.added).toBe(0);
  });

  it('keeps a record whose new embedding is on its way and drops one that is gone', () => {
    const after = carry(layout, before, projection([...left.slice(2), ...right]), none, new Set(['l0']));
    expect(at(after, 'l0')).toEqual(at(layout, 'l0'));
    expect(after.rows.some(({ id }) => id === 'l1')).toBe(false);
  });

  it('finds the place of a point of the later axes', () => {
    const next = projection([...left, ...right].map(([id, a, b]) => [id, 2 * b + 1, -a]));
    // What was at (3, 4) is at (9, -3) on the later axes, and at (4, -3) on screen.
    const point = into(layout, next, { x: 9, y: -3 })!;
    expect(point.x).toBeCloseTo(4, 3);
    expect(point.y).toBeCloseTo(-3, 3);
  });

  it('lays out anew where there is nothing to stand beside', () => {
    const few = projection(left.slice(0, 2));
    expect(carry(layOut(few), few, before, none, none).added).toBe(0);
  });
});
