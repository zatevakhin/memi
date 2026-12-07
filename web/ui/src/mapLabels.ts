import { FIT_PERCENTILES, percentileExtent, toScreen, type MapRow, type Projection, type Viewport } from './map';

/**
 * Cluster labels of the Map (design D2, D4, D5, D6). Clusters come from the positions of the displayed
 * layout alone, so they match the blobs on screen and do not depend on row order, pan or zoom.
 */

/** Cells along the frame span of grid 0 (broad), 1 and 2 (finer). */
export const GRID_CELLS = [8, 16, 32] as const;
/** Fewest points of a level's cluster: the larger of the count and this fraction of all points. */
export const MIN_POINTS = [8, 5, 4] as const;
export const MIN_FRACTION = [0.02, 0.005, 0.001] as const;
/** Fewest points for any clusters at all. */
export const MIN_ALL = 8;
/** A dense cell holds at least a quarter of what a uniform spread over the span square would give, and 3. */
const DENSE_FRACTION = 4;
const DENSE_MIN = 3;
/** Cell indexes are clamped here, so a far outlier lands in a border cell and keys stay exact integers. */
const CELL_LIMIT = 2 ** 20 - 1;
const KEY_BASE = 2 * CELL_LIMIT + 1;

/** A box in data units. */
export type Footprint = { x0: number; y0: number; x1: number; y1: number };

export type Cluster = {
  /** `<level>.<rank>`: the rank is the order of the level by size, then by footprint. */
  id: string;
  level: number;
  /** Member rows, ascending. A cluster keeps all its points; points of no child stay with the parent. */
  rows: Uint32Array;
  footprint: Footprint;
  /** The median x and median y of its points. */
  anchor: { x: number; y: number };
  parent?: string;
  children: Cluster[];
};

export type ClusterTree = { roots: Cluster[]; levels: Cluster[][]; byId: Map<string, Cluster> };

const emptyTree = (): ClusterTree => ({ roots: [], levels: [[], [], []], byId: new Map() });

type Frame = { x: number[] | Float32Array; y: number[] | Float32Array; x0: number; y0: number; span: number; n: number };

type Part = { rows: number[]; cxMin: number; cxMax: number; cyMin: number; cyMax: number };

const clampCell = (value: number) => Math.max(-CELL_LIMIT, Math.min(CELL_LIMIT, value));

/** The 8-connected components of the dense cells of grid `grid` over `rows`, with at least the grid's minimum points. */
function components(rows: ArrayLike<number>, grid: number, frame: Frame): Part[] {
  const cells = GRID_CELLS[grid], side = frame.span / cells;
  const tau = Math.max(DENSE_MIN, Math.ceil(frame.n / (DENSE_FRACTION * cells * cells)));
  const minimum = Math.max(MIN_POINTS[grid], Math.ceil(MIN_FRACTION[grid] * frame.n));
  const keys = new Float64Array(rows.length);
  const counts = new Map<number, number>();
  for (let i = 0; i < rows.length; i += 1) {
    const row = rows[i];
    const cx = clampCell(Math.floor((frame.x[row] - frame.x0) / side)), cy = clampCell(Math.floor((frame.y[row] - frame.y0) / side));
    keys[i] = (cx + CELL_LIMIT) * KEY_BASE + (cy + CELL_LIMIT);
    counts.set(keys[i], (counts.get(keys[i]) ?? 0) + 1);
  }
  const component = new Map<number, number>(), parts: Part[] = [];
  for (const [start, count] of counts) {
    if (count < tau || component.has(start)) continue;
    const id = parts.length, part: Part = { rows: [], cxMin: Infinity, cxMax: -Infinity, cyMin: Infinity, cyMax: -Infinity };
    parts.push(part);
    component.set(start, id);
    const queue = [start];
    for (let head = 0; head < queue.length; head += 1) {
      const key = queue[head], cx = Math.floor(key / KEY_BASE) - CELL_LIMIT, cy = (key % KEY_BASE) - CELL_LIMIT;
      part.cxMin = Math.min(part.cxMin, cx); part.cxMax = Math.max(part.cxMax, cx);
      part.cyMin = Math.min(part.cyMin, cy); part.cyMax = Math.max(part.cyMax, cy);
      for (let dx = -1; dx <= 1; dx += 1) for (let dy = -1; dy <= 1; dy += 1) {
        const next = key + dx * KEY_BASE + dy;
        if ((counts.get(next) ?? 0) >= tau && !component.has(next)) { component.set(next, id); queue.push(next); }
      }
    }
  }
  for (let i = 0; i < rows.length; i += 1) {
    const id = component.get(keys[i]);
    if (id !== undefined) parts[id].rows.push(rows[i]);
  }
  return parts.filter((part) => part.rows.length >= minimum);
}

