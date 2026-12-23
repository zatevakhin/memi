import { BULK, boxOf, type Box, type MapRow, type Point, type Projection } from './projection';
import { nameRegions, shades, type RegionName } from './regions';

export const isCurrent = (row: MapRow) => row.state === 'live';

/** The current rows alone, with their places and words. */
function currentOf({ rows, terms, rowTerms, rowTermStarts }: Projection, x: Float32Array, y: Float32Array) {
  const at = rows.flatMap((row, n) => (isCurrent(row) ? [n] : []));
  const words = at.map((n) => rowTerms.subarray(rowTermStarts[n], rowTermStarts[n + 1]));
  const starts = [0];
  for (const own of words) starts.push(starts.at(-1)! + own.length);
  return { rows: at.map((n) => rows[n]), x: Float32Array.from(at, (n) => x[n]), y: Float32Array.from(at, (n) => y[n]), words: { terms, rowTerms: Uint32Array.from(words.flatMap((own) => [...own])), rowTermStarts: Uint32Array.from(starts) } };
}

/**
 * Where the records stand on screen, those that are not current too, whether they are shown or not. The regions,
 * their names and what the first view holds belong to the layout: records that come later join it and change
 * none of them. Regions and names are those of the current records.
 */
export type Layout = {
  rows: MapRow[]; x: Float32Array; y: Float32Array;
  bulk: Box; all: Box;
  regions: RegionName[]; shades: number[][][];
  /** Records that were placed beside their neighbours since. */
  added: number;
};

export function layOut(projection: Projection, { x, y }: { x: Float32Array; y: Float32Array } = projection): Layout {
  const [bulk, all] = x.length ? [boxOf(x, y, BULK), boxOf(x, y)] : [{ x0: 0, y0: 0, x1: 0, y1: 0 }, { x0: 0, y0: 0, x1: 0, y1: 0 }];
  const now = currentOf(projection, x, y);
  return { rows: projection.rows, x, y, bulk, all, regions: nameRegions(now.x, now.y, now.words, now.rows), shades: shades(now.x, now.y), added: 0 };
}

const NEIGHBOURS = 5;
type Near = { row: number; far: number };

/** The rows of `among` whose embeddings are nearest to that of `row`, nearest first. */
function neighbours({ components, dim }: Projection, row: number, among: number[]): Near[] {
  const best: Near[] = [];
  for (const other of among) {
    if (other === row) continue;
    const limit = best.length < NEIGHBOURS ? Infinity : best[NEIGHBOURS - 1].far;
    let far = 0;
    for (let i = 0; i < dim && far < limit; i++) far += (components[row * dim + i] - components[other * dim + i]) ** 2;
    if (far >= limit) continue;
    let at = best.length;
    while (at && best[at - 1].far > far) at--;
    best.splice(at, 0, { row: other, far });
    best.length = Math.min(best.length, NEIGHBOURS);
  }
  return best;
}

/** A small step aside, always the same for a record, so that equal records do not hide each other. */
function aside(id: string): Point {
  let hash = 0;
  for (let i = 0; i < id.length; i++) hash = Math.imul(hash ^ id.charCodeAt(i), 0x01000193);
  const [turn, far] = [((hash >>> 0) % 360) * (Math.PI / 180), 0.6 + ((hash >>> 9) % 100) / 100];
  return { x: Math.cos(turn) * far, y: Math.sin(turn) * far };
}

/**
 * The same layout with the records of a later answer. Records that were there stay where they are; a new one
 * goes beside its nearest neighbours, and so does a `touched` one that has other neighbours than before.
 * `kept` are records to keep although the answer lacks them, because their new embedding is on its way.
 */
