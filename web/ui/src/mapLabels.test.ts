import { describe, expect, it } from 'vitest';
import { fitViewport, type MapRow, type Viewport } from './map';
import { buildClusters, nameClusters, placeLabels, type Cluster, type ClusterTree, type LabelTerms } from './mapLabels';

/** A seeded generator (mulberry32), so the synthetic layouts are the same on every run. */
function random(seed: number) {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** `count` points around (`cx`, `cy`), normally distributed with `sigma`. */
function blob(next: () => number, count: number, cx: number, cy: number, sigma: number): [number, number][] {
  return Array.from({ length: count }, () => {
    const radius = Math.sqrt(-2 * Math.log(1 - next())), angle = 2 * Math.PI * next();
    return [cx + sigma * radius * Math.cos(angle), cy + sigma * radius * Math.sin(angle)];
  });
}

const split = (points: [number, number][]) => ({ x: Float32Array.from(points, (p) => p[0]), y: Float32Array.from(points, (p) => p[1]) });

/** Two broad regions of two sub-blobs each, and 10 scattered points; `range` gives the rows of each part. */
function regions() {
  const next = random(7);
  const parts = {
    a1: blob(next, 200, -7.2, 0, 0.3), a2: blob(next, 200, -4.8, 0, 0.3),
    b1: blob(next, 200, 4.8, 0, 0.3), b2: blob(next, 200, 7.2, 0, 0.3),
    scattered: [[-9, 8], [9, 8], [0, 8], [-9, -8], [9, -8], [0, -8], [-4, 7], [4, 7], [-4, -7], [4, -7]] as [number, number][],
  };
  const points = Object.values(parts).flat();
  let from = 0;
  const range = Object.fromEntries(Object.entries(parts).map(([name, list]) => [name, [from, (from += list.length)] as const]));
  return { points, ...split(points), range };
}

const inside = (cluster: Cluster, [from, to]: readonly [number, number]) => [...cluster.rows].filter((row) => row >= from && row < to).length;

describe('clusters', () => {
  it('clusters_nest_by_level', () => {
    const { x, y, range } = regions();
    const tree = buildClusters(x, y);
    expect(tree.roots).toHaveLength(2);
    for (const root of tree.roots) {
      expect(root.level).toBe(0);
      expect(root.children).toHaveLength(2);
      const parent = new Set(root.rows);
      for (const child of root.children) {
        expect(child.level).toBe(1);
        expect(child.parent).toBe(root.id);
        expect([...child.rows].every((row) => parent.has(row))).toBe(true);
      }
    }
    // Each level-1 child is one of the four sub-blobs; each root holds the two sub-blobs of a region.
    const names = ['a1', 'a2', 'b1', 'b2'] as const;
    for (const cluster of tree.levels[1]) {
      const owner = names.filter((name) => inside(cluster, range[name]) > 150);
      expect(owner).toHaveLength(1);
    }
    for (const root of tree.roots) {
      const owners = names.filter((name) => inside(root, range[name]) > 150);
      expect(owners).toHaveLength(2);
      expect(owners[0][0]).toBe(owners[1][0]);
    }
    // The scattered points belong to no cluster.
    for (const cluster of tree.byId.values()) expect(inside(cluster, range.scattered)).toBe(0);
    expect(tree.levels[0].map((cluster) => cluster.id)).toEqual(['0.0', '0.1']);
    expect(tree.levels[1]).toHaveLength(4);
  });

  /** The clusters as (level, parent) trees of the points' coordinates, which row order cannot change. */
  const shape = (tree: ClusterTree, x: Float32Array, y: Float32Array): string[] => {
    const name = (cluster: Cluster) => `${cluster.level}:${[...cluster.rows].map((row) => `${x[row]},${y[row]}`).sort().join(';')}`;
    return [...tree.byId.values()].map((cluster) => `${name(cluster)} < ${cluster.parent ? name(tree.byId.get(cluster.parent)!) : '-'}`).sort();
  };

  it('clustering_ignores_row_order', () => {
    const { x, y, points } = regions();
    const next = random(3);
    const order = points.map((_, i) => i);
    for (let i = order.length - 1; i > 0; i -= 1) { const j = Math.floor(next() * (i + 1)); [order[i], order[j]] = [order[j], order[i]]; }
    const shuffled = split(order.map((i) => points[i]));
    const a = buildClusters(x, y), b = buildClusters(shuffled.x, shuffled.y);
    expect(shape(b, shuffled.x, shuffled.y)).toEqual(shape(a, x, y));
    expect(shape(a, x, y).length).toBe(6);
    expect([...b.byId.keys()].sort()).toEqual([...a.byId.keys()].sort());
    for (const [id, cluster] of a.byId) {
      expect(b.byId.get(id)!.footprint).toEqual(cluster.footprint);
      expect(b.byId.get(id)!.anchor).toEqual(cluster.anchor);
    }
  });

  it('small_groups_are_not_clusters', () => {
    const next = random(11);
    // 400 points make the level-0 minimum 8; a group of 7 is below it, two blobs of 150 are not.
    const points = [...blob(next, 150, -4, 0, 0.3), ...blob(next, 150, 4, 0, 0.3), ...blob(next, 7, 0, 6, 0.1),
      ...blob(next, 93, 0, -5, 3.0)];
    const { x, y } = split(points);
    const tree = buildClusters(x, y);
    expect(tree.roots.length).toBeGreaterThanOrEqual(2);
    for (const cluster of tree.byId.values()) {
      expect(cluster.rows.length).toBeGreaterThanOrEqual(cluster.level === 0 ? 8 : 4);
      // The group of 7 (rows 300..306) is no cluster of any level.
      expect([...cluster.rows].filter((row) => row >= 300 && row < 307).length).toBeLessThan(7);
    }
    // A blob with no second sub-blob has no children: a single possible child is never a child.
    for (const root of tree.roots) expect(root.children).toHaveLength(0);
    // Too few points, or no span, give no clusters at all.
    expect(buildClusters(Float32Array.from([0, 1, 2]), Float32Array.from([0, 1, 2])).roots).toEqual([]);
    expect(buildClusters(new Float32Array(20), new Float32Array(20)).roots).toEqual([]);
  });
});

/** A cluster of the given rows, for tests that name clusters without a layout. */
const cluster = (id: string, rows: number[], parent?: string): Cluster => ({
  id, level: Number(id[0]), rows: Uint32Array.from(rows), parent, children: [],
  footprint: { x0: 0, y0: 0, x1: 1, y1: 1 }, anchor: { x: 0.5, y: 0.5 },
});
const treeOf = (...clusters: Cluster[]): ClusterTree => {
  const tree: ClusterTree = { roots: [], levels: [[], [], []], byId: new Map(clusters.map((item) => [item.id, item])) };
  for (const item of clusters) {
    tree.levels[item.level].push(item);
    if (item.parent) tree.byId.get(item.parent)!.children.push(item); else tree.roots.push(item);
  }
  return tree;
};
/** The terms of rows given as word lists; a word repeated in a list is repeated in the ids. */
const termsOf = (rowWords: string[][]): LabelTerms => {
  const terms = [...new Set(rowWords.flat())].sort(), ids: number[] = [], starts = [0];
  for (const words of rowWords) { ids.push(...words.map((word) => terms.indexOf(word))); starts.push(ids.length); }
  return { terms, rowTerms: Uint32Array.from(ids), rowTermStarts: Uint32Array.from(starts) };
};
const rowsOf = (count: number, scope: (i: number) => string = () => 'work:test'): MapRow[] =>
  Array.from({ length: count }, (_, i) => ({ id: `r${i}`, scope: scope(i), kind: 'note', state: 'live', summary: '' }));
const range = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => from + i);
/** `count` rows that all have `words`. */
const same = (count: number, words: string[]) => Array.from({ length: count }, () => words);

