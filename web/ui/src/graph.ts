import { relationGroups } from './detail';
import type { Memory, MemoryDetails, MemoryGet } from './memories';

/** Drawn nodes per graph, the centre included (design G2). */
export const GRAPH_NODE_LIMIT = 40;
/** IDs per `get` batch (`validate_ids` in src/ops/read.rs). */
export const GET_LIMIT = 100;
/** Square sides in CSS pixels (design G4). */
export const NODE_SIZE = 16;
export const CENTRE_SIZE = 28;
/** Space kept outside the outer ring for labels (design G3). */
const RING_MARGIN = 56;
/** How far the `k`-th extra edge between the same two nodes bows, per step of `ceil(k / 2)` (design G3). */
export const BOW_STEP = 14;

/** The part of a `get` record the graph walks. */
type Source = Pick<MemoryDetails, 'id' | 'links' | 'near_duplicates'>;

/**
 * A finished hop read (`missing` holds the unavailable IDs), `'failed'` when the read failed (its IDs
 * are drawn as unavailable), or `'pending'` before it returns (its hop is not drawn yet).
 */
export type GraphRead = MemoryGet | 'pending' | 'failed';

/**
 * `get` answers a single unknown ID with `not_found` instead of `missing` (src/ops/read.rs), so a
 * one-ID read that fails with `not_found` is the same as `{ memories: [], missing: [id] }`. Any other
 * failure gives `undefined`.
 */
export function notFoundAsMissing(ids: string[], error: unknown): MemoryGet | undefined {
  const code = typeof error === 'object' && error !== null ? (error as { code?: unknown }).code : undefined;
  return ids.length === 1 && code === 'not_found' ? { memories: [], missing: [...ids] } : undefined;
}

const nearDuplicateOrder = (a: { id: string; similarity: number }, b: { id: string; similarity: number }) =>
  b.similarity - a.similarity || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0);

/**
 * The neighbours of one record, each at its first position: the link groups in the order of the detail
 * view (`relationGroups`: `supersedes` out then in, `derived_from` out then in, every other relation by
 * stored name, outgoing first), then near-duplicates by similarity descending and ID descending.
 * Self-links are ignored.
 */
export function neighbours(record: Source): string[] {
  const ids = new Set<string>();
  for (const group of relationGroups(record.links)) for (const id of group.ids) if (id !== record.id) ids.add(id);
  for (const item of [...(record.near_duplicates ?? [])].sort(nearDuplicateOrder)) if (item.id !== record.id) ids.add(item.id);
  return [...ids];
}

/** How many hop-1 nodes are drawn: the cap leaves one place for the centre. */
const hop1Drawn = (all: string[]) => Math.min(all.length, GRAPH_NODE_LIMIT - 1);

/**
 * Every hop-2 neighbour, in order, with the drawn hop-1 node it was first reached from: walk the drawn
 * hop-1 records and take each one's neighbours.
 */
function hop2Parents(centre: Source, hop1: MemoryGet): Map<string, string> {
  const first = neighbours(centre), drawn = first.slice(0, hop1Drawn(first));
  const known = new Set([centre.id, ...first]), records = new Map(hop1.memories.map((memory) => [memory.id, memory]));
  const parents = new Map<string, string>();
  for (const id of drawn) {
    const record = records.get(id);
    if (record) for (const next of neighbours(record)) if (!known.has(next) && !parents.has(next)) parents.set(next, id);
  }
  return parents;
}
const hop2All = (centre: Source, hop1: MemoryGet): string[] => [...hop2Parents(centre, hop1).keys()];

/** The IDs of read 2: the centre's neighbours, first `GET_LIMIT`. The drawn hop-1 nodes are always among them. */
export const hop1Ids = (centre: Source): string[] => neighbours(centre).slice(0, GET_LIMIT);

/**
 * The IDs of read 3: the neighbours of the drawn, readable hop-1 records that are neither the centre nor
 * in hop 1, first `GET_LIMIT`. Empty means read 3 is skipped.
 */
export const hop2Ids = (centre: Source, hop1: MemoryGet): string[] => hop2All(centre, hop1).slice(0, GET_LIMIT);

