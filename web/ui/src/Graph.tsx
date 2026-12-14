import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { read, useRead } from './api';
import {
  EDGE_LABEL_STEPS, EDGE_STYLES, edgePoint, graphLayout, graphModel, hop1Ids, hop2Ids, notFoundAsMissing, placeBoxes, thingHref, thingModel,
  type Box, type EdgeType, type GraphEdge, type GraphLayout, type GraphModel, type GraphNode, type GraphRead, type GraphResult,
  type MoreEntry, type NodeMemory, type NodePlace, type Thing,
} from './graph';
import { useFillHeight } from './Map';
import { KIND_COLORS, paletteColors } from './map';
import { useResolvedTheme } from './mapTheme';
import { kinds, type MemoryDetails, type MemoryGet } from './memories';
import { EntityReading } from './EntityReading';
import { MemoryDetail } from './MemoryDetail';
import { Count, focusView, formatCount, Toolbar } from './ui';
import { recordTitle } from './views';

const enc = encodeURIComponent;
const centreHref = (centre: string) => `#graph/${enc(centre)}`;
const detailHref = (centre: string, id: string) => `${centreHref(centre)}/${enc(id)}`;
/** Recentring keeps the detail open or closed (design G6). */
const recentreHref = (id: string, open: boolean) => open ? detailHref(id, id) : centreHref(id);
const MEMORY_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** Characters of a summary shown beside a node (design G4). */
const LABEL_CHARS = 32;
const cut = (text: string) => Array.from(text).length > LABEL_CHARS ? `${Array.from(text).slice(0, LABEL_CHARS - 1).join('')}\u2026` : text;
/** Labels keep this far from the plot's edge; nearer the edge they are cut shorter, never clipped. */
const LABEL_INSET = 6;
const SANS = '12px system-ui, sans-serif';
const SANS_BOLD = `600 ${SANS}`;
const MONO = '12px ui-monospace, monospace';
let context: CanvasRenderingContext2D | null | undefined;
/** The drawn width of `text` in `font`, or an estimate without a canvas. */
function measure(text: string, font: string) {
  context ??= document.createElement('canvas').getContext('2d');
  if (!context) return Array.from(text).length * 7;
  context.font = font;
  return context.measureText(text).width;
}
/** `text`, cut with `…` until it fits `room` pixels. */
function fit(text: string, room: number, font: string) {
  if (measure(text, font) <= room) return text;
  const chars = Array.from(text.replace(/\u2026$/, ''));
  while (chars.length > 1 && measure(`${chars.join('')}\u2026`, font) > room) chars.pop();
  return `${chars.join('').trimEnd()}\u2026`;
}
const accessibleName = (memory: NodeMemory) => `${memory.summary}, ${memory.scope}, ${memory.kind}, ${memory.state}`;
const secondary = (memory: NodeMemory) => memory.state === 'forgotten' || memory.state === 'superseded';
const thingName = (thing: Thing) => thing.name ? `${thing.name}, ${thing.key}, thing` : `${thing.key}, thing`;

type Reads = {
  centre: string;
  record?: MemoryDetails;
  /** Read 1 failed or found nothing: the plain line instead of the graph. */
  error?: string;
  hop1: GraphRead;
  hop2: GraphRead;
  /** Read 2 or 3 failed: the line above the plot. */
  linkError?: string;
  done: boolean;
};

/**
 * The three sequential no-touch `get` reads of design G2: the centre, hop 1, hop 2 (skipped when empty).
 * Each step is drawn as soon as it returns; a newer centre aborts the older reads.
 */
