import { describe, expect, it } from 'vitest';
import { fit, boxOf } from './projection';
import { nameRegions, placeNames, shades } from './regions';

/** Clouds of 40 records, each with its words; every record also has the word `common`. */
function clouds(at: [number, number, string][], scope = (_: number) => 's') {
  const [x, y, ids, starts]: number[][] = [[], [], [], [0]];
  const terms = ['common', ...at.map(([, , word]) => word)];
  at.forEach(([cx, cy], cloud) => {
    for (let n = 0; n < 40; n++) {
      x.push(cx + Math.sin(n * 12.9898) * 0.6); y.push(cy + Math.cos(n * 78.233) * 0.6);
      ids.push(0, ...(at[cloud][2] ? [cloud + 1] : []));
      starts.push(ids.length);
    }
  });
  const rows = x.map((_, n) => ({ id: String(n), scope: scope(Math.floor(n / 40)), kind: 'k', type: null, state: 'live', summary: '' }));
  return { x: Float32Array.from(x), y: Float32Array.from(y), words: { terms, rowTerms: Uint32Array.from(ids), rowTermStarts: Uint32Array.from(starts) }, rows };
}
const wide = (text: string) => text.length * 7;

describe('regions', () => {
  it('are named by the words that set them apart', () => {
    const { x, y, words, rows } = clouds([[0, 0, 'kiln'], [10, 0, 'rowing'], [5, 9, 'tax']]);
    const broad = nameRegions(x, y, words, rows).filter(({ level }) => level === 0);
    expect(broad.map(({ text }) => text).sort()).toEqual(['kiln', 'rowing', 'tax']);
    expect(broad.map(({ rows }) => rows.length)).toEqual([40, 40, 40]);
  });

  it('have no name when no word sets them apart, not even their scope', () => {
    const same = clouds([[0, 0, ''], [10, 0, ''], [5, 9, '']]);
    expect(nameRegions(same.x, same.y, same.words, same.rows)).toEqual([]);
    const scoped = clouds([[0, 0, ''], [10, 0, ''], [5, 9, '']], (cloud) => `scope-${cloud}`);
    expect(nameRegions(scoped.x, scoped.y, scoped.words, scoped.rows)).toEqual([]);
  });

  it('show broad names first and finer ones when zooming in, none over another', () => {
    const regions = [{ level: 0, rows: [], x: 0, y: 0, text: 'broad' }, { level: 1, rows: [], x: 0.1, y: 0, text: 'under it' }, { level: 1, rows: [], x: 0, y: 1, text: 'finer' }, { level: 3, rows: [], x: 1, y: 0, text: 'finest' }];
    const size = { width: 800, height: 600 };
    const at = (scale: number) => placeNames(regions, { x: 0, y: 0, scale }, 100, size, wide).map(({ text }) => text);
    expect(at(100)).toEqual(['broad']);
    expect(at(200)).toEqual(['broad', 'finer']);
    expect(at(300)).toEqual(['broad', 'finer']);
  });

  it('shade where the records are dense', () => {
    const { x, y } = clouds([[0, 0, ''], [10, 0, '']]);
    const [outer, inner] = shades(x, y);
    expect(outer.length).toBeGreaterThan(inner.length);
    for (const polygon of inner) expect(Math.min(Math.hypot(polygon[0], polygon[1]), Math.hypot(polygon[0] - 10, polygon[1]))).toBeLessThan(2);
    expect(shades(x.slice(0, 5), y.slice(0, 5))).toEqual([]);
    expect(fit(boxOf(x, y), { width: 100, height: 100 }).scale).toBeGreaterThan(0);
  });
});
