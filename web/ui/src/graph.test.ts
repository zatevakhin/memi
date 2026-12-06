import { describe, expect, it } from 'vitest';
import { ApiFailure } from './api';
import {
  BOW_STEP, CENTRE_SIZE, edgeStyle, GET_LIMIT, GRAPH_NODE_LIMIT, graphLayout, graphModel, hop1Ids, hop2Ids, neighbours, NODE_SIZE,
  notFoundAsMissing, ringAngles, edgePoint, placeBoxes, EDGE_LABEL_STEPS, type GraphModel,
} from './graph';
import type { Link, MemoryDetails, MemoryGet } from './memories';

const link = (from: string, to: string, relation: string): Link => ({ from, to, relation, created_at: '2026-11-20T10:00:00Z' });

type Shape = { out?: [string, string][]; in?: [string, string][]; near?: [string, number][]; kind?: MemoryDetails['kind']; state?: MemoryDetails['state'] };
/** A `get` record: `out` is `[relation, to]`, `in` is `[relation, from]`, `near` is `[id, similarity]`. */
const record = (id: string, shape: Shape = {}): MemoryDetails => ({
  id, scope: 'work', kind: shape.kind ?? 'note', summary: `Summary ${id}`, source: 'test', entities: [], topics: [], connections: [],
  importance: 0.5, pinned: false, state: shape.state ?? 'live', status_reason: null, version: 1, metadata: null, managed: null,
  embedding: { state: 'embedded' },
  usage: { access_count: 0, last_accessed_at: null, use_count: 0, last_used_at: null, recall_count: 0, last_recalled_at: null },
  created_at: '2026-11-20T10:00:00Z', updated_at: '2026-11-20T10:00:00Z', consolidated_at: null, expires_at: null, invalidated_at: null,
  forgotten_at: null,
  links: {
    outgoing: (shape.out ?? []).map(([relation, to]) => link(id, to, relation)),
    incoming: (shape.in ?? []).map(([relation, from]) => link(from, id, relation)),
  },
  near_duplicates: (shape.near ?? []).map(([other, similarity]) => ({ id: other, similarity })),
});
const got = (memories: MemoryDetails[], missing: string[] = []): MemoryGet => ({ memories, missing });
/** IDs `prefix00..` that sort in creation order. */
const ids = (prefix: string, n: number) => Array.from({ length: n }, (_, i) => `${prefix}${String(i).padStart(3, '0')}`);
const hub = (id: string, targets: string[], relation = 'depends_on') => record(id, { out: targets.map((to) => [relation, to]) });
const drawnIds = (model: GraphModel, hop?: number) => model.nodes.filter((node) => hop === undefined || node.hop === hop).map((node) => node.id);

describe('neighbour order', () => {
  it('puts_reserved_relations_first_then_custom_by_name_then_near_duplicates_by_similarity_and_id', () => {
    const centre = record('m', {
      out: [['split_from', 'z'], ['derived_from', 'a'], ['derived_from', 'b'], ['supersedes', 'o'], ['contradicts', 'c']],
      in: [['derived_from', 'i'], ['supersedes', 'n'], ['depends_on', 'd'], ['split_from', 's']],
      // Not in get's order on purpose: similarity descending, ties by ID descending.
      near: [['w', 0.9], ['y', 0.95], ['x', 0.9], ['a', 0.99]],
    });
    expect(neighbours(centre)).toEqual(['o', 'n', 'a', 'b', 'i', 'c', 'd', 'z', 's', 'y', 'x', 'w']);
    expect(hop1Ids(centre)).toEqual(neighbours(centre));
  });

  it('keeps_an_id_at_its_first_position_and_ignores_self_links', () => {
    const centre = record('m', {
      out: [['supersedes', 'o'], ['related', 'm'], ['depends_on', 'o']],
      in: [['related', 'm'], ['derived_from', 'o']],
      near: [['o', 0.97], ['m', 1]],
    });
    expect(neighbours(centre)).toEqual(['o']);
    const model = graphModel(centre, got([record('o', { in: [['supersedes', 'm'], ['depends_on', 'm']], out: [['derived_from', 'm']] })]));
    expect(model.edges.some((edge) => edge.from === edge.to)).toBe(false);
    expect(model.edges.map((edge) => [edge.from, edge.to, edge.type])).toEqual([
      ['m', 'o', 'supersedes'], ['m', 'o', 'other'], ['o', 'm', 'derived_from'], ['m', 'o', 'near_duplicate'],
    ]);
  });
});

