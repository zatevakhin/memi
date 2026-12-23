import { BULK, boxOf, toScreen, type MapRow, type Projection, type Size, type View } from './projection';

/**
 * The regions of a layout: where records stand close together, and which words set them apart from the rest.
 * They follow from the positions on screen alone, at several scales: broad ones first, finer ones to zoom into.
 */

/** Cells along the longer side of the layout. */
const CELLS = 128;
/** How far a record reaches, in cells: the broader, the fewer regions. */
const REACH = [8, 4, 2, 1] as const;
/** The fewest records of a region: a count, and a share of all. */
const LEAST = [[6, 0.02], [5, 0.006], [4, 0.002], [4, 0.001]] as const;
/** The zoom, against the first view, from which the names of a scale show. */
export const LEVEL_ZOOM = [0, 1.6, 3.2, 6.5] as const;

export type Region = { level: number; rows: number[]; x: number; y: number };
export type RegionName = Region & { text: string };
type Grid = { x0: number; y0: number; cell: number; width: number; height: number; values: Float32Array };

/** Records per cell, each spread over its surroundings. */
export function density(x: Float32Array, y: Float32Array, reach: number): Grid | undefined {
  if (x.length < LEAST[0][0]) return undefined;
  const { x0, y0, x1, y1 } = boxOf(x, y, BULK);
  const cell = Math.max(x1 - x0, y1 - y0) / CELLS;
  if (!(cell > 0)) return undefined;
  // Room around the bulk, for what stands at its edge and a little beyond.
  const room = Math.round(CELLS / 5);
  const [width, height] = [Math.ceil((x1 - x0) / cell) + 2 * room, Math.ceil((y1 - y0) / cell) + 2 * room];
  const grid: Grid = { x0: x0 - room * cell, y0: y0 - room * cell, cell, width, height, values: new Float32Array(width * height) };
  for (let i = 0; i < x.length; i++) { const at = cellOf(grid, x[i], y[i]); if (at >= 0) grid.values[at] += 1; }
  const span = Math.ceil(reach * 2.5);
  const kernel = Array.from({ length: 2 * span + 1 }, (_, k) => Math.exp(-((k - span) ** 2) / (2 * reach * reach)));
  const blur = (from: Float32Array, step: number, size: number, other: number, along: number) => {
    const into = new Float32Array(from.length);
    for (let line = 0; line < other; line++) for (let at = 0; at < size; at++) {
      const value = from[line * along + at * step];
      if (value) for (let k = Math.max(0, at - span); k <= Math.min(size - 1, at + span); k++) into[line * along + k * step] += value * kernel[k - at + span];
    }
    return into;
  };
  grid.values = blur(blur(grid.values, 1, width, height, width), width, height, width, 1);
  return grid;
}
function cellOf(grid: Grid, x: number, y: number) {
  const [cx, cy] = [Math.floor((x - grid.x0) / grid.cell), Math.floor((y - grid.y0) / grid.cell)];
  return cx < 0 || cy < 0 || cx >= grid.width || cy >= grid.height ? -1 : cy * grid.width + cx;
}

/** Every record belongs to the peak it reaches uphill. */
function regionsAt(x: Float32Array, y: Float32Array, level: number): Region[] {
  const grid = density(x, y, REACH[level]);
  if (!grid) return [];
  const { width, height, values } = grid;
  const peaks = new Map<number, number>();
  const climb = (start: number): number => {
    const way: number[] = [];
    let at = start;
    while (!peaks.has(at)) {
      way.push(at);
      let best = at;
      const [cx, cy] = [at % width, Math.floor(at / width)];
      for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) {
        if (cx + dx < 0 || cy + dy < 0 || cx + dx >= width || cy + dy >= height) continue;
        const next = at + dy * width + dx;
        if (values[next] > values[best]) best = next;
      }
      if (best === at) break;
      at = best;
    }
    const peak = peaks.get(at) ?? at;
    for (const cell of way) peaks.set(cell, peak);
    return peak;
  };
  const regions = new Map<number, number[]>();
  for (let i = 0; i < x.length; i++) {
    const at = cellOf(grid, x[i], y[i]);
    if (at < 0) continue;
    const peak = climb(at);
    const rows = regions.get(peak);
    if (rows) rows.push(i); else regions.set(peak, [i]);
  }
  const [count, share] = LEAST[level];
  return [...regions].filter(([, rows]) => rows.length >= Math.max(count, share * x.length))
    .map(([peak, rows]) => ({ level, rows, x: grid.x0 + ((peak % width) + 0.5) * grid.cell, y: grid.y0 + (Math.floor(peak / width) + 0.5) * grid.cell }))
    .sort((a, b) => b.rows.length - a.rows.length || a.y - b.y || a.x - b.x);
}

export type Words = Pick<Projection, 'terms' | 'rowTerms' | 'rowTermStarts'>;
/** A word names a region when this share of its records has it, this many times the share in the whole store. */
const [COMMON, APART] = [0.2, 1.8];
const WORDS = 3;
/** `coach` says nothing that `Quiet Coach` has not said. */
const alike = (a: string, b: string) => { const [one, other] = [a.toLowerCase(), b.toLowerCase()]; return one.includes(other) || other.includes(one); };