function useGraphReads(centre: string): Reads {
  const initial = (): Reads => ({ centre, hop1: 'pending', hop2: 'pending', done: false });
  const [reads, setReads] = useState<Reads>(initial);
  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    let state = initial();
    const set = (patch: Partial<Reads>) => {
      if (signal.aborted) return;
      state = { ...state, ...patch };
      setReads(state);
    };
    set({});
    const empty: MemoryGet = { memories: [], missing: [] };
    const batch = async (ids: string[]): Promise<MemoryGet | 'failed'> => {
      if (!ids.length) return empty;
      try {
        return await read<MemoryGet>('get', { ids, include_forgotten: true }, signal);
      } catch (error) {
        if (signal.aborted) throw error;
        const missing = notFoundAsMissing(ids, error);
        if (missing) return missing;
        set({ linkError: error instanceof Error ? error.message : String(error) });
        return 'failed';
      }
    };
    void (async () => {
      let record: MemoryDetails | undefined;
      try {
        record = (await read<MemoryGet>('get', { ids: [centre], include_forgotten: true }, signal)).memories[0];
      } catch (error) {
        set({ error: error instanceof Error ? error.message : String(error), done: true });
        return;
      }
      if (!record) { set({ error: 'memory not found', done: true }); return; }
      set({ record });
      const hop1 = await batch(hop1Ids(record));
      set({ hop1 });
      if (hop1 === 'failed') { set({ done: true }); return; }
      const ids = hop2Ids(record, hop1);
      set({ hop2: ids.length ? await batch(ids) : empty, done: true });
    })().catch(() => { /* Aborted by a newer centre. */ });
    return () => controller.abort();
  }, [centre]); // `initial` only reads `centre`.
  return reads.centre === centre ? reads : initial();
}

/** The plot's width, tracked with the page. */
function useWidth(node: HTMLElement | null) {
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    if (!node) return undefined;
    const measure = () => setWidth(Math.floor(node.clientWidth));
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, [node]);
  return width;
}

/**
 * Two label lines beside a node: right of nodes right of the centre, left (end-anchored) of the others, and
 * under the centre. Near the plot's edge a line is cut shorter so it is never clipped.
 */
type LabelText = {
  x: number; anchor: 'start' | 'middle' | 'end';
  /** The first line's baseline. */
  y: number;
  first: string; second: ReactNode; wrapped?: string;
  /** The box the lines take, for label placement. */
  box: Box;
  /** The centre's surface knockout width, or 0. */
  knockout: number;
};

/** The lines of a node's label and the box they take, cut or wrapped to fit the plot's `width` (DEV-4). */
function labelText(node: GraphNode, place: NodePlace, width: number): LabelText {
  const memory = node.memory;
  const isCentre = node.hop === 0;
  // The centre's label sits under its square, centred, clear of the edge labels on the hop-1 edges (DEV-3).
  const right = place.side === 'right';
  const x = isCentre ? place.x : place.x + (right ? 1 : -1) * (place.size / 2 + 6);
  const anchor = isCentre ? 'middle' : right ? 'start' : 'end';
  const room = (isCentre ? 2 * Math.min(x, width - x) : right ? width - x : x) - LABEL_INSET;
  // Under the centre, the knockout (13px above the baseline) starts below the 8px arrowheads of incoming links.
  const base = isCentre ? place.y + place.size / 2 + 26 : place.y - 4;
  let first: string, second: ReactNode, wrapped: string | undefined, widths: number[];
  if (node.thing) {
    // A thing: its name, or its key, then the key under a name.
    const { key, name } = node.thing;
    first = fit(name || key, room, isCentre ? SANS_BOLD : SANS);
    second = name ? <tspan className="mono">{fit(key, room, MONO)}</tspan> : '';
    widths = name ? [measure(first, isCentre ? SANS_BOLD : SANS), measure(key, MONO)] : [measure(first, isCentre ? SANS_BOLD : SANS)];
  } else if (memory) {
    first = fit(cut(memory.summary), room, isCentre ? SANS_BOLD : SANS);
    const rest = ` ${memory.kind} ${memory.state}`;
    // Near the plot's edge the scope keeps its own line rather than being cut to a few characters.
    if (measure(memory.scope, MONO) + measure(rest, SANS) > room) {
      const scope = fit(memory.scope, room, MONO);
      second = <tspan className="mono">{scope}</tspan>;
      wrapped = rest.trim();
      widths = [measure(first, isCentre ? SANS_BOLD : SANS), measure(scope, MONO), measure(wrapped, SANS)];
    } else {
      second = <><tspan className="mono">{memory.scope}</tspan>{rest}</>;
      widths = [measure(first, isCentre ? SANS_BOLD : SANS), measure(memory.scope, MONO) + measure(rest, SANS)];
    }
  } else {
    // The bare ID is the only name an unavailable node has: wrapped at a hyphen rather than cut.
    first = node.id;
    second = 'unavailable';
    widths = [measure(node.id, MONO), measure('unavailable', SANS)];
    const split = node.id.lastIndexOf('-', Math.ceil(node.id.length / 2));
    if (measure(node.id, MONO) > room && split > 0) {
      first = node.id.slice(0, split + 1);
      second = <tspan className="mono graph-label-summary">{node.id.slice(split + 1)}</tspan>;
      wrapped = 'unavailable';
      widths = [measure(first, MONO), measure(node.id.slice(split + 1), MONO), measure(wrapped, SANS)];
    }
  }
  const y = wrapped ? base - 8 : base;
  const textWidth = Math.max(...widths);
  const left = anchor === 'start' ? x : anchor === 'end' ? x - textWidth : x - textWidth / 2;
  // Under the centre's label the edges are knocked out with the plot's surface, so lines never run through it.
  const knockout = isCentre && (memory || node.thing) ? textWidth + 8 : 0;
  return { x, anchor, y, first, second, wrapped, knockout, box: { x: left - 2, y: y - 13, width: textWidth + 4, height: 16 * widths.length + 2 } };
}