describe('names', () => {
  it('cluster_is_named_by_distinctive_words', () => {
    const words = [...same(24, ['scheduler', 'taint', 'guidance']), ...same(20, ['invoice', 'guidance']),
      ...same(20, ['alpha', 'guidance']), ...same(20, ['omega', 'guidance'])];
    const tree = treeOf(cluster('0.0', range(0, 24)), cluster('0.1', range(24, 44)), cluster('0.2', range(44, 64)), cluster('0.3', range(64, 84)));
    const names = nameClusters(tree, termsOf(words), rowsOf(84));
    expect(names.get('0.0')).toBe('scheduler taint');
    expect(names.get('0.1')).toBe('invoice');
  });

  it('names_have_one_to_three_words', () => {
    const words = [...same(20, ['one', 'two', 'three', 'four', 'five']), ...same(20, ['solo']), ...same(20, ['other'])];
    const tree = treeOf(cluster('0.0', range(0, 20)), cluster('0.1', range(20, 40)), cluster('0.2', range(40, 60)));
    const names = nameClusters(tree, termsOf(words), rowsOf(60));
    expect(names.get('0.0')!.split(' ')).toHaveLength(3);
    expect(names.get('0.1')).toBe('solo');
  });

  it('sibling_names_share_no_word', () => {
    const words = [...same(12, ['router', 'router']), ...same(10, ['router', 'switch']), ...same(10, ['other'])];
    const tree = treeOf(cluster('0.0', range(0, 12)), cluster('0.1', range(12, 22)), cluster('0.2', range(22, 32)));
    const names = nameClusters(tree, termsOf(words), rowsOf(32));
    expect(names.get('0.0')).toBe('router');
    expect(names.get('0.1')).toBe('switch');
    const all = [...names.values()].flatMap((name) => name.split(' '));
    expect(new Set(all).size).toBe(all.length);
  });

  it('child_names_skip_the_parents_words', () => {
    const words = [...same(20, [...Array(3).fill('kubernetes'), ...Array(3).fill('cluster'), 'pods']), ...same(20, [...Array(3).fill('kubernetes'), ...Array(3).fill('cluster'), 'volumes']), ...same(20, ['invoice'])];
    const tree = treeOf(cluster('0.0', range(0, 40)), cluster('0.1', range(40, 60)),
      cluster('1.0', range(0, 20), '0.0'), cluster('1.1', range(20, 40), '0.0'));
    const names = nameClusters(tree, termsOf(words), rowsOf(60));
    expect(names.get('0.0')).toBe('cluster kubernetes');
    expect(names.get('1.0')).toBe('pods');
    expect(names.get('1.1')).toBe('volumes');
  });

  it('fallback_names_the_dominant_scope', () => {
    // No word reaches two rows of the cluster, so only the scope can name it; the other cluster has words.
    const words = [...Array.from({ length: 20 }, (_, i) => [`solo${i}`]), ...same(20, ['invoice']), ...same(20, ['ledger'])];
    const rows = rowsOf(60, (i) => i < 20 ? (i < 16 ? 'work:billing' : 'work:other') : 'work:test');
    const tree = treeOf(cluster('0.0', range(0, 20)), cluster('0.1', range(20, 40)), cluster('0.2', range(40, 60)));
    const names = nameClusters(tree, termsOf(words), rows);
    expect(names.get('0.0')).toBe('work:billing');
    expect(names.get('0.1')).toBe('invoice');
  });

  it('cluster_without_word_or_dominant_scope_is_unnamed', () => {
    const words = [...Array.from({ length: 20 }, (_, i) => [`solo${i}`]), ...same(20, ['invoice']), ...same(20, ['ledger'])];
    const rows = rowsOf(60, (i) => i < 20 ? `work:s${i % 4}` : 'work:test');
    const tree = treeOf(cluster('0.0', range(0, 20)), cluster('0.1', range(20, 40)), cluster('0.2', range(40, 60)));
    const names = nameClusters(tree, termsOf(words), rows);
    expect(names.has('0.0')).toBe(false);
    expect(names.get('0.1')).toBe('invoice');
  });
});

