import type { Point } from './layout';

/** Neighbours that are tied to the middle in the same way. */
export type Bunch<T> = { id: string; items: T[]; /** Neighbours the answer did not hold. */ beyond: number };
export type FanRow<T> = { bunch: string; side: -1 | 1; at: Point } & ({ kind: 'name' } | { kind: 'item'; item: T } | { kind: 'more'; count: number });
export type Fan<T> = { rows: FanRow<T>[]; /** Where each single node goes. */ single: Point[]; middle: Point; width: number; height: number; /** The width a row may fill. */ room: number };

export const ROW = 32;
/** The most the badge in the middle takes of the width. */
export const MIDDLE = 240;
const SPACE = 14;
/** From the middle down to the first single node, and from one to the next. */
const [DROP, STEP] = [64, 38];
/** Below a narrow picture, for the controls. */
const FOOT = 40;

type Part<T> = { bunch: Bunch<T>; shown: T[]; more: number };
const heightOf = <T>(part: Part<T>) => (1 + part.shown.length + (part.more ? 1 : 0)) * ROW + SPACE;

/**
 * The neighbours of one member: bunches in two columns beside it, or below it in a narrow picture. Rows never
 * share a place, so nothing can overlap. When there are too many, every bunch shows its first ones. `single`
 * nodes, which stand for more than they show, go below the middle, where no bunch is, or after the last bunch.
 */
export function fan<T>(bunches: Bunch<T>[], width: number, height: number, single = 0): Fan<T> {
  const narrow = width < 620;
  const cut = (limit: number) => bunches.map((bunch): Part<T> => {
    // Two names say more than "1 more".
    const shown = bunch.items.length <= limit + 1 && !bunch.beyond ? bunch.items : bunch.items.slice(0, limit);
    return { bunch, shown, more: bunch.items.length - shown.length + bunch.beyond };
  });
  const share = (parts: Part<T>[]) => {
    const sides: [Part<T>[], Part<T>[]] = [[], []];
    const tall = [0, 0];
    for (const part of parts) {
      const side = narrow || tall[1] <= tall[0] ? 1 : 0;
      sides[side].push(part);
      tall[side] += heightOf(part);
    }
    return { sides, tall: Math.max(...tall) };
  };
  let limit = narrow ? 4 : 10;
  let shared = share(cut(limit));
  while (!narrow && limit > 1 && shared.tall > height - 2 * SPACE) shared = share(cut(--limit));

  const total = narrow ? shared.tall + 88 + single * STEP + FOOT : Math.max(height, shared.tall + 2 * SPACE, single && 2 * (DROP + single * STEP));
  const room = narrow ? width - 56 : Math.min(300, (width - MIDDLE - 80) / 2);
  const rows: FanRow<T>[] = [];
  shared.sides.forEach((parts, index) => {
    const side = index ? 1 : -1;
    const tall = parts.reduce((sum, part) => sum + heightOf(part), 0) - SPACE;
    let y = (narrow ? 88 : (total - tall) / 2) + ROW / 2;
    const x = narrow ? 40 : side === 1 ? width - 20 - room : 20;
    const push = (row: { kind: 'name' } | { kind: 'item'; item: T } | { kind: 'more'; count: number }, bunch: string) => { rows.push({ ...row, bunch, side, at: { x, y } }); y += ROW; };
    for (const { bunch, shown, more } of parts) {
      push({ kind: 'name' }, bunch.id);
      for (const item of shown) push({ kind: 'item', item }, bunch.id);
      if (more) push({ kind: 'more', count: more }, bunch.id);
      y += SPACE;
    }
  });
  const middle = { x: width / 2, y: narrow ? 36 : total / 2 };
  const below = Array.from({ length: single }, (_, n): Point => (narrow ? { x: 40, y: 88 + shared.tall + n * STEP + ROW / 2 } : { x: middle.x, y: middle.y + DROP + n * STEP }));
  return { rows, single: below, middle, width, height: total, room };
}