/** A node's label, moved down by `shift` px by label placement. */
function Label({ node, text, className, shift = 0 }: { node: GraphNode; text: LabelText; className: string; shift?: number }) {
  const { x, anchor, first, second, wrapped } = text;
  const y = text.y + shift;
  const isCentre = node.hop === 0;
  return <>
    <text className={className} x={x} y={y} textAnchor={anchor}>
      <tspan x={x} className={`${node.memory || node.thing ? '' : 'mono '}graph-label-summary${isCentre ? ' centre' : ''}`}>{first}</tspan>
      <tspan x={x} dy={16} className="graph-label-meta">{second}</tspan>
      {wrapped && <tspan x={x} dy={16} className="graph-label-meta">{wrapped}</tspan>}
    </text>
  </>;
}

/** Vertical offsets tried for a hop-1 label, as multiples of 8px away from the centre's height first. */
const LABEL_SHIFTS = [0, 1, 2, -1, 3, -2, 4];

/**
 * Deterministic label placement (design G4): the centre and hop-1 labels, in model order, move up or down
 * by up to 32px to clear the squares and the labels placed before them; then each edge label slides
 * along its edge to clear those and the edge labels before it. Hop-2 node labels show on hover and focus
 * only, drawn over everything, so they are not placed.
 */
function useLabels(model: GraphModel, layout: GraphLayout) {
  return useMemo(() => {
    const width = layout.centre.x * 2, height = layout.centre.y * 2;
    const bounds = { x: 0, y: 0, width, height };
    const texts = model.nodes.map((node, i) => labelText(node, layout.nodes[i], width));
    const squares = layout.nodes.map((place) => ({ x: place.x - place.size / 2 - 3, y: place.y - place.size / 2 - 3, width: place.size + 6, height: place.size + 6 }));
    const shown = model.nodes.flatMap((node, i) => node.hop < 2 ? [i] : []);
    const direction = (i: number) => layout.nodes[i].y < layout.centre.y - 0.5 ? -1 : 1;
    const chosen = placeBoxes(
      shown.map((i) => model.nodes[i].hop === 0 ? [texts[i].box] : LABEL_SHIFTS.map((k) => ({ ...texts[i].box, y: texts[i].box.y + 8 * k * direction(i) }))),
      squares, bounds,
    );
    const shifts = model.nodes.map(() => 0);
    shown.forEach((i, j) => { if (model.nodes[i].hop !== 0) shifts[i] = 8 * LABEL_SHIFTS[chosen[j]] * direction(i); });
    const nodeBoxes = shown.map((i) => ({ ...texts[i].box, y: texts[i].box.y + shifts[i] }));
    const hop2 = new Set(model.nodes.filter((node) => node.hop === 2).map((node) => node.id));
    const hidden = model.edges.map((edge) => hop2.has(edge.from) || hop2.has(edge.to));
    const options = model.edges.map((edge, index) => {
      const size = { width: measure(edge.label, edge.type === 'near_duplicate' ? MONO : SANS) + 6, height: 16 };
      const points = [layout.edges[index].label, ...EDGE_LABEL_STEPS.slice(1).map((t) => edgePoint(layout.edges[index], t))];
      return { points, boxes: points.map((point) => ({ x: point.x - size.width / 2, y: point.y - 8, ...size })) };
    });
    const always = model.edges.flatMap((_, index) => hidden[index] ? [] : [index]);
    const picked = model.edges.map(() => 0);
    placeBoxes(always.map((index) => options[index].boxes), [...squares, ...nodeBoxes], bounds).forEach((choice, j) => { picked[always[j]] = choice; });
    // Labels of edges to hop 2 show only with that node's label (DEV-5): each is placed clear of what is always shown.
    const placed = always.map((index) => options[index].boxes[picked[index]]);
    model.edges.forEach((_, index) => {
      if (hidden[index]) picked[index] = placeBoxes([options[index].boxes], [...squares, ...nodeBoxes, ...placed], bounds)[0];
    });
    return { texts, shifts, hidden, edgeLabels: options.map((option, index) => option.points[picked[index]]) };
  }, [model, layout]);
}
function Node({ node, place, text, shift, centre, open, fill, setActive }: {
  node: GraphNode; place: NodePlace; text: LabelText; shift: number; centre: string; open: boolean; fill: string;
  setActive: (id: string | undefined) => void;
}) {
  const { x, y, size } = place;
  const half = size / 2;
  const memory = node.memory;
  // Hop-2 labels show on hover and keyboard focus only; the label stays in the tree for screen readers.
  const hover = node.hop === 2 ? {
    onMouseEnter: () => setActive(node.id), onMouseLeave: () => setActive(undefined),
  } : {};
  const focus = node.hop === 2 ? {
    onFocus: (event: React.FocusEvent<Element>) => { if (event.currentTarget.matches(':focus-visible')) setActive(node.id); },
    onBlur: () => setActive(undefined),
  } : {};
  if (node.thing) {
    // A thing: a circle labelled with its name or key; it opens the graph centred on it (design D20).
    return <a className="graph-thing" href={thingHref(node.thing.key)} aria-label={thingName(node.thing)} data-id={node.id} data-hop={node.hop}
      {...hover} {...focus}>
      <title>{node.thing.key}</title>
      <circle className="graph-ring" cx={x} cy={y} r={half + 3} />
      <circle className="graph-circle" cx={x} cy={y} r={half - 1} />
      {node.hop === 0 && <circle className="graph-outline" cx={x} cy={y} r={half - 1} />}
      <Label node={node} text={text} shift={shift} className="graph-label" />
    </a>;
  }
  if (!memory) {
    return <g className="graph-node unavailable" data-id={node.id} data-hop={node.hop} {...hover}>
      <rect className="graph-square" x={x - half + 0.5} y={y - half + 0.5} width={size - 1} height={size - 1} />
      <Label node={node} text={text} shift={shift} className="graph-label" />
    </g>;
  }
  const hollow = secondary(memory);
  const isCentre = node.hop === 0;
  return <a className="graph-node" href={isCentre ? detailHref(centre, centre) : recentreHref(node.id, open)}
    aria-label={accessibleName(memory)} data-id={node.id} data-hop={node.hop} data-kind={memory.kind} data-state={memory.state}
    {...hover} {...focus}>
    <title>{`${memory.summary}\n${memory.id}`}</title>
    {/* The focus ring: 2px at a 2px gap outside the square (and outside the centre's outline). */}
    <rect className="graph-ring" x={x - half - 3} y={y - half - 3} width={size + 6} height={size + 6} />
    {hollow
      ? <rect className="graph-square hollow" x={x - half + 1} y={y - half + 1} width={size - 2} height={size - 2} style={{ stroke: fill }} />
      : <rect className="graph-square" x={x - half} y={y - half} width={size} height={size} style={{ fill }} />}
    {isCentre && <rect className="graph-outline" x={x - half + 1} y={y - half + 1} width={size - 2} height={size - 2} />}
    <Label node={node} text={text} shift={shift} className={hollow ? 'graph-label secondary' : 'graph-label'} />
  </a>;
}

