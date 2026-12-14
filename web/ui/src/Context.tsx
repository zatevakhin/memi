import { useEffect, useRef } from 'react';
import { read, useRead, type ScopeList } from './api';
import {
  citedIds, contextState, DEFAULT_BUDGET, editContextForm, effectiveBudget, outcome, submitContextRequest, useBriefing,
  type ContextForm, type ContextResponse,
} from './context';
import { MemoryDetail } from './MemoryDetail';
import { editForm, recallState } from './recall';
import { ScopePicker } from './ScopePicker';
import type { ScopeRow } from './scopes';
import { focusView, formatCount, LoadState, Toolbar } from './ui';

const viewHref = '#context';
const memoryHref = (id: string) => `${viewHref}/${encodeURIComponent(id)}`;

function Controls({ form, rows, invalid }: { form: ContextForm; rows: ScopeRow[]; invalid?: string }) {
  const change = <K extends keyof ContextForm>(key: K, value: ContextForm[K]) => editContextForm({ ...form, [key]: value });
  return <form className="recall-form context-form" aria-label="Context preview" noValidate
    onKeyDown={(event) => {
      if (event.key === 'Enter' && (event.target as Element).matches('.picker-popover input')) event.preventDefault();
    }}
    onSubmit={(event) => {
      event.preventDefault();
      void submitContextRequest((params, signal) => read<ContextResponse>('context', params, signal));
    }}>
    <div className="recall-main">
      <input className="recall-query" aria-label="Query" placeholder="Task or question" value={form.query}
        onChange={(e) => change('query', e.target.value)} />
      <ScopePicker mode="multi" label="Scopes" rows={rows} selection={form.scopes} onChange={(selection) => change('scopes', selection)} />
      <label className="inline-field"><span>Budget</span>
        <input className="context-budget" type="number" min={0} step={1} placeholder={String(DEFAULT_BUDGET)} value={form.budget}
          aria-invalid={invalid ? true : undefined} aria-describedby={invalid ? 'context-budget-error' : undefined}
          onChange={(e) => change('budget', e.target.value)} /></label>
      <button type="submit">Preview</button>
    </div>
    {invalid && <p id="context-budget-error" className="notice" role="alert">{invalid}</p>}
  </form>;
}

function Diagnostics({ response, budget }: { response: ContextResponse; budget: number }) {
  const degraded = response.degraded ?? [];
  return <section className="context-diagnostics" aria-label="Diagnostics">
    <h3 className="section-label">Diagnostics</h3>
    <dl className="plain-rows">
      <div><dt>Budget</dt><dd><span className="mono">{formatCount(response.used_chars)}</span> of <span className="mono">{formatCount(budget)}</span> characters used</dd></div>
      <div><dt>Searched</dt><dd>{response.searched_scopes.length
        ? response.searched_scopes.map((scope) => <span className="mono scope-chip" key={scope}>{scope}</span>) : <span className="muted">No scopes</span>}</dd></div>
    </dl>
    {response.truncated && <p className="notice diagnostic" data-kind="truncated" role="status">
      <strong>Truncated</strong> At least one matching item did not fit the remaining budget and was skipped.
    </p>}
    {degraded.map((item) => <p className="notice diagnostic" data-kind="degraded" role="status" key={`${item.signal}:${item.reason}`}>
      <strong>Degraded</strong> <span className="mono">{item.signal}</span>: <span className="mono">{item.reason}</span>
      {item.signal === 'semantic' && ' The briefing uses the remaining signals.'}
    </p>)}
    {response.warnings.map((warning, index) => <p className="notice diagnostic" data-kind="warning" role="status" key={`${warning.code}:${index}`}>
      <strong>Warning</strong> <span className="mono">{warning.code}</span> {warning.message}
      {citedIds(warning).map((id) => <a key={id} className="mono cited" href={memoryHref(id)} title={`Inspect ${id}`}>{id.slice(0, 8)}</a>)}
    </p>)}
    {!response.truncated && !degraded.length && !response.warnings.length && <p className="muted">No warnings</p>}
  </section>;
}

function Briefing({ response, budget, selected, open }: {
  response: ContextResponse; budget: number; selected?: string; open: (link: HTMLAnchorElement) => void;
}) {
  const kind = outcome(response);
  return <>
    {kind === 'no_match' && <p className="notice" role="status" data-state="no-match">No memories match this request in the searched scopes, so the briefing is empty.</p>}
    {kind === 'no_fit' && <p className="notice" role="status" data-state="no-fit">
      Matching memories were found, but none fits within {formatCount(budget)} characters, so the briefing is empty. Raise the budget to include them.
    </p>}
    <div className="context-body">
      <section aria-label="Briefing text">
        <h3 className="section-label">Briefing</h3>
        <pre className="context-text" tabIndex={0} aria-label="Briefing Markdown">{response.text}</pre>
      </section>
      <section aria-label="Briefing items">
        <h3 className="section-label">Items <span className="muted">({response.items.length})</span></h3>
        {response.items.length ? <ol className="context-items">{response.items.map((item) => <li key={item.id} data-selected={item.id === selected || undefined}>
          <a href={memoryHref(item.id)} aria-current={item.id === selected ? 'true' : undefined} title={item.id}
            onClick={(event) => { if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) open(event.currentTarget); }}>
            <span className="clamp">{item.summary || item.id}</span></a>
          <span className="result-meta"><span className="mono">{item.scope}</span> {item.kind} <span className="muted">{item.section}</span></span>
        </li>)}</ol> : <p className="muted">No items</p>}
      </section>
    </div>
    <Diagnostics response={response} budget={budget} />
  </>;
}

export function ContextView({ id }: { id?: string }) {
  const state = useBriefing();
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
  const done = state.status === 'done' && state.response && state.submitted;
  return <>
    <Toolbar summary={done && <span><span className="mono">{formatCount(state.response!.used_chars)}</span> of <span className="mono">{formatCount(effectiveBudget(state.submitted!))}</span> characters</span>}>
      {scopes?.data ? <Controls form={state.form} rows={scopes.data.scopes} invalid={state.invalid} />
        : <LoadState subject="memory scopes" error={scopes?.error} />}
    </Toolbar>
    <div className={`memory-layout${id ? ' with-detail' : ''}`}>
      <section aria-label="Context preview" aria-busy={busy}>
        <p className="legend">A passive preview of the briefing an agent request would receive. It changes no usage. Not a replay of any past session.
          {' '}<a href="#recall" onClick={() => {
            const { query, scopes: selection } = contextState().form;
            editForm({ ...recallState().form, query, scopes: selection });
          }}>Compare signals in Recall</a></p>
        {state.status === 'idle' && <p className="notice">No preview yet. Enter a task, or leave the query empty for standing memories.</p>}
        {busy && <p className="notice" role="status">Building the briefing</p>}
        {state.status === 'error' && <p className="notice" role="alert" data-state="error">
          Context preview failed: {state.error?.code && <span className="mono">{state.error.code}</span>} {state.error?.message}
        </p>}
        {done && <Briefing response={state.response!} budget={effectiveBudget(state.submitted!)} selected={id} open={(link) => { opened.current = link; }} />}
      </section>
      {id && <MemoryDetail id={id} href={memoryHref} closeHref={viewHref} />}
    </div>
  </>;
}
