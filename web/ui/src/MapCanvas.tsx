import { Component, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  bucketRows, fitViewport, hitTest, OTHER, panViewport, zoomViewport, type MapRow, type Viewport,
} from './map';
import { token, type Resolved } from './mapTheme';
import { MapLabels, measureLabel } from './MapLabels';
import { placeLabels, type ClusterTree, type PlacedLabel } from './mapLabels';
import type { Layout } from './mapUmap';

/** Says so when the renderer throws, instead of switching to another view. */
export class RendererBoundary extends Component<{ children: ReactNode }, { error?: string }> {
  state: { error?: string } = {};
  static getDerivedStateFromError(error: unknown) { return { error: error instanceof Error ? error.message : String(error) }; }
  render() {
    return this.state.error === undefined ? this.props.children
      : <p className="notice" role="alert">The map renderer failed: {this.state.error}</p>;
  }
}

type Marked = { x: Float32Array<ArrayBuffer>; y: Float32Array<ArrayBuffer> };

export type CanvasProps = {
  rows: MapRow[]; layout: Layout; category: Uint8Array<ArrayBuffer>;
  /** One colour per category: the palette, then `Other` at position `OTHER`. */
  categoryColors: string[];
  results?: Marked; query?: { x: number; y: number }; selected?: string; theme: Resolved;
  /** Fit the full extent instead of the 2nd to 98th percentile. */
  fitAll: boolean;
  /** The clusters and names to label; none with Labels off. */
  labels?: { tree: ClusterTree; names: Map<string, string> };
  onSelect: (id: string) => void;
};

/** CSS pixels: side of a memory point, of a result outline, of the query outline and of the selection outline. */
const POINT = 5, RESULT = 11, QUERY = 15, SELECTED = 13;
/** Pick radius around the pointer, in CSS pixels. */
const PICK = 8;

export type Scene = {
  layout: Layout; buckets: ReturnType<typeof bucketRows>; colors: string[];
  results?: Marked; query?: { x: number; y: number }; selected?: number;
  resultColor: string; queryColor: string; selectedColor: string;
};

/** Category drawing order: `Other` first, so the named groups are drawn on top of it. */
const drawOrder = (categories: number) => categories > OTHER
  ? [OTHER, ...Array.from({ length: categories }, (_, i) => i).filter((i) => i !== OTHER)]
  : Array.from({ length: categories }, (_, i) => i);

/**
 * Draws one frame: flat square points per category (`Other` first), then outlined squares for the playground
 * results, the query and the selected row. `width` and `height` are CSS pixels; the canvas is `ratio` times larger.
 */
export function drawScatter(context: CanvasRenderingContext2D, width: number, height: number, ratio: number, view: Viewport, scene: Scene) {
  const { layout, buckets, colors } = scene;
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.clearRect(0, 0, width * ratio, height * ratio);
  const px = view.scale * Math.max(width, height) / 2 * ratio;
  const cx = width * ratio / 2 - view.x * px, cy = height * ratio / 2 + view.y * px;
  const size = Math.max(1, Math.round(POINT * ratio)), half = size / 2;
  const maxX = width * ratio + size, maxY = height * ratio + size;
  for (const category of drawOrder(colors.length)) {
    context.fillStyle = colors[category];
    for (let at = buckets.starts[category]; at < buckets.starts[category + 1]; at += 1) {
      const row = buckets.order[at];
      const sx = cx + layout.x[row] * px, sy = cy - layout.y[row] * px;
      if (sx < -size || sy < -size || sx > maxX || sy > maxY) continue;
      context.fillRect(Math.round(sx - half), Math.round(sy - half), size, size);
    }
  }
  const outline = (sx: number, sy: number, side: number, color: string, line: number) => {
    const edge = Math.round(side * ratio), pen = Math.max(1, Math.round(line * ratio));
    context.strokeStyle = color; context.lineWidth = pen;
    context.strokeRect(Math.round(sx - edge / 2) + pen / 2, Math.round(sy - edge / 2) + pen / 2, edge - pen, edge - pen);
  };
  if (scene.results) {
    for (let i = 0; i < scene.results.x.length; i += 1) {
      outline(cx + scene.results.x[i] * px, cy - scene.results.y[i] * px, RESULT, scene.resultColor, 2);
    }
  }
  if (scene.query) outline(cx + scene.query.x * px, cy - scene.query.y * px, QUERY, scene.queryColor, 3);
  if (scene.selected !== undefined) {
    outline(cx + layout.x[scene.selected] * px, cy - layout.y[scene.selected] * px, SELECTED, scene.selectedColor, 2);
  }
}

