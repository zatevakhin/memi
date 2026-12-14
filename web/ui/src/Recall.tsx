import { useEffect, useRef } from 'react';
import { read, useRead, type ScopeList } from './api';
import { citedIds, shareInputs } from './context';
import { thingHref } from './graph';
import { MemoryDetail } from './MemoryDetail';
import {
  contributions, editForm, filterSummary, fixed, includeStates, kinds, modes, rankCell, scoreShare, submitRecall, useRecall,
  type Degraded, type Form, type RecallMatch, type RecallResponse, type Warning,
} from './recall';
import { ScopePicker } from './ScopePicker';
import type { MemoryGet } from './memories';
import type { ScopeRow } from './scopes';
import { supportText, supportTone } from './detail';
import { focusView, LoadState, Status, Toolbar } from './ui';

const viewHref = '#recall';
const memoryHref = (id: string) => `${viewHref}/${encodeURIComponent(id)}`;

/**
 * D4.6: query, the scope picker (multi mode), mode and Run on one row; Enter in the query runs recall. The limit
 * and the other filters are in a closed `Filters` section below the row whose summary names the active ones.
 */
function Controls({ form, rows, busy }: { form: Form; rows: ScopeRow[]; busy: boolean }) {
  const change = <K extends keyof Form>(key: K, value: Form[K]) => editForm({ ...form, [key]: value });
  const toggle = (state: string, on: boolean) =>
    change('include', on ? [...form.include, state] : form.include.filter((item) => item !== state));
  const summary = filterSummary(form);
  return <form className="recall-form" aria-label="Recall playground"
    onKeyDown={(event) => {
      // Enter in the picker's search box or on its checkboxes does not run recall. Its buttons (expand a group,
      // the folded row) keep Enter, so only inputs are stopped.
      if (event.key === 'Enter' && (event.target as Element).matches('.picker-popover input')) event.preventDefault();
    }}
    onSubmit={(event) => {
      event.preventDefault();
      void submitRecall((params, signal) => read<RecallResponse>('recall', params, signal));
    }}>
    <div className="recall-main">
      <input className="recall-query" aria-label="Query" placeholder="Query" value={form.query}
        onChange={(e) => change('query', e.target.value)} />
      <ScopePicker mode="multi" label="Scopes" rows={rows} selection={form.scopes} onChange={(selection) => change('scopes', selection)} />
      <select aria-label="Mode" value={form.mode} onChange={(e) => change('mode', e.target.value as Form['mode'])}>
        {modes.map((mode) => <option key={mode}>{mode}</option>)}
      </select>
      <button type="submit" disabled={busy}>Run</button>
    </div>
    <details className="recall-filters">
      <summary title={summary}><span aria-hidden="true" className="marker" /><span className="label">{summary}</span></summary>
      <div className="recall-filter-grid">
        <label><span>Limit</span><input type="number" min={1} max={100} step={1} value={form.limit} onChange={(e) => change('limit', e.target.value)} /></label>
        <label><span>Kind</span><select value={form.kind} onChange={(e) => change('kind', e.target.value as Form['kind'])}>
          <option value="">Any</option>{kinds.map((kind) => <option key={kind}>{kind}</option>)}
        </select></label>
        <label><span>Pinned</span><select value={form.pinned} onChange={(e) => change('pinned', e.target.value as Form['pinned'])}>
          <option value="">Any</option><option value="yes">Yes</option><option value="no">No</option>
        </select></label>
        <label><span>Minimum importance</span><input type="number" min={0} max={1} step={0.05} value={form.minImportance}
          onChange={(e) => change('minImportance', e.target.value)} placeholder="0 to 1" /></label>
        <label><span>Created since</span><input value={form.since} onChange={(e) => change('since', e.target.value)} placeholder="RFC 3339" /></label>
        <label><span>Created until</span><input value={form.until} onChange={(e) => change('until', e.target.value)} placeholder="RFC 3339" /></label>
        <label><span>Topics</span><input value={form.topics} onChange={(e) => change('topics', e.target.value)} placeholder="comma separated" /></label>
        <label><span>Entities</span><input value={form.entities} onChange={(e) => change('entities', e.target.value)} placeholder="comma separated" /></label>
        <fieldset className="recall-states"><legend>Also search states</legend>
          {includeStates.map((state) => <label className="check" key={state}>
            <input type="checkbox" checked={form.include.includes(state)} onChange={(e) => toggle(state, e.target.checked)} /> {state}
          </label>)}
        </fieldset>
        <fieldset><legend>Leads</legend>
          <label className="check"><input type="checkbox" checked={form.related} onChange={(e) => change('related', e.target.checked)} /> Preview related leads</label>
        </fieldset>
        <fieldset><legend>Insights</legend>
          <label className="check"><input type="checkbox" checked={form.excludeInsights} onChange={(e) => change('excludeInsights', e.target.checked)} /> Exclude insights</label>
        </fieldset>
      </div>
    </details>
  </form>;
}

