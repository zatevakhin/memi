import type { Latest } from './recall';

export type MapRow = { id: string; scope: string; kind: string; state: string; summary: string };
export type MapResponse = {
  rows: MapRow[]; component_dim: number; xy_f32le: string; components_f32le: string;
  query_xy_f32le?: string; query_unavailable?: string;
};

/** A decoded `POST /api/map` response. Row `i` owns `x[i]`, `y[i]` and `components[i * dim .. (i + 1) * dim]`. */
export type Projection = {
  rows: MapRow[]; dim: number;
  x: Float32Array<ArrayBuffer>; y: Float32Array<ArrayBuffer>; components: Float32Array<ArrayBuffer>;
  query?: { x: number; y: number }; queryUnavailable?: string;
};

/** Standard base64 of row-major little-endian Float32 values, read independently of the host byte order. */
export function decodeF32(encoded: string): Float32Array<ArrayBuffer> {
  const binary = atob(encoded);
  if (binary.length % 4 !== 0) throw new Error('matrix is not a whole number of Float32 values');
  const view = new DataView(new ArrayBuffer(binary.length));
  for (let i = 0; i < binary.length; i += 1) view.setUint8(i, binary.charCodeAt(i));
  const values = new Float32Array(binary.length / 4);
  for (let i = 0; i < values.length; i += 1) {
    values[i] = view.getFloat32(i * 4, true);
    if (!Number.isFinite(values[i])) throw new Error('matrix holds a non-finite value');
  }
  return values;
}

/** Decodes the matrices and checks that they line up with the rows; a mismatch is an error, never a guess. */
export function decodeMap(response: MapResponse): Projection {
  const count = response.rows.length, dim = response.component_dim;
  const xy = decodeF32(response.xy_f32le), components = decodeF32(response.components_f32le);
  if (!Number.isInteger(dim) || dim < 0) throw new Error('invalid component dimension');
  if (xy.length !== count * 2) throw new Error(`XY matrix has ${xy.length} values for ${count} rows`);
  if (components.length !== count * dim) throw new Error(`component matrix has ${components.length} values for ${count} rows of ${dim}`);
  const x = new Float32Array(count), y = new Float32Array(count);
  for (let i = 0; i < count; i += 1) { x[i] = xy[i * 2]; y[i] = xy[i * 2 + 1]; }
  let query: Projection['query'];
  if (response.query_xy_f32le !== undefined) {
    const point = decodeF32(response.query_xy_f32le);
    if (point.length !== 2) throw new Error(`query point has ${point.length} values`);
    query = { x: point[0], y: point[1] };
  }
  return { rows: response.rows, dim, x, y, components, query, queryUnavailable: response.query_unavailable };
}

export const groupings = ['scope', 'kind', 'state'] as const;
export type Grouping = typeof groupings[number];
export const projections = ['pca', 'umap'] as const;
export type ProjectionMode = typeof projections[number];

/**
 * Flat categorical colours for the points, (light, dark). They carry data only. No indigo, purple or
 * violet, and none of the status red or the overlay colours, so a highlighted point is never confused
 * with a category.
 */
export const palette: readonly (readonly [string, string])[] = [
  ['#2f6f9f', '#6fb0e0'], ['#c2651a', '#f0a050'], ['#3f8a4f', '#7fcf8f'], ['#1f8a8a', '#5fcfcf'],
  ['#a8860f', '#e0c050'], ['#8a5a3c', '#c99a78'], ['#6b7a8c', '#a0b0c4'], ['#b0506a', '#e890a8'],
];
export const paletteColors = (theme: 'light' | 'dark') => palette.map(([light, dark]) => theme === 'dark' ? dark : light);

export type Group = { label: string; count: number; color: number };
export type Grouped = { groups: Group[]; category: Uint8Array<ArrayBuffer> };

/**
 * One group per distinct value, sorted by label. The category of a row is its group's position in the
 * palette; once the palette is used up colours repeat, and no row is dropped.
 */
export function groupRows(rows: MapRow[], by: Grouping): Grouped {
  const labels = [...new Set(rows.map((row) => row[by]))].sort();
  const position = new Map(labels.map((label, index) => [label, index]));
  const groups = labels.map((label, index) => ({ label, count: 0, color: index % palette.length }));
  const category = new Uint8Array(rows.length);
  rows.forEach((row, index) => {
    const group = groups[position.get(row[by])!];
    group.count += 1;
    category[index] = group.color;
  });
  return { groups, category };
}

