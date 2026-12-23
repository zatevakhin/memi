/**
 * Places badges and line names. Everything here is a pure function without chance or clock, so the same store
 * gives the same picture every time, and nothing moves once it is placed.
 */
export type Point = { x: number; y: number };
export type Box = { id: string; w: number; h: number; /** Has a loop above it. */ loop?: boolean };
export type Tie = { a: string; b: string; /** From 0 to 1. */ weight: number };
export type Rect = { x0: number; y0: number; x1: number; y1: number };

/** Free space kept around each badge, and the height of a loop above one. */
export const GAP = 14;
export const LOOP = 34;

export const overlap = (a: Rect, b: Rect, gap = 0) => a.x0 < b.x1 + gap && b.x0 < a.x1 + gap && a.y0 < b.y1 + gap && b.y0 < a.y1 + gap;

/** A badge is centred on its point; its loop is above it. */
export const rectOf = (box: Box, at: Point): Rect => (
  { x0: at.x - box.w / 2, x1: at.x + box.w / 2, y0: at.y - box.h / 2 - (box.loop ? LOOP : 0), y1: at.y + box.h / 2 });

const byName = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

/** Strongly tied badges follow each other, so that they start out as neighbours. */
function order(boxes: Box[], ties: Tie[]) {
  const tie = new Map<string, number>();
  for (const { a, b, weight } of ties) { tie.set(`${a}\n${b}`, weight); tie.set(`${b}\n${a}`, weight); }
  const between = (a: string, b: string) => tie.get(`${a}\n${b}`) ?? 0;
  const total = (id: string) => boxes.reduce((sum, box) => sum + between(id, box.id), 0);
  const left = [...boxes].sort((a, b) => total(b.id) - total(a.id) || byName(a.id, b.id));
  const placed: Box[] = left.splice(0, 1);
  while (left.length) {
    const pull = (box: Box) => placed.reduce((sum, other) => sum + between(box.id, other.id), 0);
    const next = left.reduce((best, box) => (pull(box) > pull(best) ? box : best));
    left.splice(left.indexOf(next), 1);
    placed.push(next);
  }
  return placed;
}

/** Pushes overlapping badges apart along the shorter way; true when none overlap any more. */
function separate(boxes: Box[], at: Map<string, Point>, passes: number) {
  for (let pass = 0; pass < passes; pass++) {
    let clean = true;
    for (let i = 0; i < boxes.length; i++) for (let j = i + 1; j < boxes.length; j++) {
      const [p, q] = [at.get(boxes[i].id)!, at.get(boxes[j].id)!];
      const [a, b] = [rectOf(boxes[i], p), rectOf(boxes[j], q)];
      if (!overlap(a, b, GAP)) continue;
      clean = false;
      const right = a.x1 + GAP - b.x0; const left = b.x1 + GAP - a.x0;
      const down = a.y1 + GAP - b.y0; const up = b.y1 + GAP - a.y0;
      const x = right <= left ? right : -left; const y = down <= up ? down : -up;
      const slack = 0.01;
      if (Math.abs(x) < Math.abs(y)) { const move = x / 2 + Math.sign(x) * slack; p.x -= move; q.x += move; }
      else { const move = y / 2 + Math.sign(y) * slack; p.y -= move; q.y += move; }
    }
    if (clean) return true;
  }
  return false;
}

export function layout(boxes: Box[], ties: Tie[], width: number, height: number): Map<string, Point> {
  const at = new Map<string, Point>();
  if (!boxes.length) return at;
  const sorted = order(boxes, ties);
  const [cx, cy] = [width / 2, height / 2];
  // A sunflower: the most connected badge in the middle, the others around it.
  sorted.forEach((box, n) => {
    const r = Math.sqrt(n / sorted.length);
    at.set(box.id, { x: cx + r * Math.cos(n * 2.39996) * width * 0.4, y: cy + r * Math.sin(n * 2.39996) * height * 0.4 });
  });
  const links = ties.filter((tie) => tie.a !== tie.b && at.has(tie.a) && at.has(tie.b));
  const inside = () => {
    for (const box of sorted) {
      const p = at.get(box.id)!;
      const top = box.h / 2 + (box.loop ? LOOP : 0) + GAP;
      p.x = Math.min(Math.max(p.x, Math.min(box.w / 2 + GAP, cx)), Math.max(width - box.w / 2 - GAP, cx));
      p.y = Math.min(Math.max(p.y, Math.min(top, cy)), Math.max(height - box.h / 2 - GAP, cy));
    }
  };
  // Badges are wide, so distances count in shares of the picture, not in pixels.
  const reach = 0.62 / Math.sqrt(sorted.length);
  const rounds = 300;
  for (let round = 0; round < rounds; round++) {
    const heat = 0.06 * (1 - round / rounds) ** 1.5;
    const force = new Map(sorted.map((box) => [box.id, { x: 0, y: 0 }]));
    for (let i = 0; i < sorted.length; i++) for (let j = i + 1; j < sorted.length; j++) {
      const [p, q] = [at.get(sorted[i].id)!, at.get(sorted[j].id)!];
      const dx = (p.x - q.x) / width || 1e-4 * (i + 1); const dy = (p.y - q.y) / height || 1e-4 * (j + 1);
      const push = (reach * reach) / (dx * dx + dy * dy);
      const [f, g] = [force.get(sorted[i].id)!, force.get(sorted[j].id)!];
      f.x += dx * push; f.y += dy * push; g.x -= dx * push; g.y -= dy * push;
    }
    for (const { a, b, weight } of links) {
      const [p, q] = [at.get(a)!, at.get(b)!];
      const dx = (p.x - q.x) / width; const dy = (p.y - q.y) / height;
      const pull = (Math.hypot(dx, dy) / reach) * (0.12 + 0.5 * weight);
      const [f, g] = [force.get(a)!, force.get(b)!];
      f.x -= dx * pull; f.y -= dy * pull; g.x += dx * pull; g.y += dy * pull;
    }
    for (const box of sorted) {
      const p = at.get(box.id)!; const f = force.get(box.id)!;
      f.x -= ((p.x - cx) / width) * 1.1; f.y -= ((p.y - cy) / height) * 1.1;
      const size = Math.hypot(f.x, f.y) || 1; const step = Math.min(size * 0.1, heat) / size;
      p.x += f.x * step * width; p.y += f.y * step * height;
    }
    inside();
    separate(sorted, at, 1);
  }
  inside();
  // Growing the picture ends every overlap at the latest when all badges have room side by side.
  while (!separate(sorted, at, 300)) for (const p of at.values()) { p.x = cx + (p.x - cx) * 1.12; p.y = cy + (p.y - cy) * 1.12; }
  return at;
}

