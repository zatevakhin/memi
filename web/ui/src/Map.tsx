import { lazy, Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type RefObject } from 'react';
import { useRead } from './api';
import {
  COLOR_KEY, decodeMap, emptyText, groupingLabel, groupings, groupRows, labelsHint, LABELS_KEY, overlayRows, paletteColors, PROJECTION_KEY, projections,
  queryNote, queryPoint, queryText, readMapSettings, saveMapSetting, umapUnavailable, type Grouped, type Grouping, type Projection,
  type ProjectionMode,
} from './map';
import { buildClusters, nameClusters } from './mapLabels';
import { MemoryDetail } from './MemoryDetail';
import { useRecall } from './recall';
import { focusView, formatCount, LoadState, Toolbar } from './ui';
import type { ReactNode } from 'react';
import { token, useResolvedTheme } from './mapTheme';
import { useUmap } from './mapUmap';

// The canvas is its own chunk; UMAP is a second lazily loaded chunk.
const MapCanvas = lazy(() => import('./MapCanvas').then((module) => ({ default: module.MapCanvas })));

const viewHref = '#map';
const memoryHref = (id: string) => `${viewHref}/${encodeURIComponent(id)}`;
/** The plot never gets shorter than this (D4.4); below it the page scrolls. */
const MIN_PLOT_HEIGHT = 480;
/** The main column's bottom padding, kept below the plot. */
const BOTTOM_GUTTER = 24;

type Embeddings = { endpoint: string | null; embedded: number; pending: number; failed: number; reembedding: boolean };

/** The height that takes the plot from its top to the bottom of the viewport, at least `MIN_PLOT_HEIGHT`. */
export function useFillHeight(element: RefObject<HTMLElement | null>) {
  const [height, setHeight] = useState(MIN_PLOT_HEIGHT);
  useLayoutEffect(() => {
    const measure = () => {
      const node = element.current;
      if (!node) return;
      const top = node.getBoundingClientRect().top + window.scrollY;
      setHeight(Math.max(MIN_PLOT_HEIGHT, Math.floor(window.innerHeight - top - BOTTOM_GUTTER)));
    };
    measure();
    // Notes and a legend above the plot move its top; the window sets the bottom.
    const observer = new ResizeObserver(measure);
    observer.observe(document.body);
    window.addEventListener('resize', measure);
    return () => { observer.disconnect(); window.removeEventListener('resize', measure); };
  }, [element]);
  return height;
}

function Legend({ colors, by, grouped, overlay, hint, labelsHint: unlabelled, query, height }: {
  colors: string[]; by: Grouping; grouped: Grouped; height: number;
  overlay: { total: number; shown: number } | undefined; hint: string; labelsHint: string | undefined; query: string | undefined;
}) {
  const [open, setOpen] = useState(false);
  const toggle = useRef<HTMLButtonElement>(null);
  const { groups, other, otherCount } = grouped;
  // A scope group label such as `fleet:` is the picker's group, so name the scopes it holds once.
  const prefix = by === 'group' ? [...groups, ...other].find((group) => group.label.endsWith(':'))?.label : undefined;
  const close = (event: KeyboardEvent) => {
    if (event.key !== 'Escape' || !open) return;
    event.preventDefault();
    setOpen(false);
    toggle.current?.focus();
  };
  return <aside className="map-legend" aria-label="Legend" style={{ '--plot-height': `${height}px` } as React.CSSProperties} onKeyDown={close}>
    <div className="legend-section">
      <h2 className="section-label">{groupingLabel[by]}</h2>
      <ul className="legend-groups">
        {groups.map((group) => <li key={group.label}>
          <span className="swatch" style={{ background: colors[group.color] }} aria-hidden="true" />
          <span className="mono label">{group.label}</span><span className="number">{formatCount(group.count)}</span>
        </li>)}
        {other.length > 0 && <li className="legend-other">
          <span className="swatch" style={{ background: colors[other[0].color] }} aria-hidden="true" />
          <button ref={toggle} type="button" className="disclosure-button legend-toggle" aria-expanded={open} aria-controls="map-legend-other"
            onClick={() => setOpen((value) => !value)}>
            <span className="marker" aria-hidden="true">{open ? '▾' : '▸'}</span>
            <span className="label">Other ({other.length} groups)</span>
          </button>
          <span className="number">{formatCount(otherCount)}</span>
        </li>}
      </ul>
      {other.length > 0 && <ul id="map-legend-other" className="legend-other-groups" aria-label="Other groups" hidden={!open}>
        {other.map((group) => <li key={group.label}>
          <span className="mono label">{group.label}</span><span className="number">{formatCount(group.count)}</span>
        </li>)}
      </ul>}
      {prefix && <p className="hint group-hint"><span className="mono">{prefix}</span> holds the <span className="mono">{prefix}*</span> scopes.</p>}
    </div>
    {(overlay || query) && <div className="legend-section">
      <h2 className="section-label">Playground</h2>
      <ul className="legend-groups">
        {overlay && <li>
          <span className="swatch result" aria-hidden="true" /><span className="label">Latest recall results</span>
          <span className="number">{formatCount(overlay.shown)}</span>
        </li>}
        {query && <li><span className="swatch query" aria-hidden="true" /><span className="label">{query}</span></li>}
      </ul>
      {overlay && overlay.shown < overlay.total && <p className="hint">{overlay.total - overlay.shown} of {overlay.total} results have no point.</p>}
    </div>}
    <p className="hint">{hint}</p>
    {unlabelled && <p className="hint">{unlabelled}</p>}
  </aside>;
}

