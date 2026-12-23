/** What `POST /ui/api/map` returns, decoded, and the arithmetic of looking at it. */
export type MapRow = { id: string; scope: string; kind: string; type: string | null; state: string; summary: string };
export type MapResponse = {
  rows: MapRow[]; component_dim: number; xy_f32le: string; components_f32le: string;
  terms: string[]; row_terms_u32le: string; row_term_starts_u32le: string;
  query_xy_f32le?: string; query_unavailable?: string;
};
export type Point = { x: number; y: number };
export type Projection = {
  rows: MapRow[]; dim: number; x: Float32Array; y: Float32Array; components: Float32Array;
  /** The words of each row, for the names of regions: `rowTerms` from `rowTermStarts[row]` to the next. */
  terms: string[]; rowTerms: Uint32Array; rowTermStarts: Uint32Array;
  query?: Point; queryUnavailable?: string;
};

/** Base64 of little-endian 32-bit values, whatever the byte order here. */
function decode<T extends Float32Array | Uint32Array>(encoded: string, into: (count: number) => T, read: (view: DataView, at: number) => number): T {
  const binary = atob(encoded);
  const view = new DataView(new ArrayBuffer(binary.length));
  for (let i = 0; i < binary.length; i++) view.setUint8(i, binary.charCodeAt(i));
  const values = into(Math.floor(binary.length / 4));
  for (let i = 0; i < values.length; i++) values[i] = read(view, i * 4);
  return values;
}
const floats = (encoded: string) => decode(encoded, (count) => new Float32Array(count), (view, at) => view.getFloat32(at, true));
const integers = (encoded: string) => decode(encoded, (count) => new Uint32Array(count), (view, at) => view.getUint32(at, true));

/** Matrices that do not line up with the rows are an error, never a guess. */
export function decodeMap(response: MapResponse): Projection {
  const { rows, component_dim: dim, terms } = response;
  const xy = floats(response.xy_f32le);
  const components = floats(response.components_f32le);
  const [rowTerms, rowTermStarts] = [integers(response.row_terms_u32le), integers(response.row_term_starts_u32le)];
  const fits = xy.length === rows.length * 2 && components.length === rows.length * dim && rowTermStarts.length === (rows.length ? rows.length + 1 : 0) && (rowTermStarts.at(-1) ?? 0) === rowTerms.length;
  if (!fits || !xy.every(Number.isFinite) || !components.every(Number.isFinite)) throw new Error('The map does not match its records');
  const query = response.query_xy_f32le === undefined ? undefined : floats(response.query_xy_f32le);
  return {
    rows, dim, components, terms, rowTerms, rowTermStarts,
    x: Float32Array.from(rows, (_, i) => xy[i * 2]), y: Float32Array.from(rows, (_, i) => xy[i * 2 + 1]),
    query: query && { x: query[0], y: query[1] }, queryUnavailable: response.query_unavailable,
  };
}

/** Why UMAP has nothing to work with. */
export function umapUnavailable({ rows, dim, components }: Projection): string | undefined {
  if (rows.length < 4) return 'UMAP needs at least 4 records';
  for (let i = dim; i < components.length; i++) if (components[i] !== components[i % dim]) return undefined;
  return 'UMAP cannot separate records with equal embeddings';
}

export type Box = { x0: number; y0: number; x1: number; y1: number };
/** The middle of the view, and how many pixels one unit of the layout takes. */
export type View = { x: number; y: number; scale: number };
export type Size = { width: number; height: number };

/** From the `low` to the `high` share of the values, rounded outward. */
export function extent(values: Float32Array, low: number, high: number): [number, number] {
  const sorted = Float32Array.from(values).sort();
  const last = sorted.length - 1;
  return [sorted[Math.floor(low * last)], sorted[Math.ceil(high * last)]];
}
/** Far outliers must not shrink the rest: the first view holds the bulk of the points. */
export const BULK = [0.02, 0.98] as const;
export function boxOf(x: Float32Array, y: Float32Array, [low, high]: readonly [number, number] = [0, 1]): Box {
  const [[x0, x1], [y0, y1]] = [extent(x, low, high), extent(y, low, high)];
  return { x0, y0, x1, y1 };
}

export function fit(box: Box, { width, height }: Size, margin = 0.06): View {
  const [w, h] = [box.x1 - box.x0, box.y1 - box.y0];
  // One point, or all on a line, still get a zoom.
  const other = Math.max(w, h) || 1;
  const room = 1 + 2 * margin;
  return { x: (box.x0 + box.x1) / 2, y: (box.y0 + box.y1) / 2, scale: Math.max(1e-6, Math.min(width / ((w || other) * room), height / ((h || other) * room))) };
}
/** The layout's y points up, the screen's down. */
export const toScreen = (view: View, { width, height }: Size, x: number, y: number): Point => ({ x: width / 2 + (x - view.x) * view.scale, y: height / 2 - (y - view.y) * view.scale });
export const toLayout = (view: View, { width, height }: Size, x: number, y: number): Point => ({ x: view.x + (x - width / 2) / view.scale, y: view.y - (y - height / 2) / view.scale });
export const pan = (view: View, dx: number, dy: number): View => ({ ...view, x: view.x - dx / view.scale, y: view.y + dy / view.scale });
/** What is under `at` stays there. */
export function zoom(view: View, size: Size, at: Point, by: number, home: number): View {
  const scale = Math.min(home * 60, Math.max(home / 4, view.scale * by));
  const under = toLayout(view, size, at.x, at.y);
  return { x: under.x - (at.x - size.width / 2) / scale, y: under.y + (at.y - size.height / 2) / scale, scale };
}

/** The row nearest to a pixel, within `radius` pixels. */
export function nearest(layout: { x: Float32Array; y: Float32Array }, view: View, size: Size, at: Point, radius: number, allowed?: (row: number) => boolean): number {
  const point = toLayout(view, size, at.x, at.y);
  let [best, least] = [-1, (radius / view.scale) ** 2];
  for (let i = 0; i < layout.x.length; i++) {
    const far = (layout.x[i] - point.x) ** 2 + (layout.y[i] - point.y) ** 2;
    if (far <= least && (!allowed || allowed(i))) [best, least] = [i, far];
  }
  return best;
}

/** The nearest other row from `from` towards an arrow key; straight ahead counts for more than near. */
export function towards(layout: { x: Float32Array; y: Float32Array }, from: Point, dx: number, dy: number, allowed?: (row: number) => boolean): number {
  let [best, least] = [-1, Infinity];
  for (let i = 0; i < layout.x.length; i++) {
    const [x, y] = [layout.x[i] - from.x, layout.y[i] - from.y];
    const [ahead, aside] = [x * dx + y * dy, Math.abs(x * dy - y * dx)];
    if (ahead <= 1e-9 || aside > ahead || (allowed && !allowed(i))) continue;
    if (ahead + 2 * aside < least) [best, least] = [i, ahead + 2 * aside];
  }
  return best;
}