/** A free place for one more badge, near what it is tied to; the others stay where they are. */
export function placeOne(box: Box, boxes: Box[], at: Map<string, Point>, ties: Tie[], width: number, height: number): Point {
  const near = ties.flatMap(({ a, b }) => (a === box.id ? at.get(b) : b === box.id ? at.get(a) : undefined) ?? []);
  const mean = (values: number[], other: number) => (values.length ? values.reduce((sum, value) => sum + value, 0) / values.length : other);
  const from = { x: mean(near.map((p) => p.x), width / 2), y: mean(near.map((p) => p.y), height / 2) };
  const taken = boxes.flatMap((other) => { const p = at.get(other.id); return p ? [rectOf(other, p)] : []; });
  let outside: Point | undefined;
  for (let n = 0; ; n++) {
    const r = 12 * Math.sqrt(n);
    const p = { x: from.x + r * Math.cos(n * 2.39996), y: from.y + r * Math.sin(n * 2.39996) };
    const rect = rectOf(box, p);
    if (taken.some((other) => overlap(rect, other, GAP))) continue;
    if (rect.x0 >= GAP && rect.y0 >= GAP && rect.x1 <= width - GAP && rect.y1 <= height - GAP) return p;
    outside ??= p;
    if (r > Math.max(width, height)) return outside;
  }
}

/** Where the line from a badge's middle leaves it towards `to`. */
export function edgeOf(box: Box, at: Point, to: Point): Point {
  const dx = to.x - at.x; const dy = to.y - at.y;
  if (!dx && !dy) return at;
  const share = Math.min(dx ? box.w / 2 / Math.abs(dx) : Infinity, dy ? box.h / 2 / Math.abs(dy) : Infinity);
  return share >= 1 ? at : { x: at.x + dx * share, y: at.y + dy * share };
}

export type Named = { id: string; a: string; b: string; w: number; h: number };

/**
 * Places for the names of lines, the first ones first; a name without a free place gets none. In a narrow
 * picture lines are short and close, so a name beside its line would look like that of another: `beside` is
 * false there.
 */
export function placeNames(lines: Named[], boxes: Box[], at: Map<string, Point>, beside = true): Map<string, Point> {
  const byId = new Map(boxes.map((box) => [box.id, box]));
  const taken = boxes.map((box) => rectOf(box, at.get(box.id)!));
  const names = new Map<string, Point>();
  for (const line of lines) {
    const [a, b] = [byId.get(line.a), byId.get(line.b)];
    if (!a || !b) continue;
    const [p, q] = [at.get(a.id)!, at.get(b.id)!];
    let places: Point[];
    let onLine = 1;
    if (a === b) {
      const top = p.y - a.h / 2 - LOOP - line.h / 2 - 2;
      places = [{ x: p.x, y: top }, { x: p.x + line.w / 2 + 16, y: top + 18 }, { x: p.x - line.w / 2 - 16, y: top + 18 }];
    } else {
      const [from, to] = [edgeOf(a, p, q), edgeOf(b, q, p)];
      const shares = [0.5, 0.42, 0.58, 0.34, 0.66, 0.26, 0.74, 0.18, 0.82];
      const on = shares.map((share) => ({ x: from.x + (to.x - from.x) * share, y: from.y + (to.y - from.y) * share }));
      onLine = on.length;
      // Beside a line that is too short or too crowded to carry its name.
      const [dx, dy] = [to.x - from.x, to.y - from.y];
      const length = Math.hypot(dx, dy) || 1;
      const off = (Math.abs(dy / length) * line.w) / 2 + (Math.abs(dx / length) * line.h) / 2 + 4;
      places = [...on, ...[1, -1].flatMap((way) => on.map((point) => ({ x: point.x - (dy / length) * off * way, y: point.y + (dx / length) * off * way })))];
    }
    if (!beside) places = places.slice(0, onLine);
    for (const place of places) {
      const rect = { x0: place.x - line.w / 2, x1: place.x + line.w / 2, y0: place.y - line.h / 2, y1: place.y + line.h / 2 };
      if (taken.some((other) => overlap(rect, other, 2))) continue;
      taken.push(rect);
      names.set(line.id, place);
      break;
    }
  }
  return names;
}
