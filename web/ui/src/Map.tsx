import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react';
import { useRead } from './api';
import {
  decodeMap, emptyText, groupings, groupRows, overlayRows, paletteColors, projections, queryNote, queryPoint, queryText,
  umapUnavailable, type Grouping, type Projection, type ProjectionMode,
} from './map';
import { MemoryDetail } from './MemoryDetail';
import { useRecall } from './recall';
import { LoadState } from './ui';
import { useGpu, useResolvedTheme } from './mapTheme';
import { useUmap } from './mapUmap';

// The renderer and UMAP are large, so only this view loads them.
const MapCanvas = lazy(() => import('./MapCanvas').then((module) => ({ default: module.MapCanvas })));

const viewHref = '#map';
const memoryHref = (id: string) => `${viewHref}/${encodeURIComponent(id)}`;
const groupingLabel: Record<Grouping, string> = { scope: 'Scope', kind: 'Kind', state: 'State' };

type Embeddings = { endpoint: string | null; embedded: number; pending: number; failed: number; reembedding: boolean };

function Legend({ colors, by, groups, overlay, results, query }: {
  colors: string[]; by: Grouping; groups: ReturnType<typeof groupRows>['groups'];
  overlay: { total: number; shown: number } | undefined; results: string; query: string | undefined;
}) {
  return <aside className="map-legend" aria-label="Legend">
    <h2>{groupingLabel[by]}</h2>
    <ul>
      {groups.map((group) => <li key={group.label}>
        <span className="swatch" style={{ background: colors[group.color] }} aria-hidden="true" />
        <span className="mono label">{group.label}</span><span className="number">{group.count}</span>
      </li>)}
    </ul>
    {groups.length > colors.length && <p className="hint">Colors repeat after {colors.length} groups.</p>}
    {(overlay || query) && <>
      <h2>Playground</h2>
      <ul>
        {overlay && <li>
          <span className="swatch result" aria-hidden="true" /><span className="label">Latest recall results</span>
          <span className="number">{overlay.shown}</span>
        </li>}
        {query && <li><span className="swatch query" aria-hidden="true" /><span className="label">{query}</span></li>}
      </ul>
      {overlay && overlay.shown < overlay.total && <p className="hint">{overlay.total - overlay.shown} of {overlay.total} results have no point.</p>}
    </>}
    <p className="hint">{results}</p>
  </aside>;
}

function Plot({ projection, mode, by, id }: { projection: Projection; mode: ProjectionMode; by: Grouping; id?: string }) {
  const theme = useResolvedTheme();
  const gpu = useGpu();
  const recall = useRecall().latest;
  const unavailable = mode === 'umap' ? umapUnavailable(projection) : undefined;
  const umap = useUmap(projection.components, projection.rows.length, projection.dim, mode === 'umap' && !unavailable);
  const grouped = useMemo(() => groupRows(projection.rows, by), [projection, by]);
  const colors = useMemo(() => paletteColors(theme), [theme]);
  const layout = mode === 'pca' ? projection : umap?.status === 'done' ? umap.layout : undefined;
  const highlighted = useMemo(() => overlayRows(projection.rows, recall), [projection, recall]);
  const results = useMemo(() => layout && highlighted.length
    ? { x: Float32Array.from(highlighted, (index) => layout.x[index]), y: Float32Array.from(highlighted, (index) => layout.y[index]) }
    : undefined, [layout, highlighted]);
  const query = queryPoint(projection, mode, recall);
  const note = queryNote(projection, mode, recall);
  let status: string;
  if (unavailable) status = unavailable;
  else if (mode === 'umap' && umap?.status === 'failed') status = `UMAP failed: ${umap.message}`;
  else if (mode === 'umap' && umap?.status !== 'done') status = umap?.status === 'running' ? `Running UMAP, epoch ${umap.epoch} of ${umap.total}` : 'Starting UMAP';
  else status = `${projection.rows.length} points, ${mode === 'pca' ? `PCA of ${projection.dim} components` : 'UMAP of the PCA components'}`;
  const failed = !!unavailable || umap?.status === 'failed';
  const select = (selected: string) => { window.location.hash = memoryHref(selected); };
  return <>
    <p className="map-status" role="status" aria-label="Map status" data-state={failed ? 'unavailable' : layout ? 'ready' : 'working'}>{status}</p>
    {recall && highlighted.length === 0 && recall.ids.length > 0 && <p className="map-note">None of the latest recall results has a point on this map.</p>}
    {note && <p className="map-note">{note}</p>}
    <div className="map-body">
      <div className="map-plot" data-projection={mode} data-grouping={by} data-theme-resolved={theme}
        data-ready={layout && gpu.status === 'ready' ? 'true' : undefined}>
        {gpu.status === 'unavailable' ? <p className="notice" role="alert">The map renderer is unavailable: it needs WebGPU with shader-f16 and {gpu.reason}; see docs/ui.md.</p>
          : gpu.status === 'checking' ? <p className="notice" role="status">Checking WebGPU</p>
            : layout ? <Suspense fallback={<p className="notice" role="status">Loading renderer</p>}>
          <MapCanvas key={mode} rows={projection.rows} layout={layout} category={grouped.category} categoryColors={colors} results={results}
            query={query} selected={id} theme={theme} onSelect={select} />
        </Suspense> : <p className="notice" role={failed ? 'alert' : 'status'}>{failed ? status : 'Waiting for UMAP'}</p>}
      </div>
      <Legend colors={colors} by={by} groups={grouped.groups}
        overlay={recall && highlighted.length ? { total: recall.ids.length, shown: highlighted.length } : undefined}
        results={mode === 'pca' ? 'Axes are the first two PCA components.' : 'Distances are not comparable between clusters.'}
        query={query ? `Query: ${recall!.query}` : undefined} />
    </div>
  </>;
}