function Plot({ projection, mode, by, id, fitAll, labels, controls }: {
  projection: Projection; mode: ProjectionMode; by: Grouping; id?: string; fitAll: boolean; labels: boolean; controls: ReactNode;
}) {
  const theme = useResolvedTheme();
  const recall = useRecall().latest;
  const unavailable = mode === 'umap' ? umapUnavailable(projection) : undefined;
  const umap = useUmap(projection.components, projection.rows.length, projection.dim, mode === 'umap' && !unavailable);
  const grouped = useMemo(() => groupRows(projection.rows, by), [projection, by]);
  // The palette, then `Other` in the theme's `--muted`.
  const colors = useMemo(() => [...paletteColors(theme), token('muted')], [theme]);
  const layout = mode === 'pca' ? projection : umap?.status === 'done' ? umap.layout : undefined;
  // Clusters and names follow the layout on screen; with Labels off they are not computed.
  const clusters = useMemo(() => labels && layout ? buildClusters(layout.x, layout.y) : undefined, [labels, layout]);
  const names = useMemo(() => clusters ? nameClusters(clusters, projection, projection.rows) : undefined, [clusters, projection]);
  const labelling = useMemo(() => clusters && names ? { tree: clusters, names } : undefined, [clusters, names]);
  const highlighted = useMemo(() => overlayRows(projection.rows, recall), [projection, recall]);
  const results = useMemo(() => layout && highlighted.length
    ? { x: Float32Array.from(highlighted, (index) => layout.x[index]), y: Float32Array.from(highlighted, (index) => layout.y[index]) }
    : undefined, [layout, highlighted]);
  const query = queryPoint(projection, mode, recall);
  const note = queryNote(projection, mode, recall);
  const plotRef = useRef<HTMLDivElement>(null);
  const height = useFillHeight(plotRef);
  let status: string;
  if (unavailable) status = unavailable;
  else if (mode === 'umap' && umap?.status === 'failed') status = `UMAP failed: ${umap.message}`;
  else if (mode === 'umap' && umap?.status !== 'done') status = umap?.status === 'running' ? `Running UMAP, epoch ${umap.epoch} of ${umap.total}` : 'Starting UMAP';
  else status = `${formatCount(projection.rows.length)} points, ${mode === 'pca' ? `PCA of ${projection.dim} components` : 'UMAP of the PCA components'}`;
  const failed = !!unavailable || umap?.status === 'failed';
  const select = (selected: string) => { window.location.hash = memoryHref(selected); };
  return <>
    <Toolbar summary={<p className="map-status" role="status" aria-label="Map status" data-state={failed ? 'unavailable' : layout ? 'ready' : 'working'}>{status}</p>}>
      {controls}
    </Toolbar>
    {recall && highlighted.length === 0 && recall.ids.length > 0 && <p className="map-note">None of the latest recall results has a point on this map.</p>}
    {note && <p className="map-note">{note}</p>}
    <div className="map-body">
      <div ref={plotRef} className="map-plot" style={{ height }} data-projection={mode} data-grouping={by} data-theme-resolved={theme}
        data-fit={fitAll ? 'all' : 'percentile'} data-ready={layout ? 'true' : undefined}>
        {layout ? <Suspense fallback={<p className="notice" role="status">Loading renderer</p>}>
          <MapCanvas key={mode} rows={projection.rows} layout={layout} category={grouped.category} categoryColors={colors} results={results}
            query={query} selected={id} theme={theme} fitAll={fitAll} labels={labelling} onSelect={select} />
        </Suspense> : <p className="notice" role={failed ? 'alert' : 'status'}>{failed ? status : 'Waiting for UMAP'}</p>}
      </div>
      <Legend key={by} colors={colors} by={by} grouped={grouped} height={height}
        overlay={recall && highlighted.length ? { total: recall.ids.length, shown: highlighted.length } : undefined}
        hint={mode === 'pca' ? 'Axes are the first two PCA components.' : 'Distances are not comparable between clusters.'}
        labelsHint={names ? labelsHint(labels, names.size) : undefined}
        query={query ? `Query: ${recall!.query}` : undefined} />
    </div>
  </>;
}

