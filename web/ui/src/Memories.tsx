import { useEffect, useReducer, useRef, useState } from 'react';
import { useRead, type ScopeList, type ServerStatus } from './api';
import { MemoryDetail } from './MemoryDetail';
import {
  filterSummary, initialCriteria, kinds, listParams, paging, presetCriteria, startPaging, states, validations,
  type Criteria, type ListedMemory, type MemoryList,
} from './memories';
import { ScopePicker } from './ScopePicker';
import { catalogOf, discoveryRequest, issueSummary, kindNames, recordTitle, type Catalog } from './views';
import { isPattern, type ScopeRow } from './scopes';
import { focusView, healthTone, LoadState, Status, Toolbar, yesNo } from './ui';

const viewHref = '#memories';

/** The types the catalog offers, plus the one a link asked for even if the catalog no longer lists it. */
const typeNames = (catalog: Catalog | undefined, chosen: string) =>
  [...new Set([...(catalog?.types.map((type) => type.name) ?? []), ...(chosen ? [chosen] : [])])].sort();
const memoryHref = (id: string) => `${viewHref}/${encodeURIComponent(id)}`;

/** A text box that applies its value on Enter or when it loses focus, not on every key. */
function useDraft(value: string, apply: (value: string) => void) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => { if (draft !== value) apply(draft); };
  return {
    value: draft,
    onChange: (event: { target: { value: string } }) => setDraft(event.target.value),
    onBlur: commit,
    onKeyDown: (event: { key: string; preventDefault: () => void }) => { if (event.key === 'Enter') { event.preventDefault(); commit(); } },
  };
}

/** D4.7: scope picker, text and order in one row; kind, state, pinned, stale and near-duplicates under `Filters`. */
function Controls({ criteria, rows, apply, filtersOpen, toggleFilters }: {
  criteria: Criteria; rows: ScopeRow[]; apply: (criteria: Criteria) => void; filtersOpen: boolean; toggleFilters: () => void;
}) {
  const change = <K extends keyof Criteria>(key: K, value: Criteria[K]) => apply({ ...criteria, [key]: value });
  const text = useDraft(criteria.text, (value) => change('text', value));
  return <form className="memory-controls" aria-label="Memory filters" onSubmit={(event) => event.preventDefault()}>
    <ScopePicker mode="single" label="Scope" showLabel rows={rows} value={criteria.scope} onChange={(scope) => change('scope', scope)} />
    <label className="inline"><span>Text contains</span><input className="text-filter" {...text} /></label>
    <label className="inline"><span>Order</span><select value={criteria.order} onChange={(e) => change('order', e.target.value as Criteria['order'])}>
      <option value="newest">Newest</option><option value="oldest">Oldest</option><option value="last_used">Last used</option>
    </select></label>
    <button type="button" className="disclosure-button" aria-expanded={filtersOpen} aria-controls="memory-filters" onClick={toggleFilters}>
      <span aria-hidden="true" className="marker">{filtersOpen ? '▾' : '▸'}</span><span className="label" title={filterSummary(criteria)}>{filterSummary(criteria)}</span>
    </button>
  </form>;
}

