import { describe, expect, it } from 'vitest';
import { BULK, boxOf, decodeMap, fit, nearest, pan, toLayout, toScreen, towards, umapUnavailable, zoom, type MapResponse } from './projection';

const encode = (values: number[], integers = false) => {
  const view = new DataView(new ArrayBuffer(values.length * 4));
  values.forEach((value, n) => (integers ? view.setUint32(n * 4, value, true) : view.setFloat32(n * 4, value, true)));
  return btoa(String.fromCharCode(...new Uint8Array(view.buffer)));
};
const row = (id: string) => ({ id, scope: 's', kind: 'k', type: null, state: 'live', summary: id });
const response = (more: Partial<MapResponse> = {}): MapResponse => ({
  rows: [row('a'), row('b')], component_dim: 3, xy_f32le: encode([1, 2, 3, 4]), components_f32le: encode([1, 2, 0, 3, 4, 0]),
  terms: ['kiln'], row_terms_u32le: encode([0], true), row_term_starts_u32le: encode([0, 1, 1], true), ...more,
});
const size = { width: 800, height: 600 };

describe('the map', () => {
  it('is decoded, or refused when it does not match its records', () => {
    const map = decodeMap(response({ query_xy_f32le: encode([5, 6]) }));
    expect([...map.x, ...map.y]).toEqual([1, 3, 2, 4]);
    expect(map.query).toEqual({ x: 5, y: 6 });
    for (const wrong of [{ xy_f32le: encode([1, 2]) }, { components_f32le: encode([1]) }, { xy_f32le: encode([1, 2, 3, NaN]) }, { row_term_starts_u32le: encode([0], true) }]) expect(() => decodeMap(response(wrong))).toThrow();
    expect(umapUnavailable(map)).toMatch(/at least 4/);
  });

  it('first shows the bulk of the points, or all of them', () => {
    const x = Float32Array.from({ length: 200 }, (_, n) => (n < 2 ? 1000 : n / 200));
    const y = Float32Array.from({ length: 200 }, (_, n) => (n < 2 ? 1000 : (n * 7 % 200) / 200));
    const across = (view: ReturnType<typeof fit>) => toScreen(view, size, 1, 0).x - toScreen(view, size, 0, 0).x;
    expect(across(fit(boxOf(x, y, BULK), size))).toBeGreaterThan(400);
    const all = fit(boxOf(x, y), size);
    for (const n of [0, 5, 199]) { const at = toScreen(all, size, x[n], y[n]); expect(at.x > 0 && at.x < 800 && at.y > 0 && at.y < 600).toBe(true); }
    expect(Number.isFinite(fit({ x0: 1, y0: 1, x1: 1, y1: 1 }, size).scale)).toBe(true);
  });

  it('keeps what is under the pointer while it moves', () => {
    const view = { x: 1, y: 2, scale: 10 };
    const under = toLayout(view, size, 100, 50);
    const near = toScreen(zoom(view, size, { x: 100, y: 50 }, 2, 10), size, under.x, under.y);
    expect([near.x, near.y].map(Math.round)).toEqual([100, 50]);
    const moved = toScreen(pan(view, 30, -20), size, under.x, under.y);
    expect([moved.x, moved.y].map(Math.round)).toEqual([130, 30]);
  });

  it('finds records by pointer and by arrow', () => {
    const layout = { x: Float32Array.from([0, 5, 9, 0]), y: Float32Array.from([0, 1, 0, 7]) };
    const view = { x: 0, y: 0, scale: 10 };
    expect(nearest(layout, view, size, { x: 452, y: 291 }, 8)).toBe(1);
    expect(nearest(layout, view, size, { x: 470, y: 260 }, 8)).toBe(-1);
    expect(towards(layout, { x: 0, y: 0 }, 1, 0)).toBe(1);
    expect(towards(layout, { x: 0, y: 0 }, 1, 0, (row) => row !== 1)).toBe(2);
    expect(towards(layout, { x: 0, y: 0 }, 0, 1)).toBe(3);
    expect(towards(layout, { x: 9, y: 0 }, 1, 0)).toBe(-1);
  });
});
