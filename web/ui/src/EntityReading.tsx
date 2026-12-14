import { useReducer } from 'react';
import { useRead, type ScopeList } from './api';
import {
  entityListParams, ENTITY_PAGE_SIZE, nextPage, occurrence, pageScopes, previousPage, startEntityPaging, ties,
} from './entity';
import type { MemoryGet, MemoryList } from './memories';
import { formatCount, LoadState } from './ui';

const enc = encodeURIComponent;

/**
 * The reading view of a thing: a paged list of the live memories that mention the canonical entity, beyond the
 * graph's cap. An event is a historical occurrence and is labelled so; a direct mention and an explicit relation
 * are separate ties. The graph above is a sample; this list is read page by page.
 */
export function EntityReading({ centre, entity, selected, open }: {
  centre: string; entity: string; selected?: string; open: (link: HTMLAnchorElement) => void;
}) {
  const [paging, dispatch] = useReducer(
    (state: ReturnType<typeof startEntityPaging>, action: { type: 'next'; cursor: string } | { type: 'previous' } | { type: 'reset'; key: string }) =>
      action.type === 'next' ? nextPage(state, action.cursor) : action.type === 'previous' ? previousPage(state) : startEntityPaging(action.key),
    entity, startEntityPaging,
  );
  const cursor = paging.key === entity ? paging.cursors.at(-1) : undefined;
  const page = paging.key === entity ? paging.cursors.length : 1;
  const list = useRead<MemoryList>('query', entityListParams(entity, cursor));
  const ids = list?.data?.items.map((memory) => memory.id);
  const details = useRead<MemoryGet>('get', ids?.length ? { ids } : null);
  const scopes = useRead<ScopeList>('catalog', { section: 'scopes', all: true });
  const byId = new Map(details?.data?.memories.map((memory) => [memory.id, memory]));
  const next = list?.data?.next_cursor;
  const rows = list?.data?.items ?? [];
  const where = list?.data ? pageScopes(rows, scopes?.data?.scopes ?? []) : [];
  const href = (id: string) => `#graph/${enc(centre)}/${enc(id)}`;
  return <section className="entity-reading" aria-labelledby="entity-reading" aria-busy={!list}>
    <h2 id="entity-reading" className="section-label">Memories mentioning this thing</h2>
    <p className="legend">A page of live memories that mention {entity}, newest first. It reads beyond the graph's node cap.
      An event describes something that happened and is not necessarily a current fact.</p>
    {list?.data ? rows.length ? <>
      <div className="table-scroll" tabIndex={0} role="region" aria-label="Entity memory list">
        <table className="memory-table entity-table" aria-label="Memories of this thing">
          <thead><tr><th scope="col">Summary</th><th scope="col">Type</th><th scope="col">Scope</th><th scope="col">Ties</th><th scope="col">Created</th></tr></thead>
          <tbody>{rows.map((memory) => {
            const detail = byId.get(memory.id);
            return <tr key={memory.id} data-selected={memory.id === selected || undefined} data-occurrence={occurrence(memory.kind)}>
              <th scope="row"><a href={href(memory.id)} aria-current={memory.id === selected ? 'true' : undefined}
                onClick={(event) => { if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) open(event.currentTarget); }}>
                <span className="clamp">{memory.summary || memory.id}</span></a></th>
              <td>{occurrence(memory.kind) === 'event' ? <span className="occurrence">Event</span> : <span>Current {memory.kind}</span>}</td>
              <td className="mono">{memory.scope}</td>
              <td>{detail ? ties(detail, entity).join(', ') || <span className="muted">None</span> : <span className="muted">Loading</span>}</td>
              <td><time dateTime={memory.created_at} title={memory.created_at}>{memory.created_at.slice(0, 10)}</time></td>
            </tr>;
          })}</tbody>
        </table>
      </div>
      <dl className="plain-rows entity-scopes" aria-label="Scopes on this page">{where.map((item) => <div key={item.scope}>
        <dt className="mono">{item.scope}</dt><dd>{formatCount(item.count)} on this page{item.description ? <> · {item.description}</> : null}</dd>
      </div>)}</dl>
    </> : <p className="notice" role="status">{page > 1 ? 'No more memories' : 'No live memories mention this thing'}</p>
      : <LoadState subject="memories of this thing" error={list?.error} />}
    {list?.data && (page > 1 || next) && <nav className="paging" aria-label="Entity pages">
      <button type="button" disabled={page === 1} onClick={() => dispatch({ type: 'previous' })}>Previous</button>
      <span role="status">Page <span className="mono">{page}</span>{next ? <>, more follow ({ENTITY_PAGE_SIZE} per page)</> : <>, last page</>}</span>
      <button type="button" disabled={!next} onClick={() => { if (next) dispatch({ type: 'next', cursor: next }); }}>Next</button>
    </nav>}
  </section>;
}