function FilterPanel({ criteria, apply, catalog }: { criteria: Criteria; apply: (criteria: Criteria) => void; catalog?: Catalog }) {
  const change = <K extends keyof Criteria>(key: K, value: Criteria[K]) => apply({ ...criteria, [key]: value });
  const stale = useDraft(criteria.stale, (value) => change('stale', value));
  return <div id="memory-filters" className="filter-panel" role="group" aria-label="Filters">
    <label><span>Kind</span><select value={criteria.kind} onChange={(e) => change('kind', e.target.value as Criteria['kind'])}>
      <option value="">Any</option>{kindNames(kinds, catalog, criteria.kind ? [criteria.kind] : []).map((kind) => <option key={kind}>{kind}</option>)}
    </select></label>
    <label><span>Type</span><select value={criteria.type} onChange={(e) => change('type', e.target.value)}>
      <option value="">Any</option>{typeNames(catalog, criteria.type).map((type) => <option key={type}>{type}</option>)}
    </select></label>
    <label><span>Validation</span><select value={criteria.validation} onChange={(e) => change('validation', e.target.value as Criteria['validation'])}>
      <option value="">Any</option>{validations.map((validation) => <option key={validation}>{validation}</option>)}
    </select></label>
    <label><span>State</span><select value={criteria.state} onChange={(e) => change('state', e.target.value as Criteria['state'])}>
      {states.map((state) => <option key={state}>{state}</option>)}
    </select></label>
    <label><span>Pinned</span><select value={criteria.pinned} onChange={(e) => change('pinned', e.target.value as Criteria['pinned'])}>
      <option value="">Any</option><option value="yes">Yes</option><option value="no">No</option>
    </select></label>
    <label><span>Stale for</span><input className="duration" {...stale} placeholder="e.g. 30d" title="Duration such as 12h, 30d or 1w" /></label>
    <label className="check-filter"><input type="checkbox" checked={criteria.nearDuplicates}
      onChange={(e) => change('nearDuplicates', e.target.checked)} /> Has near duplicates</label>
    <label className="check-filter"><input type="checkbox" checked={criteria.needsReview}
      onChange={(e) => change('needsReview', e.target.checked)} /> Insights needing review</label>
  </div>;
}

function Table({ memories, selected, withScope, pick }: {
  memories: ListedMemory[]; selected?: string; withScope: boolean; pick: (link: HTMLAnchorElement) => void;
}) {
  const columns = ['Summary', ...(withScope ? ['Scope'] : []), 'Kind', 'Type', 'Validation', 'State', 'Pin', 'Created'];
  return <div className="table-scroll" tabIndex={0} role="region" aria-label="Memory results">
    <table className="memory-table" aria-label="Memories">
      <thead><tr>{columns.map((column) => <th scope="col" key={column}>{column}</th>)}</tr></thead>
      <tbody>{memories.map((memory) => <tr key={memory.id} data-selected={memory.id === selected || undefined}
        onClick={(event) => {
          // The summary link is the keyboard target; a click elsewhere on the row follows it.
          const link = event.currentTarget.querySelector('a');
          if (!link || (event.target as Element).closest('a') || window.getSelection()?.toString()) return;
          pick(link);
          window.location.hash = link.hash;
        }}>
        <th scope="row"><a href={memoryHref(memory.id)} aria-current={memory.id === selected ? 'true' : undefined}
          onClick={(event) => { if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) pick(event.currentTarget); }}>
          <span className="clamp">{recordTitle(memory)}</span></a></th>
        {withScope && <td className="mono">{memory.scope}</td>}
        <td>{memory.kind}</td>
        <td className={memory.type ? 'mono' : 'muted'}>{memory.type ?? 'Untyped'}</td>
        <td>{memory.validation?.status === 'incomplete'
          ? <Status tone="warn"><span title={memory.validation.issues?.map((issue) => issue.reason).join('; ')}>Incomplete: {issueSummary(memory)}</span></Status>
          : memory.validation?.status === 'complete' ? 'Complete' : <span className="muted">None</span>}</td>
        <td><Status tone={healthTone(memory.state)}>{memory.state}</Status></td><td className={memory.pinned ? undefined : 'muted'}>{yesNo(memory.pinned)}</td>
        <td><time dateTime={memory.created_at} title={memory.created_at}>{memory.created_at.slice(0, 10)}</time></td>
      </tr>)}</tbody>
    </table>
  </div>;
}