function Degradation({ degraded }: { degraded: Degraded[] }) {
  if (!degraded.length) return null;
  return <div className="notice degraded" role="status" aria-label="Degraded signals">
    {degraded.map((item) => <p key={`${item.signal}:${item.reason}`}>
      <strong>Degraded</strong> <span className="mono">{item.signal}</span>: <span className="mono">{item.reason}</span>
    </p>)}
    {degraded.some((item) => item.signal === 'semantic') && <p>Results use the remaining signals.</p>}
  </div>;
}

function Warnings({ warnings }: { warnings: Warning[] }) {
  if (!warnings.length) return null;
  return <div className="notice degraded" role="status" aria-label="Warnings">
    {warnings.map((warning, index) => <p key={`${warning.code}:${index}`}>
      <strong>Warning</strong> <span className="mono">{warning.code}</span> {warning.message}
      {citedIds(warning).map((id) => <a key={id} className="mono cited" href={memoryHref(id)} title={`Inspect ${id}`}>{id.slice(0, 8)}</a>)}
    </p>)}
  </div>;
}

/** Supporting leads of one result: other records it connects to. They are not ranked and have no score. */
function Leads({ match, names, open }: { match: RecallMatch; names: Map<string, string>; open: (link: HTMLAnchorElement) => void }) {
  if (!match.leads) return null;
  const pick = (event: { metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; currentTarget: HTMLAnchorElement }) => {
    if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) open(event.currentTarget);
  };
  return <div className="leads" role="group" aria-label={`Related leads for ${match.summary || match.id}`}>
    <span className="leads-label">Related leads (not ranked results)</span>
    {match.leads.length ? <ul className="link-list">{match.leads.map((lead) => <li key={lead.id}>
      <a href={memoryHref(lead.id)} title={lead.id} onClick={pick}>{names.get(lead.id) ?? lead.id}</a>
      <span className="item-meta"><span className="mono">{lead.scope}</span>{' '}
        {lead.via === 'entity' && lead.entity
          ? <>shares <a className="mono" href={thingHref(lead.entity)}>{lead.entity}</a></>
          : `${lead.relation} (${lead.direction})`}</span>
    </li>)}</ul> : <span className="muted"> No related leads</span>}
    {match.leads_truncated && <span className="muted"> More leads exist</span>}
  </div>;
}

function Bar({ value }: { value: number }) {
  return <span className="bar" aria-hidden="true"><span style={{ width: `${Math.round(value * 100)}%` }} /></span>;
}

function Row({ match, index, mode, degraded, selected, open, names }: {
  match: RecallMatch; index: number; mode: Form['mode']; degraded: Degraded[]; selected?: string; open: (link: HTMLAnchorElement) => void;
  names: Map<string, string>;
}) {
  const explain = match.explain;
  const cell = (signal: 'keyword' | 'semantic') => {
    const rank = rankCell(signal, explain, mode, degraded);
    return <td className={rank.kind === 'rank' ? 'rank' : `rank ${rank.kind}`} title={rank.title}>{rank.text}</td>;
  };
  return <tr data-selected={match.id === selected || undefined}
    onClick={(event) => {
      const link = event.currentTarget.querySelector('a');
      if (!link || (event.target as Element).closest('a') || window.getSelection()?.toString()) return;
      open(link);
      window.location.hash = link.hash;
    }}>
    <td className="number">{index + 1}</td>
    <th scope="row"><a href={memoryHref(match.id)} aria-current={match.id === selected ? 'true' : undefined}
      onClick={(event) => { if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) open(event.currentTarget); }}>
      <span className="clamp">{match.summary || match.id}</span></a>
      <span className="meta-line"><span className="result-meta"><span className="mono">{match.scope}</span> {match.kind}</span>
      {match.support && match.support !== 'supported' && <span className="support"><Status tone={supportTone(match.support)}>{supportText(match.support)}</Status></span>}</span>
      <Leads match={match} names={names} open={open} /></th>
    <td className="number score">{fixed(match.score)}<Bar value={scoreShare(match.score, explain)} /></td>
    {cell('keyword')}{cell('semantic')}
    {explain ? contributions(explain).map((item) => <td className="number contribution" key={item.label} title={item.title}>
      <span className={item.value === 0 ? 'muted' : undefined}>{fixed(item.value)}</span>
    </td>) : <td colSpan={4}>No explanation returned</td>}
  </tr>;
}