/** The fields of a memory a node shows. */
export type NodeMemory = Pick<Memory, 'id' | 'scope' | 'kind' | 'summary' | 'state'>;
/** A thing (entity): its canonical key and curated name. */
export type Thing = { key: string; name?: string | null };

export type GraphNode = {
  /** A memory ID, or a thing's key. */
  id: string; hop: 0 | 1 | 2;
  /** Position within the hop, in model order. */
  index: number;
  /** Hop 2 only: the drawn hop-1 node it was first reached from (design G2, hop-2 order). */
  parent?: string;
  /** The record, or `undefined` for an unavailable node (missing, or its read failed) or a thing. */
  memory?: NodeMemory;
  /** Set on a thing node, drawn as a circle (design D20). */
  thing?: Thing;
};

/** `read`: the record is known; `missing`: `get` did not find it; `unread`: past the read limit or its read failed. */
export type MoreEntry = { id: string; hop: 1 | 2; status: 'read' | 'missing' | 'unread'; memory?: NodeMemory; thing?: Thing };

/** A thing's graph, `#graph/<type:key>`: only the characters the route cannot hold are escaped. */
export const thingHref = (key: string) => `#graph/${key.replace(/[%/?#\s]/g, (c) => encodeURIComponent(c))}`;

/**
 * A memory's things in order: its entities as stored, then the other ends of its relations to things
 * (outgoing, then incoming), each once, with the curated name where a relation gives it.
 */
export function thingsOf(record: Pick<MemoryDetails, 'entities' | 'relations'>): Thing[] {
  const things = new Map<string, Thing>();
  for (const key of record.entities) things.set(key, { key });
  for (const relation of [...(record.relations?.outgoing ?? []), ...(record.relations?.incoming ?? [])]) {
    const { key, name } = relation.entity;
    things.set(key, { key, name: name ?? things.get(key)?.name });
  }
  return [...things.values()];
}

export type EdgeType = 'supersedes' | 'derived_from' | 'near_duplicate' | 'other';
export type GraphEdge = {
  key: string; from: string; to: string; type: EdgeType;
  /** The stored relation, or `null` for a near-duplicate. */
  relation: string | null;
  similarity?: number;
  /** Text shown on the edge: the relation, or the similarity to 3 decimals. */
  label: string;
  /** SVG `stroke-dasharray`, `null` for a solid line. */
  dash: string | null;
  width: number;
  /** An arrowhead at `to`: every link, never a near-duplicate. */
  arrow: boolean;
  /** 0 for the first edge between two nodes, `k` for the `k`-th extra one, which is bowed (design G3). */
  parallel: number;
};

export type GraphModel = { nodes: GraphNode[]; edges: GraphEdge[]; more: MoreEntry[] };

/** Line style and arrowhead per edge type (design G5), shared by the edges and the legend's samples. */
export const EDGE_STYLES: Readonly<Record<EdgeType, Pick<GraphEdge, 'dash' | 'width' | 'arrow'>>> = {
  supersedes: { dash: null, width: 1.5, arrow: true },
  derived_from: { dash: '6 4', width: 1.5, arrow: true },
  near_duplicate: { dash: '1.5 3', width: 1.5, arrow: false },
  other: { dash: '8 3 2 3', width: 1, arrow: true },
};

/** The line style, arrowhead and label of an edge (design G5). `relation` is `null` for a near-duplicate. */
export function edgeStyle(relation: string | null, similarity?: number): Pick<GraphEdge, 'type' | 'label' | 'dash' | 'width' | 'arrow'> {
  if (relation === null) return { type: 'near_duplicate', label: (similarity ?? 0).toFixed(3), ...EDGE_STYLES.near_duplicate };
  const type: EdgeType = relation === 'supersedes' || relation === 'derived_from' ? relation : 'other';
  return { type, label: relation, ...EDGE_STYLES[type] };
}

/** Records of a finished read by ID, and the IDs it reported missing. */
function lookup(read: GraphRead) {
  if (read === 'pending' || read === 'failed') return { records: new Map<string, MemoryDetails>(), missing: new Set<string>() };
  return { records: new Map(read.memories.map((memory) => [memory.id, memory])), missing: new Set(read.missing) };
}