describe('edges', () => {
  it('dedupes_a_link_seen_from_both_ends_and_a_near_duplicate_pair', () => {
    const centre = record('m', { out: [['supersedes', 'o']], near: [['x', 0.95]] });
    const model = graphModel(centre, got([
      record('o', { in: [['supersedes', 'm']] }),
      record('x', { near: [['m', 0.95]] }),
    ]), 'pending');
    expect(model.edges.map((edge) => [edge.from, edge.to, edge.relation])).toEqual([['m', 'o', 'supersedes'], ['m', 'x', null]]);
    // The same two ends with a different relation, or the opposite direction, are separate edges.
    const two = graphModel(record('m', { out: [['supersedes', 'o'], ['depends_on', 'o']], in: [['depends_on', 'o']] }),
      got([record('o', { in: [['supersedes', 'm'], ['depends_on', 'm']], out: [['depends_on', 'm']] })]));
    expect(two.edges.map((edge) => `${edge.from}>${edge.to}:${edge.relation}`)).toEqual(['m>o:supersedes', 'm>o:depends_on', 'o>m:depends_on']);
  });

  it('draws_edges_only_between_drawn_nodes_including_between_two_hop_1_nodes', () => {
    // Hop 1 fills the graph: a and b are drawn, the 40th neighbour is not.
    const first = ids('h', GRAPH_NODE_LIMIT);
    const centre = hub('m', first);
    const a = record(first[0], { in: [['depends_on', 'm']], out: [['split_from', first[1]], ['split_from', first[39]]] });
    const b = record(first[1], { in: [['depends_on', 'm'], ['split_from', first[0]]] });
    const model = graphModel(centre, got([a, b, ...first.slice(2).map((id) => record(id, { in: [['depends_on', 'm']] }))]), got([]));
    expect(drawnIds(model)).toHaveLength(GRAPH_NODE_LIMIT);
    expect(drawnIds(model)).not.toContain(first[39]);
    expect(model.edges.filter((edge) => edge.relation === 'split_from').map((edge) => [edge.from, edge.to])).toEqual([[first[0], first[1]]]);
    expect(model.edges.every((edge) => drawnIds(model).includes(edge.from) && drawnIds(model).includes(edge.to))).toBe(true);
    expect(model.edges.filter((edge) => edge.relation === 'depends_on')).toHaveLength(GRAPH_NODE_LIMIT - 1);
  });

  it('styles_every_relation_with_an_arrow_for_links_and_none_for_near_duplicates', () => {
    expect(edgeStyle('supersedes')).toEqual({ type: 'supersedes', label: 'supersedes', dash: null, width: 1.5, arrow: true });
    expect(edgeStyle('derived_from')).toEqual({ type: 'derived_from', label: 'derived_from', dash: '6 4', width: 1.5, arrow: true });
    expect(edgeStyle('split_from')).toEqual({ type: 'other', label: 'split_from', dash: '8 3 2 3', width: 1, arrow: true });
    expect(edgeStyle('Supersedes_v2')).toMatchObject({ type: 'other', label: 'Supersedes_v2', arrow: true });
    expect(edgeStyle(null, 0.98149)).toEqual({ type: 'near_duplicate', label: '0.981', dash: '1.5 3', width: 1.5, arrow: false });
    expect(edgeStyle(null, 0.9)).toMatchObject({ label: '0.900' });

    const centre = record('m', {
      out: [['supersedes', 'old'], ['derived_from', 's1'], ['split_from', 'p']],
      in: [['derived_from', 'ins'], ['depends_on', 'd']],
      near: [['dup', 0.98149]],
    });
    const model = graphModel(centre, got([]));
    expect(model.edges.map((edge) => [edge.from, edge.to, edge.type, edge.label, edge.arrow])).toEqual([
      ['m', 'old', 'supersedes', 'supersedes', true],
      ['m', 's1', 'derived_from', 'derived_from', true],
      ['m', 'p', 'other', 'split_from', true],
      ['ins', 'm', 'derived_from', 'derived_from', true],
      ['d', 'm', 'other', 'depends_on', true],
      // A near-duplicate pair is unordered: it runs from the lower ID to the higher.
      ['dup', 'm', 'near_duplicate', '0.981', false],
    ]);
    expect(model.edges.find((edge) => edge.type === 'near_duplicate')).toMatchObject({ relation: null, similarity: 0.98149 });
  });
});