/** Row positions of the latest playground results that this map has points for, in result order. */
export function overlayRows(rows: MapRow[], latest: Latest | undefined): number[] {
  if (!latest) return [];
  const position = new Map(rows.map((row, index) => [row.id, index]));
  return latest.ids.flatMap((id) => position.has(id) ? [position.get(id)!] : []);
}

/**
 * Whether the map should ask the server to project the latest query: a semantic or hybrid submission
 * with a nonblank query whose semantic signal did not degrade.
 */
export function wantsQuery(latest: Latest | undefined): latest is Latest {
  return !!latest && (latest.mode === 'semantic' || latest.mode === 'hybrid') && latest.query.trim() !== ''
    && !latest.degraded.some((item) => item.signal === 'semantic');
}

/** The `query` of the map request; `undefined` leaves the field out. UMAP never asks. */
export const queryText = (mode: ProjectionMode, latest: Latest | undefined) =>
  mode === 'pca' && wantsQuery(latest) ? latest.query : undefined;

/** The query marker. Only the PCA basis can place it; UMAP has no out-of-sample transform. */
export function queryPoint(projection: Projection, mode: ProjectionMode, latest: Latest | undefined) {
  return mode === 'pca' && wantsQuery(latest) ? projection.query : undefined;
}

const QUERY_REASONS: Record<string, string> = {
  no_basis: 'there are too few points to define a basis',
  generation_changed: 'the embeddings changed while the query was embedded',
  incompatible_vector: 'the query vector does not match the stored embeddings',
  semantic_timeout: 'the embedding endpoint did not answer in time',
};

/** Why the PCA map has no query marker although the latest run was semantic or hybrid. */
export function queryNote(projection: Projection, mode: ProjectionMode, latest: Latest | undefined) {
  if (mode !== 'pca') return latest && (latest.mode !== 'keyword') && latest.query.trim() !== '' ? 'No query point in UMAP; UMAP cannot place new points.' : undefined;
  if (!latest || latest.query.trim() === '') return undefined;
  if (latest.mode === 'keyword') return 'No query point: the latest recall used keyword mode.';
  if (latest.degraded.some((item) => item.signal === 'semantic')) return 'No query point: the latest recall had no semantic signal.';
  if (projection.query) return undefined;
  const reason = projection.queryUnavailable;
  return `No query point: ${reason ? QUERY_REASONS[reason] ?? reason : 'the server returned none'}.`;
}

/** UMAP needs neighbours and a spread of positions; otherwise says why it cannot run. */
export function umapUnavailable(projection: Projection): string | undefined {
  if (projection.rows.length < 4) return 'UMAP needs at least 4 points.';
  if (projection.dim < 2) return 'UMAP needs at least 2 PCA components.';
  const { components, dim } = projection;
  for (let i = dim; i < components.length; i += 1) if (components[i] !== components[i % dim]) return undefined;
  return 'UMAP cannot separate points that have identical embeddings.';
}

/** The epoch budget for a point count; large sets get fewer epochs to keep the wait bounded. */
export const umapEpochs = (count: number) => count > 10_000 ? 150 : 300;
/** Epochs advanced per `step`, so progress text updates and the page keeps responding. */
export const UMAP_STEP = 10;

/** Plain text for a map without points, from the embedding status. */
export function emptyText(status: { endpoint: string | null; embedded: number; pending: number; failed: number; reembedding: boolean } | undefined): string {
  if (!status) return 'No memories have a usable embedding.';
  if (!status.endpoint) return 'No embeddings are configured, so there is nothing to plot.';
  if (status.reembedding) return `Re-embedding is in progress (${status.embedded} embedded, ${status.pending} pending, ${status.failed} failed). Memories without a current embedding are not plotted.`;
  if (status.pending > 0) return `Nothing is embedded yet (${status.pending} pending, ${status.failed} failed).`;
  return 'No memories have a usable embedding.';
}

/** An Embedding Atlas viewport: centre in data units, and `scale` maps data units to [-1, 1] on the longer side. */
export type Viewport = { x: number; y: number; scale: number };

/** The `rank`-th smallest value (0-based) of `values`. */
function nth(values: Float32Array, rank: number) {
  if (rank === 0) return values.reduce((a, b) => Math.min(a, b), Infinity);
  if (rank === values.length - 1) return values.reduce((a, b) => Math.max(a, b), -Infinity);
  return Float32Array.from(values).sort()[rank];
}

/**
 * The viewport that fits the points (and any extra marker) into a `width` x `height` plot with a margin of
 * `margin` of the extent on each side. The most extreme 0.5% of points per side are left out of the extent
 * so a few outliers do not shrink the rest; with fewer than 200 points every point is inside.
 */