/**
 * The regions that have a name, by scale. A name is up to three words. A word names one region of a scale, and a finer region does not repeat the broader one it lies in. A region
 * that no word sets apart has no name: one that says nothing would be worse.
 */
export function nameRegions(x: Float32Array, y: Float32Array, words: Words, rows: MapRow[]): RegionName[] {
  const wordsOf = (row: number) => new Set(words.rowTerms.subarray(words.rowTermStarts[row], words.rowTermStarts[row + 1]));
  const everywhere = new Map<number, number>();
  rows.forEach((_, row) => { for (const word of wordsOf(row)) everywhere.set(word, (everywhere.get(word) ?? 0) + 1); });
  const named: RegionName[] = [];
  let broader = new Map<number, string[]>();
  REACH.forEach((_, level) => {
    const used = new Set<string>();
    const mine = new Map(broader);
    for (const region of regionsAt(x, y, level)) {
      const size = region.rows.length;
      const counts = new Map<number, number>();
      const above = new Map<string, number>();
      for (const row of region.rows) {
        for (const word of wordsOf(row)) counts.set(word, (counts.get(word) ?? 0) + 1);
        for (const word of broader.get(row) ?? []) above.set(word, (above.get(word) ?? 0) + 1);
      }
      const taken = [...used, ...[...above].filter(([, count]) => count >= size / 2).map(([word]) => word)];
      const free = (word: string) => !taken.some((other) => alike(word, other));
      const found = [...counts].flatMap(([word, count]) => {
        const [here, all] = [count / size, everywhere.get(word)! / rows.length];
        const text = words.terms[word];
        return count >= 3 && here >= COMMON && here >= APART * all && free(text) ? [{ text, score: here * Math.log(here / all) }] : [];
      }).sort((a, b) => b.score - a.score || (a.text < b.text ? -1 : 1));
      const chosen = found.filter((one, at) => found.findIndex((other) => alike(one.text, other.text)) === at)
        .slice(0, WORDS).filter((one) => one.score >= found[0].score * 0.6).map((one) => one.text);
      if (!chosen.length) continue;
      for (const word of chosen) used.add(word);
      for (const row of region.rows) mine.set(row, [...(broader.get(row) ?? []), ...chosen]);
      named.push({ ...region, text: chosen.join(', ') });
    }
    broader = mine;
  });
  return named;
}

/** Outlines of where half and most of the records stand, as one polygon per cell, in units of the layout. */
export function shades(x: Float32Array, y: Float32Array): number[][][] {
  const grid = density(x, y, 4.5);
  if (!grid || x.length < 40) return [];
  const { width, height, values, cell } = grid;
  const at = Array.from(x, (_, i) => { const own = cellOf(grid, x[i], y[i]); return own < 0 ? 0 : values[own]; }).sort((a, b) => a - b);
  return [0.25, 0.6].map((share) => {
    const line = at[Math.floor(share * at.length)];
    const polygons: number[][] = [];
    for (let cy = 0; cy + 1 < height; cy++) for (let cx = 0; cx + 1 < width; cx++) {
      const corners = [[cx, cy], [cx + 1, cy], [cx + 1, cy + 1], [cx, cy + 1]].map(([px, py]) => ({ px, py, over: values[py * width + px] - line }));
      if (corners.every(({ over }) => over <= 0)) continue;
      const polygon: number[] = [];
      corners.forEach((corner, n) => {
        const next = corners[(n + 1) % 4];
        if (corner.over > 0) polygon.push(corner.px, corner.py);
        if (corner.over > 0 !== next.over > 0) {
          const part = corner.over / (corner.over - next.over);
          polygon.push(corner.px + (next.px - corner.px) * part, corner.py + (next.py - corner.py) * part);
        }
      });
      polygons.push(polygon.map((value, n) => (n % 2 ? grid.y0 : grid.x0) + (value + 0.5) * cell));
    }
    return polygons;
  });
}

export type PlacedName = { key: string; text: string; broad: boolean; x: number; y: number; width: number };
const [HEIGHT, MOST] = [22, 26];

/** The names a view shows: those of its scale and of the one above, broad and large ones first, none over another. */
export function placeNames(regions: RegionName[], view: View, home: number, size: Size, measure: (text: string, broad: boolean) => number): PlacedName[] {
  const fine = LEVEL_ZOOM.reduce<number>((level, from, n) => (view.scale / home >= from * 0.999 ? n : level), 0);
  const placed: PlacedName[] = [];
  for (const { level, text, x, y } of regions) {
    if (placed.length >= MOST) break;
    if (level > fine || level < fine - 1) continue;
    const at = toScreen(view, size, x, y);
    const broad = level < fine || fine === 0;
    const width = measure(text, broad) + 12;
    if (at.x < 0 || at.y < 0 || at.x > size.width || at.y > size.height) continue;
    // A name at the edge moves in, so that it is whole.
    const [px, py] = [Math.min(size.width - width / 2, Math.max(width / 2, at.x)), Math.min(size.height - HEIGHT / 2, Math.max(HEIGHT / 2, at.y))];
    if (placed.some((other) => Math.abs(px - other.x) < (width + other.width) / 2 && Math.abs(py - other.y) < HEIGHT)) continue;
    placed.push({ key: `${level} ${text}`, text, broad, x: px, y: py, width });
  }
  return placed;
}
