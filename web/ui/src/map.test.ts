import { describe, expect, it } from 'vitest';
import {
  bucketRows, COLOR_KEY, decodeF32, labelsHint, LABELS_KEY, parseLabels, decodeU32, KIND_COLORS, decodeMap, emptyText, fitViewport, groupKey, groupRows, hitTest, nearestRow, OTHER, palette, panViewport,
  parseGrouping, parseProjection, percentileExtent, pixelsPerUnit, PROJECTION_KEY, readMapSettings, saveMapSetting, SLATE, toData, toScreen,
  zoomViewport, overlayRows, paletteColors, queryNote, queryPoint, queryText, umapUnavailable, wantsQuery, type MapResponse, type MapRow,
} from './map';
import type { Latest } from './recall';

/** Standard base64 of little-endian Float32 values, built byte by byte so the test fixes the byte order. */
const encode = (values: number[]) => {
  const view = new DataView(new ArrayBuffer(values.length * 4));
  values.forEach((value, i) => view.setFloat32(i * 4, value, true));
  return btoa(String.fromCharCode(...new Uint8Array(view.buffer)));
};

/** Standard base64 of little-endian UInt32 values, byte by byte. */
const encodeU32 = (values: number[]) => {
  const view = new DataView(new ArrayBuffer(values.length * 4));
  values.forEach((value, i) => view.setUint32(i * 4, value, true));
  return btoa(String.fromCharCode(...new Uint8Array(view.buffer)));
};

const row = (id: string, scope = 'work', kind = 'note', state = 'live'): MapRow => ({ id, scope, kind, state, summary: id });
const response = (rows: MapRow[], extra: Partial<MapResponse> = {}): MapResponse => ({
  rows, component_dim: 3,
  xy_f32le: encode(rows.flatMap((_, i) => [i, -i])),
  components_f32le: encode(rows.flatMap((_, i) => [i, -i, i * 0.5])),
  terms: [], row_terms_u32le: '', row_term_starts_u32le: encodeU32(Array(rows.length + 1).fill(0)),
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

  it('reads_label_terms_aligned_with_the_rows', () => {
    const projection = decodeMap(response([row('a'), row('b'), row('c')], {
      terms: ['alpha', 'beta'], row_terms_u32le: encodeU32([0, 1, 1, 0]), row_term_starts_u32le: encodeU32([0, 3, 3, 4]),
    }));
    expect(projection.terms).toEqual(['alpha', 'beta']);
    expect([...projection.rowTerms]).toEqual([0, 1, 1, 0]);
    expect([...projection.rowTermStarts]).toEqual([0, 3, 3, 4]);
  });

  it('rejects_label_terms_that_do_not_match_the_rows', () => {
    const rows = [row('a'), row('b')], terms = ['alpha', 'beta'];
    const bad = (extra: Partial<MapResponse>) => () => decodeMap(response(rows, { terms, ...extra }));
    expect(bad({ row_terms_u32le: encodeU32([0, 1]), row_term_starts_u32le: encodeU32([0, 2, 1]) })).toThrow(/decrease|end at/);
    expect(bad({ row_terms_u32le: encodeU32([0, 1]), row_term_starts_u32le: encodeU32([0, 1, 1]) })).toThrow(/end at 1 for 2 ids/);
    expect(bad({ row_terms_u32le: encodeU32([0, 2]), row_term_starts_u32le: encodeU32([0, 1, 2]) })).toThrow(/outside the 2 words/);
    expect(bad({ row_terms_u32le: encodeU32([0, 1]), row_term_starts_u32le: encodeU32([0, 2]) })).toThrow(/offsets have 2 values for 2 rows/);
    expect(bad({ row_terms_u32le: encodeU32([1, 0]), row_term_starts_u32le: encodeU32([1, 1, 2]) })).toThrow(/start at 0/);
    expect(() => decodeU32(btoa('abc'))).toThrow(/whole number/);
  });

  it('decodes_an_empty_set', () => {
    const projection = decodeMap(response([], { component_dim: 0, row_term_starts_u32le: '' }));
    expect(projection.rows).toEqual([]);
    expect(projection.x.length).toBe(0);
  });

  it('decodes_an_empty_term_set', () => {
    const none = decodeMap(response([row('a'), row('b')]));
    expect(none.terms).toEqual([]);
    expect(none.rowTerms.length).toBe(0);
    expect([...none.rowTermStarts]).toEqual([0, 0, 0]);
    const empty = decodeMap(response([], { component_dim: 0, row_term_starts_u32le: '' }));
    expect(empty.rowTermStarts.length).toBe(0);
  });
});