function Results({ response, mode, selected, open }: {
  response: RecallResponse; mode: Form['mode']; selected?: string; open: (link: HTMLAnchorElement) => void;
}) {
  const degraded = response.degraded ?? [];
  const leadIds = [...new Set(response.results.flatMap((match) => (match.leads ?? []).map((lead) => lead.id)))].sort();
  const named = useRead<MemoryGet>('get', leadIds.length ? { ids: leadIds, include_forgotten: true } : null);
  const names = new Map(named?.data?.memories.map((memory) => [memory.id, memory.summary || memory.id]));
  return <>
    <Degradation degraded={degraded} />
    {response.results.length ? <>
      <div className="table-scroll" tabIndex={0} role="region" aria-label="Recall result list">
        <table className="recall-table" aria-label="Recall results">
          <thead><tr>
            <th scope="col" className="number">#</th><th scope="col">Summary</th><th scope="col" className="number">Score</th>
            <th scope="col">Keyword</th><th scope="col">Semantic</th><th scope="col">Fused</th>
            <th scope="col">Importance</th><th scope="col">Activation</th><th scope="col">Pinned</th>
          </tr></thead>
          <tbody>{response.results.map((match, index) =>
            <Row key={match.id} match={match} index={index} mode={mode} degraded={degraded} selected={selected} open={open} names={names} />)}</tbody>
        </table>
      </div>
      <p className="legend">Keyword and Semantic are ranks. Fused is normalized RRF, 0 to 1. Importance, Activation and Pinned are weighted contributions to the score. Hover a cell for detail.</p>
    </> : <p className="notice" role="status">No matching memories</p>}
    <Warnings warnings={response.warnings ?? []} />
  </>;
}

export function Recall({ id }: { id?: string }) {
  const state = useRecall();
  const scopes = useRead<ScopeList>('catalog', { section: 'scopes', all: true });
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
  const busy = state.status === 'loading';
  const mode = state.submitted?.mode ?? state.form.mode;
  const count = state.status === 'done' ? state.response?.results.length : undefined;
  return <>
    <Toolbar summary={count !== undefined && <span>
      <span className="mono">{count}</span> {count === 1 ? 'result' : 'results'}, <span className="mono">{mode}</span>
    </span>}>
      {scopes?.data ? <Controls form={state.form} rows={scopes.data.scopes} busy={busy} />
        : <LoadState subject="memory scopes" error={scopes?.error} />}
    </Toolbar>
    <div className={`memory-layout${id ? ' with-detail' : ''}`}>
      <section aria-label="Recall results" aria-busy={busy}>
        {state.status === 'idle' && <p className="notice">No recall run yet. An empty query lists recent memories.</p>}
        {busy && <p className="notice" role="status">Running recall</p>}
        {state.status === 'error' && <p className="notice" role="alert">
          Recall failed: {state.error?.code && <span className="mono">{state.error.code}</span>} {state.error?.message}
        </p>}
        {state.status === 'done' && state.response && <Results response={state.response} mode={mode} selected={id} open={(link) => { opened.current = link; }} />}
        <p className="legend"><a href="#context" onClick={() => shareInputs({ query: state.form.query, scopes: state.form.scopes })}>
          Preview this query as a briefing</a> in Context.</p>
      </section>
      {id && <MemoryDetail id={id} href={memoryHref} closeHref={viewHref} />}
    </div>
  </>;
}