/**
 * The graph centred on `centre` from the three reads (design G2): the centre, then hop 1, then hop 2, in
 * order, up to `GRAPH_NODE_LIMIT` nodes; every other known neighbour in `more`, hop 1 first; and the edges
 * of every record read whose ends are both drawn. A pending read adds nothing for its hop; a failed read
 * draws its IDs as unavailable nodes. Which IDs are drawn never depends on what a read returns.
 */
export function graphModel(centre: MemoryDetails, hop1: GraphRead = 'pending', hop2: GraphRead = 'pending'): GraphModel {
  const nodes: GraphNode[] = [{ id: centre.id, hop: 0, index: 0, memory: centre }];
  const more: MoreEntry[] = [];
  const read: MemoryDetails[] = [centre];
  let thingsDrawn = 0;
  const place = (all: string[], hop: 1 | 2, result: GraphRead, room: number, parents?: Map<string, string>) => {
    if (result === 'pending') return;
    const { records, missing } = lookup(result);
    all.forEach((id, index) => {
      const memory = index < GET_LIMIT ? records.get(id) : undefined;
      if (index < room) {
        const parent = parents?.get(id);
        nodes.push(parent === undefined ? { id, hop, index, memory } : { id, hop, index, parent, memory });
        if (memory) read.push(memory);
      } else {
        more.push({ id, hop, memory, status: memory ? 'read' : missing.has(id) ? 'missing' : 'unread' });
      }
    });
  };
  const first = neighbours(centre);
  place(first, 1, hop1, hop1Drawn(first));
  // The centre's things at hop 1, after its memories and within the cap; they are never expanded (design D20).
  if (hop1 !== 'pending') {
    const room = GRAPH_NODE_LIMIT - 1 - hop1Drawn(first);
    thingsOf(centre).forEach((thing, i) => {
      if (i < room) nodes.push({ id: thing.key, hop: 1, index: hop1Drawn(first) + i, thing });
      else more.push({ id: thing.key, hop: 1, status: 'read', thing });
    });
    thingsDrawn = Math.min(room, thingsOf(centre).length);
  }
  if (hop1 !== 'pending' && hop1 !== 'failed') {
    const parents = hop2Parents(centre, hop1);
    place([...parents.keys()], 2, hop2, GRAPH_NODE_LIMIT - 1 - hop1Drawn(first) - thingsDrawn, parents);
  }

  const drawn = new Set(nodes.map((node) => node.id));
  const seen = new Set<string>(), edges: GraphEdge[] = [], pairs = new Map<string, number>();
  const add = (from: string, to: string, relation: string | null, similarity?: number, role = '') => {
    if (from === to || !drawn.has(from) || !drawn.has(to)) return;
    const pair = from < to ? `${from}\u0000${to}` : `${to}\u0000${from}`;
    const key = relation === null ? `near\u0000${pair}` : `link\u0000${from}\u0000${to}\u0000${relation}\u0000${role}`;
    if (seen.has(key)) return;
    seen.add(key);
    const parallel = pairs.get(pair) ?? 0;
    pairs.set(pair, parallel + 1);
    edges.push({ key, from, to, relation, similarity, parallel, ...edgeStyle(relation, similarity) });
  };
  for (const record of read) {
    for (const link of record.links.outgoing) add(link.from, link.to, link.relation);
    for (const link of record.links.incoming) add(link.from, link.to, link.relation);
    for (const item of [...(record.near_duplicates ?? [])].sort(nearDuplicateOrder)) {
      const [a, b] = record.id < item.id ? [record.id, item.id] : [item.id, record.id];
      add(a, b, null, item.similarity);
    }
    for (const relation of record.relations?.outgoing ?? []) add(record.id, relation.entity.key, relation.relation, undefined, relation.role ?? '');
    for (const relation of record.relations?.incoming ?? []) add(relation.entity.key, record.id, relation.relation, undefined, relation.role ?? '');
    for (const key of record.entities) add(record.id, key, MENTIONS);
  }
  return { nodes, edges, more };
}

/** The derived edge from a memory to each thing it names (memory-graph). */
export const MENTIONS = 'mentions';