describe('grouping', () => {
  const rows = [row('a', 'work', 'fact', 'live'), row('b', 'global', 'note', 'live'), row('c', 'work', 'note', 'superseded')];

  it('groups_rows_by_scope_kind_and_state_largest_first', () => {
    const scope = groupRows(rows, 'scope');
    expect(scope.groups).toEqual([{ label: 'work', count: 2, color: 0 }, { label: 'global', count: 1, color: 1 }]);
    expect(scope.other).toEqual([]);
    expect([...scope.category]).toEqual([0, 1, 0]);
    expect(groupRows(rows, 'kind').groups.map((group) => [group.label, group.count])).toEqual([['note', 2], ['fact', 1]]);
    expect(groupRows(rows, 'state').groups.map((group) => [group.label, group.count])).toEqual([['live', 2], ['superseded', 1]]);
  });

  it('groups_scopes_by_the_prefix_before_the_first_colon', () => {
    const scoped = [row('a', 'fleet:rig6'), row('b', 'fleet:node3:x'), row('c', 'fleet'), row('d', 'global'), row('e', 'project:memi')];
    expect(scoped.map((item) => groupKey(item, 'group'))).toEqual(['fleet:', 'fleet:', 'fleet', 'global', 'project:']);
    // A bare `fleet` is not in the `fleet:` group; ties rank by name.
    expect(groupRows(scoped, 'group').groups.map((group) => [group.label, group.count])).toEqual(
      [['fleet:', 2], ['fleet', 1], ['global', 1], ['project:', 1]]);
  });

  /** `n` groups `s00..`, group `i` with `n - i` rows, so the rank is the index. */
  const ranked = (n: number) => Array.from({ length: n }, (_, i) => Array.from({ length: n - i }, (__, k) => row(`r${i}-${k}`, `s${String(i).padStart(2, '0')}`))).flat();

  it('gives_up_to_eight_groups_each_its_own_colour_in_rank_order', () => {
    const grouped = groupRows(ranked(8), 'scope');
    expect(grouped.groups.map((group) => group.color)).toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
    expect(grouped.other).toEqual([]);
    expect(Math.max(...grouped.category)).toBeLessThan(OTHER);
    // The slate grey is the last colour: up to 7 groups never use it.
    expect(SLATE).toBe(palette.length - 1);
    for (const n of [1, 5, 7]) expect(groupRows(ranked(n), 'scope').groups.map((group) => group.color)).not.toContain(SLATE);
  });

  it('colours_the_seven_largest_and_folds_the_rest_into_other_beyond_eight', () => {
    const many = ranked(20), grouped = groupRows(many, 'scope');
    expect(grouped.groups.map((group) => group.label)).toEqual(['s00', 's01', 's02', 's03', 's04', 's05', 's06']);
    const colours = grouped.groups.map((group) => group.color);
    // Seven distinct colours, none of them the slate grey, which would look like Other.
    expect(new Set(colours).size).toBe(7);
    expect(colours).not.toContain(SLATE);
    expect(colours.every((colour) => colour < palette.length)).toBe(true);
    expect(grouped.other.map((group) => group.label)).toEqual(Array.from({ length: 13 }, (_, i) => `s${String(i + 7).padStart(2, '0')}`));
    expect(grouped.other.every((group) => group.color === OTHER)).toBe(true);
    // Every row has a colour: its group's, or Other.
    many.forEach((item, i) => {
      const named = grouped.groups.find((group) => group.label === item.scope);
      expect(grouped.category[i]).toBe(named ? named.color : OTHER);
    });
  });

  it('legend_counts_sum_to_the_point_count', () => {
    for (const n of [1, 3, 8, 9, 20]) {
      const many = ranked(n), grouped = groupRows(many, 'scope');
      const named = grouped.groups.reduce((sum, group) => sum + group.count, 0);
      expect(grouped.otherCount).toBe(grouped.other.reduce((sum, group) => sum + group.count, 0));
      expect(named + grouped.otherCount).toBe(many.length);
      // At most 8 rows with Other closed: 8 groups, or 7 and Other.
      expect(grouped.groups.length + (grouped.other.length ? 1 : 0)).toBeLessThanOrEqual(8);
      expect(grouped.groups.length + grouped.other.length).toBe(n);
    }
  });

  it('keeps_a_group_colour_stable_for_the_same_data_in_any_order', () => {
    const many = ranked(12), shuffled = [...many].reverse();
    const colourOf = (rows: MapRow[]) => Object.fromEntries(groupRows(rows, 'scope').groups.map((group) => [group.label, group.color]));
    expect(colourOf(shuffled)).toEqual(colourOf(many));
    expect(groupRows(many, 'scope')).toEqual(groupRows(many, 'scope'));
    // Equal counts rank by name, not by the order the rows arrive in.
    const tied = [row('a', 'b'), row('b', 'a'), row('c', 'c')];
    expect(groupRows(tied, 'scope').groups.map((group) => group.label)).toEqual(['a', 'b', 'c']);
    expect(groupRows([...tied].reverse(), 'scope').groups.map((group) => [group.label, group.color])).toEqual([['a', 0], ['b', 1], ['c', 2]]);
  });

  it('gives_six_kinds_six_distinct_fixed_non_slate_colours', () => {
    expect(KIND_COLORS).toEqual({ note: 0, fact: 1, preference: 2, procedure: 3, event: 4, insight: 6 });
    const colours = Object.values(KIND_COLORS);
    expect(new Set(colours).size).toBe(6);
    expect(colours).not.toContain(SLATE);
    expect(colours.every((colour) => Number.isInteger(colour) && colour >= 0 && colour < palette.length)).toBe(true);
    for (const theme of ['light', 'dark'] as const) {
      const resolved = colours.map((colour) => paletteColors(theme)[colour]);
      expect(new Set(resolved).size).toBe(6);
      expect(resolved).not.toContain(paletteColors(theme)[SLATE]);
    }
  });

  it('colours_kinds_by_kind_whatever_their_counts_ties_and_order', () => {
    const kindRows = (counts: Record<string, number>) => Object.entries(counts)
      .flatMap(([kind, n]) => Array.from({ length: n }, (_, k) => row(`${kind}-${k}`, 'work', kind)));
    const colourOf = (rows: MapRow[]) => Object.fromEntries(groupRows(rows, 'kind').groups.map((group) => [group.label, group.color]));
    const fixed = { ...KIND_COLORS };
    // Different counts, so different ranks: the colours stay the same.
    const a = kindRows({ note: 6, fact: 5, preference: 4, procedure: 3, event: 2, insight: 1 });
    const b = kindRows({ insight: 6, event: 5, procedure: 4, preference: 3, fact: 2, note: 1 });
    expect(colourOf(a)).toEqual(fixed);
    expect(colourOf(b)).toEqual(fixed);
    // Ties and any row order.
    const tied = kindRows({ event: 2, fact: 2, insight: 2, note: 2, preference: 2, procedure: 2 });
    expect(colourOf(tied)).toEqual(fixed);
    expect(colourOf([...tied].reverse())).toEqual(fixed);
    // A subset keeps each kind's colour; a single insight is still rose, never the first colour.
    expect(colourOf([row('x', 'work', 'insight')])).toEqual({ insight: 6 });
    expect(colourOf(kindRows({ event: 3, fact: 1 }))).toEqual({ event: 4, fact: 1 });
    // Every row is drawn in its kind's colour, and nothing is Other or grey.
    const grouped = groupRows(b, 'kind');
    b.forEach((item, i) => expect(grouped.category[i]).toBe(KIND_COLORS[item.kind as keyof typeof KIND_COLORS]));
    expect(grouped.other).toEqual([]);
    expect(grouped.otherCount).toBe(0);
    expect([...grouped.category]).not.toContain(SLATE);
  });

  it('puts_an_unknown_kind_into_other_and_keeps_the_known_kinds_fixed', () => {
    const rows = [row('a', 'w', 'mystery'), row('b', 'w', 'mystery'), row('c', 'w', 'insight'), row('d', 'w', 'constructor')];
    const grouped = groupRows(rows, 'kind');
    expect(grouped.groups).toEqual([{ label: 'insight', count: 1, color: 6 }]);
    expect(grouped.other).toEqual([{ label: 'mystery', count: 2, color: OTHER }, { label: 'constructor', count: 1, color: OTHER }]);
    expect(grouped.otherCount).toBe(3);
    expect([...grouped.category]).toEqual([OTHER, OTHER, 6, OTHER]);
  });

  it('keeps_the_kind_legend_largest_first_with_counts', () => {
    const rows = [row('a', 'w', 'insight'), row('b', 'w', 'insight'), row('c', 'w', 'event'), row('d', 'w', 'fact'), row('e', 'w', 'fact'), row('f', 'w', 'insight')];
    expect(groupRows(rows, 'kind').groups).toEqual([
      { label: 'insight', count: 3, color: 6 }, { label: 'fact', count: 2, color: 1 }, { label: 'event', count: 1, color: 4 },
    ]);
  });

  it('keeps_the_rank_colours_for_scope_group_scope_and_state', () => {
    // The same labels as kinds, grouped by something else, still get the rank colour.
    const rows = [row('a', 'insight', 'note', 'insight'), row('b', 'insight', 'note', 'insight'), row('c', 'note', 'note', 'note')];
    for (const by of ['group', 'scope', 'state'] as const) {
      expect(groupRows(rows, by).groups).toEqual([{ label: 'insight', count: 2, color: 0 }, { label: 'note', count: 1, color: 1 }]);
    }
    const states = ['live', 'superseded', 'forgotten', 'invalidated', 'inactive', 'expired'];
    const many = states.flatMap((state, i) => Array.from({ length: 6 - i }, (_, k) => row(`${state}-${k}`, 'w', 'note', state)));
    expect(groupRows(many, 'state').groups.map((group) => [group.label, group.color])).toEqual(states.map((state, i) => [state, i]));
  });

  it('keeps_category_colors_away_from_indigo_and_purple', () => {
    for (const theme of ['light', 'dark'] as const) {
      for (const [index, color] of paletteColors(theme).entries()) {
        const [r, g, b] = [1, 3, 5].map((at) => parseInt(color.slice(at, at + 2), 16));
        const max = Math.max(r, g, b), min = Math.min(r, g, b);
        // Only the slate entry, which Other replaces, is close to grey.
        if (index !== SLATE) expect(max - min, `${color} is not grey`).toBeGreaterThan(48);
        if (max - min < 24) continue; // A grey has no hue.
        const hue = max === r ? 60 * (((g - b) / (max - min) + 6) % 6) : max === g ? 60 * ((b - r) / (max - min) + 2) : 60 * ((r - g) / (max - min) + 4);
        expect(hue < 240 || hue > 320, `${color} has hue ${Math.round(hue)}`).toBe(true);
      }
    }
  });
});