/** `count` points in a 6 x 5 field of blobs with 12 term ids per row: 4 words of the blob, 8 of its region. */
function largeMap(count: number) {
  const next = random(5), x = new Float32Array(count), y = new Float32Array(count);
  const vocabulary = 300, ids = new Uint32Array(count * 12), starts = new Uint32Array(count + 1);
  const rows: MapRow[] = [];
  for (let i = 0; i < count; i += 1) {
    const blobIndex = Math.floor(next() * 30), region = blobIndex % 6;
    const [px, py] = blob(next, 1, (blobIndex % 6) * 4, Math.floor(blobIndex / 6) * 4, 0.6)[0];
    x[i] = px; y[i] = py;
    for (let k = 0; k < 12; k += 1) ids[i * 12 + k] = k < 4 ? (blobIndex * 4 + k) % vocabulary : (200 + region * 8 + Math.floor(next() * 8)) % vocabulary;
    starts[i + 1] = (i + 1) * 12;
    rows.push({ id: `r${i}`, scope: 'work:test', kind: 'note', state: 'live', summary: '' });
  }
  return { x, y, rows, terms: { terms: Array.from({ length: vocabulary }, (_, k) => `word${k}`), rowTerms: ids, rowTermStarts: starts } };
}

describe('budget', () => {
  it('large_maps_label_within_budget', () => {
    for (const [count, limit] of [[10_000, 240], [50_000, 1500]] as const) {
      const map = largeMap(count);
      const started = performance.now();
      const tree = buildClusters(map.x, map.y);
      const clustered = performance.now();
      const names = nameClusters(tree, map.terms, map.rows);
      const done = performance.now();
      const view = fitViewport(map.x, map.y, 1200, 800), place = performance.now();
      const placed = placeLabels(tree, names, view, view.scale, 1200, 800, measure);
      const placing = performance.now() - place;
      console.log(`${count} points: ${tree.byId.size} clusters, ${names.size} names; cluster ${(clustered - started).toFixed(1)} ms, name ${(done - clustered).toFixed(1)} ms, total ${(done - started).toFixed(1)} ms; place ${placing.toFixed(2)} ms (${placed.length} labels)`);
      expect(tree.roots.length).toBeGreaterThan(0);
      expect(done - started).toBeLessThanOrEqual(limit);
    }
  });
});