function Plot({ model, layout, centre, open, colors }: {
  model: GraphModel; layout: GraphLayout; centre: string; open: boolean; colors: (kind: string) => string;
}) {
  const [active, setActive] = useState<string>();
  const activeIndex = model.nodes.findIndex((node) => node.id === active);
  const { texts, shifts, hidden, edgeLabels } = useLabels(model, layout);
  const edgeLabel = (edge: GraphEdge, index: number) => {
    const label = edgeLabels[index];
    return <text key={edge.key} className={edge.type === 'near_duplicate' ? 'graph-edge-label mono' : 'graph-edge-label'}
      x={label.x} y={label.y} textAnchor="middle" dominantBaseline="central" data-from={edge.from} data-to={edge.to}>{edge.label}</text>;
  };
  return <svg className="graph-svg" width={Math.max(0, layout.centre.x * 2)} height={Math.max(0, layout.centre.y * 2)} role="group" aria-label="Memory graph">
    <defs>
      <marker id="graph-arrow" markerUnits="userSpaceOnUse" markerWidth={8} markerHeight={8} refX={8} refY={4} orient="auto">
        <path className="graph-arrowhead" d="M0,0 L8,4 L0,8 z" />
      </marker>
    </defs>
    <g aria-hidden="true">
      {model.edges.map((edge, index) => {
        const place = layout.edges[index];
        const d = place.control
          ? `M${place.start.x},${place.start.y} Q${place.control.x},${place.control.y} ${place.end.x},${place.end.y}`
          : `M${place.start.x},${place.start.y} L${place.end.x},${place.end.y}`;
        return <path key={edge.key} className="graph-edge" d={d} data-type={edge.type} data-from={edge.from} data-to={edge.to}
          data-relation={edge.relation ?? undefined} strokeWidth={edge.width} strokeDasharray={edge.dash ?? undefined}
          markerEnd={edge.arrow ? 'url(#graph-arrow)' : undefined} />;
      })}
      {/* Edges under the centre's label are knocked out with the plot's surface; edge labels stay above it. */}
      {texts[0]?.knockout > 0 && <rect className="graph-knockout" x={texts[0].x - texts[0].knockout / 2} y={texts[0].y - 13} width={texts[0].knockout} height={34} />}
      {model.edges.map((edge, index) => !hidden[index] && edgeLabel(edge, index))}
    </g>
    {model.nodes.map((node, index) => <Node key={node.id} node={node} place={layout.nodes[index]} text={texts[index]} shift={shifts[index]} centre={centre} open={open}
      fill={node.memory ? colors(node.memory.kind) : ''} setActive={setActive} />)}
    {activeIndex > 0 && <g aria-hidden="true" className="graph-label-overlay">
      {model.edges.map((edge, index) => hidden[index] && (edge.from === active || edge.to === active) && edgeLabel(edge, index))}
      <Label node={model.nodes[activeIndex]} text={texts[activeIndex]}
        className={model.nodes[activeIndex].memory && secondary(model.nodes[activeIndex].memory!) ? 'graph-label secondary' : 'graph-label'} />
    </g>}
  </svg>;
}