describe('saved settings', () => {
  const store = (values: Record<string, string>) => {
    const saved = { ...values };
    return { saved, storage: () => ({ getItem: (key: string) => saved[key] ?? null, setItem: (key: string, value: string) => { saved[key] = value; } }) };
  };

  it('validates_saved_values_and_falls_back_to_pca_and_scope_group', () => {
    expect(parseProjection('umap')).toBe('umap');
    expect(parseProjection('pca')).toBe('pca');
    for (const bad of [null, undefined, '', 'UMAP', 'tsne', 1]) expect(parseProjection(bad)).toBe('pca');
    for (const good of ['group', 'scope', 'kind', 'state']) expect(parseGrouping(good)).toBe(good);
    for (const bad of [null, '', 'Scope', 'topic', 'summary', '__proto__']) expect(parseGrouping(bad)).toBe('group');
  });

  it('reads_and_writes_both_keys', () => {
    const { saved, storage } = store({});
    expect(readMapSettings(storage)).toEqual({ projection: 'pca', color: 'group', labels: true });
    saveMapSetting(PROJECTION_KEY, 'umap', storage);
    saveMapSetting(COLOR_KEY, 'kind', storage);
    saveMapSetting(LABELS_KEY, 'off', storage);
    expect(saved).toEqual({ 'memi.map.projection': 'umap', 'memi.map.color': 'kind', 'memi.map.labels': 'off' });
    expect(readMapSettings(storage)).toEqual({ projection: 'umap', color: 'kind', labels: false });
    expect(readMapSettings(store({ 'memi.map.projection': 'umap', 'memi.map.color': 'hue' }).storage)).toEqual({ projection: 'umap', color: 'group', labels: true });
  });

  it('reads_saved_labels_switch', () => {
    expect(readMapSettings(store({ [LABELS_KEY]: 'off' }).storage).labels).toBe(false);
    expect(readMapSettings(store({ [LABELS_KEY]: 'on' }).storage).labels).toBe(true);
    expect(readMapSettings(store({}).storage).labels).toBe(true);
  });

  it('unknown_labels_value_reads_as_on', () => {
    for (const bad of [null, undefined, '', 'OFF', 'false', '0', 'no', 1]) expect(parseLabels(bad)).toBe(true);
    expect(readMapSettings(store({ [LABELS_KEY]: 'maybe' }).storage).labels).toBe(true);
    const blocked = () => { throw new Error('SecurityError'); };
    expect(readMapSettings(blocked).labels).toBe(true);
  });

  it('nothing_to_label_is_said', () => {
    expect(labelsHint(true, 0)).toBe('No cluster is large enough to label.');
    expect(labelsHint(true, 3)).toBeUndefined();
    expect(labelsHint(false, 0)).toBeUndefined();
  });

  it('ignores_storage_that_throws', () => {
    const blocked = () => { throw new Error('SecurityError'); };
    expect(readMapSettings(blocked)).toEqual({ projection: 'pca', color: 'group', labels: true });
    expect(() => saveMapSetting(COLOR_KEY, 'kind', blocked)).not.toThrow();
    const failing = () => ({ getItem: () => { throw new Error('denied'); }, setItem: () => { throw new Error('quota'); } });
    expect(readMapSettings(failing)).toEqual({ projection: 'pca', color: 'group', labels: true });
    expect(() => saveMapSetting(PROJECTION_KEY, 'umap', failing)).not.toThrow();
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
    const view = fitViewport(x, y, 1000, 600);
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
    const view = fitViewport(x, y, 800, 800, { extra: { x: 3, y: -2 } });
    const p = pixel(view, 800, 800, 3, -2);
    expect(p.x).toBeLessThanOrEqual(800);
    expect(p.y).toBeLessThanOrEqual(800);
    const single = fitViewport(new Float32Array([2]), new Float32Array([2]), 800, 600);
    expect(single).toEqual({ x: 2, y: 2, scale: expect.any(Number) });
    expect(Number.isFinite(single.scale) && single.scale > 0).toBe(true);
  });

  it('takes_the_2nd_to_98th_percentile_by_nearest_rank', () => {
    const values = Float32Array.from({ length: 101 }, (_, i) => i);
    expect(percentileExtent(values, 0.02, 0.98)).toEqual([2, 98]);
    expect(percentileExtent(values, 0, 1)).toEqual([0, 100]);
    // Fewer than 51 points: every point is inside.
    const few = Float32Array.from([5, 1, 9, 3]);
    expect(percentileExtent(few, 0.02, 0.98)).toEqual([1, 9]);
  });

  /** 300 points on a 3:1 grid in [0, 3] x [0, 1], and three far outliers. */
  const bulk = () => {
    const x = new Float32Array(303), y = new Float32Array(303);
    for (let i = 0; i < 300; i += 1) { x[i] = (i % 30) / 10; y[i] = Math.floor(i / 30) / 9; }
    [[40, 0], [0, -30], [-25, 25]].forEach(([px, py], k) => { x[300 + k] = px; y[300 + k] = py; });
    return { x, y };
  };

  it('fits_the_bulk_to_the_plot_aspect_with_a_uniform_scale', () => {
    const { x, y } = bulk(), [w, h] = [1200, 400];
    const view = fitViewport(x, y, w, h);
    // The bulk spans the width less the 5 % margins, so its 3:1 extent fills the 3:1 plot; outliers are outside.
    const left = pixel(view, w, h, 0, 0), right = pixel(view, w, h, 2.9, 1);
    expect(right.x - left.x).toBeGreaterThan(w * 0.85);
    expect(left.y - right.y).toBeGreaterThan(h * 0.85);
    expect(pixel(view, w, h, 40, 0).x).toBeGreaterThan(w);
    // One unit is as many pixels across as up.
    const unitX = pixel(view, w, h, 1, 0).x - pixel(view, w, h, 0, 0).x, unitY = pixel(view, w, h, 0, 0).y - pixel(view, w, h, 0, 1).y;
    expect(unitX).toBeCloseTo(unitY, 6);
  });

  it('fits_every_point_with_all_and_restores_the_bulk_fit_without_it', () => {
    const { x, y } = bulk(), [w, h] = [900, 600];
    const all = fitViewport(x, y, w, h, { all: true });
    for (let i = 0; i < x.length; i += 1) {
      const p = pixel(all, w, h, x[i], y[i]);
      expect(p.x).toBeGreaterThanOrEqual(0); expect(p.x).toBeLessThanOrEqual(w);
      expect(p.y).toBeGreaterThanOrEqual(0); expect(p.y).toBeLessThanOrEqual(h);
    }
    const bulkView = fitViewport(x, y, w, h);
    expect(bulkView.scale).toBeGreaterThan(all.scale * 5);
    expect(fitViewport(x, y, w, h)).toEqual(bulkView);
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