/** A node of the `graph` read (src/ops/graph.rs). */
export type ApiNode = {
  kind: 'memory' | 'entity'; id: string; key?: string; name?: string | null; aliases?: string[];
  description?: string | null; metadata?: unknown; memories?: number; relations?: number;
  scope?: string; memory_kind?: Memory['kind']; state?: Memory['state']; summary?: string;
};
export type ApiEdge = {
  from: string; to: string; relation: string; role?: string; since?: string; until?: string;
  evidence?: string; similarity?: number; scope?: string;
  /** A relation projected from typed records: the live, visible records that support it. */
  supported_by?: string[];
};
export type GraphResult = { nodes: ApiNode[]; edges: ApiEdge[]; truncated: boolean };

/**
 * The graph centred on a thing, from one `graph` read of depth 2 (design D20): the start node, then hop 1,
 * then hop 2 by their distance over the returned edges, in the read's order, up to `GRAPH_NODE_LIMIT`
 * nodes; the others under `more`; the edges whose ends are both drawn. A thing node's ID is its key.
 */
export function thingModel(result: GraphResult): GraphModel {
  const idOf = new Map(result.nodes.map((node) => [node.id, node.kind === 'entity' ? node.key! : node.id]));
  const ends = result.edges.map((edge) => [idOf.get(edge.from) ?? edge.from, idOf.get(edge.to) ?? edge.to] as const);
  const start = idOf.get(result.nodes[0].id)!;
  const hops = new Map<string, number>([[start, 0]]);
  for (let hop = 1; hop <= 2; hop++) {
    for (const [a, b] of ends) {
      if (hops.get(a) === hop - 1 && !hops.has(b)) hops.set(b, hop);
      if (hops.get(b) === hop - 1 && !hops.has(a)) hops.set(a, hop);
    }
  }
  const view = (node: ApiNode): Pick<GraphNode, 'memory' | 'thing'> => node.kind === 'entity'
    ? { thing: { key: node.key!, name: node.name } }
    : { memory: { id: node.id, scope: node.scope!, kind: node.memory_kind!, summary: node.summary!, state: node.state! } };
  const byHop = (hop: number) => result.nodes.filter((node) => hops.get(idOf.get(node.id)!) === hop);
  const nodes: GraphNode[] = [{ id: start, hop: 0, index: 0, ...view(result.nodes[0]) }];
  const more: MoreEntry[] = [];
  const first = byHop(1), drawnFirst = new Set<string>();
  first.forEach((node, index) => {
    const id = idOf.get(node.id)!;
    if (nodes.length < GRAPH_NODE_LIMIT) { nodes.push({ id, hop: 1, index, ...view(node) }); drawnFirst.add(id); }
    else more.push({ id, hop: 1, status: 'read', ...view(node) });
  });
  byHop(2).forEach((node, index) => {
    const id = idOf.get(node.id)!;
    if (nodes.length < GRAPH_NODE_LIMIT) {
      const parent = ends.find(([a, b]) => (a === id && drawnFirst.has(b)) || (b === id && drawnFirst.has(a)));
      nodes.push({ id, hop: 2, index, parent: parent ? (parent[0] === id ? parent[1] : parent[0]) : undefined, ...view(node) });
    } else more.push({ id, hop: 2, status: 'read', ...view(node) });
  });
  const drawn = new Set(nodes.map((node) => node.id));
  const seen = new Set<string>(), edges: GraphEdge[] = [], pairs = new Map<string, number>();
  result.edges.forEach((edge, i) => {
    const [from, to] = ends[i];
    if (from === to || !drawn.has(from) || !drawn.has(to)) return;
    const relation = edge.relation === 'near_duplicate' ? null : edge.relation;
    const pair = from < to ? `${from}\u0000${to}` : `${to}\u0000${from}`;
    const key = relation === null ? `near\u0000${pair}` : `link\u0000${from}\u0000${to}\u0000${relation}\u0000${edge.role ?? ''}\u0000${edge.scope ?? ''}`;
    if (seen.has(key)) return;
    seen.add(key);
    const parallel = pairs.get(pair) ?? 0;
    pairs.set(pair, parallel + 1);
    edges.push({ key, from, to, relation, similarity: edge.similarity, parallel, ...edgeStyle(relation, edge.similarity) });
  });
  return { nodes, edges, more };
}

