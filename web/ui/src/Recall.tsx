import { useEffect, useRef } from 'react';
import { read, useRead, type ScopeList } from './api';
import { shareInputs } from './context';
import { MemoryDetail } from './MemoryDetail';
import {
  contributions, editForm, filterSummary, fixed, includeStates, kinds, modes, rankCell, scoreShare, submitRecall, useRecall,
  type Degraded, type Form, type RecallMatch, type RecallResponse,
} from './recall';
import { ScopePicker } from './ScopePicker';
import type { ScopeRow } from './scopes';
import { focusView, LoadState, Toolbar } from './ui';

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

function Bar({ value }: { value: number }) {
  return <span className="bar" aria-hidden="true"><span style={{ width: `${Math.round(value * 100)}%` }} /></span>;
}

function Row({ match, index, mode, degraded, selected, open }: {
  match: RecallMatch; index: number; mode: Form['mode']; degraded: Degraded[]; selected?: string; open: (link: HTMLAnchorElement) => void;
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
      <span className="result-meta"><span className="mono">{match.scope}</span> {match.kind}</span></th>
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
            <Row key={match.id} match={match} index={index} mode={mode} degraded={degraded} selected={selected} open={open} />)}</tbody>
        </table>
      </div>
      <p className="legend">Keyword and Semantic are ranks. Fused is normalized RRF, 0 to 1. Importance, Activation and Pinned are weighted contributions to the score. Hover a cell for detail.</p>
    </> : <p className="notice" role="status">No matching memories</p>}
  </>;
}

export function Recall({ id }: { id?: string }) {
  const state = useRecall();
  const scopes = useRead<ScopeList>('scopes', { all: true });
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
