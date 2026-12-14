import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from 'react';
import { useRead } from './api';
import {
  changedFields, changeReasonText, day, GROUP_LIMIT, metadataRows, relatedIds, relationGroups, sourceReason, summaryIsDerived,
  supportText, supportTone, type RelationGroup,
} from './detail';
import { MENTIONS, thingHref } from './graph';
import type { History, Memory, MemoryDetails, MemoryGet, ThingRelation } from './memories';
import { Fields, healthTone, LoadState, Status, yesNo } from './ui';
import { derivedRendering, recordTitle } from './views';

type MemoryHref = (id: string) => string;
type Related = Map<string, MemoryDetails> | undefined;

/** One line per linked record: its summary as the link, then scope, kind and state; a bare ID when unreadable. */
function Item({ id, related, href, similarity }: { id: string; related: Related; href: MemoryHref; similarity?: number }) {
  const memory = related?.get(id);
  return <li>
    {similarity !== undefined && <span className="mono similarity">{similarity.toFixed(3)}</span>}{similarity !== undefined && ' '}
    <a href={href(id)} title={id} className={memory ? undefined : 'mono'}>{memory ? recordTitle(memory) : id}</a>
    {memory && <span className="item-meta"><span className="mono">{memory.scope}</span> {memory.kind} {memory.state}{memory.change_reason && <>{" \u00b7 "}{changeReasonText(memory.change_reason)}</>}</span>}
  </li>;
}

function Group({ group, related, href }: { group: RelationGroup; related: Related; href: MemoryHref }) {
  const [open, setOpen] = useState(false);
  const hidden = group.ids.length - GROUP_LIMIT;
  return <div className="relation" role="group" aria-label={group.label}>
    <h4>{group.label} <span className="muted">({group.ids.length})</span></h4>
    <ul className="link-list">
      {(open ? group.ids : group.ids.slice(0, GROUP_LIMIT)).map((id) => <Item key={id} id={id} related={related} href={href} />)}
    </ul>
    {hidden > 0 && !open && <button type="button" className="show-more" onClick={() => setOpen(true)}>Show {hidden} more</button>}
  </div>;
}

const notRecorded = <span className="muted">Not recorded</span>;

/** A locator is opaque text: selectable, copyable and never a link, so nothing here fetches or opens it. */
function Reference({ locator, description }: { locator: string; description?: string }) {
  const [copied, setCopied] = useState(false);
  return <li className="reference">
    <code className="locator" data-locator>{locator}</code>
    <button type="button" className="copy" aria-label={`Copy reference ${locator}`}
      onClick={() => { void navigator.clipboard?.writeText(locator).then(() => setCopied(true), () => undefined); }}>{copied ? 'Copied' : 'Copy'}</button>
    {description && <span className="item-meta">{description}</span>}
  </li>;
}

/**
 * Who asserted this, how and when it was observed against when it was recorded, why it replaced an earlier
 * record, what it cites and, for an insight, whether its sources still back it. A missing value says so.
 */
