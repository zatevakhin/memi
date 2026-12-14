import { Fragment, useEffect, useRef, useState, type ReactNode } from 'react';
import { useRead, type ApiError, type ServerStatus } from './api';
import { incompleteHref, kinds, states, type MemoryDetails, type MemoryGet, type MemoryList } from './memories';
import { MemoryDetail } from './MemoryDetail';
import {
  columns, groupedScopes, NEAR_DUPLICATE_LIMIT, nearDuplicateText, ordered, reasonLabel, REPLACEMENT_SAMPLE, replacements, REVIEW_LIMIT, reviewText, shortTime, sumCounts,
  type ScopeCounts, type Stats,
} from './overview';
import { foldText } from './ScopePicker';
import { bytes, Count, Fields, focusView, healthTone, LoadState, Status, Toolbar, Value, yesNo } from './ui';

type Embeddings = {
  model: string | null; dims: number | null; endpoint: string | null;
  worker: string; embedded: number; pending: number; failed: number; reembedding: boolean;
  last_success: string | null; last_error: ApiError | null; consecutive_failures: number; circuit: string;
};

const viewHref = '#overview';
const memoryHref = (id: string) => `${viewHref}/${encodeURIComponent(id)}`;
/** Memories with the near-duplicate filter over all scopes (applied once by Memories, see `presetCriteria`). */
export const nearDuplicatesHref = '#memories?scope=*&near_duplicates=1';
export const needsReviewHref = '#memories?scope=*&needs_review=1';

/** The limit of the bounded read of incomplete records, as for near-duplicates. */
const INCOMPLETE_LIMIT = 50;
/** The open fields among the first page, e.g. `beneficiary missing`, so the row says what is missing. */
const incompleteFields = (items: MemoryList['items']) =>
  [...new Set(items.flatMap((item) => (item.validation?.issues ?? []).map((issue) => `${issue.field} ${issue.code === 'missing_required' ? 'missing' : 'rejected'}`)))].slice(0, 3).join(', ');

const errorText = (error: ApiError | null) => error && `${error.code}: ${error.message}`;

/** The toolbar row: live, scopes with live memories, pinned, insights and the embedding coverage. */
function Totals({ stats, embeddings }: { stats: Stats; embeddings?: Embeddings }) {
  const scopes = Object.values(stats.scopes).filter((counts) => (counts.states.live ?? 0) > 0).length;
  const coverage = embeddings && embeddings.embedded + embeddings.pending + embeddings.failed;
  const item = (value: number, label: string) => <span className="total"><Count value={value} /> {label}</span>;
  return <p className="totals" aria-label="Totals">
    {item(stats.states.live ?? 0, 'live')}
    {item(scopes, scopes === 1 ? 'scope' : 'scopes')}
    {item(stats.pinned, 'pinned')}
    {item(stats.insights, stats.insights === 1 ? 'insight' : 'insights')}
    {embeddings && <span className="total coverage">embedded <span className="count">{embeddings.endpoint && coverage
      ? <><Count value={embeddings.embedded} />/<Count value={coverage} /></> : <span className="muted">None</span>}</span>
      {embeddings.endpoint && coverage ? <meter aria-label="Embedding coverage" min={0} max={coverage} value={embeddings.embedded} /> : null}
    </span>}
  </p>;
}

function Attention({ embeddings }: { embeddings?: Embeddings }) {
  const near = useRead<MemoryList>('query', { scopes: ['*'], has_near_duplicates: true, limit: NEAR_DUPLICATE_LIMIT });
  const review = useRead<MemoryList>('query', { scopes: ['*'], needs_review: true, limit: REVIEW_LIMIT });
  // Missing information has its own path: typed records with open issues, not the insights whose evidence is stale.
  const incomplete = useRead<MemoryList>('query', { scopes: ['*'], validation: 'incomplete', limit: INCOMPLETE_LIMIT });
  const none = <span className="muted">None</span>;
  const loading = (read: { error?: string } | undefined) => read?.error ? <span className="bad-text">Could not load: {read.error}</span> : <span className="muted">Loading</span>;
  const reviewSummary = review?.data && reviewText(review.data);
  return <section aria-labelledby="attention">
    <h2 id="attention" className="section-label">Needs attention</h2>
    <dl className="fields attention">
      <div><dt>Insights to review</dt><dd>{review?.data
        ? review.data.items.length ? <span className="with-link"><span className="count" title={review.data.next_cursor ? 'More than the bounded read returned' : undefined}>
          {reviewSummary!.total}{reviewSummary!.detail && <span className="muted"> ({reviewSummary!.detail})</span>}</span><a href={needsReviewHref}>Show in Memories</a></span> : none
        : loading(review)}</dd></div>
      <div><dt>Incomplete records</dt><dd>{incomplete?.data
        ? incomplete.data.items.length ? <span className="with-link"><span className="count" title={incomplete.data.next_cursor ? 'More than the bounded read returned' : 'Live typed records with a missing or rejected field; not a finding that they are false'}>
          {nearDuplicateText(incomplete.data)}<span className="muted"> ({incompleteFields(incomplete.data.items)})</span></span><a href={incompleteHref}>Show in Memories</a></span> : none
        : loading(incomplete)}</dd></div>
      <div><dt>With near-duplicates</dt><dd>{near?.data
        ? near.data.items.length ? <span className="with-link"><span className="count" title={near.data.next_cursor ? 'More than the bounded read returned' : undefined}>
          {nearDuplicateText(near.data)}</span><a href={nearDuplicatesHref}>Show in Memories</a></span> : none
        : loading(near)}</dd></div>
      <div><dt>Failed embeddings</dt><dd>{embeddings
        ? embeddings.failed ? <><Status tone="bad"><Count value={embeddings.failed} /></Status>
          {embeddings.last_error && <span className="last-error" title="Last embedding error">{errorText(embeddings.last_error)}</span>}</> : none
        : <span className="muted">Loading</span>}</dd></div>
    </dl>
  </section>;
}