export function MapView({ id }: { id?: string }) {
  const recall = useRecall().latest;
  // One response serves both projections: the rows and the PCA query point always come from the same read.
  const request = useMemo(() => ({ query: queryText('pca', recall) }), [recall]);
  const response = useRead<Parameters<typeof decodeMap>[0]>('map', request);
  const embeddings = useRead<Embeddings>('embeddings.status');
  const [mode, setMode] = useState<ProjectionMode>('pca');
  const [by, setBy] = useState<Grouping>('scope');
  const heading = useRef<HTMLHeadingElement>(null);
  const lastId = useRef(id);
  useEffect(() => {
    if (lastId.current && !id) heading.current?.focus({ preventScroll: true });
    lastId.current = id;
  }, [id]);
  const decoded = useMemo(() => {
    if (!response?.data) return undefined;
    try { return { projection: decodeMap(response.data) }; } catch (error) { return { error: error instanceof Error ? error.message : String(error) }; }
  }, [response]);
  return <>
    <h1 ref={heading} tabIndex={-1}>Map</h1>
    <form className="map-controls" aria-label="Map options" onSubmit={(event) => event.preventDefault()}>
      <label><span>Projection</span><select value={mode} onChange={(e) => setMode(e.target.value as ProjectionMode)}>
        {projections.map((item) => <option key={item} value={item}>{item.toUpperCase()}</option>)}
      </select></label>
      <label><span>Color by</span><select value={by} onChange={(e) => setBy(e.target.value as Grouping)}>
        {groupings.map((item) => <option key={item} value={item}>{groupingLabel[item]}</option>)}
      </select></label>
    </form>
    <div className={`memory-layout stack-narrow${id ? ' with-detail' : ''}`}>
      <section aria-label="Embedding map">
        {!response ? <LoadState subject="map" />
          : response.error !== undefined ? <LoadState subject="map" error={response.error} />
            : decoded?.error !== undefined ? <p className="notice" role="alert">Could not read the map: {decoded.error}</p>
              : decoded && decoded.projection.rows.length === 0
                ? <p className="notice" role="status">{embeddings?.data || embeddings?.error !== undefined ? emptyText(embeddings?.data) : 'Loading embedding status'}</p>
                : decoded?.projection && <Plot projection={decoded.projection} mode={mode} by={by} id={id} />}
      </section>
      {id && <MemoryDetail id={id} href={memoryHref} closeHref={viewHref} />}
    </div>
  </>;
}