const median = (frame: Float32Array | number[], rows: ArrayLike<number>) => {
  const values = Float64Array.from({ length: rows.length }, (_, i) => frame[rows[i]]).sort();
  const mid = values.length >> 1;
  return values.length % 2 ? values[mid] : (values[mid - 1] + values[mid]) / 2;
};

const bySize = (a: Cluster, b: Cluster) =>
  b.rows.length - a.rows.length || a.footprint.y0 - b.footprint.y0 || a.footprint.x0 - b.footprint.x0;

/**
 * The nested clusters of the layout (design D2): three grids of 8, 16 and 32 cells along the 2nd to 98th
 * percentile span, dense cells, 8-connected components, and per-level minimum sizes. A cluster is split by
 * the first finer grid that gives at least two parts; a single possible child is never a child.
 * Fewer than 8 points or a zero span give no clusters.
 */
export function buildClusters(x: Float32Array | number[], y: Float32Array | number[]): ClusterTree {
  const n = x.length, tree = emptyTree();
  if (n < MIN_ALL) return tree;
  const xs = Float32Array.from(x), ys = Float32Array.from(y);
  const [loX, hiX] = percentileExtent(xs, ...FIT_PERCENTILES), [loY, hiY] = percentileExtent(ys, ...FIT_PERCENTILES);
  const span = Math.max(hiX - loX, hiY - loY);
  if (!(span > 0)) return tree;
  const frame: Frame = { x: xs, y: ys, x0: loX, y0: loY, span, n };
  const make = (part: Part, grid: number, level: number, parent?: string): Cluster => {
    const side = span / GRID_CELLS[grid], rows = Uint32Array.from(part.rows);
    return {
      id: '', level, rows, parent, children: [],
      footprint: { x0: loX + part.cxMin * side, y0: loY + part.cyMin * side, x1: loX + (part.cxMax + 1) * side, y1: loY + (part.cyMax + 1) * side },
      anchor: { x: median(xs, rows), y: median(ys, rows) },
    };
  };
  const split = (cluster: Cluster, from: number) => {
    for (let grid = from; grid < GRID_CELLS.length; grid += 1) {
      const parts = components(cluster.rows, grid, frame);
      if (parts.length < 2) continue;
      cluster.children = parts.map((part) => make(part, grid, cluster.level + 1)).sort(bySize);
      for (const child of cluster.children) { child.parent = cluster.id; split(child, grid + 1); }
      return;
    }
  };
  const all = Uint32Array.from({ length: n }, (_, i) => i);
  tree.roots = components(all, 0, frame).map((part) => make(part, 0, 0)).sort(bySize);
  for (const root of tree.roots) split(root, 1);
  // Ids come from the order of each level, so they need the whole tree; parents are renamed after.
  const visit = (cluster: Cluster) => { tree.levels[cluster.level].push(cluster); cluster.children.forEach(visit); };
  tree.roots.forEach(visit);
  for (const level of tree.levels) {
    level.sort(bySize);
    level.forEach((cluster, rank) => { cluster.id = `${cluster.level}.${rank}`; tree.byId.set(cluster.id, cluster); });
  }
  for (const cluster of tree.byId.values()) for (const child of cluster.children) child.parent = cluster.id;
  return tree;
}