/** The toolbar and the list. The detail sits beside them in `Memories`, so it is not remounted when scopes load. */
function Browse({ initial, rows, id, pick, catalog }: {
  initial: Criteria; rows: ScopeRow[]; id?: string; pick: (link: HTMLAnchorElement) => void; catalog?: Catalog;
}) {
  const [pages, dispatch] = useReducer(paging, initial, startPaging);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const results = useRead<MemoryList>('query', listParams(pages));
  const page = pages.cursors.length;
  const next = results?.data?.next_cursor;
  const shown = results?.data?.items.length;
  const apply = (criteria: Criteria) => dispatch({ type: 'apply', criteria });
  return <>
    <Toolbar summary={shown !== undefined && <span>
      <span className="mono">{shown}</span> shown, page <span className="mono">{page}</span>
    </span>}>
      <Controls criteria={pages.criteria} rows={rows} apply={apply} filtersOpen={filtersOpen} toggleFilters={() => setFiltersOpen((open) => !open)} />
    </Toolbar>
    {filtersOpen && <FilterPanel criteria={pages.criteria} apply={apply} catalog={catalog} />}
    <section aria-label="Memory list">
      {results?.data ? results.data.items.length
        ? <Table memories={results.data.items} selected={id} withScope={isPattern(pages.criteria.scope)} pick={pick} />
        : <p className="notice" role="status">No matching memories</p> : <LoadState subject="memories" error={results?.error} />}
      {(page > 1 || next) && <nav className="paging" aria-label="Pages">
        <button type="button" disabled={page === 1} onClick={() => dispatch({ type: 'previous' })}>Previous</button>
        <span role="status">Page <span className="mono">{page}</span></span>
        <button type="button" disabled={!next} onClick={() => { if (next) dispatch({ type: 'next', cursor: next }); }}>Next</button>
      </nav>}
    </section>
  </>;
}

/** `query` is the part after `?` in `#memories?scope=*&near_duplicates=1`; it sets the criteria once and is dropped from the URL. */
export function Memories({ id, query }: { id?: string; query?: string }) {
  const scopes = useRead<ScopeList>('catalog', { section: 'scopes', all: true });
  const status = useRead<ServerStatus>('server.status');
  // Kinds and types come from the catalog, so a package installed after the UI was built shows up by name.
  const discovery = useRead<Partial<Catalog>>('catalog', discoveryRequest);
  const catalog = discovery?.data ? catalogOf(discovery.data) : undefined;
  const opened = useRef<HTMLAnchorElement | null>(null);
  const lastId = useRef(id);
  const [preset, setPreset] = useState({ query, generation: 0 });
  // A new preset remounts the list with its criteria. Dropping it from the URL re-renders with no query, which
  // keeps the preset (the list may still be waiting for scopes) and whatever the user changed since.
  useEffect(() => {
    if (!query) return;
    setPreset((last) => last.query === query ? last : { query, generation: last.generation + 1 });
    window.history.replaceState(null, '', viewHref);
  }, [query]);
  useEffect(() => {
    if (lastId.current && !id) {
      if (opened.current?.isConnected) opened.current.focus({ preventScroll: true });
      else focusView();
      opened.current = null;
    }
    lastId.current = id;
  }, [id]);
  let browse;
  if (scopes?.data && status?.data) {
    const fallback = initialCriteria(status.data.config.default_scope.value);
    const initial = presetCriteria(preset.query, initialCriteria(fallback.scope)) ?? fallback;
    browse = <Browse key={preset.generation} initial={initial} rows={scopes.data.scopes} id={id} catalog={catalog} pick={(link) => { opened.current = link; }} />;
  } else {
    browse = <><Toolbar /><section aria-label="Memory list"><LoadState subject="memory scopes" error={scopes?.error ?? status?.error} /></section></>;
  }
  // The toolbar spans the grid; the list and the detail share its last row.
  return <div className={`memory-layout toolbar-grid${id ? ' with-detail' : ''}`}>
    {browse}
    {id && <MemoryDetail id={id} href={memoryHref} closeHref={viewHref} />}
  </div>;
}