export type Point = { x: number; y: number };
export type NodePlace = Point & { size: number; side: 'left' | 'right'; circle?: boolean };
/**
 * An edge from the edge of one square to the edge of the other: a straight line, or with `control` a
 * quadratic curve. `label` is the midpoint, or the curve's apex.
 */
export type EdgePlace = { start: Point; end: Point; control?: Point; label: Point };
export type GraphLayout = {
  nodes: NodePlace[]; edges: EdgePlace[];
  centre: Point; r1: number; r2: number;
};

/** An axis-aligned box: a label or a node square. */
export type Box = { x: number; y: number; width: number; height: number };
const overlaps = (a: Box, b: Box) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
const inside = (a: Box, bounds: Box) => a.x >= bounds.x && a.y >= bounds.y && a.x + a.width <= bounds.x + bounds.width && a.y + a.height <= bounds.y + bounds.height;

/** The point at `t` (0 to 1) along an edge's line or curve. */
export function edgePoint(place: EdgePlace, t: number): Point {
  const { start, end, control } = place;
  if (!control) return { x: start.x + (end.x - start.x) * t, y: start.y + (end.y - start.y) * t };
  const u = 1 - t;
  return { x: u * u * start.x + 2 * u * t * control.x + t * t * end.x, y: u * u * start.y + 2 * u * t * control.y + t * t * end.y };
}

/** Where along an edge its label is tried, in order: the midpoint (or the bowed curve's apex) first. */
export const EDGE_LABEL_STEPS = [0.5, 0.42, 0.58, 0.34, 0.66, 0.26, 0.74, 0.18, 0.82];

const overlapArea = (a: Box, b: Box) =>
  Math.max(0, Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x)) * Math.max(0, Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y));

/**
 * Deterministic greedy label placement: each item, in order, takes its first candidate box that stays
 * inside `bounds` and overlaps no obstacle and no box placed before it. When every candidate overlaps,
 * it takes the one inside `bounds` with the least overlapping area (the first on a tie). Returns the
 * chosen candidate index per item.
 */
export function placeBoxes(candidates: Box[][], obstacles: Box[], bounds: Box): number[] {
  const taken = [...obstacles];
  return candidates.map((options) => {
    let index = options.findIndex((box) => inside(box, bounds) && !taken.some((other) => overlaps(box, other)));
    if (index < 0) {
      let least = Infinity;
      options.forEach((box, i) => {
        const area = (inside(box, bounds) ? 0 : 1e9) + taken.reduce((sum, other) => sum + overlapArea(box, other), 0);
        if (area < least) { least = area; index = i; }
      });
    }
    index = Math.max(0, index);
    if (options[index]) taken.push(options[index]);
    return index;
  });
}

/** Where a ray from the middle of a square of side `size` (or a circle of that diameter) towards `toward` leaves it. */
function squareEdge(at: Point, size: number, toward: Point, circle = false): Point {
  const dx = toward.x - at.x, dy = toward.y - at.y;
  const reach = circle ? Math.hypot(dx, dy) : Math.max(Math.abs(dx), Math.abs(dy));
  if (reach === 0) return { ...at };
  const t = Math.min(1, size / 2 / reach);
  return { x: at.x + dx * t, y: at.y + dy * t };
}

/**
 * The angle of every node (the centre's is 0), as a radial tree (design G3). Each hop-1 node gets a
 * sector of the circle, clockwise from the top in model order, with the weight `max(c, max(1, n2 / n1))`
 * for its `c` drawn hop-2 children; it sits in the middle of its sector, the first one at the top, and its
 * children are spread evenly across the sector on the outer ring. Without hop 2 every weight is 1, so hop 1
 * is evenly spaced. A hop-2 node without a drawn parent (none in practice) falls back to an even spread.
 */