/** The label words of a decoded response: all that naming reads of it. */
export type LabelTerms = Pick<Projection, 'terms' | 'rowTerms' | 'rowTermStarts'>;

/** A name has at most this many words; a word after the first needs half the best word's score. */
export const MAX_NAME_WORDS = 3;
/** A cluster with no word is named by a scope holding at least this share of its points. */
export const DOMINANT_SCOPE = 0.6;

type Candidate = { word: string; score: number };

/** The words that can name `cluster`, best first (design D4): c-TF-IDF with a row-coverage filter. */
function candidates(cluster: Cluster, terms: LabelTerms, total: Map<number, number>, mean: number): Candidate[] {
  const counts = new Map<number, number>(), rowsWith = new Map<number, number>(), lastRow = new Map<number, number>();
  let weight = 0;
  for (const row of cluster.rows) {
    for (let i = terms.rowTermStarts[row]; i < terms.rowTermStarts[row + 1]; i += 1) {
      const id = terms.rowTerms[i];
      counts.set(id, (counts.get(id) ?? 0) + 1);
      weight += 1;
      if (lastRow.get(id) !== row) { lastRow.set(id, row); rowsWith.set(id, (rowsWith.get(id) ?? 0) + 1); }
    }
  }
  const coverage = Math.max(2, Math.ceil(0.1 * cluster.rows.length)), found: Candidate[] = [];
  for (const [id, count] of counts) {
    if (rowsWith.get(id)! < coverage) continue;
    found.push({ word: terms.terms[id], score: (count / weight) * Math.log(1 + mean / total.get(id)!) });
  }
  found.sort((a, b) => b.score - a.score || (a.word < b.word ? -1 : a.word > b.word ? 1 : 0));
  // Two stems of different languages can show the same word: it names the cluster once, with its best score.
  return found.filter((candidate, index) => found.findIndex((other) => other.word === candidate.word) === index);
}

/** The weighted count of each word over the clusters of a level, and the mean weight of a cluster. */
function levelTotals(clusters: Cluster[], terms: LabelTerms) {
  const total = new Map<number, number>();
  let all = 0;
  for (const cluster of clusters) for (const row of cluster.rows) {
    for (let i = terms.rowTermStarts[row]; i < terms.rowTermStarts[row + 1]; i += 1) {
      total.set(terms.rowTerms[i], (total.get(terms.rowTerms[i]) ?? 0) + 1);
      all += 1;
    }
  }
  return { total, mean: clusters.length ? all / clusters.length : 0 };
}

/** The scope that holds at least `DOMINANT_SCOPE` of the cluster's points, if any. */
function dominantScope(cluster: Cluster, rows: MapRow[]): string | undefined {
  const counts = new Map<string, number>();
  for (const row of cluster.rows) counts.set(rows[row].scope, (counts.get(rows[row].scope) ?? 0) + 1);
  for (const [scope, count] of counts) if (count >= DOMINANT_SCOPE * cluster.rows.length) return scope;
  return undefined;
}

/**
 * The names of the clusters, by cluster id (design D4, D5), from keyword statistics alone. A name is one to
 * three words. Levels are named top-down and each level's clusters largest first; a word names at most one
 * cluster of a level and never repeats a word of the parent's name. A cluster with no such word is named by
 * its dominant scope, or stays unnamed. This is the only function that reads the terms.
 */