describe('hops and the cap', () => {
  it('orders_hop_2_by_parent_from_drawn_hop_1_records_only', () => {
    const centre = record('m', { out: [['supersedes', 'a'], ['depends_on', 'b']] });
    // Link ends come from `get` by ID ascending.
    const a = record('a', { in: [['supersedes', 'm']], out: [['derived_from', 'p'], ['derived_from', 'q']] });
    const b = record('b', { in: [['depends_on', 'm']], out: [['derived_from', 'a']], near: [['r', 0.9], ['q', 0.95]] });
    expect(hop2Ids(centre, got([a, b]))).toEqual(['p', 'q', 'r']);
    // Order of the hop-1 records in the response does not matter; hop-1 order does.
    expect(hop2Ids(centre, got([b, a]))).toEqual(['p', 'q', 'r']);
    const model = graphModel(centre, got([b, a]), got(['p', 'q', 'r'].map((id) => record(id))));
    expect(model.nodes.map((node) => [node.id, node.hop, node.index])).toEqual([
      ['m', 0, 0], ['a', 1, 0], ['b', 1, 1], ['p', 2, 0], ['q', 2, 1], ['r', 2, 2],
    ]);

    // A hop-1 node past the cap adds no hop-2 neighbours: only drawn hop-1 records are walked.
    const first = ids('h', 41);
    const full = hub('m', first);
    const records = first.map((id, i) => record(id, { out: [['depends_on', `far${i}`]] }));
    expect(hop2Ids(full, got(records))).toEqual(Array.from({ length: GRAPH_NODE_LIMIT - 1 }, (_, i) => `far${i}`));
  });

  it('caps_at_40_nodes_and_lists_the_rest_in_more_hop_1_first', () => {
    // 42 hop-1 neighbours: 39 drawn, 3 in more; the first has 3 hop-2 neighbours, all in more after them.
    const first = ids('h', 42);
    const centre = hub('m', first);
    const hop1 = got([record(first[0], { out: [['split_from', 'x1'], ['split_from', 'x2'], ['split_from', 'x3']] }), ...first.slice(1).map((id) => record(id))]);
    expect(hop2Ids(centre, hop1)).toEqual(['x1', 'x2', 'x3']);
    const model = graphModel(centre, hop1, got([record('x1'), record('x2')], ['x3']));
    expect(model.nodes).toHaveLength(GRAPH_NODE_LIMIT);
    expect(drawnIds(model, 1)).toEqual(first.slice(0, 39));
    expect(drawnIds(model, 2)).toEqual([]);
    expect(model.more.map((entry) => [entry.id, entry.hop, entry.status])).toEqual([
      [first[39], 1, 'read'], [first[40], 1, 'read'], [first[41], 1, 'read'], ['x1', 2, 'read'], ['x2', 2, 'read'], ['x3', 2, 'missing'],
    ]);
    expect(model.more[0].memory?.summary).toBe(`Summary ${first[39]}`);

    // 10 hop-1 nodes with 5 hop-2 each: the centre, 10 and the first 29 hop-2 nodes are drawn, 21 are in more.
    const ten = ids('a', 10), centre2 = hub('m', ten);
    const tenRecords = got(ten.map((id) => hub(id, ids(`${id}-`, 5))));
    const second = hop2Ids(centre2, tenRecords);
    expect(second).toHaveLength(50);
    const capped = graphModel(centre2, tenRecords, got(second.map((id) => record(id))));
    expect(capped.nodes).toHaveLength(GRAPH_NODE_LIMIT);
    expect(drawnIds(capped, 2)).toEqual(second.slice(0, 29));
    expect(capped.more.map((entry) => entry.id)).toEqual(second.slice(29));
    expect(capped.more.every((entry) => entry.hop === 2 && entry.status === 'read')).toBe(true);

    // Fewer than 40: everything drawn, nothing in more.
    const small = graphModel(centre, got([]), 'pending');
    expect(small.more.filter((entry) => entry.hop === 1)).toHaveLength(3);
    const few = hub('m', ['a', 'b']);
    const fewModel = graphModel(few, got([hub('a', ['c']), record('b')]), got([record('c')]));
    expect(drawnIds(fewModel)).toEqual(['m', 'a', 'b', 'c']);
    expect(fewModel.more).toEqual([]);
  });

  it('reads_at_most_100_ids_and_lists_the_rest_as_bare_ids', () => {
    const first = ids('h', 105);
    const centre = hub('m', first);
    expect(hop1Ids(centre)).toEqual(first.slice(0, GET_LIMIT));
    const model = graphModel(centre, got(first.slice(0, GET_LIMIT).map((id) => record(id))), got([]));
    expect(model.more).toHaveLength(105 - 39);
    expect(model.more.slice(0, GET_LIMIT - 39).every((entry) => entry.status === 'read' && entry.memory)).toBe(true);
    expect(model.more.slice(GET_LIMIT - 39).map((entry) => [entry.id, entry.status, entry.memory])).toEqual(
      first.slice(GET_LIMIT).map((id) => [id, 'unread', undefined]));

    // Hop 2 past 100: one hop-1 node with 120 neighbours.
    const wide = ids('w', 120), centre2 = hub('m', ['a']), hop1 = got([hub('a', wide)]);
    expect(hop2Ids(centre2, hop1)).toEqual(wide.slice(0, GET_LIMIT));
    const model2 = graphModel(centre2, hop1, got(wide.slice(0, GET_LIMIT).map((id) => record(id))));
    expect(drawnIds(model2, 2)).toEqual(wide.slice(0, 38));
    expect(model2.more.map((entry) => entry.status)).toEqual([...Array(GET_LIMIT - 38).fill('read'), ...Array(20).fill('unread')]);
  });

  it('draws_missing_and_not_found_ids_as_unavailable_nodes_without_links', () => {
    const centre = record('ins', { kind: 'insight', out: [['derived_from', 'gone'], ['derived_from', 'src']] });
    // `gone` is missing; `src` exists. A missing node adds no hop-2 neighbours and keeps its edge.
    const hop1 = got([record('src', { in: [['derived_from', 'ins']], out: [['split_from', 'far']] })], ['gone']);
    expect(hop2Ids(centre, hop1)).toEqual(['far']);
    const model = graphModel(centre, hop1, got([record('far')]));
    const gone = model.nodes.find((node) => node.id === 'gone')!;
    expect(gone).toMatchObject({ hop: 1, index: 0 });
    expect(gone.memory).toBeUndefined();
    expect(model.nodes.find((node) => node.id === 'src')!.memory?.id).toBe('src');
    expect(model.edges.filter((edge) => edge.from === 'gone' || edge.to === 'gone').map((edge) => [edge.from, edge.to, edge.relation]))
      .toEqual([['ins', 'gone', 'derived_from']]);

    // A one-ID read answered with `not_found` is the same as a missing ID.
    const single = record('ins', { out: [['derived_from', 'gone']] });
    expect(hop1Ids(single)).toEqual(['gone']);
    const asMissing = notFoundAsMissing(['gone'], new ApiFailure('memory not found', 'not_found'));
    expect(asMissing).toEqual({ memories: [], missing: ['gone'] });
    const fromNotFound = graphModel(single, asMissing, 'pending');
    expect(fromNotFound.nodes.map((node) => [node.id, node.memory === undefined])).toEqual([['ins', false], ['gone', true]]);
    expect(hop2Ids(single, asMissing!)).toEqual([]);
    expect(notFoundAsMissing(['a', 'b'], new ApiFailure('x', 'not_found'))).toBeUndefined();
    expect(notFoundAsMissing(['a'], new ApiFailure('store is busy', 'unavailable'))).toBeUndefined();
    expect(notFoundAsMissing(['a'], new Error('network'))).toBeUndefined();

    // A failed read draws its IDs as unavailable and lists the rest as unread; a pending read draws nothing yet.
    const first = ids('h', 41), wide = hub('m', first);
    const failed = graphModel(wide, 'failed', 'pending');
    expect(failed.nodes.slice(1).every((node) => node.memory === undefined)).toBe(true);
    expect(failed.nodes).toHaveLength(GRAPH_NODE_LIMIT);
    expect(failed.more.map((entry) => entry.status)).toEqual(['unread', 'unread']);
    expect(graphModel(wide).nodes.map((node) => node.id)).toEqual(['m']);
    expect(graphModel(wide).more).toEqual([]);
  });
});