const edgeNames: [EdgeType, string][] = [
  ['supersedes', 'supersedes'], ['derived_from', 'derived_from'],
  ['near_duplicate', 'near-duplicate (similarity)'], ['other', 'other relation (name)'],
];

/** Only what the current graph shows (design G5); `info` describes a thing centre. */
function Legend({ model, colors, info }: { model: GraphModel; colors: (kind: string) => string; info?: ReactNode }) {
  const types = new Set(model.edges.map((edge) => edge.type));
  const shownKinds = new Set(model.nodes.flatMap((node) => node.memory ? [node.memory.kind] : []));
  const kindList = [...kinds.filter((kind) => shownKinds.has(kind)), ...[...shownKinds].filter((kind) => !(kinds as readonly string[]).includes(kind))];
  const anySecondary = model.nodes.some((node) => node.memory && secondary(node.memory));
  const anyUnavailable = model.nodes.some((node) => !node.memory && !node.thing);
  const anyThing = model.nodes.some((node) => node.thing);
  return <aside className="graph-legend" aria-label="Legend">
    {info}
    {types.size > 0 && <div className="legend-section">
      <h2 className="section-label">Edges</h2>
      <ul>{edgeNames.filter(([type]) => types.has(type)).map(([type, name]) => {
        const sample = EDGE_STYLES[type];
        return <li key={type}>
          <svg className="edge-sample" width={32} height={12} aria-hidden="true">
            <line x1={0} y1={6} x2={sample.arrow ? 26 : 32} y2={6} strokeWidth={sample.width} strokeDasharray={sample.dash ?? undefined} />
            {sample.arrow && <path d="M24,2 L32,6 L24,10 z" />}
          </svg>
          <span className={type === 'near_duplicate' || type === 'other' ? 'label' : 'label mono'}>{name}</span>
        </li>;
      })}</ul>
    </div>}
    {kindList.length > 0 && <div className="legend-section">
      <h2 className="section-label">Kinds</h2>
      <ul>{kindList.map((kind) => <li key={kind}>
        <span className="swatch" style={{ background: colors(kind) }} aria-hidden="true" /><span className="label">{kind}</span>
      </li>)}</ul>
    </div>}
    <div className="legend-section">
      <h2 className="section-label">Nodes</h2>
      <ul>
        <li><span className="swatch node-centre" aria-hidden="true" /><span className="label">centre</span></li>
        {anySecondary && <li><span className="swatch node-secondary" aria-hidden="true" /><span className="label">forgotten or superseded</span></li>}
        {anyUnavailable && <li><span className="swatch node-unavailable" aria-hidden="true" /><span className="label">unavailable</span></li>}
        {anyThing && <li><span className="swatch node-thing" aria-hidden="true" /><span className="label">thing</span></li>}
      </ul>
    </div>
  </aside>;
}

