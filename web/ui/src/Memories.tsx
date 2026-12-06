import { useEffect, useReducer, useRef, useState } from 'react';
import { useRead, type ScopeList, type ServerStatus } from './api';
import { MemoryDetail } from './MemoryDetail';
import { initialCriteria, kinds, listParams, paging, startPaging, states, type Criteria, type Memory, type MemoryList } from './memories';
import { focusView, healthTone, LoadState, Status, Toolbar, yesNo } from './ui';

const viewHref = '#memories';
const memoryHref = (id: string) => `${viewHref}/${encodeURIComponent(id)}`;

function Filters({ scopes, initial, apply }: { scopes: string[]; initial: Criteria; apply: (criteria: Criteria) => void }) {
  const [draft, setDraft] = useState(initial);
  const change = <K extends keyof Criteria>(key: K, value: Criteria[K]) => setDraft((d) => ({ ...d, [key]: value }));
  return <form className="filter" aria-label="Memory filters" onSubmit={(event) => { event.preventDefault(); apply(draft); }}>
    <label><span>Scope</span><select title={draft.scope} value={draft.scope} onChange={(e) => change('scope', e.target.value)}>
      {scopes.map((scope) => <option key={scope} value={scope}>{scope}</option>)}
    </select></label>
    <label><span>Kind</span><select value={draft.kind} onChange={(e) => change('kind', e.target.value as Criteria['kind'])}>
      <option value="">Any</option>{kinds.map((kind) => <option key={kind}>{kind}</option>)}
    </select></label>
    <label><span>State</span><select value={draft.state} onChange={(e) => change('state', e.target.value as Criteria['state'])}>
      {states.map((state) => <option key={state}>{state}</option>)}
    </select></label>
    <label><span>Pinned</span><select value={draft.pinned} onChange={(e) => change('pinned', e.target.value as Criteria['pinned'])}>
      <option value="">Any</option><option value="yes">Yes</option><option value="no">No</option>
    </select></label>
    <label><span>Stale for</span><input className="duration" value={draft.stale} onChange={(e) => change('stale', e.target.value)}
      placeholder="e.g. 30d" title="Duration such as 12h, 30d or 1w" /></label>
    <label><span>Order</span><select value={draft.order} onChange={(e) => change('order', e.target.value as Criteria['order'])}>
      <option value="newest">Newest</option><option value="oldest">Oldest</option><option value="last_used">Last used</option>
    </select></label>
    <label className="text-filter"><span>Text contains</span><input value={draft.text} onChange={(e) => change('text', e.target.value)} /></label>
    <label className="check-filter"><input type="checkbox" checked={draft.nearDuplicates} onChange={(e) => change('nearDuplicates', e.target.checked)} /> Has near duplicates</label>
    <button type="submit">Apply filters</button>
  </form>;
}

function Table({ memories, selected, pick }: { memories: Memory[]; selected?: string; pick: (link: HTMLAnchorElement) => void }) {
  return <div className="table-scroll" tabIndex={0} role="region" aria-label="Memory results">
    <table className="memory-table" aria-label="Memories">
      <thead><tr>{['Summary', 'Kind', 'State', 'Pin', 'Created'].map((column) => <th scope="col" key={column}>{column}</th>)}</tr></thead>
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
          <span className="clamp">{memory.summary || memory.id}</span></a></th>
        <td>{memory.kind}</td><td><Status tone={healthTone(memory.state)}>{memory.state}</Status></td><td className={memory.pinned ? undefined : 'muted'}>{yesNo(memory.pinned)}</td>
        <td><time dateTime={memory.created_at} title={memory.created_at}>{memory.created_at.slice(0, 10)}</time></td>
      </tr>)}</tbody>
    </table>
  </div>;
}

/** The toolbar and the list. The detail sits beside them in `Memories`, so it is not remounted when scopes load. */
function Browse({ scope, scopes, id, pick }: { scope: string; scopes: string[]; id?: string; pick: (link: HTMLAnchorElement) => void }) {
  const [pages, dispatch] = useReducer(paging, scope, (value) => startPaging(initialCriteria(value)));
  const results = useRead<MemoryList>('list', listParams(pages));
  const page = pages.cursors.length;
  const next = results?.data?.next_cursor;
  const shown = results?.data?.memories.length;
  return <>
    <Toolbar labelled summary={shown !== undefined && <span>
      <span className="mono">{shown}</span> shown, page <span className="mono">{page}</span>
    </span>}>
      <Filters scopes={scopes} initial={pages.criteria} apply={(criteria) => dispatch({ type: 'apply', criteria })} />
    </Toolbar>
    <section aria-label="Memory list">
      {results?.data ? results.data.memories.length ? <Table memories={results.data.memories} selected={id} pick={pick} />
        : <p className="notice" role="status">No matching memories</p> : <LoadState subject="memories" error={results?.error} />}
      {(page > 1 || next) && <nav className="paging" aria-label="Pages">
        <button type="button" disabled={page === 1} onClick={() => dispatch({ type: 'previous' })}>Previous</button>
        <span role="status">Page <span className="mono">{page}</span></span>
        <button type="button" disabled={!next} onClick={() => { if (next) dispatch({ type: 'next', cursor: next }); }}>Next</button>
      </nav>}
    </section>
  </>;
}

export function Memories({ id }: { id?: string }) {
  const scopes = useRead<ScopeList>('scopes');
  const status = useRead<ServerStatus>('server.status');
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
  let browse;
  if (scopes?.data && status?.data) {
    const scope = status.data.config.default_scope.value;
    const names = scopes.data.scopes.map((row) => row.scope);
    if (!names.includes(scope)) names.unshift(scope);
    browse = <Browse scope={scope} scopes={names} id={id} pick={(link) => { opened.current = link; }} />;
  } else {
    browse = <><Toolbar /><section aria-label="Memory list"><LoadState subject="memory scopes" error={scopes?.error ?? status?.error} /></section></>;
  }
  // The toolbar spans the grid; the list and the detail share its second row.
  return <div className={`memory-layout toolbar-grid${id ? ' with-detail' : ''}`}>
    {browse}
    {id && <MemoryDetail id={id} href={memoryHref} closeHref={viewHref} />}
  </div>;
}