/**
 * Recent replacements: the newest live records, within a bounded sample, that supersede an earlier one. The reason
 * is what the recorder reported when replacing; it is not a finding that the new statement is true.
 */
function Replacements({ selected, open }: { selected?: string; open: (link: HTMLAnchorElement) => void }) {
  const sample = useRead<MemoryList>('query', { scopes: ['*'], order: 'newest', limit: REPLACEMENT_SAMPLE });
  const shown = sample?.data ? replacements(sample.data.items) : undefined;
  const current = useRead<MemoryGet>('get', shown?.length ? { ids: shown.map((item) => item.id) } : null);
  const earlier = (record: MemoryDetails) => [...new Set(record.links.outgoing.filter((link) => link.relation === 'supersedes').map((link) => link.to))];
  const earlierIds = current?.data ? [...new Set(current.data.memories.flatMap(earlier))].sort() : [];
  const names = useRead<MemoryGet>('get', earlierIds.length ? { ids: earlierIds, include_forgotten: true } : null);
  const summaries = new Map(names?.data?.memories.map((memory) => [memory.id, memory.summary]));
  const details = new Map(current?.data?.memories.map((memory) => [memory.id, memory]));
  return <section aria-labelledby="replacements">
    <h2 id="replacements" className="section-label">Recent replacements</h2>
    {sample?.data ? shown!.length ? <div className="table-scroll" role="region" aria-label="Recent replacement list" tabIndex={0}>
      <table className="memory-table replacement-table" aria-label="Recent replacements">
        <thead><tr><th scope="col">Reported reason</th><th scope="col">Replacement</th><th scope="col">Replaces</th></tr></thead>
        <tbody>{shown!.map((memory) => {
          const record = details.get(memory.id);
          const reason = record?.change_reason ?? memory.change_reason;
          return <tr key={memory.id} data-selected={memory.id === selected || undefined} data-reason={reason ?? 'none'}>
            <td className={reason ? undefined : 'muted'}>{reasonLabel(reason)}</td>
            <th scope="row"><a href={memoryHref(memory.id)} aria-current={memory.id === selected ? 'true' : undefined}
              onClick={(event) => { if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) open(event.currentTarget); }}>
              <span className="clamp">{memory.summary || memory.id}</span></a></th>
            <td>{record ? earlier(record).map((id) => <a key={id} className="earlier" href={memoryHref(id)} title={id}
              onClick={(event) => { if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) open(event.currentTarget); }}>
              <span className="clamp">{summaries.get(id) ?? id}</span></a>) : <span className="muted">Loading</span>}</td>
          </tr>;
        })}</tbody>
      </table>
    </div> : <p className="notice">No replacements among the newest live memories</p> : <LoadState subject="replacements" error={sample?.error} />}
    {sample?.data && <p className="legend">Searched the newest {Math.min(REPLACEMENT_SAMPLE, sample.data.items.length)} live memories{sample.data.next_cursor ? '; older replacements are not listed' : ''}.
      A reason is what the recorder reported, not a finding that the new statement is true.</p>}
  </section>;
}

