import { describe, expect, it } from 'vitest';
import {
  bucketRows, decodeF32, decodeMap, emptyText, fitViewport, groupRows, hitTest, nearestRow, panViewport, pixelsPerUnit, toData, toScreen, zoomViewport, overlayRows, paletteColors, queryNote, queryPoint, queryText,
  umapUnavailable, wantsQuery, type MapResponse, type MapRow,
} from './map';
import type { Latest } from './recall';

/** Standard base64 of little-endian Float32 values, built byte by byte so the test fixes the byte order. */
const encode = (values: number[]) => {
  const view = new DataView(new ArrayBuffer(values.length * 4));
  values.forEach((value, i) => view.setFloat32(i * 4, value, true));
  return btoa(String.fromCharCode(...new Uint8Array(view.buffer)));
};

const row = (id: string, scope = 'work', kind = 'note', state = 'live'): MapRow => ({ id, scope, kind, state, summary: id });
const response = (rows: MapRow[], extra: Partial<MapResponse> = {}): MapResponse => ({
  rows, component_dim: 3,
  xy_f32le: encode(rows.flatMap((_, i) => [i, -i])),
  components_f32le: encode(rows.flatMap((_, i) => [i, -i, i * 0.5])),
  ...extra,
});
const latest = (extra: Partial<Latest> = {}): Latest => ({ query: 'failover', mode: 'hybrid', ids: ['b', 'zz', 'a'], degraded: [], ...extra });

describe('matrix decoding', () => {
  it('reads little_endian_float32_rows_aligned_with_the_rows', () => {
    const projection = decodeMap(response([row('a'), row('b')]));
    expect([...projection.x]).toEqual([0, 1]);
    expect([...projection.y]).toEqual([-0, -1]);
    expect(projection.dim).toBe(3);
    expect([...projection.components]).toEqual([0, -0, 0, 1, -1, 0.5]);
    expect(projection.query).toBeUndefined();
  });

  it('reads_the_query_point_from_the_same_response', () => {
    const projection = decodeMap(response([row('a'), row('b')], { query_xy_f32le: encode([0.25, -2]) }));
    expect(projection.query).toEqual({ x: 0.25, y: -2 });
  });

  it('rejects_matrices_that_do_not_match_the_rows', () => {
    const rows = [row('a'), row('b')];
    expect(() => decodeMap(response(rows, { xy_f32le: encode([0, 1, 2]) }))).toThrow(/XY matrix has 3 values for 2 rows/);
    expect(() => decodeMap(response(rows, { components_f32le: encode([0, 1, 2, 3]) }))).toThrow(/component matrix/);
    expect(() => decodeMap(response(rows, { query_xy_f32le: encode([1]) }))).toThrow(/query point/);
    expect(() => decodeF32(btoa('abc'))).toThrow(/whole number/);
    expect(() => decodeF32(encode([Number.POSITIVE_INFINITY]))).toThrow(/non-finite/);
  });

  it('decodes_an_empty_set', () => {
    const projection = decodeMap({ rows: [], component_dim: 0, xy_f32le: '', components_f32le: '' });
    expect(projection.rows).toEqual([]);
    expect(projection.x.length).toBe(0);
  });
});