/** A stub measurer: 6 px per character. */
const measure = (text: string) => text.length * 6;
const PLOT = 1000;
/** The view at `zoom` times the fit zoom, centred on (0.5, 0.5); data units map to 500 px at zoom 1. */
const at = (zoom: number): Viewport => ({ x: 0.5, y: 0.5, scale: zoom });
const box = (id: string, rows: number, x0: number, y0: number, x1: number, y1: number, parent?: string): Cluster => ({
  ...cluster(id, range(0, rows), parent), footprint: { x0, y0, x1, y1 }, anchor: { x: (x0 + x1) / 2, y: (y0 + y1) / 2 },
});
const shownAt = (tree: ClusterTree, names: Map<string, string>, zoom: number) =>
  placeLabels(tree, names, at(zoom), 1, PLOT, PLOT, measure).map((label) => label.id).sort();

/** A region with two sub-regions: level 0 `0.0`, level 1 `1.0` and `1.1`, each with two level-2 children. */
const nested = () => {
  const tree = treeOf(box('0.0', 100, 0.3, 0.3, 0.7, 0.7),
    box('1.0', 50, 0.3, 0.3, 0.5, 0.7, '0.0'), box('1.1', 50, 0.5, 0.3, 0.7, 0.7, '0.0'),
    box('2.0', 25, 0.3, 0.3, 0.4, 0.7, '1.0'), box('2.1', 25, 0.4, 0.3, 0.5, 0.7, '1.0'),
    box('2.2', 25, 0.5, 0.3, 0.6, 0.7, '1.1'), box('2.3', 25, 0.6, 0.3, 0.7, 0.7, '1.1'));
  const names = new Map([['0.0', 'region'], ['1.0', 'left'], ['1.1', 'right'], ['2.0', 'one'], ['2.1', 'two'], ['2.2', 'three'], ['2.3', 'four']]);
  return { tree, names };
};