function Newest({ selected, open }: { selected?: string; open: (link: HTMLAnchorElement) => void }) {
  const newest = useRead<MemoryList>('query', { scopes: ['*'], order: 'newest', limit: 8 });
  return <section aria-labelledby="newest">
    <h2 id="newest" className="section-label">Newest memories</h2>
    {newest?.data ? newest.data.items.length ? <div className="table-scroll" role="region" aria-label="Newest memory list" tabIndex={0}>
      <table className="memory-table newest-table" aria-label="Newest memories">
        <thead><tr><th scope="col">Time</th><th scope="col">Scope</th><th scope="col">Kind</th><th scope="col">Summary</th></tr></thead>
        <tbody>{newest.data.items.map((memory) => <tr key={memory.id} data-selected={memory.id === selected || undefined} onClick={(event) => {
          const link = event.currentTarget.querySelector('a');
          if (!link || (event.target as Element).closest('a') || window.getSelection()?.toString()) return;
          open(link);
          window.location.hash = link.hash;
        }}>
          <td><time dateTime={memory.created_at} title={memory.created_at}>{shortTime(memory.created_at)}</time></td>
          <td className="mono">{memory.scope}</td><td>{memory.kind}</td>
          <th scope="row"><a href={memoryHref(memory.id)} aria-current={memory.id === selected ? 'true' : undefined}
            onClick={(event) => { if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) open(event.currentTarget); }}>
            <span className="clamp">{memory.summary || memory.id}</span></a></th>
        </tr>)}</tbody>
      </table>
    </div> : <p className="notice">No live memories</p> : <LoadState subject="newest memories" error={newest?.error} />}
    <p className="more-link"><a href="#activity">Live changes</a></p>
  </section>;
}

function CountCells({ counts }: { counts: Omit<ScopeCounts, 'scope'> }) {
  return <>
    {columns.map(([label, key]) => <td key={label} className="number"><Count value={counts[key]} /></td>)}
    <td>{counts.latest ? <time dateTime={counts.latest} title={counts.latest}>{counts.latest.slice(0, 10)}</time> : <span className="muted">None</span>}</td>
  </>;
}

function Toggle({ open, flip, controls, children }: { open: boolean; flip: () => void; controls: string; children: ReactNode }) {
  return <button type="button" className="row-toggle" aria-expanded={open} aria-controls={controls} onClick={flip}>
    <span aria-hidden="true" className="marker">{open ? '▾' : '▸'}</span>{children}
  </button>;
}

/** D4.3: one row per group and per ungrouped scope; a group expands to its scopes; zero-live scopes fold into one row. */
function Scopes({ stats }: { stats: Stats }) {
  const { entries, folded } = groupedScopes(stats);
  const [expanded, setExpanded] = useState<string[]>([]);
  const [foldOpen, setFoldOpen] = useState(false);
  const flip = (prefix: string) => setExpanded((list) => list.includes(prefix) ? list.filter((p) => p !== prefix) : [...list, prefix]);
  const memberRow = (row: ScopeCounts, id?: string) => <tr key={row.scope} className="member" data-group={id}>
    <th scope="row" className="mono">{row.scope}</th><CountCells counts={row} />
  </tr>;
  return <section aria-labelledby="scopes">
    <h2 id="scopes" className="section-label">Scopes</h2>
    <div className="table-scroll" role="region" aria-label="Scope counts" tabIndex={0}>
      <table className="scope-table" aria-label="Scopes">
        <thead><tr><th scope="col">Scope</th>{columns.map(([label]) => <th scope="col" key={label} className="number">{label}</th>)}<th scope="col">Latest memory</th></tr></thead>
        <tbody>
          {entries.map((entry) => {
            if (entry.kind === 'scope') return <tr key={entry.row.scope}><th scope="row" className="mono plain">{entry.row.scope}</th><CountCells counts={entry.row} /></tr>;
            const open = expanded.includes(entry.prefix);
            const id = `scope-group-${entry.prefix}`;
            return <Fragment key={entry.prefix}>
              <tr className="group">
                <th scope="row"><Toggle open={open} flip={() => flip(entry.prefix)} controls={id}>
                  <span className="mono">{entry.prefix}</span> <span className="muted">({entry.members.length})</span>
                </Toggle></th>
                <CountCells counts={sumCounts(entry.members)} />
              </tr>
              {open && entry.members.map((row) => memberRow(row, id))}
            </Fragment>;
          })}
          {folded.length > 0 && <>
            <tr className="group"><th scope="row" colSpan={columns.length + 2}>
              <Toggle open={foldOpen} flip={() => setFoldOpen((value) => !value)} controls="scope-folded">
                <span className="muted">{foldText(folded.length)}</span>
              </Toggle>
            </th></tr>
            {foldOpen && folded.map((row) => memberRow(row, 'scope-folded'))}
          </>}
        </tbody>
      </table>
    </div>
    <dl className="totals-rows">
      <div><dt>States</dt><dd>{ordered(states, stats.states).map((key) => <span key={key}>{key} <Count value={stats.states[key] ?? 0} /></span>)}</dd></div>
      <div><dt>Kinds</dt><dd>{ordered(kinds, stats.kinds).map((key) => <span key={key}>{key} <Count value={stats.kinds[key] ?? 0} /></span>)}</dd></div>
    </dl>
  </section>;
}