function MoreItem({ entry, open }: { entry: MoreEntry; open: boolean }) {
  const memory = entry.memory;
  if (entry.thing) {
    return <li>
      <a href={thingHref(entry.thing.key)} className={entry.thing.name ? 'more-summary' : 'mono'} title={entry.thing.key}>{entry.thing.name || entry.thing.key}</a>
      <span className="item-meta">hop {entry.hop} thing</span>
    </li>;
  }
  return <li>
    {memory ? <a href={recentreHref(entry.id, open)} title={entry.id} className="more-summary">{memory.summary}</a>
      : entry.status === 'unread' ? <a href={recentreHref(entry.id, open)} className="mono">{entry.id}</a>
        : <span className="mono">{entry.id}</span>}
    <span className="item-meta">hop {entry.hop}{memory ? <> <span className="mono">{memory.scope}</span> {memory.kind} {memory.state}</> : entry.status === 'missing' ? ' unavailable' : ''}</span>
  </li>;
}

function More({ model, open }: { model: GraphModel; open: boolean }) {
  if (!model.more.length) return null;
  return <details className="graph-more">
    <summary>{formatCount(model.more.length)} more</summary>
    <ul>{model.more.map((entry) => <MoreItem key={entry.id} entry={entry} open={open} />)}</ul>
  </details>;
}

function CentreGraph({ centre, id }: { centre: string; id?: string }) {
  const reads = useGraphReads(centre);
  const theme = useResolvedTheme();
  const palette = useMemo(() => paletteColors(theme), [theme]);
  const colors = (kind: string) => palette[KIND_COLORS[kind as keyof typeof KIND_COLORS] ?? 0];
  const plotRef = useRef<HTMLDivElement | null>(null);
  const [plotNode, setPlotNode] = useState<HTMLDivElement | null>(null);
  const height = useFillHeight(plotRef);
  const width = useWidth(plotNode);
  const attachPlot = useCallback((node: HTMLDivElement | null) => { plotRef.current = node; setPlotNode(node); }, []);
  const model = useMemo(() => reads.record ? graphModel(reads.record, reads.hop1, reads.hop2) : undefined, [reads]);
  const layout = useMemo(() => model && width > 0 ? graphLayout(model, width, height - 2) : undefined, [model, width, height]);
  const open = id !== undefined;

  // Focus the centre node once drawn after a recentre or a close with the detail closed (design G6). With
  // the detail open, `MemoryDetail` focuses its heading instead.
  const wantFocus = useRef(false);
  const last = useRef({ centre, id });
  useEffect(() => {
    if (!id && (last.current.centre !== centre || last.current.id)) wantFocus.current = true;
    last.current = { centre, id };
  }, [centre, id]);
  useEffect(() => {
    if (!wantFocus.current || id) return;
    if (reads.error !== undefined) { wantFocus.current = false; focusView(); return; }
    const node = plotRef.current?.querySelector<SVGAElement>('a.graph-node[data-hop="0"]');
    if (node) { wantFocus.current = false; node.focus({ preventScroll: true }); }
  });

  if (reads.error !== undefined) {
    return <div className="memory-layout">
      <section aria-label="Memory graph view">
        <Toolbar />
        <p className="notice" role="alert">Could not load memory {centre}: {reads.error}</p>
      </section>
    </div>;
  }
  const record = reads.record;
  const nodes = model ? model.nodes.length : 0, total = model ? nodes + model.more.length : 0;
  const summary = model && <span className="graph-counts" role="status">
    {total > nodes ? <><span className="mono">{formatCount(nodes)}</span> of <span className="mono">{formatCount(total)}</span> nodes</>
      : <><span className="mono">{formatCount(nodes)}</span> {nodes === 1 ? 'node' : 'nodes'}</>}
    , <span className="mono">{formatCount(model.edges.length)}</span> {model.edges.length === 1 ? 'edge' : 'edges'}
  </span>;
  return <div className={`memory-layout${open ? ' with-detail' : ''}`}>
    <section aria-label="Memory graph view" className="graph-view">
      <Toolbar summary={summary}>
        {record && <p className="graph-centre">
          <span className="graph-centre-label">Centre</span>
          <span className="graph-centre-summary" title={record.summary}>{record.summary}</span>
          <span className="muted graph-centre-meta"><span className="mono">{record.scope}</span> {record.kind} {record.state}</span>
        </p>}
      </Toolbar>
      {reads.linkError !== undefined && <p className="notice graph-note" role="alert">Could not load linked memories: {reads.linkError}</p>}
      <div className="graph-body">
        <div ref={attachPlot} className="graph-plot" style={{ height }} data-state={!record ? 'loading' : reads.done ? 'ready' : 'partial'} data-theme-resolved={theme}>
          {model && layout ? <Plot model={model} layout={layout} centre={centre} open={open} colors={colors} />
            : !record && <p className="notice" role="status">Loading graph</p>}
        </div>
        {model && <Legend model={model} colors={colors} />}
        {model && <More model={model} open={open} />}
      </div>
    </section>
    {id && <MemoryDetail id={id} href={(target) => detailHref(centre, target)} closeHref={centreHref(centre)} />}
  </div>;
}