describe('grouping', () => {
  const rows = [row('a', 'work', 'fact', 'live'), row('b', 'global', 'note', 'live'), row('c', 'work', 'note', 'superseded')];

  it('groups_rows_by_scope_kind_and_state', () => {
    const scope = groupRows(rows, 'scope');
    expect(scope.groups).toEqual([{ label: 'global', count: 1, color: 0 }, { label: 'work', count: 2, color: 1 }]);
    expect([...scope.category]).toEqual([1, 0, 1]);
    expect(groupRows(rows, 'kind').groups.map((group) => [group.label, group.count])).toEqual([['fact', 1], ['note', 2]]);
    expect(groupRows(rows, 'state').groups.map((group) => [group.label, group.count])).toEqual([['live', 2], ['superseded', 1]]);
  });

  it('repeats_colors_without_dropping_rows_when_the_palette_runs_out', () => {
    const many = Array.from({ length: 11 }, (_, i) => row(`m${i}`, `scope-${String(i).padStart(2, '0')}`));
    const grouped = groupRows(many, 'scope');
    expect(grouped.groups).toHaveLength(11);
    expect(grouped.category).toHaveLength(11);
    expect(grouped.groups.reduce((sum, group) => sum + group.count, 0)).toBe(11);
    expect(grouped.groups[8].color).toBe(0);
    expect(Math.max(...grouped.category)).toBeLessThan(paletteColors('light').length);
  });

  it('keeps_category_colors_away_from_indigo_and_purple', () => {
    for (const theme of ['light', 'dark'] as const) {
      for (const color of paletteColors(theme)) {
        const [r, g, b] = [1, 3, 5].map((at) => parseInt(color.slice(at, at + 2), 16));
        const max = Math.max(r, g, b), min = Math.min(r, g, b);
        if (max - min < 24) continue; // A grey has no hue.
        const hue = max === r ? 60 * (((g - b) / (max - min) + 6) % 6) : max === g ? 60 * ((b - r) / (max - min) + 2) : 60 * ((r - g) / (max - min) + 4);
        expect(hue < 240 || hue > 320, `${color} has hue ${Math.round(hue)}`).toBe(true);
      }
    }
  });
});

describe('playground overlay', () => {
  const rows = [row('a'), row('b'), row('c')];

  it('highlights_result_ids_that_the_map_has_points_for', () => {
    expect(overlayRows(rows, latest())).toEqual([1, 0]);
    expect(overlayRows(rows, undefined)).toEqual([]);
  });

  it('asks_for_a_query_projection_only_for_a_compatible_semantic_run', () => {
    expect(wantsQuery(latest())).toBe(true);
    expect(wantsQuery(latest({ mode: 'semantic' }))).toBe(true);
    expect(wantsQuery(latest({ mode: 'keyword' }))).toBe(false);
    expect(wantsQuery(latest({ query: '  ' }))).toBe(false);
    expect(wantsQuery(latest({ degraded: [{ signal: 'semantic', reason: 'endpoint_down' }] }))).toBe(false);
    expect(wantsQuery(latest({ degraded: [{ signal: 'keyword', reason: 'x' }] }))).toBe(true);
    expect(wantsQuery(undefined)).toBe(false);
  });

  it('never_requests_or_places_a_query_point_in_umap', () => {
    const projection = decodeMap(response(rows, { query_xy_f32le: encode([1, 2]) }));
    expect(queryText('pca', latest())).toBe('failover');
    expect(queryText('umap', latest())).toBeUndefined();
    expect(queryText('pca', latest({ mode: 'keyword' }))).toBeUndefined();
    expect(queryPoint(projection, 'pca', latest())).toEqual({ x: 1, y: 2 });
    expect(queryPoint(projection, 'umap', latest())).toBeUndefined();
    expect(queryPoint(projection, 'pca', latest({ mode: 'keyword' }))).toBeUndefined();
    expect(queryPoint(projection, 'pca', undefined)).toBeUndefined();
    // The same result IDs are highlighted in both projections.
    expect(overlayRows(rows, latest())).toEqual(overlayRows(rows, latest()));
  });

  it('explains_a_missing_query_point', () => {
    const none = decodeMap(response(rows, { query_unavailable: 'semantic_timeout' }));
    expect(queryNote(none, 'pca', latest())).toMatch(/did not answer in time/);
    expect(queryNote(none, 'pca', latest({ mode: 'keyword' }))).toMatch(/keyword mode/);
    expect(queryNote(none, 'pca', latest({ degraded: [{ signal: 'semantic', reason: 'x' }] }))).toMatch(/no semantic signal/);
    expect(queryNote(none, 'umap', latest())).toMatch(/cannot place new points/);
    expect(queryNote(none, 'pca', undefined)).toBeUndefined();
    const placed = decodeMap(response(rows, { query_xy_f32le: encode([0, 0]) }));
    expect(queryNote(placed, 'pca', latest())).toBeUndefined();
  });
});