export function ringAngles(model: GraphModel): number[] {
  const hop1 = model.nodes.filter((node) => node.hop === 1);
  const hop2 = model.nodes.filter((node) => node.hop === 2);
  const children = new Map<string, number>();
  for (const node of hop2) if (node.parent !== undefined) children.set(node.parent, (children.get(node.parent) ?? 0) + 1);
  const floor = Math.max(1, hop1.length ? hop2.length / hop1.length : 1);
  const weights = hop1.map((node) => Math.max(children.get(node.id) ?? 0, floor));
  const total = weights.reduce((sum, weight) => sum + weight, 0) || 1;
  const unit = (2 * Math.PI) / total;
  // Sector i spans [start_i, start_i + weight_i * unit), the first one centred on the top.
  const sectors = new Map<string, { start: number; width: number; next: number; count: number }>();
  let start = -Math.PI / 2 - (weights[0] ?? 0) * unit / 2;
  const hop1Angle = new Map<string, number>();
  hop1.forEach((node, i) => {
    const width = weights[i] * unit;
    sectors.set(node.id, { start, width, next: 0, count: children.get(node.id) ?? 0 });
    hop1Angle.set(node.id, start + width / 2);
    start += width;
  });
  return model.nodes.map((node) => {
    if (node.hop === 1) return hop1Angle.get(node.id)!;
    if (node.hop === 2) {
      const sector = node.parent === undefined ? undefined : sectors.get(node.parent);
      if (!sector) return -Math.PI / 2 + (2 * Math.PI * node.index) / hop2.length;
      return sector.start + sector.width * (sector.next++ + 0.5) / sector.count;
    }
    return 0;
  });
}

/**
 * Deterministic positions for a `width` x `height` plot (design G3): the centre in the middle, hop 1 on
 * the ring of radius `r1` and hop 2 on the ring of radius `r2`, at the angles of `ringAngles`.
 * `r2 = min(width, height) / 2 - 56`; `r1` is half of it with hop 2 and three quarters without. Labels go
 * right of nodes right of the centre, left of the others. The `k`-th extra edge between two nodes bows
 * `14 * ceil(k / 2)` px, alternating sides.
 */
export function graphLayout(model: GraphModel, width: number, height: number): GraphLayout {
  const centre = { x: width / 2, y: height / 2 };
  const r2 = Math.max(0, Math.min(width, height) / 2 - RING_MARGIN);
  const angles = ringAngles(model);
  const n2 = model.nodes.filter((node) => node.hop === 2).length;
  const r1 = n2 > 0 ? r2 / 2 : 0.75 * r2;
  const nodes = model.nodes.map((node, i): NodePlace => {
    const circle = node.thing ? { circle: true } : {};
    if (node.hop === 0) return { ...centre, size: CENTRE_SIZE, side: 'left', ...circle };
    const radius = node.hop === 1 ? r1 : r2;
    const x = centre.x + radius * Math.cos(angles[i]), y = centre.y + radius * Math.sin(angles[i]);
    return { x, y, size: NODE_SIZE, side: x > centre.x + 0.5 ? 'right' : 'left', ...circle };
  });
  const at = new Map(model.nodes.map((node, i) => [node.id, nodes[i]]));
  const edges = model.edges.map((edge): EdgePlace => {
    const from = at.get(edge.from)!, to = at.get(edge.to)!;
    const middle = { x: (from.x + to.x) / 2, y: (from.y + to.y) / 2 };
    if (edge.parallel === 0) {
      return { start: squareEdge(from, from.size, to, from.circle), end: squareEdge(to, to.size, from, to.circle), label: middle };
    }
    // Bow on a side fixed by the ordered pair, so the same pair bows the same way whichever end is `from`.
    const [a, b] = edge.from < edge.to ? [from, to] : [to, from];
    const length = Math.hypot(b.x - a.x, b.y - a.y) || 1;
    const normal = { x: -(b.y - a.y) / length, y: (b.x - a.x) / length };
    const bow = BOW_STEP * Math.ceil(edge.parallel / 2) * (edge.parallel % 2 === 1 ? 1 : -1);
    // A quadratic curve's apex lies halfway between the chord's midpoint and the control point.
    const control = { x: middle.x + 2 * bow * normal.x, y: middle.y + 2 * bow * normal.y };
    return {
      start: squareEdge(from, from.size, control, from.circle), end: squareEdge(to, to.size, control, to.circle), control,
      label: { x: middle.x + bow * normal.x, y: middle.y + bow * normal.y },
    };
  });
  return { nodes, edges, centre, r1, r2 };
}
