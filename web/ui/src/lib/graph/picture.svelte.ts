import { GAP, layout, LOOP, placeOne, rectOf, type Box, type Point, type Rect, type Tie } from './layout';
import { names } from '../store.svelte';
import { openingOf, roomFor, type Group, type Shape } from './shape';
import { fitText, widthOf } from './text';

export const BADGE = 20;

/** What a badge shows, measured once: a new count must not make it wider. */
export type Badge = { box: Box; name: string };

function badgeOf(group: Group, loop: boolean, room: number): Badge {
  const name = fitText(group.name, room, 13.5, 500) + (group.sort === 'kind' && names.types.has(group.name) ? ' (untyped)' : '');
  const digits = '0'.repeat(String(group.count).length + 1);
  return { name, box: { id: group.id, w: Math.ceil(6 + BADGE + 8 + widthOf(name, 13.5, 500) + 7 + widthOf(digits, 12.5)), h: 32, loop } };
}

/** One store picture of one size. Its badges stay where they are until the reader moves them. */
export class Picture {
  badges = $state.raw(new Map<string, Badge>());
  at = $state.raw(new Map<string, Point>());

  constructor(private width: number, private height: number) {}

  #badge = (group: Group, loops: Set<string>) => badgeOf(group, loops.has(group.id), Math.min(230, this.width * 0.42));

  #ties(shape: Shape): Tie[] {
    const most = Math.max(1, ...shape.lines.map((line) => line.count));
    return shape.lines.map((line) => ({ a: line.a, b: line.b, weight: (Math.log1p(line.count) / Math.log1p(most)) * (line.named.length ? 1 : 0.4) }));
  }

  /** Takes over what the store has now: new groups find a free place, the others keep theirs. */
  sync(shape: Shape, chosen: string | undefined) {
    const loops = new Set(shape.lines.filter((line) => line.a === line.b).map((line) => line.a));
    const room = roomFor(this.width, this.height);
    const groups = new Map(shape.groups.map((group) => [group.id, group]));
    const ties = this.#ties(shape);
    if (!this.badges.size) {
      const badges = new Map(openingOf(shape, room).map((id) => [id, this.#badge(groups.get(id)!, loops)]));
      this.at = layout([...badges.values()].map((badge) => badge.box), ties, this.width, this.height);
      this.badges = badges;
    }
    const kept = [...this.badges].filter(([id]) => groups.has(id));
    const missing = kept.length < room ? openingOf(shape, room, kept.map(([id]) => id)) : [];
    if (chosen && groups.has(chosen) && !this.badges.has(chosen) && !missing.includes(chosen)) missing.push(chosen);
    if (!missing.length && kept.length === this.badges.size) return;
    const badges = new Map(kept);
    const at = new Map([...this.at].filter(([id]) => groups.has(id)));
    for (const id of missing) {
      const badge = this.#badge(groups.get(id)!, loops);
      at.set(id, placeOne(badge.box, [...badges.values()].map((other) => other.box), at, ties, this.width, this.height));
      badges.set(id, badge);
    }
    this.at = at;
    this.badges = badges;
  }

  move(id: string, dx: number, dy: number) {
    const from = this.at.get(id);
    if (from) this.at = new Map(this.at).set(id, { x: from.x + dx, y: from.y + dy });
  }

  bounds = $derived.by((): Rect => {
    const rects = [...this.badges.values()].flatMap(({ box }) => { const at = this.at.get(box.id); return at ? [rectOf(box, at)] : []; });
    return {
      x0: Math.min(...rects.map((r) => r.x0)) - GAP, y0: Math.min(...rects.map((r) => r.y0)) - GAP - (rects.length ? LOOP / 2 : 0),
      x1: Math.max(...rects.map((r) => r.x1)) + GAP, y1: Math.max(...rects.map((r) => r.y1)) + GAP,
    };
  });
}

const pictures = new Map<string, Picture>();

/** The same picture again when the reader comes back to it, with what they moved. */
export function pictureFor(key: string, width: number, height: number) {
  const id = `${key} ${width}x${height}`;
  const picture = pictures.get(id) ?? new Picture(width, height);
  pictures.set(id, picture);
  return picture;
}
