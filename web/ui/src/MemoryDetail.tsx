import { useEffect, useRef } from 'react';
import { useRead } from './api';
import type { History, Link, Memory, MemoryDetails, MemoryGet } from './memories';
import { Fields, healthTone, LoadState, Status, yesNo } from './ui';

type MemoryHref = (id: string) => string;
const label = (relation: string, incoming: boolean) => {
  if (relation === 'supersedes') return incoming ? 'Superseded by' : 'Supersedes';
  if (relation === 'derived_from') return incoming ? 'Source for' : 'Derived from';
  return relation;
};

/** IDs of the records this memory links to or nearly duplicates, sorted so the request is stable. */
const relatedIds = (data: MemoryDetails) => [...new Set([
  ...data.links.outgoing.map((item) => item.to), ...data.links.incoming.map((item) => item.from),
  ...(data.near_duplicates ?? []).map((item) => item.id),
])].sort();

function Lineage({ data, href }: { data: MemoryDetails; href: MemoryHref }) {
  const ids = relatedIds(data);
  // One no-touch batch read names the related records; an ID stands in where that read fails.
  const related = useRead<MemoryGet>('get', ids.length ? { ids, include_forgotten: true } : null);
  const summaries = new Map(related?.data?.memories.map((memory) => [memory.id, memory.summary]));
  const target = (id: string) => {
    const summary = summaries.get(id);
    return summary ? <a href={href(id)} title={id}>{summary}</a> : <a className="mono" href={href(id)}>{id}</a>;
  };
  const links = (items: Link[], incoming: boolean) => items.map((item) => {
    const id = incoming ? item.from : item.to;
    const source = data.derived_from?.find((source) => source.id === id);
    return <li key={`${item.relation}:${id}`}>
      <span>{label(item.relation, incoming)}</span> {target(id)}
      {source && item.relation === 'derived_from' && <> <Status tone={healthTone(source.state)}>{source.state}</Status></>}
    </li>;
  });
  return <section aria-labelledby="lineage-heading">
    <h3 id="lineage-heading">Links and lineage</h3>
    <h4>Outgoing</h4>
    {data.links.outgoing.length ? <ul className="link-list">{links(data.links.outgoing, false)}</ul> : <p>None</p>}
    <h4>Incoming</h4>
    {data.links.incoming.length ? <ul className="link-list">{links(data.links.incoming, true)}</ul> : <p>None</p>}
    {data.near_duplicates && data.near_duplicates.length > 0 && <>
      <h4>Near duplicates <span className="hint">(similarity)</span></h4>
      <ul className="link-list near-list">{data.near_duplicates.map((item) => <li key={item.id}>
        <span className="mono">{item.similarity.toFixed(3)}</span> {target(item.id)}
      </li>)}</ul>
    </>}
  </section>;
}

function Metadata({ memory }: { memory: Memory }) {
  const join = (values: string[]) => values.join(', ') || null;
  return <Fields rows={[
    ['Source', memory.source], ['Topics', join(memory.topics)], ['Entities', join(memory.entities)],
    ['Connections', join(memory.connections)], ['Importance', memory.importance], ['Pinned', yesNo(memory.pinned)],
    ['State reason', memory.status_reason], ['Created', memory.created_at], ['Updated', memory.updated_at],
    ['Consolidated', memory.consolidated_at], ['Expires', memory.expires_at],
    ['Invalidated', memory.invalidated_at], ['Forgotten', memory.forgotten_at],
    ['Metadata', memory.metadata == null ? null : <pre>{JSON.stringify(memory.metadata, null, 2)}</pre>],
  ]} />;
}

function Versions({ history }: { history: ReturnType<typeof useRead<History>> }) {
  if (!history?.data) return <LoadState subject="version history" error={history?.error} />;
  if (!history.data.versions.length) return <p>No saved versions</p>;
  return <div className="versions">{history.data.versions.map(({ version, replaced_at, snapshot }) => (
    <details key={version}>
      <summary>Version <span className="mono">{version}</span> <time dateTime={replaced_at}>{replaced_at}</time></summary>
      <div className="version-content">
        <p><strong>{snapshot.summary}</strong></p>
        <p className="memory-text">{snapshot.text || 'No text'}</p>
        <Metadata memory={snapshot} />
      </div>
    </details>
  ))}</div>;
}

export function MemoryDetail({ id, href, closeHref }: { id: string; href: MemoryHref; closeHref: string }) {
  const record = useRead<MemoryGet>('get', { ids: [id], include_forgotten: true });
  const history = useRead<History>('history', { id });
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus(); }, [id]);
  const data = record?.data?.memories[0];
  return <aside className="detail" aria-labelledby="detail-heading">
    <header className="detail-header">
      <h2 id="detail-heading" tabIndex={-1} ref={heading}>Memory detail</h2>
      <a href={closeHref}>Close</a>
    </header>
    <p className="detail-id mono">{id}</p>
    {data ? <>
      <h3 className="detail-summary">{data.summary}</h3>
      <p className="memory-text">{data.text || 'No text'}</p>
      <Fields rows={[
        ['Scope', data.scope], ['Kind', data.kind], ['State', <Status tone={healthTone(data.state)}>{data.state}</Status>],
        ['Version', data.version],
        ['Managed source', data.managed?.source],
        ...(data.managed ? [['Layer', data.managed.layer], ['Key', data.managed.key]] as [string, string | null][] : []),
      ]} />
      <Lineage data={data} href={href} />
      <section aria-labelledby="versions-heading">
        <h3 id="versions-heading">Version history</h3>
        <Versions history={history} />
      </section>
      <section aria-labelledby="usage-heading">
        <h3 id="usage-heading">Usage</h3>
        <Fields rows={[
          ['Accesses', data.usage.access_count], ['Last accessed', data.usage.last_accessed_at],
          ['Uses', data.usage.use_count], ['Last used', data.usage.last_used_at],
          ['Recall count', data.usage.recall_count], ['Last recalled', data.usage.last_recalled_at],
        ]} />
      </section>
      <section aria-labelledby="embedding-heading">
        <h3 id="embedding-heading">Embedding</h3>
        <Fields rows={[
          ['State', <Status tone={healthTone(data.embedding.state)}>{data.embedding.state}</Status>],
          ['Chunks', data.embedding.chunks], ['Truncated', data.embedding.truncated == null ? null : yesNo(data.embedding.truncated)],
          ['Attempts', data.embedding.attempts],
          ['Error', data.embedding.error && `${data.embedding.error.code}: ${data.embedding.error.message}`],
        ]} />
      </section>
      <section aria-labelledby="metadata-heading"><h3 id="metadata-heading">Metadata</h3><Metadata memory={data} /></section>
    </> : <LoadState subject="memory" error={record?.error ?? (record?.data ? 'memory not found' : undefined)} />}
  </aside>;
}