function ServerBlock({ embeddings, server, loading }: { embeddings?: Embeddings; server?: ServerStatus; loading: boolean }) {
  const health = !embeddings ? undefined
    : !embeddings.endpoint ? 'disabled' : embeddings.consecutive_failures ? 'degraded' : embeddings.last_success ? 'ok' : 'not checked';
  const coverage = embeddings && embeddings.embedded + embeddings.pending + embeddings.failed;
  const mcp = server && (typeof server.subsystems.mcp === 'string' ? server.subsystems.mcp : server.subsystems.mcp?.state);
  const rows: [string, ReactNode][] = [];
  if (server) rows.push(['Server', <Status tone={healthTone(server.state)}>{server.state}</Status>]);
  if (embeddings) {
    rows.push(
      ['Coverage', embeddings.endpoint && coverage ? <><Count value={embeddings.embedded} />/<Count value={coverage} /></> : null],
      ['Pending', <Count value={embeddings.pending} />], ['Failed', <Count value={embeddings.failed} />],
      ['Re-embedding', embeddings.reembedding ? <Status tone="warn">in progress</Status> : <span className="muted">no</span>],
      ['Worker', <Status tone={healthTone(embeddings.worker)}>{embeddings.worker}</Status>],
      ['Endpoint', <Status tone={healthTone(health!)}>{health}</Status>],
      ['Circuit', embeddings.endpoint ? <Status tone={healthTone(embeddings.circuit)}>{embeddings.circuit}</Status> : null],
      ['Last error', errorText(embeddings.last_error)],
    );
  }
  if (server) {
    rows.push(['UI', server.ui.url], ['MCP', server.mcp.enabled
      ? <Status tone={healthTone(mcp ?? 'ok')}>{mcp ?? 'enabled'}</Status> : <span className="muted">disabled</span>]);
  }
  return <section aria-labelledby="server-block">
    <h2 id="server-block" className="section-label">Embeddings and server</h2>
    {rows.length ? <dl className="inline-fields">{rows.map(([label, value]) =>
      <div key={label}><dt>{label}</dt><dd><Value value={value} /></dd></div>)}</dl> : null}
    {loading && <LoadState subject="server status" />}
    {server && embeddings && <details className="disclosure">
      <summary>More server details</summary>
      <div><Fields rows={[
        ['PID', server.pid], ['Version', server.version], ['Protocol', server.protocol], ['Started', server.started_at],
        ['Store', server.store.path], ['Schema', server.store.schema],
        ['Store size', <span title={`${server.store.size_bytes} bytes`}>{bytes(server.store.size_bytes)}</span>],
        ['Control socket', server.socket],
        ['Model', embeddings.model], ['Dimensions', embeddings.dims], ['Endpoint URL', embeddings.endpoint],
        ['Last success', embeddings.last_success], ['Consecutive failures', embeddings.consecutive_failures],
        ...Object.entries(server.subsystems).map(([name, value]): [string, ReactNode] => [
          `${name === 'mcp' ? 'MCP' : name[0].toUpperCase() + name.slice(1)} health`, typeof value === 'string'
            ? <Status tone={healthTone(value)}>{value}</Status>
            : <Status tone={healthTone(value.state)}>{value.state}: {value.error.message}</Status>,
        ]),
        ['MCP enabled', yesNo(server.mcp.enabled)], ['MCP sessions', server.mcp.sessions],
        ['MCP socket', server.mcp.socket], ['MCP TCP', server.mcp.tcp],
      ]} /></div>
    </details>}
  </section>;
}

export function Overview({ id }: { id?: string }) {
  const stats = useRead<Stats>('stats');
  const embeddings = useRead<Embeddings>('embeddings.status');
  const server = useRead<ServerStatus>('server.status');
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
  return <div className={`memory-layout toolbar-grid${id ? ' with-detail' : ''}`}>
    <Toolbar>{stats?.data ? <Totals stats={stats.data} embeddings={embeddings?.data} /> : <LoadState subject="counts" error={stats?.error} />}</Toolbar>
    <section className="overview" aria-label="Overview">
      {stats?.data && <div className="overview-top">
        <Attention embeddings={embeddings?.data} />
        <Newest selected={id} open={(link) => { opened.current = link; }} />
        <Replacements selected={id} open={(link) => { opened.current = link; }} />
      </div>}
      {stats?.data && <Scopes stats={stats.data} />}
      {embeddings?.error && <LoadState subject="embedding status" error={embeddings.error} />}
      {server?.error && <LoadState subject="server status" error={server.error} />}
      <ServerBlock embeddings={embeddings?.data} server={server?.data}
        loading={(!embeddings?.data && !embeddings?.error) || (!server?.data && !server?.error)} />
    </section>
    {id && <MemoryDetail id={id} href={memoryHref} closeHref={viewHref} />}
  </div>;
}