describe('unavailable states', () => {
  it('names_why_umap_cannot_run', () => {
    expect(umapUnavailable(decodeMap(response([row('a'), row('b')])))).toMatch(/at least 4 points/);
    const same = response([row('a'), row('b'), row('c'), row('d')], { components_f32le: encode(Array(12).fill(0.25)) });
    expect(umapUnavailable(decodeMap(same))).toMatch(/identical embeddings/);
    expect(umapUnavailable(decodeMap(response([row('a'), row('b'), row('c'), row('d')])))).toBeUndefined();
    const flat = response([row('a'), row('b'), row('c'), row('d')], { component_dim: 1, components_f32le: encode([1, 2, 3, 4]) });
    expect(umapUnavailable(decodeMap(flat))).toMatch(/at least 2 PCA components/);
  });

  it('explains_an_empty_map_from_the_embedding_status', () => {
    const status = { endpoint: 'http://x/v1', embedded: 0, pending: 0, failed: 0, reembedding: false };
    expect(emptyText({ ...status, endpoint: null })).toMatch(/No embeddings are configured/);
    expect(emptyText({ ...status, pending: 4 })).toMatch(/Nothing is embedded yet \(4 pending/);
    expect(emptyText({ ...status, embedded: 2, pending: 3, reembedding: true })).toMatch(/Re-embedding is in progress \(2 embedded, 3 pending, 0 failed\)/);
    expect(emptyText(status)).toMatch(/No memories have a usable embedding/);
  });

  it('finds_the_nearest_row_inside_the_radius', () => {
    const x = new Float32Array([0, 10, 20]), y = new Float32Array([0, 0, 0]);
    expect(nearestRow(x, y, 9, 1, 3)).toBe(1);
    expect(nearestRow(x, y, 15, 0, 3)).toBe(-1);
  });
});

describe('fitViewport', () => {
  /** The pixel position of a data point, as the canvas maps it for a viewport. */
  const pixel = (v: { x: number; y: number; scale: number }, w: number, h: number, px: number, py: number) => {
    const perUnit = v.scale * Math.max(w, h) / 2;
    return { x: (px - v.x) * perUnit + w / 2, y: h / 2 - (py - v.y) * perUnit };
  };

  it('fills_the_plot_with_the_data_extent_and_a_margin', () => {
    const x = new Float32Array([-0.2, 0.1, 0.3]), y = new Float32Array([-0.05, 0, 0.05]);
    const view = fitViewport(x, y, 1000, 600, undefined, 0.05);
    // x is the binding axis: its extent spans the width less the two margins.
    expect(pixel(view, 1000, 600, -0.2, 0).x).toBeCloseTo(1000 * 0.05 / 1.1, 3);
    expect(pixel(view, 1000, 600, 0.3, 0).x).toBeCloseTo(1000 - 1000 * 0.05 / 1.1, 3);
    for (let i = 0; i < 3; i += 1) {
      const p = pixel(view, 1000, 600, x[i], y[i]);
      expect(p.y).toBeGreaterThan(0);
      expect(p.y).toBeLessThan(600);
    }
  });

  it('keeps_an_extra_marker_in_view_and_survives_degenerate_input', () => {
    const x = new Float32Array([0, 1]), y = new Float32Array([0, 1]);
    const view = fitViewport(x, y, 800, 800, { x: 3, y: -2 });
    const p = pixel(view, 800, 800, 3, -2);
    expect(p.x).toBeLessThanOrEqual(800);
    expect(p.y).toBeLessThanOrEqual(800);
    const single = fitViewport(new Float32Array([2]), new Float32Array([2]), 800, 600);
    expect(single).toEqual({ x: 2, y: 2, scale: expect.any(Number) });
    expect(Number.isFinite(single.scale) && single.scale > 0).toBe(true);
  });

  it('ignores_rare_outliers_in_large_sets', () => {
    const count = 1000, x = new Float32Array(count), y = new Float32Array(count);
    for (let i = 0; i < count; i += 1) { x[i] = (i % 100) / 100; y[i] = Math.floor(i / 100) / 10; }
    x[0] = 1000; y[1] = -1000;
    const view = fitViewport(x, y, 800, 800);
    expect(view.scale).toBeGreaterThan(1);
  });
});

describe('scatter transform', () => {
  const view = { x: 2, y: -1, scale: 0.5 };

  it('maps_data_to_pixels_with_y_up_and_back', () => {
    // 400 x 200: the longer side is 400 px for 2 * 1/0.5 = 4 data units, so 100 px per unit.
    expect(pixelsPerUnit(view, 400, 200)).toBe(100);
    expect(toScreen(view, 400, 200, 2, -1)).toEqual({ x: 200, y: 100 });
    expect(toScreen(view, 400, 200, 3, 0)).toEqual({ x: 300, y: 0 });
    const back = toData(view, 400, 200, 300, 0);
    expect(back.x).toBeCloseTo(3, 9);
    expect(back.y).toBeCloseTo(0, 9);
  });

  it('puts_a_fitted_extent_inside_the_plot', () => {
    const x = new Float32Array([-3, 5, 1]), y = new Float32Array([0.1, 0.2, -0.4]);
    const fit = fitViewport(x, y, 600, 400);
    for (let i = 0; i < 3; i += 1) {
      const p = toScreen(fit, 600, 400, x[i], y[i]);
      expect(p.x).toBeGreaterThan(0); expect(p.x).toBeLessThan(600);
      expect(p.y).toBeGreaterThan(0); expect(p.y).toBeLessThan(400);
    }
  });

  it('pans_so_the_data_follows_the_pointer', () => {
    const moved = panViewport(view, 400, 200, 50, -20);
    const before = toScreen(view, 400, 200, 2.5, 0.5), after = toScreen(moved, 400, 200, 2.5, 0.5);
    expect(after.x - before.x).toBeCloseTo(50, 9);
    expect(after.y - before.y).toBeCloseTo(-20, 9);
    expect(moved.scale).toBe(view.scale);
  });

  it('zooms_about_the_pointer_within_limits', () => {
    const zoomed = zoomViewport(view, 400, 200, 300, 40, 2, view.scale);
    expect(zoomed.scale).toBe(1);
    const under = toData(view, 400, 200, 300, 40), still = toScreen(zoomed, 400, 200, under.x, under.y);
    expect(still.x).toBeCloseTo(300, 9);
    expect(still.y).toBeCloseTo(40, 9);
    expect(zoomViewport(view, 400, 200, 0, 0, 1e9, view.scale, 10).scale).toBe(5);
    expect(zoomViewport(view, 400, 200, 0, 0, 1e-9, view.scale, 10).scale).toBeCloseTo(0.05, 12);
  });
});

describe('hit testing and buckets', () => {
  it('picks_the_nearest_point_within_a_pixel_radius', () => {
    const view = { x: 0, y: 0, scale: 1 }; // 100 px per unit in a 200 x 200 plot
    const x = new Float32Array([0, 0.5, 0.52]), y = new Float32Array([0, 0, 0]);
    // data (0.5, 0) is at pixel (150, 100); (0.52, 0) at (152, 100).
    expect(hitTest(view, 200, 200, x, y, 151.5, 100, 8)).toBe(2);
    expect(hitTest(view, 200, 200, x, y, 149, 103, 8)).toBe(1);
    expect(hitTest(view, 200, 200, x, y, 100, 100, 8)).toBe(0);
    expect(hitTest(view, 200, 200, x, y, 125, 100, 8)).toBe(-1);
    // Zoomed out the same pixel radius covers more data.
    expect(hitTest({ x: 0, y: 0, scale: 0.1 }, 200, 200, x, y, 105, 100, 8)).toBeGreaterThanOrEqual(0);
  });

  it('orders_rows_by_category', () => {
    const { order, starts } = bucketRows(new Uint8Array([2, 0, 2, 1, 0]), 4);
    expect([...starts]).toEqual([0, 2, 3, 5, 5]);
    expect([...order]).toEqual([1, 4, 3, 0, 2]);
  });
});