export function MapView({ id }: { id?: string }) {
  const recall = useRecall().latest;
  // The saved settings are read before the first draw, so a reload never draws the defaults first.
  const [saved] = useState(() => readMapSettings());
  const [mode, setMode] = useState<ProjectionMode>(saved.projection);
  // No query projection is asked for while only UMAP has been shown (D5). Once PCA is shown, one response
  // serves both projections: the rows and the PCA query point always come from the same read.
  const [pcaShown, setPcaShown] = useState(saved.projection === 'pca');
  const request = useMemo(() => ({ query: pcaShown ? queryText('pca', recall) : undefined }), [recall, pcaShown]);
  const response = useRead<Parameters<typeof decodeMap>[0]>('map', request);
  const embeddings = useRead<Embeddings>('embeddings.status');
  const [by, setBy] = useState<Grouping>(saved.color);
  const [labels, setLabels] = useState(saved.labels);
  const [fitAll, setFitAll] = useState(false);
  const lastId = useRef(id);
  useEffect(() => {
    if (lastId.current && !id) {
      const canvas = document.querySelector<HTMLElement>('.map-frame canvas');
      if (canvas) canvas.focus({ preventScroll: true });
      else focusView();
    }
    lastId.current = id;
  }, [id]);
  const decoded = useMemo(() => {
    if (!response?.data) return undefined;
    try { return { projection: decodeMap(response.data) }; } catch (error) { return { error: error instanceof Error ? error.message : String(error) }; }
  }, [response]);
  const plotted = !!decoded?.projection && decoded.projection.rows.length > 0;
  const changeMode = (value: ProjectionMode) => {
    setMode(value);
    if (value === 'pca') setPcaShown(true);
    saveMapSetting(PROJECTION_KEY, value);
  };
  const changeBy = (value: Grouping) => { setBy(value); saveMapSetting(COLOR_KEY, value); };
  const changeLabels = (value: boolean) => { setLabels(value); saveMapSetting(LABELS_KEY, value ? 'on' : 'off'); };
  const controls = <form className="map-controls" aria-label="Map options" onSubmit={(event) => event.preventDefault()}>
      <label><span>Projection</span><select value={mode} onChange={(e) => changeMode(e.target.value as ProjectionMode)}>
        {projections.map((item) => <option key={item} value={item}>{item.toUpperCase()}</option>)}
      </select></label>
      <label><span>Color by</span><select value={by} onChange={(e) => changeBy(e.target.value as Grouping)}>
        {groupings.map((item) => <option key={item} value={item}>{groupingLabel[item]}</option>)}
      </select></label>
      {plotted && <label className="check"><input type="checkbox" checked={labels} onChange={(e) => changeLabels(e.target.checked)} /> Labels</label>}
      {plotted && <button type="button" className="fit-toggle" aria-pressed={fitAll} onClick={() => setFitAll((value) => !value)}>Fit all</button>}
    </form>;
  return <>
    {!plotted && <Toolbar>{controls}</Toolbar>}
    <div className={`memory-layout${id ? ' with-detail' : ''}`}>
      <section aria-label="Embedding map">
        {!response ? <LoadState subject="map" />
          : response.error !== undefined ? <LoadState subject="map" error={response.error} />
            : decoded?.error !== undefined ? <p className="notice" role="alert">Could not read the map: {decoded.error}</p>
              : decoded && decoded.projection.rows.length === 0
                ? <p className="notice" role="status">{embeddings?.data || embeddings?.error !== undefined ? emptyText(embeddings?.data) : 'Loading embedding status'}</p>
                : decoded?.projection && <Plot projection={decoded.projection} mode={mode} by={by} id={id} fitAll={fitAll} labels={labels} controls={controls} />}
      </section>
      {id && <MemoryDetail id={id} href={memoryHref} closeHref={viewHref} />}
    </div>
  </>;
}