export function nameClusters(tree: ClusterTree, terms: LabelTerms, rows: MapRow[]): Map<string, string> {
  const names = new Map<string, string>(), words = new Map<string, string[]>();
  for (const clusters of tree.levels) {
    const { total, mean } = levelTotals(clusters, terms), used = new Set<string>();
    for (const cluster of clusters) {
      const skipped = new Set(cluster.parent ? words.get(cluster.parent) ?? [] : []);
      const pool = candidates(cluster, terms, total, mean).filter((c) => !used.has(c.word) && !skipped.has(c.word));
      const chosen = pool.filter((c, i) => i < MAX_NAME_WORDS && c.score >= pool[0].score / 2);
      if (chosen.length) {
        for (const c of chosen) used.add(c.word);
        words.set(cluster.id, chosen.map((c) => c.word));
        names.set(cluster.id, chosen.map((c) => c.word).join(' '));
        continue;
      }
      const scope = dominantScope(cluster, rows);
      if (scope !== undefined) names.set(cluster.id, scope);
    }
  }
  return names;
}

/** The view must be this many times the fit zoom to show level 1 and level 2 names. */
export const LEVEL_ZOOM = [1, 2, 4] as const;
/** A name shows only when its cluster's footprint on screen is this wide and high (px) and this share of the name's width. */
export const MIN_FOOTPRINT = { width: 48, height: 24, name: 0.6 } as const;
/** Label boxes: padding added to the text width (px), height by level 0 and below, and the cap. */
export const LABEL_PADDING = 8;
export const LABEL_HEIGHT = [20, 16] as const;
export const MAX_LABELS = 12;

export type PlacedLabel = { id: string; level: number; text: string; x: number; y: number; width: number; height: number };

/** Text width in CSS pixels of a name at a level: the label font of that level (design D6). */
export type Measure = (text: string, level: number) => number;

/**
 * The labels to show for a view (design D6). Stateless: the same view gives the same labels. `x` and `y` of a
 * placed label are the centre of its box in plot pixels; `width` and `height` are the box.
 */
export function placeLabels(
  tree: ClusterTree, names: Map<string, string>, view: Viewport, home: number, width: number, height: number, measure: Measure,
): PlacedLabel[] {
  const zoom = view.scale / home;
  const allowed = LEVEL_ZOOM.reduce((level, need, index) => zoom >= need ? index : level, 0);
  const qualifies = (cluster: Cluster) => {
    const text = names.get(cluster.id);
    if (text === undefined || cluster.level > allowed) return false;
    const a = toScreen(view, width, height, cluster.footprint.x0, cluster.footprint.y1), b = toScreen(view, width, height, cluster.footprint.x1, cluster.footprint.y0);
    return b.x - a.x >= MIN_FOOTPRINT.width && b.y - a.y >= MIN_FOOTPRINT.height && b.x - a.x >= MIN_FOOTPRINT.name * measure(text, cluster.level);
  };
  const shown: Cluster[] = [];
  const choose = (cluster: Cluster) => {
    const children = cluster.children.filter(qualifies);
    if (children.length >= 2) children.forEach(choose);
    else if (qualifies(cluster)) shown.push(cluster);
  };
  tree.roots.forEach(choose);
  shown.sort((a, b) => b.rows.length - a.rows.length || a.level - b.level || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  const placed: PlacedLabel[] = [];
  for (const cluster of shown) {
    if (placed.length >= MAX_LABELS) break;
    const text = names.get(cluster.id)!, at = toScreen(view, width, height, cluster.anchor.x, cluster.anchor.y);
    const box = { id: cluster.id, level: cluster.level, text, x: at.x, y: at.y, width: measure(text, cluster.level) + LABEL_PADDING, height: LABEL_HEIGHT[cluster.level === 0 ? 0 : 1] };
    const left = box.x - box.width / 2, right = box.x + box.width / 2, top = box.y - box.height / 2, bottom = box.y + box.height / 2;
    if (left < 0 || top < 0 || right > width || bottom > height) continue;
    if (placed.some((other) => left < other.x + other.width / 2 && right > other.x - other.width / 2 && top < other.y + other.height / 2 && bottom > other.y - other.height / 2)) continue;
    placed.push(box);
  }
  return placed;
}