/** The flat scatter of one projection: category points plus result and query layers, on a 2D canvas. */
export function MapCanvas({ rows, layout, category, categoryColors, results, query, selected, theme, fitAll, labels, onSelect }: CanvasProps) {
  const frame = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState<{ width: number; height: number }>();
  const [placed, setPlaced] = useState<PlacedLabel[]>([]);
  const [hover, setHover] = useState<{ row: number; x: number; y: number }>();
  // The canvas exists only while the frame has an area; listeners on it are re-attached when it comes back.
  const shown = !!size && size.width > 0 && size.height > 0;
  useEffect(() => {
    const element = frame.current!;
    const measure = () => setSize({ width: Math.floor(element.clientWidth), height: Math.floor(element.clientHeight) });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Start fitted to the bulk of the points (and the query marker), or to all of them with Fit all; once the user
  // pans or zooms, keep their view for this layout until Fit all changes.
  const fitted = useMemo(() => size && fitViewport(layout.x, layout.y, size.width, size.height, { extra: query, all: fitAll }),
    [layout, size, query, fitAll]);
  const view = useRef<Viewport | undefined>(undefined);
  const home = useRef(1);
  const touched = useRef<Layout | undefined>(undefined);
  const lastFitAll = useRef(fitAll);
  if (lastFitAll.current !== fitAll) { lastFitAll.current = fitAll; touched.current = undefined; }
  if (fitted && touched.current !== layout) { view.current = fitted; home.current = fitted.scale; }

  const buckets = useMemo(() => bucketRows(category, Math.max(categoryColors.length, 1)), [category, categoryColors]);
  const selectedRow = useMemo(() => {
    const index = rows.findIndex((row) => row.id === selected);
    return index < 0 ? undefined : index;
  }, [rows, selected]);
  const scene = useMemo<Scene>(() => ({
    layout, buckets, colors: categoryColors, results, query, selected: selectedRow,
    resultColor: token('text'), queryColor: token('bad'), selectedColor: token('accent'),
  }), [layout, buckets, categoryColors, results, query, selectedRow, theme]);

  const sceneRef = useRef(scene);
  sceneRef.current = scene;
  const labelsRef = useRef(labels);
  labelsRef.current = labels;
  const frameId = useRef(0);
  const draw = useCallback(() => {
    cancelAnimationFrame(frameId.current);
    frameId.current = requestAnimationFrame(() => {
      const element = canvas.current, current = view.current, dimensions = sizeRef.current;
      const context = element?.getContext('2d');
      if (!element || !context || !current || !dimensions) return;
      drawScatter(context, dimensions.width, dimensions.height, element.width / dimensions.width, current, sceneRef.current);
      // The placed list is state only when it changes, so a pan that moves no label renders nothing.
      const wanted = labelsRef.current;
      const next = (wanted ? placeLabels(wanted.tree, wanted.names, current, home.current, dimensions.width, dimensions.height, measureLabel) : [])
        .map((label) => ({ ...label, x: Math.round(label.x), y: Math.round(label.y) }));
      const key = (list: PlacedLabel[]) => list.map((label) => `${label.id}:${label.x}:${label.y}`).join('|');
      setPlaced((before) => key(before) === key(next) ? before : next);
    });
  }, []);
  const sizeRef = useRef(size);
  sizeRef.current = size;
  useEffect(() => { draw(); }, [draw, scene, size, fitted, labels]);
  useEffect(() => () => cancelAnimationFrame(frameId.current), []);

  // The device pixel ratio changes with browser zoom and when the window moves to another screen; the latter
  // may leave the CSS size alone, so ResizeObserver alone would miss it.
  const [ratio, setRatio] = useState(() => window.devicePixelRatio || 1);
  useEffect(() => {
    const media = window.matchMedia(`(resolution: ${ratio}dppx)`);
    const change = () => setRatio(window.devicePixelRatio || 1);
    media.addEventListener('change', change);
    return () => media.removeEventListener('change', change);
  }, [ratio]);
  useEffect(() => {
    if (!size || !canvas.current) return;
    canvas.current.width = Math.round(size.width * ratio);
    canvas.current.height = Math.round(size.height * ratio);
    draw();
  }, [size, ratio, draw]);

  const move = useCallback((next: Viewport) => { touched.current = layout; view.current = next; draw(); }, [layout, draw]);

  // Wheel zoom needs a non-passive listener so the page does not scroll as well.
  useEffect(() => {
    const element = canvas.current;
    if (!element) return undefined;
    const wheel = (event: WheelEvent) => {
      const current = view.current, dimensions = sizeRef.current;
      if (!current || !dimensions) return;
      event.preventDefault();
      const lines = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? 400 : 1;
      const at = element.getBoundingClientRect();
      move(zoomViewport(current, dimensions.width, dimensions.height, event.clientX - at.left, event.clientY - at.top,
        Math.exp(-event.deltaY * lines * 0.0015), home.current));
      setHover(undefined);
    };
    element.addEventListener('wheel', wheel, { passive: false });
    return () => element.removeEventListener('wheel', wheel);
  }, [move, shown]);

  const drag = useRef<{ x: number; y: number; moved: boolean } | undefined>(undefined);
  const local = (event: { clientX: number; clientY: number }) => {
    const at = canvas.current!.getBoundingClientRect();
    return { x: event.clientX - at.left, y: event.clientY - at.top };
  };
  const pick = (x: number, y: number) => {
    const current = view.current;
    return current && size ? hitTest(current, size.width, size.height, layout.x, layout.y, x, y, PICK) : -1;
  };
  const onPointerDown = (event: React.PointerEvent) => {
    if (event.button !== 0) return;
    canvas.current!.setPointerCapture(event.pointerId);
    drag.current = { ...local(event), moved: false };
  };
  const onPointerMove = (event: React.PointerEvent) => {
    const at = local(event), start = drag.current;
    if (start) {
      if (!start.moved && Math.hypot(at.x - start.x, at.y - start.y) < 4) return;
      if (view.current && size) move(panViewport(view.current, size.width, size.height, at.x - start.x, at.y - start.y));
      drag.current = { x: at.x, y: at.y, moved: true };
      setHover(undefined);
      return;
    }
    const row = pick(at.x, at.y);
    setHover((before) => row < 0 ? undefined : before?.row === row && before.x === at.x && before.y === at.y ? before : { row, x: at.x, y: at.y });
  };
  const onPointerUp = (event: React.PointerEvent) => {
    const start = drag.current;
    drag.current = undefined;
    if (!start || start.moved) return;
    const at = local(event), row = pick(at.x, at.y);
    if (row >= 0) { setHover(undefined); onSelect(rows[row].id); }
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    const current = view.current;
    if (!current || !size) return;
    const step = 64, centre = { x: size.width / 2, y: size.height / 2 };
    const pan: Record<string, [number, number]> = { ArrowLeft: [step, 0], ArrowRight: [-step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    if (pan[event.key]) move(panViewport(current, size.width, size.height, ...pan[event.key]));
    else if (event.key === '+' || event.key === '=') move(zoomViewport(current, size.width, size.height, centre.x, centre.y, 1.25, home.current));
    else if (event.key === '-') move(zoomViewport(current, size.width, size.height, centre.x, centre.y, 0.8, home.current));
    else if (event.key === '0' && fitted) { touched.current = undefined; view.current = fitted; draw(); }
    else return;
    event.preventDefault();
  };

  const tip = hover && size && view.current ? hover : undefined;
  return <div className="map-frame" ref={frame}>
    {shown && <RendererBoundary>
      <canvas ref={canvas} tabIndex={0} role="img" aria-label="Embedding map. Drag to pan, scroll to zoom, arrow keys pan, plus and minus zoom, 0 resets."
        style={{ width: size.width, height: size.height }}
        onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={onPointerUp}
        onPointerCancel={() => { drag.current = undefined; }} onPointerLeave={() => setHover(undefined)} onKeyDown={onKeyDown} />
      {labels && <MapLabels labels={placed} />}
      {tip && <p className="map-tip" role="tooltip" style={{
        left: Math.min(tip.x + 12, size.width - 8), top: Math.min(tip.y + 12, size.height - 8),
        transform: `translate(${tip.x + 12 > size.width / 2 ? '-100%' : '0'}, ${tip.y + 12 > size.height / 2 ? '-100%' : '0'})`,
      }}>{rows[tip.row].summary}</p>}
    </RendererBoundary>}
  </div>;
}