function Evidence({ memory }: { memory: MemoryDetails }) {
  const replaces = memory.links.outgoing.some((link) => link.relation === 'supersedes');
  const references = memory.references ?? [];
  const rows: [string, ReactNode][] = [
    ['Recorded by', memory.recorded_by ?? notRecorded],
    ['Origin', memory.origin ?? notRecorded],
    ['Observed', memory.observed_at ? <time dateTime={memory.observed_at} title={memory.observed_at}>{memory.observed_at}</time> : notRecorded],
    ['Recorded', <time dateTime={memory.created_at} title={memory.created_at}>{memory.created_at}</time>],
  ];
  if (memory.change_reason || replaces) rows.push(['Change reason', memory.change_reason ? changeReasonText(memory.change_reason) : notRecorded]);
  if (memory.support) rows.push(['Support', <Status tone={supportTone(memory.support)}>{supportText(memory.support)}</Status>]);
  return <section className="detail-section" aria-labelledby="detail-evidence">
    <h3 id="detail-evidence" className="section-label">Evidence</h3>
    <dl className="fields">{rows.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
    <div className="evidence-group" role="group" aria-label="References">
      <h4>References <span className="muted">({references.length})</span></h4>
      {references.length ? <ul className="link-list reference-list">{references.map((reference, index) =>
        <Reference key={`${reference.locator}-${index}`} {...reference} />)}</ul> : <p className="muted">No references</p>}
    </div>
  </section>;
}

/** The insight's sources as captured: each one's state and, when it no longer backs the insight, why. */
function Sources({ data, related, href }: { data: MemoryDetails; related: Related; href: MemoryHref }) {
  const sources = data.derived_from ?? [];
  if (data.kind !== 'insight' || !sources.length) return null;
  return <section className="detail-section" aria-labelledby="detail-sources">
    <h3 id="detail-sources" className="section-label">Insight sources <span>({sources.length})</span></h3>
    <ul className="link-list source-list">{sources.map((source) => {
      const memory = related?.get(source.id);
      const reason = sourceReason(source.reason);
      return <li key={source.id} data-state={source.state} data-reason={source.reason}>
        <a href={href(source.id)} title={source.id} className={memory ? undefined : 'mono'}>{memory ? memory.summary : source.id}</a>
        <span className="item-meta"><Status tone={healthTone(source.state)}>{source.state === 'purged' ? 'purged, unavailable' : source.state}</Status>
          {source.captured_version !== undefined && <> derived from v{source.captured_version}</>}</span>
        {reason && <span className="item-meta source-reason">{reason}</span>}
      </li>;
    })}</ul>
  </section>;
}

function Lineage({ data, href }: { data: MemoryDetails; href: MemoryHref }) {
  const ids = relatedIds(data);
  // One no-touch batch names every linked and near-duplicate record. `links` already omits disallowed
  // scopes and near-duplicates share the record's scope, so the read cannot fail on policy; purged IDs
  // come back in `missing` and, like every ID while the read is pending or failed, show as the bare ID.
  const read = useRead<MemoryGet>('get', ids.length ? { ids, include_forgotten: true } : null);
  const related: Related = read?.data ? new Map(read.data.memories.map((memory) => [memory.id, memory])) : undefined;
  const groups = relationGroups(data.links);
  const near = data.near_duplicates ?? [];
  return <>
    <Sources data={data} related={related} href={href} />
    <Projected data={data} related={related} href={href} />
    <section className="detail-section" aria-labelledby="detail-links">
      <h3 id="detail-links" className="section-label">Links</h3>
      {groups.length ? groups.map((group) => <Group key={group.key} group={group} related={related} href={href} />)
        : <p className="muted">No links</p>}
    </section>
    <section className="detail-section" aria-labelledby="detail-near">
      <h3 id="detail-near" className="section-label">Near-duplicates <span>({near.length})</span></h3>
      {near.length ? <ul className="link-list near-list">
        {near.map((item) => <Item key={item.id} id={item.id} related={related} href={href} similarity={item.similarity} />)}
      </ul> : <p className="muted">No near-duplicates</p>}
    </section>
  </>;
}

/**
 * Relations projected from the typed fields of live records. They are derived, not links someone added, so they
 * name the records that support each one. Direct mentions and explicit relations stay under Things and Links.
 */
function Projected({ data, related, href }: { data: MemoryDetails; related: Related; href: MemoryHref }) {
  const relations = data.derived_relations ?? [];
  if (!relations.length) return null;
  return <section className="detail-section" aria-labelledby="detail-projected">
    <h3 id="detail-projected" className="section-label">Projected relations <span>({relations.length})</span></h3>
    <p className="muted">Derived from typed fields of the records that support them; not links anyone added.</p>
    <ul className="link-list projected-list">{relations.map((relation) => <li key={`${relation.relation}-${relation.from}-${relation.to}`} data-relation={relation.relation}>
      <a href={thingHref(relation.from)} className="mono">{relation.from}</a> {relation.relation} <a href={thingHref(relation.to)} className="mono">{relation.to}</a>
      <span className="item-meta">in <span className="mono">{relation.scope}</span>, supported by</span>
      <ul className="link-list">{relation.supported_by.map((id) => id === data.id
        ? <li key={id}><span className="muted">this record</span></li> : <Item key={id} id={id} related={related} href={href} />)}</ul>
    </li>)}</ul>
  </section>;
}

/**
 * The typed side of a record: the package's revision, the current valid field values, what is missing or
 * rejected, where it claims authority from and the derived rendering. The authored text is shown once, by the
 * caller; the rendering here leaves it out.
 */
function Typed({ data }: { data: MemoryDetails }) {
  if (!data.type) return null;
  const fields = Object.entries(data.fields ?? {});
  const issues = data.validation?.issues ?? [];
  const rendering = derivedRendering(data.rendered_text, data.text);
  return <section className="detail-section" aria-labelledby="detail-typed">
    <h3 id="detail-typed" className="section-label">Typed record</h3>
    <dl className="fields">
      <div><dt>Type</dt><dd className="mono">{data.type}</dd></div>
      <div><dt>Definition revision</dt><dd>{data.definition_revision ?? <span className="muted">Not recorded</span>}</dd></div>
      <div><dt>Validation</dt><dd><Status tone={data.validation?.status === 'incomplete' ? 'warn' : 'ok'}>{data.validation?.status ?? 'untyped'}</Status></dd></div>
      <div><dt>Authority</dt><dd>{data.authority === 'external'
        ? <>External: <code className="locator">{data.authority_locator ?? 'no locator'}</code> <span className="muted">recorded, not verified</span></>
        : 'Local'}</dd></div>
    </dl>
    <h4>Current fields</h4>
    {fields.length ? <dl className="fields typed-fields">{fields.map(([name, value]) =>
      <div key={name} data-field={name}><dt className="mono">{name}</dt><dd>{typeof value === 'string' ? value : JSON.stringify(value)}</dd></div>)}</dl>
      : <p className="muted">No valid field values</p>}
    {issues.length > 0 && <div role="group" aria-label="Validation issues">
      <h4>Validation issues <span className="muted">({issues.length})</span></h4>
      <p className="muted">Incomplete is not false: the record is kept, and these fields are open.</p>
      <ul className="link-list issue-list">{issues.map((issue) => <li key={`${issue.field}-${issue.code}`} data-field={issue.field}>
        <span className="mono">{issue.field}</span> {issue.code === 'missing_required' ? 'is missing' : 'was rejected'}
        <span className="item-meta">{issue.reason}{issue.rejected !== undefined && <> Input kept as text: <code className="locator">{typeof issue.rejected === 'string' ? issue.rejected : JSON.stringify(issue.rejected)}</code></>}</span>
      </li>)}</ul>
    </div>}
    {rendering && <details className="disclosure">
      <summary>Derived rendering</summary>
      <div><p className="muted">Generated from the fields; the authored text is above.</p><pre className="rendering">{rendering}</pre></div>
    </details>}
  </section>;
}

type ThingItem = { key: string; name?: string | null; role?: string; since?: string; until?: string };

/** One thing: its key as a link to its graph, its name, then role and validity when set. */
function ThingLine({ item }: { item: ThingItem }) {
  const validity = item.since || item.until ? `${item.since ? day(item.since) : ''}\u2013${item.until ? day(item.until) : ''}` : '';
  return <li>
    <a href={thingHref(item.key)} className="mono" title={item.key}>{item.key}</a>
    {item.name && <span>{item.name}</span>}
    {(item.role || validity) && <span className="item-meta">{[item.role, validity].filter(Boolean).join(' ')}</span>}
  </li>;
}

/**
 * The memory's things (design D20): the entities it mentions, then its relations to things grouped by
 * relation and direction, outgoing as `relation` and incoming as `relation (incoming)`, as Links are.
 */
function Things({ data }: { data: MemoryDetails }) {
  const groups = new Map<string, { label: string; items: ThingItem[] }>();
  const add = (relation: ThingRelation, incoming: boolean) => {
    const label = incoming ? `${relation.relation} (incoming)` : relation.relation;
    const group = groups.get(label) ?? { label, items: [] };
    group.items.push({ key: relation.entity.key, name: relation.entity.name, role: relation.role, since: relation.since, until: relation.until });
    groups.set(label, group);
  };
  data.relations?.outgoing.forEach((relation) => add(relation, false));
  data.relations?.incoming.forEach((relation) => add(relation, true));
  const all = [
    ...(data.entities.length ? [{ label: MENTIONS, items: data.entities.map((key) => ({ key })) }] : []),
    ...[...groups.values()].sort((a, b) => a.label < b.label ? -1 : a.label > b.label ? 1 : 0),
  ];
  return <section className="detail-section" aria-labelledby="detail-things">
    <h3 id="detail-things" className="section-label">Things</h3>
    {all.length ? all.map((group) => <div key={group.label} className="relation" role="group" aria-label={group.label}>
      <h4>{group.label} <span className="muted">({group.items.length})</span></h4>
      <ul className="link-list thing-list">{group.items.map((item, i) => <ThingLine key={`${item.key}-${i}`} item={item} />)}</ul>
    </div>) : <p className="muted">No things</p>}
  </section>;
}

function SourceAndMetadata({ memory }: { memory: Memory }) {
  const rows = metadataRows(memory.metadata);
  return <section className="detail-section" aria-labelledby="detail-source">
    <h3 id="detail-source" className="section-label">Source and metadata</h3>
    <dl className="fields">
      <div><dt>source</dt><dd>{memory.source}</dd></div>
      {memory.managed && <>
        <div><dt>managed source</dt><dd>{memory.managed.source}</dd></div>
        {memory.managed.layer && <div><dt>managed layer</dt><dd>{memory.managed.layer}</dd></div>}
        {memory.managed.key && <div><dt>managed key</dt><dd>{memory.managed.key}</dd></div>}
      </>}
      {rows.map((row) => <div key={row.key}><dt className="mono">{row.key}</dt><dd>{row.json ? <pre>{row.value}</pre> : row.value}</dd></div>)}
    </dl>
    {rows.length === 0 && <p className="muted">No metadata</p>}
  </section>;
}

/** Topics, connections, state reason and the lifecycle dates that are set; entities are under Things. */
function Context({ memory }: { memory: Memory }) {
  const rows: [string, string | null][] = [
    ['Topics', memory.topics.join(', ') || null],
    ['Connections', memory.connections.join(', ') || null], ['State reason', memory.status_reason],
    ['Consolidated', memory.consolidated_at], ['Expires', memory.expires_at],
    ['Invalidated', memory.invalidated_at], ['Forgotten', memory.forgotten_at],
  ];
  const set = rows.filter((row): row is [string, string] => !!row[1]);
  if (!set.length) return null;
  return <dl className="plain-rows">{set.map(([label, value]) => <div key={label}>
    <dt>{label}</dt><dd>{['Consolidated', 'Expires', 'Invalidated', 'Forgotten'].includes(label) ? <time dateTime={value} title={value}>{day(value)}</time> : value}</dd>
  </div>)}</dl>;
}

function Versions({ memory, history }: { memory: Memory; history: ReturnType<typeof useRead<History>> }) {
  if (!history?.data) return <LoadState subject="version history" error={history?.error} />;
  const saved = [...history.data.versions].sort((a, b) => b.version - a.version);
  return <ul className="versions">
    <li><span className="mono">v{memory.version}</span> current, updated <time dateTime={memory.updated_at} title={memory.updated_at}>{day(memory.updated_at)}</time></li>
    {saved.map(({ version, replaced_at, snapshot }, index) => {
      const next = index === 0 ? memory : saved[index - 1].snapshot;
      const changes = changedFields(snapshot, next);
      return <li key={version}><details>
        <summary><span className="mono">v{version}</span> replaced <time dateTime={replaced_at} title={replaced_at}>{day(replaced_at)}</time></summary>
        <div className="version-body">
          {!summaryIsDerived(snapshot.summary, snapshot.text, snapshot.rendered_text) && <p><strong>{snapshot.summary}</strong></p>}
          {snapshot.type && snapshot.fields && Object.keys(snapshot.fields).length > 0 && <dl className="fields typed-fields" aria-label={`Fields in v${version}`}>
            {Object.entries(snapshot.fields).map(([name, value]) => <div key={name}><dt className="mono">{name}</dt><dd>{typeof value === 'string' ? value : JSON.stringify(value)}</dd></div>)}
          </dl>}
          <p className="memory-text">{snapshot.text || 'No text'}</p>
          {changes.length > 0 && <Fields rows={changes.map(([label, before, after]): [string, string] =>
            [`${label} in v${next.version}`, after ? `${before} \u2192 ${after}` : before])} />}
        </div>
      </details></li>;
    })}
  </ul>;
}

function Body({ data, history, href }: { data: MemoryDetails; history: ReturnType<typeof useRead<History>>; href: MemoryHref }) {
  const versions = history?.data ? history.data.versions.length + 1 : undefined;
  return <>
    <p className="detail-essentials">
      <span className="mono">{data.scope}</span>
      <span>{data.kind}</span>
      {data.type && <span className="mono">type {data.type}</span>}
      <Status tone={healthTone(data.state)}>{data.state}</Status>
      {data.pinned && <span>Pinned</span>}
      <span>importance <span className="mono" title={String(data.importance)}>{data.importance.toFixed(2)}</span></span>
    </p>
    <p className="detail-dates">
      <span className="mono" title={`version ${data.version}`}>v{data.version}</span>
      <span>created <time dateTime={data.created_at} title={data.created_at}>{day(data.created_at)}</time></span>
      <span>updated <time dateTime={data.updated_at} title={data.updated_at}>{day(data.updated_at)}</time></span>
    </p>
    <p className="detail-id mono">{data.id}</p>
    {!summaryIsDerived(data.summary, data.text, data.rendered_text) && <h3 className="detail-summary">{data.summary}</h3>}
    <p className="memory-text">{data.text || 'No text'}</p>
    <Typed data={data} />
    <Context memory={data} />
    <Evidence memory={data} />
    <SourceAndMetadata memory={data} />
    <Things data={data} />
    <Lineage data={data} href={href} />
    <details className="disclosure">
      <summary>History{versions !== undefined && ` (${versions} ${versions === 1 ? 'version' : 'versions'})`}</summary>
      <div><Versions memory={data} history={history} /></div>
    </details>
    <details className="disclosure">
      <summary>Usage</summary>
      <div><Fields rows={[
        ['Accesses', data.usage.access_count], ['Last accessed', data.usage.last_accessed_at],
        ['Uses', data.usage.use_count], ['Last used', data.usage.last_used_at],
        ['Recalls', data.usage.recall_count], ['Last recalled', data.usage.last_recalled_at],
      ]} /></div>
    </details>
    <details className="disclosure">
      <summary>Embedding</summary>
      <div><Fields rows={[
        ['State', <Status tone={healthTone(data.embedding.state)}>{data.embedding.state}</Status>],
        ['Chunks', data.embedding.chunks], ['Truncated', data.embedding.truncated == null ? null : yesNo(data.embedding.truncated)],
        ['Attempts', data.embedding.attempts],
        ['Error', data.embedding.error && `${data.embedding.error.code}: ${data.embedding.error.message}`],
      ]} /></div>
    </details>
  </>;
}

/**
 * The shared detail view (D4.5) for every page: a side column from 1200px, an overlay drawer below.
 * Close, Escape and Back close it; the views return focus to the opener.
 */
export function MemoryDetail({ id, href, closeHref }: { id: string; href: MemoryHref; closeHref: string }) {
  const record = useRead<MemoryGet>('get', { ids: [id], include_forgotten: true });
  const history = useRead<History>('history', { id });
  const heading = useRef<HTMLHeadingElement>(null);
  const panel = useRef<HTMLElement>(null);
  useEffect(() => {
    heading.current?.focus({ preventScroll: true });
    panel.current?.scrollTo({ top: 0 });
  }, [id]);
  useEffect(() => {
    const close = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return;
      if ((event.target as Element | null)?.closest?.('select')) return;
      window.location.hash = closeHref;
    };
    window.addEventListener('keydown', close);
    return () => window.removeEventListener('keydown', close);
  }, [closeHref]);
  const data = record?.data?.memories[0];
  // Below 1200px the detail is a drawer over the content: Tab cycles inside it, so focus never lands on
  // controls hidden under it. Escape or Close leaves it.
  const keepTabInside = (event: ReactKeyboardEvent<HTMLElement>) => {
    if (event.key !== 'Tab' || !window.matchMedia('(max-width: 1199px)').matches) return;
    const stops = [...event.currentTarget.querySelectorAll<HTMLElement>('a[href], button:not(:disabled), summary, input, select, textarea, [tabindex]:not([tabindex="-1"])')]
      .filter((element) => element.getClientRects().length > 0);
    if (!stops.length) return;
    const first = stops[0], last = stops[stops.length - 1];
    const active = document.activeElement;
    if (event.shiftKey && (active === first || active === heading.current)) { event.preventDefault(); last.focus(); }
    else if (!event.shiftKey && active === last) { event.preventDefault(); first.focus(); }
  };
  return <aside className="detail" aria-labelledby="detail-heading" ref={panel} onKeyDown={keepTabInside}>
    <header className="detail-header">
      <h2 id="detail-heading" tabIndex={-1} ref={heading}>Memory detail</h2>
      <span className="detail-actions">
        <a href={`#graph/${encodeURIComponent(id)}/${encodeURIComponent(id)}`}>Show graph</a>
        <a href={closeHref}>Close</a>
      </span>
    </header>
    {data ? <Body data={data} history={history} href={href} />
      : <LoadState subject="memory" error={record?.error ?? (record?.data ? 'memory not found' : undefined)} />}
  </aside>;
}
