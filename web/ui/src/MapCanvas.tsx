import { Component, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { EmbeddingView, type DataPoint } from 'embedding-atlas/react';
import { fitViewport, nearestRow, type MapRow, type Viewport } from './map';
import { token, type Resolved } from './mapTheme';

/** Says so when the renderer throws, instead of switching to another view. */
export class RendererBoundary extends Component<{ children: ReactNode }, { error?: string }> {
  state: { error?: string } = {};
  static getDerivedStateFromError(error: unknown) { return { error: error instanceof Error ? error.message : String(error) }; }
  render() {
    return this.state.error === undefined ? this.props.children
      : <p className="notice" role="alert">The map renderer failed: {this.state.error}</p>;
  }
}

import type { Layout } from './mapUmap';
type Marked = { x: Float32Array<ArrayBuffer>; y: Float32Array<ArrayBuffer> };

export type CanvasProps = {
  rows: MapRow[]; layout: Layout; category: Uint8Array<ArrayBuffer>; categoryColors: string[];
  results?: Marked; query?: { x: number; y: number }; selected?: string; theme: Resolved;
  onSelect: (id: string) => void;
};

/** The Embedding Atlas view of one projection: category points plus result and query layers. */
export function MapCanvas({ rows, layout, category, categoryColors, results, query, selected, theme, onSelect }: CanvasProps) {
  const frame = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ width: number; height: number }>();
  useEffect(() => {
    const element = frame.current!;
    const measure = () => setSize({ width: Math.floor(element.clientWidth), height: Math.floor(element.clientHeight) });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Start fitted to the points (and the query marker); once the user pans or zooms, keep their view for this layout.
  const fitted = useMemo(() => size && fitViewport(layout.x, layout.y, size.width, size.height, query),
    [layout, size, query]);
  const [moved, setMoved] = useState<{ layout: Layout; viewport: Viewport }>();
  const viewport = moved?.layout === layout ? moved.viewport : fitted;
  const onViewport = useCallback((value: Viewport) => {
    if (fitted && value.x === fitted.x && value.y === fitted.y && value.scale === fitted.scale) return;
    setMoved({ layout, viewport: value });
  }, [layout, fitted]);

  const data = useMemo(() => ({ x: layout.x, y: layout.y, category }), [layout, category]);
  const point = useCallback((index: number): DataPoint => ({
    x: layout.x[index], y: layout.y[index], category: category[index], text: rows[index].summary, identifier: rows[index].id,
  }), [layout, category, rows]);
  const querySelection = useCallback(async (x: number, y: number, unitDistance: number) => {
    const index = nearestRow(layout.x, layout.y, x, y, unitDistance * 8);
    return index < 0 ? null : point(index);
  }, [layout, point]);
  const selection = useMemo(() => {
    const index = rows.findIndex((row) => row.id === selected);
    return index < 0 ? [] : [point(index)];
  }, [rows, selected, point]);

  const resultColor = useMemo(() => token('text'), [theme]);
  const queryColor = useMemo(() => token('bad'), [theme]);
  const layers = useMemo(() => [
    { type: 'points' as const, id: 'memories', opacity: 1, pointSize: 6 },
    ...(results && results.x.length ? [{
      type: 'points' as const, id: 'results', opacity: 1, pointSize: 10,
      data: { ...results, category: new Uint8Array(results.x.length) }, categoryColors: [resultColor],
    }] : []),
    ...(query ? [{
      type: 'points' as const, id: 'query', opacity: 1, pointSize: 14,
      data: { x: new Float32Array([query.x]), y: new Float32Array([query.y]), category: new Uint8Array(1) }, categoryColors: [queryColor],
    }] : []),
  ], [results, query, resultColor, queryColor]);
  const config = useMemo(() => ({ colorScheme: theme, mode: 'points' as const, autoLabelEnabled: false }), [theme]);
  const atlasTheme = useMemo(() => ({
    fontFamily: 'system-ui, sans-serif', statusBar: false, brandingLink: null, clusterLabelColor: token('text'),
  }), [theme]);

  return <div className="map-frame" ref={frame}>
    {size && size.width > 0 && size.height > 0 && <RendererBoundary>
      <EmbeddingView data={data} categoryColors={categoryColors} layers={layers} width={size.width} height={size.height}
        config={config} theme={atlasTheme} selection={selection} querySelection={querySelection}
        viewportState={viewport} onViewportState={onViewport}
        onSelection={(points) => { const id = points?.[0]?.identifier; if (typeof id === 'string') onSelect(id); }} />
    </RendererBoundary>}
  </div>;
}