describe('placement', () => {
  it('level_1_needs_twice_the_fit_zoom', () => {
    const { tree, names } = nested();
    expect(shownAt(tree, names, 1)).toEqual(['0.0']);
    expect(shownAt(tree, names, 1.99)).toEqual(['0.0']);
    expect(shownAt(tree, names, 2)).toEqual(['1.0', '1.1']);
    // Zooming out beyond the fit still shows the broad label, when its footprint is large enough.
    expect(shownAt(tree, names, 0.5)).toEqual(['0.0']);
  });

  it('level_2_needs_four_times_the_fit_zoom', () => {
    const { tree, names } = nested();
    expect(shownAt(tree, names, 3.99)).toEqual(['1.0', '1.1']);
    expect(shownAt(tree, names, 4)).toEqual(['2.0', '2.1', '2.2', '2.3']);
  });

  it('parent_is_replaced_only_by_two_or_more_children', () => {
    const { tree, names } = nested();
    // The right child has no name, so only one child of the region qualifies and the region keeps its label.
    const single = new Map(names);
    single.delete('1.1');
    expect(shownAt(tree, single, 2)).toEqual(['0.0']);
    // A cluster that does not qualify itself still hands over to two qualifying children.
    const small = treeOf(box('0.0', 100, 0.4, 0.4, 0.45, 0.45), box('1.0', 50, 0.3, 0.3, 0.5, 0.7, '0.0'), box('1.1', 50, 0.5, 0.3, 0.7, 0.7, '0.0'));
    expect(shownAt(small, new Map([['0.0', 'region'], ['1.0', 'left'], ['1.1', 'right']]), 2)).toEqual(['1.0', '1.1']);
    expect(shownAt(small, new Map([['0.0', 'region'], ['1.0', 'left'], ['1.1', 'right']]), 1)).toEqual([]);
  });

  it('small_cluster_on_screen_shows_no_label', () => {
    const clusters = [
      box('0.0', 90, 0, 0, 0.09, 0.5), // 45 px wide at zoom 1
      box('0.1', 80, 0.2, 0, 0.5, 0.045), // 22.5 px high
      box('0.2', 70, 0.6, 0, 0.7, 0.5), // 50 px wide, but the name needs 60 % of 6 * 20 = 72 px
      box('0.3', 60, 0.75, 0, 0.9, 0.5), // 75 px wide and 250 high: fits
    ];
    const tree = treeOf(...clusters);
    const names = new Map([['0.0', 'wide'], ['0.1', 'flat'], ['0.2', 'long name for a blob'], ['0.3', 'fits']]);
    expect(shownAt(tree, names, 1)).toEqual(['0.3']);
    // Zooming makes the others large enough.
    expect(shownAt(tree, names, 2)).toEqual(['0.0', '0.1', '0.2', '0.3'].sort());
  });

  it('labels_never_overlap_and_stay_capped', () => {
    // 20 qualifying clusters in a grid, 6 px per character names.
    const clusters = Array.from({ length: 20 }, (_, i) => {
      const col = i % 5, row = Math.floor(i / 5);
      const x0 = 0.2 + col * 0.12, y0 = 0.2 + row * 0.12;
      return box(`0.${i}`, 100 - i, x0 - 0.05, y0 - 0.05, x0 + 0.05, y0 + 0.05);
    });
    const names = new Map(clusters.map((item, i) => [item.id, `name${i}`]));
    const placed = placeLabels(treeOf(...clusters), names, at(1), 1, PLOT, PLOT, measure);
    expect(placed).toHaveLength(12);
    // The largest clusters keep their labels.
    expect(placed.map((label) => label.id)).toEqual(clusters.slice(0, 12).map((item) => item.id));
    // Two clusters whose names would overlap: the larger keeps its label.
    const near = treeOf(box('0.0', 60, 0.3, 0.3, 0.7, 0.7), box('0.1', 50, 0.32, 0.31, 0.72, 0.71));
    const collided = placeLabels(near, new Map([['0.0', 'first'], ['0.1', 'second']]), at(1), 1, PLOT, PLOT, measure);
    expect(collided.map((label) => label.id)).toEqual(['0.0']);
    // A label that would leave the plot is not drawn.
    const edge = treeOf(box('0.0', 60, 0, 0, 0.4, 0.4));
    expect(placeLabels(edge, new Map([['0.0', 'edge']]), { x: 0.2, y: 0.2, scale: 1 }, 1, PLOT, PLOT, measure)).toHaveLength(1);
    expect(placeLabels(edge, new Map([['0.0', 'edge']]), { x: 1.18, y: 1.18, scale: 1 }, 1, PLOT, PLOT, measure)).toHaveLength(0);
    for (const group of [placed, collided]) {
      for (const a of group) {
        expect(a.x - a.width / 2).toBeGreaterThanOrEqual(0);
        expect(a.x + a.width / 2).toBeLessThanOrEqual(PLOT);
        for (const b of group) if (a !== b) {
          expect(a.x - a.width / 2 >= b.x + b.width / 2 || b.x - b.width / 2 >= a.x + a.width / 2 || a.y - a.height / 2 >= b.y + b.height / 2 || b.y - b.height / 2 >= a.y + a.height / 2).toBe(true);
        }
      }
    }
  });
});