export function fitViewport(
  x: Float32Array, y: Float32Array, width: number, height: number, extra?: { x: number; y: number }, margin = 0.06,
): Viewport {
  const count = x.length;
  if (count === 0 || width <= 0 || height <= 0) return { x: 0, y: 0, scale: 1 };
  const trim = Math.floor(count * 0.005);
  let [minX, maxX, minY, maxY] = [nth(x, trim), nth(x, count - 1 - trim), nth(y, trim), nth(y, count - 1 - trim)];
  if (extra) {
    minX = Math.min(minX, extra.x); maxX = Math.max(maxX, extra.x);
    minY = Math.min(minY, extra.y); maxY = Math.max(maxY, extra.y);
  }
  // A single point or a line still gets a finite zoom: give a zero extent the size of the other one, or 1.
  const spanX = maxX - minX, spanY = maxY - minY, fallback = Math.max(spanX, spanY) || 1;
  const rangeX = (spanX || fallback) * (1 + 2 * margin), rangeY = (spanY || fallback) * (1 + 2 * margin);
  const pixelsPerUnit = Math.min(width / rangeX, height / rangeY);
  return { x: (minX + maxX) / 2, y: (minY + maxY) / 2, scale: (2 * pixelsPerUnit) / Math.max(width, height) };
}

/** The nearest row within `radius` of a point, or `-1`. Distances are squared in the plot's units. */
export function nearestRow(x: number[] | Float32Array, y: number[] | Float32Array, px: number, py: number, radius: number): number {
  let best = -1, bestDistance = radius * radius;
  for (let i = 0; i < x.length; i += 1) {
    const distance = (x[i] - px) ** 2 + (y[i] - py) ** 2;
    if (distance <= bestDistance) { best = i; bestDistance = distance; }
  }
  return best;
}

/** Pixels per data unit of a viewport in a `width` x `height` plot. */
export const pixelsPerUnit = (view: Viewport, width: number, height: number) => view.scale * Math.max(width, height) / 2;

/** Where a data point lands in the plot, in CSS pixels from its top left; data y points up, screen y down. */
export function toScreen(view: Viewport, width: number, height: number, x: number, y: number) {
  const perUnit = pixelsPerUnit(view, width, height);
  return { x: width / 2 + (x - view.x) * perUnit, y: height / 2 - (y - view.y) * perUnit };
}

/** The data point under a plot pixel: the inverse of `toScreen`. */
export function toData(view: Viewport, width: number, height: number, px: number, py: number) {
  const perUnit = pixelsPerUnit(view, width, height);
  return { x: view.x + (px - width / 2) / perUnit, y: view.y - (py - height / 2) / perUnit };
}

/** Moves the view with a drag of `dx`, `dy` pixels: the data under the pointer stays under it. */
export function panViewport(view: Viewport, width: number, height: number, dx: number, dy: number): Viewport {
  const perUnit = pixelsPerUnit(view, width, height);
  return { x: view.x - dx / perUnit, y: view.y + dy / perUnit, scale: view.scale };
}

/**
 * Zooms by `factor` about a plot pixel so the data under it stays put. The zoom stays within `limit` times
 * the `home` scale either way, so the data can neither vanish into a dot nor be magnified without end.
 */
export function zoomViewport(view: Viewport, width: number, height: number, px: number, py: number, factor: number, home: number, limit = 200): Viewport {
  const scale = Math.min(home * limit, Math.max(home / limit, view.scale * factor));
  const anchor = toData(view, width, height, px, py);
  const perUnit = (scale * Math.max(width, height)) / 2;
  return { x: anchor.x - (px - width / 2) / perUnit, y: anchor.y + (py - height / 2) / perUnit, scale };
}

/** The row nearest a plot pixel within `radius` pixels, or `-1`. */
export function hitTest(view: Viewport, width: number, height: number, x: Float32Array, y: Float32Array, px: number, py: number, radius: number): number {
  const at = toData(view, width, height, px, py);
  return nearestRow(x, y, at.x, at.y, radius / pixelsPerUnit(view, width, height));
}

/** Row positions ordered by category, with `starts[c]..starts[c + 1]` the rows of category `c`. */
export function bucketRows(category: Uint8Array, categories: number): { order: Uint32Array; starts: Uint32Array } {
  const starts = new Uint32Array(categories + 1);
  for (const value of category) starts[value + 1] += 1;
  for (let i = 0; i < categories; i += 1) starts[i + 1] += starts[i];
  const next = starts.slice(0, categories), order = new Uint32Array(category.length);
  category.forEach((value, row) => { order[next[value]++] = row; });
  return { order, starts };
}