describe('layout', () => {
  const centre = record('m', { out: [['supersedes', 'a'], ['derived_from', 'b'], ['depends_on', 'c'], ['depends_on', 'd']] });
  const flat = graphModel(centre, got(['a', 'b', 'c', 'd'].map((id) => record(id))), got([]));
  const deep = graphModel(centre, got([hub('a', ['p', 'q']), ...['b', 'c', 'd'].map((id) => record(id))]), got([record('p'), record('q')]));

  it('places_the_same_model_identically', () => {
    expect(graphLayout(deep, 900, 700)).toEqual(graphLayout(deep, 900, 700));
    const again = graphModel(centre, got([hub('a', ['p', 'q']), ...['b', 'c', 'd'].map((id) => record(id))]), got([record('p'), record('q')]));
    expect(graphLayout(again, 900, 700)).toEqual(graphLayout(deep, 900, 700));
  });

  it('puts_hop_1_and_hop_2_on_rings_clockwise_from_the_top', () => {
    const close = (value: number, expected: number) => expect(value).toBeCloseTo(expected, 6);
    // Without hop 2: hop 1 at three quarters of the outer radius.
    const one = graphLayout(flat, 800, 600);
    expect(one.r2).toBe(300 - 56);
    expect(one.r1).toBe(0.75 * 244);
    expect(one.nodes[0]).toEqual({ x: 400, y: 300, size: CENTRE_SIZE, side: 'left' });
    const r = one.r1;
    // Four hop-1 nodes: top, right, bottom, left.
    [[400, 300 - r], [400 + r, 300], [400, 300 + r], [400 - r, 300]].forEach(([x, y], i) => {
      close(one.nodes[i + 1].x, x); close(one.nodes[i + 1].y, y);
      expect(one.nodes[i + 1].size).toBe(NODE_SIZE);
    });
    expect(one.nodes.slice(1).map((node) => node.side)).toEqual(['left', 'right', 'left', 'left']);

    // With hop 2: hop 1 at half the outer radius, hop 2 on the outer ring.
    const two = graphLayout(deep, 800, 600);
    expect(two.r1).toBe(244 / 2);
    const angle = (node: { x: number; y: number }) => Math.atan2(node.y - 300, node.x - 400);
    const deg = (degrees: number) => Math.atan2(Math.sin(degrees * Math.PI / 180), Math.cos(degrees * Math.PI / 180));
    const hop2 = deep.nodes.flatMap((node, i) => node.hop === 2 ? [two.nodes[i]] : []);
    for (const node of hop2) close(Math.hypot(node.x - 400, node.y - 300), 244);
    for (const node of deep.nodes.flatMap((item, i) => item.hop === 1 ? [two.nodes[i]] : [])) close(Math.hypot(node.x - 400, node.y - 300), 122);
    // A radial tree: a (2 children) weighs 2, b, c and d weigh 1, so 72° per unit. a's sector is centred on
    // the top, its children split it, and the others follow clockwise in the middle of theirs.
    expect(deep.nodes.filter((node) => node.hop === 2).map((node) => node.parent)).toEqual(['a', 'a']);
    close(angle(two.nodes[1]), deg(-90));
    close(angle(hop2[0]), deg(-126)); close(angle(hop2[1]), deg(-54));
    [18, 90, 162].forEach((degrees, i) => close(angle(two.nodes[i + 2]), deg(degrees)));
    // Node i of n sits at -90° + 360° * i / n.
    const five = graphModel(hub('m', ids('n', 5)), got([]));
    const placed = graphLayout(five, 1000, 1000);
    placed.nodes.slice(1).forEach((node, i) => close(Math.atan2(node.y - 500, node.x - 500), Math.atan2(Math.sin(-Math.PI / 2 + 2 * Math.PI * i / 5), Math.cos(-Math.PI / 2 + 2 * Math.PI * i / 5))));
  });

  it('places_hop_2_in_its_parents_sector_as_a_radial_tree', () => {
    // 12 hop-1 nodes with 3 children each: the cap leaves 27 hop-2 places, so the last three have none.
    const first = ids('h', 12);
    const hop1 = got(first.map((id, i) => hub(id, ids(`c${i}-`, 3))));
    const capped = graphModel(hub('m', first), hop1, got(first.flatMap((_, i) => ids(`c${i}-`, 3).map((id) => record(id)))));
    expect(capped.nodes.filter((node) => node.hop === 2)).toHaveLength(27);
    const angles = ringAngles(capped);
    const turn = (value: number) => ((value + Math.PI / 2) % (2 * Math.PI) + 2 * Math.PI) % (2 * Math.PI);
    // Floor weight 27 / 12 = 2.25: parents with 3 children weigh 3, the childless ones 2.25 (33.75 units).
    const unit = 360 / 33.75;
    const hop1Angles = capped.nodes.flatMap((node, i) => node.hop === 1 ? [turn(angles[i]) * 180 / Math.PI] : []);
    const expected = [0];
    for (let i = 1; i < 12; i++) expected.push(expected[i - 1] + ((i < 9 ? 3 : 2.25) + (i - 1 < 9 ? 3 : 2.25)) * unit / 2);
    hop1Angles.forEach((value, i) => expect(value).toBeCloseTo(expected[i], 6));
    // Each child lies within half its parent's sector of the parent, so children of different parents never interleave.
    let previous = -Infinity;
    capped.nodes.forEach((node, i) => {
      if (node.hop !== 2) return;
      const parent = capped.nodes.findIndex((item) => item.id === node.parent);
      expect(parent).toBeGreaterThan(0);
      const delta = Math.abs(Math.atan2(Math.sin(angles[i] - angles[parent]), Math.cos(angles[i] - angles[parent])) * 180 / Math.PI);
      expect(delta).toBeLessThan(1.5 * unit + 1e-9);
      // Clockwise in model order, once round, starting before the top (the first sector is centred on it).
      const at = turn(angles[i] + 1.5 * unit * Math.PI / 180);
      expect(at).toBeGreaterThan(previous);
      previous = at;
    });
    expect(graphLayout(capped, 1100, 870)).toEqual(graphLayout(capped, 1100, 870));
  });

  it('finds_points_along_edges_and_places_labels_greedily', () => {
    const straight = { start: { x: 0, y: 0 }, end: { x: 100, y: 50 }, label: { x: 50, y: 25 } };
    expect(edgePoint(straight, 0.5)).toEqual({ x: 50, y: 25 });
    expect(edgePoint(straight, 0.2)).toEqual({ x: 20, y: 10 });
    const bowed = { start: { x: 0, y: 0 }, end: { x: 100, y: 0 }, control: { x: 50, y: 40 }, label: { x: 50, y: 20 } };
    expect(edgePoint(bowed, 0.5)).toEqual({ x: 50, y: 20 });
    expect(EDGE_LABEL_STEPS[0]).toBe(0.5);

    const bounds = { x: 0, y: 0, width: 200, height: 100 };
    const at = (x: number, y = 10) => ({ x, y, width: 20, height: 10 });
    // The first free candidate inside the bounds wins; earlier items become obstacles for later ones.
    expect(placeBoxes([[at(10), at(50)], [at(15), at(25), at(100)]], [], bounds)).toEqual([0, 2]);
    // Outside the bounds is never free; obstacles block.
    expect(placeBoxes([[at(190), at(10), at(50)]], [at(5)], bounds)).toEqual([2]);
    // With no free candidate, the least overlap wins (the first on a tie).
    expect(placeBoxes([[at(0), at(14)]], [at(0, 10), at(30, 10)], bounds)).toEqual([1]);
    expect(placeBoxes([[at(0), at(0)]], [at(0, 10)], bounds)).toEqual([0]);
    // Deterministic.
    const items = [[at(0), at(30)], [at(10), at(40), at(70)]];
    expect(placeBoxes(items, [], bounds)).toEqual(placeBoxes(items, [], bounds));
  });

  it('handles_degenerate_inputs', () => {
    // No neighbours: only the centre, in the middle, and no read 2 or 3.
    const alone = record('m');
    expect(hop1Ids(alone)).toEqual([]);
    const lone = graphModel(alone, got([]), got([]));
    expect(lone).toEqual({ nodes: [{ id: 'm', hop: 0, index: 0, memory: alone }], edges: [], more: [] });
    expect(graphLayout(lone, 800, 600).nodes).toEqual([{ x: 400, y: 300, size: CENTRE_SIZE, side: 'left' }]);
    // Every neighbour missing: all drawn as unavailable, no hop 2, the edges from the centre kept.
    const gone = hub('m', ['g1', 'g2', 'g3']);
    const hop1 = got([], ['g1', 'g2', 'g3']);
    expect(hop2Ids(gone, hop1)).toEqual([]);
    const missing = graphModel(gone, hop1, got([]));
    expect(missing.nodes.slice(1).map((node) => [node.id, node.memory])).toEqual([['g1', undefined], ['g2', undefined], ['g3', undefined]]);
    expect(missing.edges).toHaveLength(3);
    expect(graphLayout(missing, 800, 600).r1).toBe(0.75 * 244);
    // Exactly 40 nodes (39 hop-1 neighbours): nothing in more, hop-2 neighbours of a full graph go to more.
    const full = hub('m', ids('h', 39));
    const fullHop1 = got(ids('h', 39).map((id, i) => i === 0 ? hub(id, ['x']) : record(id)));
    const exact = graphModel(full, fullHop1, got([record('x')]));
    expect(exact.nodes).toHaveLength(GRAPH_NODE_LIMIT);
    expect(exact.more.map((entry) => [entry.id, entry.hop, entry.status])).toEqual([['x', 2, 'read']]);
    // A plot smaller than the label margin collapses the rings onto the centre rather than going negative.
    expect(graphLayout(exact, 80, 80).r2).toBe(0);
  });

  it('runs_edges_between_square_edges_and_bows_parallel_edges_alternately', () => {
    const pair = record('m', { out: [['supersedes', 'o'], ['depends_on', 'o']], in: [['split_from', 'o']], near: [['o', 0.97]] });
    const model = graphModel(pair, got([record('o')]));
    expect(model.edges.map((edge) => edge.parallel)).toEqual([0, 1, 2, 3]);
    const layout = graphLayout(model, 800, 600);
    const [m, o] = layout.nodes;
    const [straight, ...bowed] = layout.edges;
    expect(straight.control).toBeUndefined();
    // A straight edge leaves the centre's square edge and ends at the target's square edge.
    const onEdge = (point: { x: number; y: number }, node: typeof m) =>
      expect(Math.max(Math.abs(point.x - node.x), Math.abs(point.y - node.y))).toBeCloseTo(node.size / 2, 6);
    onEdge(straight.start, m); onEdge(straight.end, o);
    expect(straight.label).toEqual({ x: (m.x + o.x) / 2, y: (m.y + o.y) / 2 });
    // The k-th extra edge bows 14 * ceil(k / 2) px from the chord's midpoint, alternating sides.
    const mid = { x: (m.x + o.x) / 2, y: (m.y + o.y) / 2 };
    const length = Math.hypot(o.x - m.x, o.y - m.y), normal = { x: -(o.y - m.y) / length, y: (o.x - m.x) / length };
    const offset = (point: { x: number; y: number }) => (point.x - mid.x) * normal.x + (point.y - mid.y) * normal.y;
    expect(bowed.map((edge) => Math.round(offset(edge.label) * 1000) / 1000)).toEqual([BOW_STEP, -BOW_STEP, 2 * BOW_STEP]);
    for (const edge of bowed) {
      expect(edge.control).toBeDefined();
      // The apex of the quadratic curve is the label point.
      const apex = { x: 0.25 * m.x + 0.5 * edge.control!.x + 0.25 * o.x, y: 0.25 * m.y + 0.5 * edge.control!.y + 0.25 * o.y };
      expect(apex.x).toBeCloseTo(edge.label.x, 6); expect(apex.y).toBeCloseTo(edge.label.y, 6);
    }
  });
});