export function carry(layout: Layout, before: Projection, next: Projection, touched: ReadonlySet<string>, kept: ReadonlySet<string>): Layout {
  // Nothing to stand beside.
  if (layout.rows.length < 3) return layOut(next);
  const was = new Map(layout.rows.map((row, at) => [row.id, at]));
  const [rows, x, y]: [MapRow[], number[], number[]] = [[], [], []];
  const loose: number[] = [];
  const firm: number[] = [];
  next.rows.forEach((row, at) => (was.has(row.id) && !touched.has(row.id) ? firm : loose).push(at));
  const placeOf = (row: number) => was.get(next.rows[row].id)!;
  const old = new Map(before.rows.map((row, at) => [row.id, at]));
  const firmBefore = firm.flatMap((row) => old.get(next.rows[row].id) ?? []);
  const span = Math.max(layout.all.x1 - layout.all.x0, layout.all.y1 - layout.all.y0) || 1;
  const moved = new Map<number, Point>();
  let added = 0;
  for (const row of loose) {
    const { id } = next.rows[row];
    const near = neighbours(next, row, firm);
    const [here, formerly] = [was.get(id), old.get(id)];
    if (here !== undefined && formerly !== undefined) {
      const same = new Set(neighbours(before, formerly, firmBefore).map((one) => before.rows[one.row].id));
      if (near.filter((one) => same.has(next.rows[one.row].id)).length * 2 >= near.length) continue;
    }
    if (!near.length) { if (here === undefined) moved.set(row, { x: layout.x[0], y: layout.y[0] }); continue; }
    // The middle of the neighbours that stand together with the nearest: between two regions there is nothing.
    const first = placeOf(near[0].row);
    let [sumX, sumY, sum] = [0, 0, 0];
    for (const one of near) {
      const at = placeOf(one.row);
      if (Math.hypot(layout.x[at] - layout.x[first], layout.y[at] - layout.y[first]) > span * 0.06) continue;
      const weight = 1 / (one.far + 1e-6);
      sumX += layout.x[at] * weight; sumY += layout.y[at] * weight; sum += weight;
    }
    const step = aside(id);
    moved.set(row, { x: sumX / sum + step.x * span * 0.008, y: sumY / sum + step.y * span * 0.008 });
    if (here === undefined) added++;
  }
  next.rows.forEach((row, at) => {
    const to = moved.get(at);
    const from = was.get(row.id);
    rows.push(row);
    x.push(to ? to.x : layout.x[from!]);
    y.push(to ? to.y : layout.y[from!]);
  });
  const there = new Set(next.rows.map((row) => row.id));
  layout.rows.forEach((row, at) => { if (!there.has(row.id) && kept.has(row.id)) { rows.push(row); x.push(layout.x[at]); y.push(layout.y[at]); } });
  return { ...layout, rows, x: Float32Array.from(x), y: Float32Array.from(y), added: layout.added + added };
}

/**
 * Where a point of a later PCA belongs in a layout made from an earlier one: the axes turn a little with each
 * new record, and the records in both say how. Least squares of an affine map.
 */
export function into(layout: Layout, next: Projection, point: Point): Point | undefined {
  const was = new Map(layout.rows.map((row, at) => [row.id, at]));
  const m = [0, 0, 0, 0, 0, 0];
  const [r, s] = [[0, 0, 0], [0, 0, 0]];
  next.rows.forEach((row, i) => {
    const at = was.get(row.id);
    if (at === undefined) return;
    const [a, b] = [next.x[i], next.y[i]];
    m[0] += a * a; m[1] += a * b; m[2] += a; m[3] += b * b; m[4] += b; m[5] += 1;
    [a, b, 1].forEach((one, k) => { r[k] += one * layout.x[at]; s[k] += one * layout.y[at]; });
  });
  const [aa, ab, a1, bb, b1, n] = m;
  const det = aa * (bb * n - b1 * b1) - ab * (ab * n - b1 * a1) + a1 * (ab * b1 - bb * a1);
  if (!(Math.abs(det) > 1e-12)) return undefined;
  const solve = ([p, q, t]: number[]) => [
    (p * (bb * n - b1 * b1) - ab * (q * n - b1 * t) + a1 * (q * b1 - bb * t)) / det,
    (aa * (q * n - b1 * t) - p * (ab * n - b1 * a1) + a1 * (ab * t - q * a1)) / det,
    (aa * (bb * t - q * b1) - ab * (ab * t - q * a1) + p * (ab * b1 - bb * a1)) / det,
  ];
  const [u, v] = [solve(r), solve(s)];
  return { x: u[0] * point.x + u[1] * point.y + u[2], y: v[0] * point.x + v[1] * point.y + v[2] };
}
