import type { Kind } from './memories';
import type { Latest } from './recall';

export type MapRow = { id: string; scope: string; kind: string; state: string; summary: string };
export type MapResponse = {
  rows: MapRow[]; component_dim: number; xy_f32le: string; components_f32le: string;
  terms: string[]; row_terms_u32le: string; row_term_starts_u32le: string;
  query_xy_f32le?: string; query_unavailable?: string;
};

/** A decoded `POST /ui/api/map` response. Row `i` owns `x[i]`, `y[i]` and `components[i * dim .. (i + 1) * dim]`. */
export type Projection = {
  rows: MapRow[]; dim: number;
  x: Float32Array<ArrayBuffer>; y: Float32Array<ArrayBuffer>; components: Float32Array<ArrayBuffer>;
  /** Label words; row `i` holds the word ids `rowTerms[rowTermStarts[i] .. rowTermStarts[i + 1]]`, a word repeated for weight. */
  terms: string[]; rowTerms: Uint32Array<ArrayBuffer>; rowTermStarts: Uint32Array<ArrayBuffer>;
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

/** Standard base64 of little-endian UInt32 values, read independently of the host byte order. */
export function decodeU32(encoded: string): Uint32Array<ArrayBuffer> {
  const binary = atob(encoded);
  if (binary.length % 4 !== 0) throw new Error('matrix is not a whole number of UInt32 values');
  const view = new DataView(new ArrayBuffer(binary.length));
  for (let i = 0; i < binary.length; i += 1) view.setUint8(i, binary.charCodeAt(i));
  const values = new Uint32Array(binary.length / 4);
  for (let i = 0; i < values.length; i += 1) values[i] = view.getUint32(i * 4, true);
  return values;
}

/** The label term ids and offsets of a response, checked against the rows and the word list. */
function decodeTerms(response: MapResponse, count: number) {
  const ids = decodeU32(response.row_terms_u32le), starts = decodeU32(response.row_term_starts_u32le);
  if (starts.length !== (count === 0 ? 0 : count + 1)) throw new Error(`label term offsets have ${starts.length} values for ${count} rows`);
  if (starts.length > 0 && starts[0] !== 0) throw new Error('label term offsets do not start at 0');
  for (let i = 1; i < starts.length; i += 1) if (starts[i] < starts[i - 1]) throw new Error('label term offsets decrease');
  if ((starts.length > 0 ? starts[starts.length - 1] : 0) !== ids.length) throw new Error(`label term offsets end at ${starts[starts.length - 1]} for ${ids.length} ids`);
  for (const id of ids) if (id >= response.terms.length) throw new Error(`label term ${id} is outside the ${response.terms.length} words`);
  return { terms: response.terms, rowTerms: ids, rowTermStarts: starts };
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
  return { rows: response.rows, dim, x, y, components, ...decodeTerms(response, count), query, queryUnavailable: response.query_unavailable };
}

export const groupings = ['group', 'scope', 'kind', 'state'] as const;
export type Grouping = typeof groupings[number];
export const groupingLabel: Record<Grouping, string> = { group: 'Scope group', scope: 'Scope', kind: 'Kind', state: 'State' };
export const projections = ['pca', 'umap'] as const;
export type ProjectionMode = typeof projections[number];

/** The `localStorage` keys of the saved Map settings (design D4.4, and D7 of the labels change). */
export const PROJECTION_KEY = 'memi.map.projection';
export const COLOR_KEY = 'memi.map.color';
export const LABELS_KEY = 'memi.map.labels';
export type MapSettings = { projection: ProjectionMode; color: Grouping; labels: boolean };

/** A saved projection, or PCA for a missing or unknown value. */
export const parseProjection = (value: unknown): ProjectionMode =>
  (projections as readonly unknown[]).includes(value) ? value as ProjectionMode : 'pca';
/** A saved colour grouping, or Scope group for a missing or unknown value. */
export const parseGrouping = (value: unknown): Grouping =>
  (groupings as readonly unknown[]).includes(value) ? value as Grouping : 'group';

/** The saved Labels switch: on unless it is saved as `off`. */
export const parseLabels = (value: unknown): boolean => value !== 'off';

/** The line under the legend when Labels is on and no cluster has a name, else nothing. */
export const labelsHint = (labels: boolean, named: number) =>
  labels && named === 0 ? 'No cluster is large enough to label.' : undefined;

type SettingsStorage = Pick<Storage, 'getItem' | 'setItem'>;
const browserStorage = (): SettingsStorage => window.localStorage;

/** The saved Map settings. Storage that is blocked or throws reads as nothing saved. */
export function readMapSettings(storage: () => SettingsStorage = browserStorage): MapSettings {
  const read = (key: string) => { try { return storage().getItem(key); } catch { return null; } };
  return { projection: parseProjection(read(PROJECTION_KEY)), color: parseGrouping(read(COLOR_KEY)), labels: parseLabels(read(LABELS_KEY)) };
}

/** Saves one Map setting; a storage failure is ignored and the choice still applies to this page. */
export function saveMapSetting(key: typeof PROJECTION_KEY | typeof COLOR_KEY | typeof LABELS_KEY, value: string, storage: () => SettingsStorage = browserStorage) {
  try { storage().setItem(key, value); } catch { /* Storage can be blocked or full. */ }
}

/**
 * Flat categorical colours for the points, (light, dark). They carry data only. No indigo, purple or
 * violet, and none of the status red or the overlay colours, so a highlighted point is never confused
 * with a category. The last entry, `SLATE`, is the one grey colour: only an 8th group of exactly 8 gets it,
 * and it is skipped when `Other` is drawn in `--muted`, so grey means `Other` whenever there is one.
 */
export const palette: readonly (readonly [string, string])[] = [
  ['#2f6f9f', '#6fb0e0'], ['#c2651a', '#f0a050'], ['#3f8a4f', '#7fcf8f'], ['#1f8a8a', '#5fcfcf'],
  ['#a8860f', '#e0c050'], ['#8a5a3c', '#c99a78'], ['#b0506a', '#e890a8'], ['#6b7a8c', '#a0b0c4'],
];
export const SLATE = 7;
/** The category of the rows in `Other`, drawn in `--muted`. */
export const OTHER = palette.length;
export const paletteColors = (theme: 'light' | 'dark') => palette.map(([light, dark]) => theme === 'dark' ? dark : light);

/**
 * The fixed palette position of each kind, shared by the Map's Kind colouring and the Graph (design G7):
 * note blue, fact orange, preference green, procedure teal, event ochre, insight rose. Brown (5) and
 * `SLATE` are never a kind colour, so a kind is never grey.
 */
export const KIND_COLORS: Readonly<Record<Kind, number>> = {
  note: 0, fact: 1, preference: 2, procedure: 3, event: 4, insight: 6,
};

/** `color` is a palette position, or `OTHER`. */
export type Group = { label: string; count: number; color: number };
/**
 * `groups` have their own colours, largest first; `other` holds the rest, largest first, drawn as one `Other`.
 * `category[i]` is the colour of row `i`: a palette position or `OTHER`.
 */
export type Grouped = { groups: Group[]; other: Group[]; otherCount: number; category: Uint8Array<ArrayBuffer> };

/** The value a row is grouped by. A scope group is the prefix up to the first colon (`fleet:`), or the bare scope. */
export function groupKey(row: MapRow, by: Grouping) {
  if (by !== 'group') return row[by];
  const colon = row.scope.indexOf(':');
  return colon < 0 ? row.scope : row.scope.slice(0, colon + 1);
}

const byName = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

const kindColor = (label: string): number | undefined =>
  Object.hasOwn(KIND_COLORS, label) ? KIND_COLORS[label as Kind] : undefined;

/**
 * Groups ranked by point count, ties by name. By kind, every kind gets its fixed `KIND_COLORS` entry and
 * an unknown kind falls into `Other`. Otherwise up to 8 groups each get the palette colour of their rank;
 * with more, the 7 largest get the 7 non-grey colours in rank order and the rest are one `Other`, so
 * colours never repeat and no row is dropped. The result depends only on the rows' values, not on their order.
 */
export function groupRows(rows: MapRow[], by: Grouping): Grouped {
  const counts = new Map<string, number>();
  for (const row of rows) { const key = groupKey(row, by); counts.set(key, (counts.get(key) ?? 0) + 1); }
  const ranked = [...counts].map(([label, count]) => ({ label, count }))
    .sort((a, b) => b.count - a.count || byName(a.label, b.label));
  let groups: Group[], other: Group[];
  if (by === 'kind') {
    groups = ranked.flatMap((group) => { const color = kindColor(group.label); return color === undefined ? [] : [{ ...group, color }]; });
    other = ranked.filter((group) => kindColor(group.label) === undefined).map((group) => ({ ...group, color: OTHER }));
  } else {
    const many = ranked.length > palette.length;
    const colors = palette.map((_, index) => index).filter((index) => !many || index !== SLATE);
    groups = ranked.slice(0, colors.length).map((group, rank) => ({ ...group, color: colors[rank] }));
    other = ranked.slice(colors.length).map((group) => ({ ...group, color: OTHER }));
  }
  const colorOf = new Map([...groups, ...other].map((group) => [group.label, group.color]));
  const category = Uint8Array.from(rows, (row) => colorOf.get(groupKey(row, by))!);
  return { groups, other, otherCount: other.reduce((sum, group) => sum + group.count, 0), category };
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

/** A plot viewport: centre in data units, and `scale` maps data units to [-1, 1] on the longer side. */
export type Viewport = { x: number; y: number; scale: number };

/** The `rank`-th smallest value (0-based) of `values`. */
function nth(values: Float32Array, rank: number) {
  if (rank === 0) return values.reduce((a, b) => Math.min(a, b), Infinity);
  if (rank === values.length - 1) return values.reduce((a, b) => Math.max(a, b), -Infinity);
  return Float32Array.from(values).sort()[rank];
}

/** The fit percentiles: the bulk of the points, so a few far outliers do not shrink the rest. */
export const FIT_PERCENTILES = [0.02, 0.98] as const;

/** The extent of `values` from the `low` to the `high` percentile, by nearest rank rounded outward. */
export function percentileExtent(values: Float32Array, low: number, high: number): [number, number] {
  const last = values.length - 1;
  return [nth(values, Math.floor(low * last)), nth(values, Math.ceil(high * last))];
}

/**
 * The viewport that fits the points into a `width` x `height` plot: the 2nd to 98th percentile extent of each
 * axis, or with `all` the full extent, plus any `extra` marker, centred with `margin` of the extent on each
 * side. The scale is the same on both axes, so distances keep their meaning. Points outside stay drawn and
 * are reached by pan or zoom.
 */
export function fitViewport(
  x: Float32Array, y: Float32Array, width: number, height: number,
  { extra, all = false, margin = 0.05 }: { extra?: { x: number; y: number }; all?: boolean; margin?: number } = {},
): Viewport {
  const count = x.length;
  if (count === 0 || width <= 0 || height <= 0) return { x: 0, y: 0, scale: 1 };
  const [low, high] = all ? [0, 1] : FIT_PERCENTILES;
  let [minX, maxX] = percentileExtent(x, low, high), [minY, maxY] = percentileExtent(y, low, high);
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