/** The rows describing a thing centre, from the start node of its `graph` read. */
function ThingInfo({ node }: { node: GraphResult['nodes'][number] }) {
  const rows: [string, ReactNode][] = [
    ['Key', <span className="mono">{node.key}</span>],
    ['Name', node.name || null],
    ['Aliases', node.aliases?.length ? <span className="mono">{node.aliases.join(', ')}</span> : null],
    ['Description', node.description || null],
    ['Memories', <Count value={node.memories ?? 0} />],
    ['Relations', <Count value={node.relations ?? 0} />],
  ];
  return <div className="legend-section graph-thing-info">
    <h2 className="section-label">Thing</h2>
    <dl className="plain-rows">{rows.filter(([, value]) => value !== null).map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
  </div>;
}

/**
 * Relations the server projected from typed records, each with the records that support it. They are not
 * explicit links: they exist while a supporting record is live and valid.
 */
function ProjectedEdges({ result, centre }: { result: GraphResult; centre: string }) {
  const edges = result.edges.filter((edge) => edge.supported_by?.length);
  const ids = [...new Set(edges.flatMap((edge) => edge.supported_by ?? []))].sort();
  const names = useRead<MemoryGet>('get', ids.length ? { ids, include_forgotten: true } : null);
  const summaries = new Map(names?.data?.memories.map((memory) => [memory.id, recordTitle(memory)]));
  const keyOf = new Map(result.nodes.map((node) => [node.id, node.key ?? node.id]));
  if (!edges.length) return null;
  return <div className="legend-section projected-edges">
    <h2 className="section-label">Projected relations</h2>
    <p className="muted">Derived from typed records; not links anyone added.</p>
    <ul>{edges.map((edge) => <li key={`${edge.relation}-${edge.from}-${edge.to}-${edge.scope ?? ''}`} data-relation={edge.relation}>
      <span className="mono">{keyOf.get(edge.from) ?? edge.from} {edge.relation} {keyOf.get(edge.to) ?? edge.to}</span>
      <span className="muted"> supported by</span>
      <ul>{edge.supported_by!.map((id) => <li key={id}><a href={detailHref(centre, id)} title={id}>{summaries.get(id) ?? id}</a></li>)}</ul>
    </li>)}</ul>
  </div>;
}

/** `#graph/<type:key>`: the graph centred on a thing, from one no-touch `graph` read of depth 2 (design D20). */
function ThingGraph({ centre, id }: { centre: string; id?: string }) {
  const result = useRead<GraphResult>('graph', { node: centre, depth: 2 });
  const theme = useResolvedTheme();
  const palette = useMemo(() => paletteColors(theme), [theme]);
  const colors = (kind: string) => palette[KIND_COLORS[kind as keyof typeof KIND_COLORS] ?? 0];
  const plotRef = useRef<HTMLDivElement | null>(null);
  const [plotNode, setPlotNode] = useState<HTMLDivElement | null>(null);
  const height = useFillHeight(plotRef);
  const width = useWidth(plotNode);
  const attachPlot = useCallback((node: HTMLDivElement | null) => { plotRef.current = node; setPlotNode(node); }, []);
  const model = useMemo(() => result?.data ? thingModel(result.data) : undefined, [result]);
  const layout = useMemo(() => model && width > 0 ? graphLayout(model, width, height - 2) : undefined, [model, width, height]);
  // Closing the detail returns focus to the list item that opened it.
  const opened = useRef<HTMLAnchorElement | null>(null);
  const lastId = useRef(id);
  useEffect(() => {
    if (lastId.current && !id) {
      if (opened.current?.isConnected) opened.current.focus({ preventScroll: true });
      else focusView();
      opened.current = null;
    }
    lastId.current = id;
  }, [id]);
  // Focus the centre once drawn, as after a recentre on a memory (design G6).
  const focused = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (focused.current === centre) return;
    if (result?.error !== undefined) { focused.current = centre; focusView(); return; }
    const node = plotRef.current?.querySelector<SVGAElement>('a.graph-thing[data-hop="0"]');
    if (node) { focused.current = centre; node.focus({ preventScroll: true }); }
  });
  if (result?.error !== undefined) {
    return <div className="memory-layout">
      <section aria-label="Memory graph view">
        <Toolbar />
        <p className="notice" role="alert">Could not load thing {centre}: {result.error}</p>
      </section>
    </div>;
  }
  const start = result?.data?.nodes[0];
  const nodes = model ? model.nodes.length : 0, total = model ? nodes + model.more.length : 0;
  const summary = model && <span className="graph-counts" role="status">
    {total > nodes ? <><span className="mono">{formatCount(nodes)}</span> of <span className="mono">{formatCount(total)}</span> nodes</>
      : <><span className="mono">{formatCount(nodes)}</span> {nodes === 1 ? 'node' : 'nodes'}</>}
    , <span className="mono">{formatCount(model.edges.length)}</span> {model.edges.length === 1 ? 'edge' : 'edges'}
  </span>;
  return <div className={`memory-layout${id ? ' with-detail' : ''}`}>
    <section aria-label="Memory graph view" className="graph-view">
      <Toolbar summary={summary}>
        {start && <p className="graph-centre">
          <span className="graph-centre-label">Centre</span>
          <span className="graph-centre-summary" title={start.name ?? start.key}>{start.name || <span className="mono">{start.key}</span>}</span>
          {start.name && <span className="muted graph-centre-meta mono">{start.key}</span>}
        </p>}
      </Toolbar>
      <div className="graph-body">
        <div ref={attachPlot} className="graph-plot" style={{ height }} data-state={model ? 'ready' : 'loading'} data-theme-resolved={theme}>
          {model && layout ? <Plot model={model} layout={layout} centre={centre} open={false} colors={colors} />
            : !model && <p className="notice" role="status">Loading graph</p>}
        </div>
        {model && start && <Legend model={model} colors={colors} info={<><ThingInfo node={start} /><ProjectedEdges result={result!.data!} centre={centre} /></>} />}
        {model && <More model={model} open={false} />}
      </div>
      {start && <EntityReading centre={centre} entity={start.key ?? centre} selected={id} open={(link) => { opened.current = link; }} />}
    </section>
    {id && <MemoryDetail id={id} href={(target) => detailHref(centre, target)} closeHref={centreHref(centre)} />}
  </div>;
}

/**
 * `#graph`: the empty line; `#graph/<centre>` and `#graph/<centre>/<id>`: the graph, with the detail of `<id>`
 * (design G1); a centre that is not a memory ID is a thing's key (design D20).
 */
export function Graph({ centre, id }: { centre?: string; id?: string }) {
  if (!centre) {
    return <>
      <Toolbar />
      <p className="notice">Open a memory and choose Show graph to centre the graph on it.</p>
    </>;
  }
  if (!MEMORY_ID.test(centre)) return <ThingGraph key={centre} centre={centre} id={id} />;
  return <CentreGraph centre={centre} id={id} />;
}
