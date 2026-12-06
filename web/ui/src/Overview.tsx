import type { ReactNode } from 'react';
import { useRead, type ApiError, type ServerStatus } from './api';
import { kinds, states } from './memories';
import { bytes, Fields, healthTone, LoadState, Status, Toolbar, Value, yesNo } from './ui';

type Counts = {
  total: number; states: Record<string, number>; kinds: Record<string, number>;
  unconsolidated: number; insights: number; pinned: number; never_used: number;
};
type Stats = Counts & { scopes: Record<string, Counts> };
type Embeddings = {
  model: string | null; dims: number | null; endpoint: string | null;
  worker: string; embedded: number; pending: number; failed: number; reembedding: boolean;
  last_success: string | null; last_error: ApiError | null; consecutive_failures: number; circuit: string;
};

type Column = [string, (counts: Counts) => number];
type CountGroup = { id: string; title: string; label: string; columns: Column[] };

// Server order first, then any key the catalog adds later.
const ordered = (canonical: readonly string[], present: Record<string, number>) =>
  [...canonical, ...Object.keys(present).filter((key) => !canonical.includes(key))];

function countGroups(stats: Stats): CountGroup[] {
  return [
    { id: 'state', title: 'By state', label: 'Counts by state', columns: [
      ['Total', (c) => c.total],
      ...ordered(states, stats.states).map((key): Column => [key, (c) => c.states[key] ?? 0]),
    ] },
    { id: 'kind', title: 'By kind', label: 'Counts by kind',
      columns: ordered(kinds, stats.kinds).map((key): Column => [key, (c) => c.kinds[key] ?? 0]) },
    { id: 'other', title: 'Other', label: 'Other counts', columns: [
      ['Unconsolidated', (c) => c.unconsolidated], ['Pinned', (c) => c.pinned], ['Never used', (c) => c.never_used],
    ] },
  ];
}

function CountsTable({ stats, group }: { stats: Stats; group: CountGroup }) {
  const rows: [string, Counts, boolean][] = [['All scopes', stats, true],
    ...Object.entries(stats.scopes).map(([scope, counts]): [string, Counts, boolean] => [scope, counts, false])];
  return <div className="count-group">
    <h3 id={`counts-${group.id}`} className="group-label">{group.title}</h3>
    <div className="table-scroll" tabIndex={0} role="region" aria-labelledby={`counts-${group.id}`}>
      <table className="counts-table" aria-label={group.label}>
        <thead><tr><th scope="col">Scope</th>{group.columns.map(([label]) =>
          <th scope="col" key={label} className="number">{label}</th>)}</tr></thead>
        <tbody>{rows.map(([scope, counts, totals]) => <tr key={totals ? '' : scope}>
          <th scope="row" className={totals ? '' : 'mono'}>{scope}</th>
          {group.columns.map(([label, value]) => <td key={label} className="number"><Value value={value(counts)} /></td>)}
        </tr>)}</tbody>
      </table>
    </div>
  </div>;
}

function EmbeddingStatus({ data }: { data: Embeddings }) {
  const count = data.embedded + data.pending + data.failed;
  const health = !data.endpoint ? 'disabled' : data.consecutive_failures ? 'degraded' : data.last_success ? 'ok' : 'not checked';
  return <>
    <Fields rows={[
      ['Coverage', <div className="coverage">
        <span>{data.endpoint && count ? `${data.embedded} / ${count}` : 'None'}</span>
        {data.endpoint && count > 0 && <meter aria-label="Embedding coverage" min={0} max={count} value={data.embedded} />}
      </div>],
      ['Embedded', data.embedded], ['Pending', data.pending], ['Failed', data.failed],
      ['Re-embedding', <Status tone={data.reembedding ? 'warn' : 'neutral'}>{data.reembedding ? 'In progress' : 'Not in progress'}</Status>],
      ['Worker', <Status tone={healthTone(data.worker)}>{data.worker}</Status>],
      ['Endpoint health', <Status tone={healthTone(health)}>{health}</Status>],
      ['Circuit', data.endpoint ? <Status tone={healthTone(data.circuit)}>{data.circuit}</Status> : null],
      ['Endpoint', data.endpoint], ['Model', data.model], ['Dimensions', data.dims],
      ['Last success', data.last_success], ['Consecutive failures', data.consecutive_failures],
      ['Last error', data.last_error && `${data.last_error.code}: ${data.last_error.message}`],
    ]} />
  </>;
}

function ServerInfo({ data }: { data: ServerStatus }) {
  return <Fields rows={[
    ['Status', <Status tone={healthTone(data.state)}>{data.state}</Status>],
    ['PID', data.pid], ['Version', data.version], ['Protocol', data.protocol], ['Started', data.started_at],
    ['Store', data.store.path], ['Schema', data.store.schema],
    ['Store size', <span title={`${data.store.size_bytes} bytes`}>{bytes(data.store.size_bytes)}</span>],
    ['Control socket', data.socket],
    ['UI URL', data.ui.url],
    ...Object.entries(data.subsystems).map(([name, value]): [string, ReactNode] => [
      `${name === 'mcp' ? 'MCP' : name[0].toUpperCase() + name.slice(1)} health`, typeof value === 'string'
        ? <Status tone={healthTone(value)}>{value}</Status>
        : <Status tone={healthTone(value.state)}>{value.state}: {value.error.message}</Status>,
    ]),
    ['MCP enabled', yesNo(data.mcp.enabled)], ['MCP sessions', data.mcp.sessions],
    ['MCP socket', data.mcp.socket], ['MCP TCP', data.mcp.tcp],
  ]} />;
}

export function Overview() {
  const stats = useRead<Stats>('stats');
  const embeddings = useRead<Embeddings>('embeddings.status');
  const server = useRead<ServerStatus>('server.status');
  const scopes = stats?.data ? Object.keys(stats.data.scopes).length : undefined;
  return <>
    <Toolbar summary={stats?.data && <span>
      <span className="mono">{stats.data.total}</span> memories in <span className="mono">{scopes}</span> {scopes === 1 ? 'scope' : 'scopes'}
    </span>} />
    <section aria-labelledby="store-counts">
      <h2 id="store-counts" className="section-label">Store counts</h2>
      {stats?.data ? <div className="counts">
        {countGroups(stats.data).map((group) => <CountsTable key={group.id} stats={stats.data} group={group} />)}
      </div> : <LoadState subject="counts" error={stats?.error} />}
    </section>
    <div className="overview-status">
      <section aria-labelledby="embeddings"><h2 id="embeddings" className="section-label">Embeddings</h2>
        {embeddings?.data ? <EmbeddingStatus data={embeddings.data} /> : <LoadState subject="embedding status" error={embeddings?.error} />}
      </section>
      <section aria-labelledby="server"><h2 id="server" className="section-label">Server</h2>
        {server?.data ? <ServerInfo data={server.data} /> : <LoadState subject="server status" error={server?.error} />}
      </section>
    </div>
  </>;
}
