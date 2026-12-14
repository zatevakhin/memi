import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { read, useRead, type ScopeList, type ServerStatus } from './api';
import type { ListedMemory, MemoryList } from './memories';
import { typeHref } from './memories';
import { MemoryDetail } from './MemoryDetail';
import { ScopePicker } from './ScopePicker';
import { isPattern } from './scopes';
import { focusView, LoadState, Status, Toolbar } from './ui';
import {
  acceptsText, catalogOf, cellOf, checkParameters, classify, discoveryRequest, displayColumns, issueSummary, queryRequest, requestJson,
  pageType, recordTitle, runScope, searchCatalog,
  type Catalog, type FieldDef, type Failure, type TypeEntry, type ViewEntry,
} from './views';

const viewHref = '#views';
const memoryHref = (id: string) => `${viewHref}/${encodeURIComponent(id)}`;

type Page = MemoryList & {
  searched_scopes: string[]; warnings: { code: string; message: string }[];
  view?: { name: string; revision: number; columns?: string[] };
};
type Run = { view: ViewEntry; scope: string; values: Record<string, unknown>; sequence: number };
type Outcome = { key: string; page?: Page; failure?: Failure };

/** The passive catalog, re-read on demand. */
function useCatalog() {
  const [state, setState] = useState<{ catalog?: Catalog; error?: string }>({});
  const [generation, setGeneration] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    read<Partial<Catalog>>('catalog', discoveryRequest, controller.signal).then(
      (raw) => { if (!controller.signal.aborted) setState({ catalog: catalogOf(raw) }); },
      (error: Error) => { if (!controller.signal.aborted) setState({ error: error.message }); },
    );
    return () => controller.abort();
  }, [generation]);
  return { ...state, reload: useCallback(() => setGeneration((value) => value + 1), []) };
}

const ownerLabel = (view: ViewEntry) => view.package ? `package ${view.package}` : `local to ${view.scope}`;

function FieldTable({ fields, label }: { fields: Record<string, FieldDef>; label: string }) {
  const entries = Object.entries(fields);
  if (!entries.length) return <p className="muted">No fields</p>;
  return <div className="table-scroll" role="region" aria-label={`${label} fields`} tabIndex={0}>
    <table className="definition-table" aria-label={`${label} fields`}>
      <thead><tr><th scope="col">Field</th><th scope="col">Accepts</th><th scope="col">Required</th><th scope="col">Default</th><th scope="col">About</th></tr></thead>
      <tbody>{entries.map(([name, field]) => <tr key={name}>
        <th scope="row" className="mono">{name}</th><td>{acceptsText(field)}</td>
        <td>{field.required ? 'Yes' : 'No'}</td>
        <td>{field.default === undefined ? <span className="muted">None</span> : String(field.default)}</td>
        <td>{field.description ?? <span className="muted">None</span>}</td>
      </tr>)}</tbody>
    </table>
  </div>;
}

function TypeCard({ type }: { type: TypeEntry }) {
  return <li className="definition" data-type={type.name}>
    <h4><span className="mono">{type.name}</span> <span className="muted">kind {type.kind}, {type.behavior}</span></h4>
    <p>{type.description}</p>
    <p className="definition-links"><a href={typeHref(type.name)}>Show {type.name} records in Memories</a></p>
    <details className="disclosure">
      <summary>Fields and behavior</summary>
      <div>
        <p className="muted">Behavior {type.behavior}{type.identity?.length ? `, one live record per ${type.identity.join(' and ')}` : ''}{type.on_match ? `, on match ${type.on_match}` : ''}.</p>
        <FieldTable fields={type.fields} label={type.name} />
      </div>
    </details>
  </li>;
}

function ViewCard({ view, selected, choose }: { view: ViewEntry; selected: boolean; choose: (view: ViewEntry) => void }) {
  const names = Object.keys(view.parameters);
  return <li className="definition" data-view={view.name} data-selected={selected || undefined}>
    <h4><span className="mono">{view.name}</span> <span className="muted">{ownerLabel(view)}, revision {view.revision}</span></h4>
    <p>{view.description}</p>
    <p className="muted">{names.length ? `Asks for ${names.join(', ')}` : 'No parameters'}</p>
    <button type="button" aria-pressed={selected} aria-label={`Open ${view.name}`} onClick={() => choose(view)}>Open view</button>
    {names.length > 0 && <details className="disclosure">
      <summary>Parameters</summary>
      <div><FieldTable fields={view.parameters} label={`${view.name} parameter`} /></div>
    </details>}
  </li>;
}

function Discovery({ catalog, active, selected, choose }: {
  catalog: Catalog; active: Set<string> | undefined; selected?: ViewEntry; choose: (view: ViewEntry) => void;
}) {
  const local = catalog.views.filter((view) => !view.package);
  const sameView = (view: ViewEntry) => selected?.name === view.name && selected.scope === view.scope;
  return <section aria-label="Packages and views" className="discovery">
    <h2 className="section-label">Packages</h2>
    <ul className="definition-list">{catalog.packages.map((pkg) => {
      const types = catalog.types.filter((type) => type.package === pkg.name);
      const kinds = catalog.kinds.filter((kind) => kind.package === pkg.name);
      const views = catalog.views.filter((view) => view.package === pkg.name);
      return <li key={pkg.name} className="package" data-package={pkg.name}>
        <h3><span className="mono">{pkg.name}</span> <span className="muted">version {pkg.version}</span>
          {active?.has(pkg.name) && <> <Status tone="ok">Active in this scope</Status></>}</h3>
        <p>{pkg.description}</p>
        <p className="muted">{pkg.name === 'core' ? 'Built in, applies to every scope' : pkg.bindings.length ? `Bound to ${pkg.bindings.join(', ')}` : 'Not bound to any scope'}</p>
        {kinds.length > 0 && <ul className="kind-list" aria-label={`Kinds of ${pkg.name}`}>{kinds.map((kind) => <li key={kind.name}><span className="mono">{kind.name}</span> <span className="muted">{kind.description}</span></li>)}</ul>}
        {types.length > 0 && <ul className="definition-list">{types.map((type) => <TypeCard key={type.name} type={type} />)}</ul>}
        {views.length > 0 && <ul className="definition-list">{views.map((view) => <ViewCard key={view.name} view={view} selected={sameView(view)} choose={choose} />)}</ul>}
      </li>;
    })}</ul>
    {local.length > 0 && <>
      <h2 className="section-label">Local views</h2>
      <ul className="definition-list">{local.map((view) => <ViewCard key={`${view.scope}-${view.name}`} view={view} selected={sameView(view)} choose={choose} />)}</ul>
    </>}
  </section>;
}

function Parameters({ view, inputs, errors, change, submitted }: {
  view: ViewEntry; inputs: Record<string, string>; errors: Record<string, string>; change: (name: string, value: string) => void; submitted: boolean;
}) {
  const prefix = useId();
  return <>{Object.entries(view.parameters).map(([name, field]) => {
    const id = `${prefix}-${name}`;
    const hint = `${id}-hint`;
    const error = submitted ? errors[name] : undefined;
    const common = { id, value: inputs[name] ?? '', 'aria-describedby': hint, 'aria-invalid': error ? true : undefined, autoComplete: 'off' };
    const choices = field.type === 'enum' ? field.values ?? [] : field.type === 'boolean' ? ['true', 'false'] : undefined;
    return <div className="parameter" key={name} data-parameter={name}>
      <label htmlFor={id}>{name}{' '}<span className="muted">(required)</span></label>
      {choices
        ? <select {...common} onChange={(event) => change(name, event.target.value)}><option value="">Choose</option>{choices.map((value) => <option key={value}>{value}</option>)}</select>
        : <input {...common} type="text" onChange={(event) => change(name, event.target.value)} placeholder={field.type === 'entity' ? 'e.g. person:alex' : undefined} />}
      <span id={hint} className="hint">{field.description ? `${field.description}. ` : ''}Accepts {acceptsText(field)}.{field.type === 'entity' ? ' A key or an alias.' : ''}</span>
      {error && <span className="field-error" role="alert">{error}</span>}
    </div>;
  })}</>;
}

function Cells({ memory, columns }: { memory: ListedMemory; columns: string[] }) {
  return <>{columns.map((column) => {
    const cell = cellOf(memory, column);
    return <td key={column} data-column={column} data-tone={cell.tone} title={cell.title} className={cell.tone === 'value' ? undefined : cell.tone === 'missing' ? 'muted' : 'rejected-cell'}>{cell.text}</td>;
  })}</>;
}

function Results({ page, run, types, selected, pick }: {
  page: Page; run: Run; types: TypeEntry[]; selected?: string; pick: (link: HTMLAnchorElement) => void;
}) {
  // A view without display columns shows the declared fields of the type its rows share.
  const columns = displayColumns(page.view?.columns, run.view, pageType(page.items, types));
  return <div className="table-scroll" tabIndex={0} role="region" aria-label="View results">
    <table className="memory-table view-table" aria-label="View rows">
      <thead><tr>
        <th scope="col">Summary</th>{columns.map((column) => <th scope="col" key={column} className="mono">{column}</th>)}
        <th scope="col">Validation</th><th scope="col">Version</th><th scope="col">ID</th>
      </tr></thead>
      <tbody>{page.items.map((memory) => <tr key={memory.id} data-selected={memory.id === selected || undefined}
        onClick={(event) => {
          const link = event.currentTarget.querySelector('a');
          if (!link || (event.target as Element).closest('a') || window.getSelection()?.toString()) return;
          pick(link);
          window.location.hash = link.hash;
        }}>
        <th scope="row"><a href={memoryHref(memory.id)} aria-current={memory.id === selected ? 'true' : undefined}
          onClick={(event) => { if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) pick(event.currentTarget); }}>
          <span className="clamp">{recordTitle(memory)}</span></a></th>
        <Cells memory={memory} columns={columns} />
        <td>{memory.validation?.status === 'incomplete' ? <Status tone="warn">Incomplete: {issueSummary(memory)}</Status> : memory.validation?.status ?? ''}</td>
        <td className="mono">v{memory.version}</td>
        <td className="mono" title={memory.id}>{memory.id}</td>
      </tr>)}</tbody>
    </table>
  </div>;
}

function FailureNotice({ failure, again, reload }: { failure: Failure; again: () => void; reload: () => void }) {
  const text = {
    unavailable: ['This view is unavailable', 'Its definition may have been removed or unbound since the list was loaded.'],
    cursor: ['This page has expired', 'The question or its definition changed after the page was loaded. Rows from before are not shown.'],
    rejected: ['The server rejected the question', 'Fix the parameter it names and run again.'],
    denied: ['You may not read this scope', 'The server policy does not allow it.'],
    other: ['The view could not be run', ''],
  }[failure.kind];
  return <div className="notice" role="alert" data-failure={failure.kind}>
    <strong>{text[0]}.</strong> {text[1]} <span className="server-message">{failure.message}</span>{' '}
    {failure.kind === 'cursor' && <button type="button" onClick={again}>Run a fresh query</button>}
    {failure.kind === 'unavailable' && <button type="button" onClick={reload}>Reload the catalog</button>}
  </div>;
}

function Equivalent({ run }: { run: Run }) {
  const [copied, setCopied] = useState(false);
  const json = requestJson(queryRequest(run.view.name, run.scope, run.values));
  return <details className="disclosure" onToggle={() => setCopied(false)}>
    <summary>Equivalent memory_query request</summary>
    <div>
      <p className="muted">The same arguments an agent sends to <span className="mono">memory_query</span>. The page cursor is not part of the question.</p>
      <pre aria-label="memory_query request" className="request-json">{json}</pre>
      <button type="button" onClick={() => { void navigator.clipboard?.writeText(json).then(() => setCopied(true), () => undefined); }}>{copied ? 'Copied' : 'Copy request'}</button>
    </div>
  </details>;
}

/**
 * The selected question: typed parameters, a scope, and the server's own pages of rows. The parameters live in
 * this component's state only: never in the URL, storage or a request other than the query itself.
 */
function Question({ view, rows, types, defaultScope, selected, pick, reload }: {
  view: ViewEntry; rows: ScopeList['scopes']; types: TypeEntry[]; defaultScope: string; selected?: string; pick: (link: HTMLAnchorElement) => void; reload: () => void;
}) {
  const [scope, setScope] = useState(defaultScope);
  const [inputs, setInputs] = useState<Record<string, string>>({});
  const [submitted, setSubmitted] = useState(false);
  const [run, setRun] = useState<Run>();
  const [cursors, setCursors] = useState<{ key: string; list: (string | undefined)[] }>({ key: '', list: [undefined] });
  const [outcome, setOutcome] = useState<Outcome>();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus({ preventScroll: true }), []);
  const checked = checkParameters(view, inputs);
  const key = run ? JSON.stringify([queryRequest(run.view.name, run.scope, run.values), run.sequence]) : '';
  const list = cursors.key === key ? cursors.list : [undefined];
  const cursor = list.at(-1);
  const fetchKey = `${key}|${cursor ?? ''}`;
  useEffect(() => {
    if (!run) return undefined;
    const controller = new AbortController();
    // The cursor is the server's own; anything else about the question stays as the user ran it.
    read<Page>('query', { ...queryRequest(run.view.name, run.scope, run.values), cursor }, controller.signal).then(
      (page) => { if (!controller.signal.aborted) setOutcome({ key: fetchKey, page }); },
      (error: unknown) => { if (!controller.signal.aborted) setOutcome({ key: fetchKey, failure: classify(error) }); },
    );
    return () => controller.abort();
    // `fetchKey` already covers the run and the cursor.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fetchKey]);
  const submit = () => {
    setSubmitted(true);
    if (!checked.valid) return;
    setRun((last) => ({ view, scope: runScope(view, scope), values: checked.values, sequence: (last?.sequence ?? 0) + 1 }));
  };
  const current = outcome?.key === fetchKey ? outcome : undefined;
  const page = list.length;
  const next = current?.page?.next_cursor;
  return <section className="question" aria-labelledby="question-heading">
    <h2 id="question-heading" tabIndex={-1} ref={heading}>{view.name}</h2>
    <p>{view.description}</p>
    <p className="muted">{ownerLabel(view)}, revision {view.revision}</p>
    <form className="question-form" aria-label="View parameters" onSubmit={(event) => { event.preventDefault(); submit(); }}>
      {view.scope
        ? <div className="parameter"><span>Scope</span><span className="mono">{view.scope}</span></div>
        : <ScopePicker mode="single" label="Scope" showLabel rows={rows} value={scope} onChange={setScope} />}
      <Parameters view={view} inputs={inputs} errors={checked.errors} submitted={submitted}
        change={(name, value) => setInputs((last) => ({ ...last, [name]: value }))} />
      <button type="submit">Run</button>
    </form>
    {run && <>
      <Equivalent run={run} />
      <div className="results" aria-live="polite">
        {current?.page ? <>
          <p className="summary-line" role="status">
            <span className="mono">{current.page.items.length}</span> rows, page <span className="mono">{page}</span>
            {current.page.view && <>, revision <span className="mono">{current.page.view.revision}</span></>}
            , searched <span className="mono">{current.page.searched_scopes.join(', ') || 'no scopes'}</span>
          </p>
          {current.page.warnings.length > 0 && <ul className="warnings">{current.page.warnings.map((warning) =>
            <li key={warning.code} role="status"><Status tone="warn">{warning.code}</Status> {warning.message}</li>)}</ul>}
          {current.page.items.length
            ? <Results page={current.page} run={run} types={types} selected={selected} pick={pick} />
            : <p className="notice" role="status">No records match these parameters.</p>}
          {(page > 1 || next) && <nav className="paging" aria-label="Pages">
            <button type="button" disabled={page === 1} onClick={() => setCursors({ key, list: list.slice(0, -1) })}>Previous</button>
            <span role="status">Page <span className="mono">{page}</span></span>
            <button type="button" disabled={!next} onClick={() => { if (next) setCursors({ key, list: [...list, next] }); }}>Next</button>
          </nav>}
        </> : current?.failure
          ? <FailureNotice failure={current.failure} reload={reload} again={() => setRun((last) => last && { ...last, sequence: last.sequence + 1 })} />
          : <LoadState subject="rows" />}
      </div>
    </>}
  </section>;
}

export function Views({ id }: { id?: string }) {
  const scopes = useRead<ScopeList>('catalog', { section: 'scopes', all: true });
  const status = useRead<ServerStatus>('server.status');
  const { catalog, error, reload } = useCatalog();
  const [search, setSearch] = useState('');
  const [chosen, setChosen] = useState<ViewEntry>();
  const defaultScope = status?.data?.config.default_scope.value;
  // What is in effect where the user is looking: the scope's own catalog, for a literal scope only.
  const inEffect = useRead<Partial<Catalog>>('catalog', defaultScope && !isPattern(defaultScope) ? { scope: defaultScope } : null);
  const active = inEffect?.data ? new Set(catalogOf(inEffect.data).packages.map((pkg) => pkg.name)) : undefined;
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
  const shown = catalog && searchCatalog(catalog, search);
  // A definition that vanished from the catalog is no longer offered, but a run that already failed says why.
  const selected = chosen && catalog?.views.find((view) => view.name === chosen.name && view.scope === chosen.scope);
  const empty = catalog && catalog.views.length === 0 && catalog.types.length === 0 && catalog.packages.every((pkg) => pkg.name === 'core');
  return <div className={`memory-layout toolbar-grid views-layout${id ? ' with-detail' : ''}`}>
    <Toolbar summary={catalog && <span><span className="mono">{catalog.views.length}</span> views, <span className="mono">{catalog.types.length}</span> types</span>}>
      <form className="views-search" role="search" aria-label="Search definitions" onSubmit={(event) => event.preventDefault()}>
        <label className="inline"><span>Search</span><input type="search" value={search} onChange={(event) => setSearch(event.target.value)}
          placeholder="packages, kinds, types, views" /></label>
      </form>
    </Toolbar>
    <section className="views-page" aria-label="Views">
      {error && <LoadState subject="the catalog" error={error} />}
      {!catalog && !error && <LoadState subject="the catalog" />}
      {chosen && scopes?.data && defaultScope && <Question key={`${chosen.name}|${chosen.scope}`} view={selected ?? chosen} rows={scopes.data.scopes} types={catalog?.types ?? []}
        defaultScope={defaultScope} selected={id} pick={(link) => { opened.current = link; }} reload={reload} />}
      {empty && <p className="notice" role="status">No packages or saved views yet. Memories, Recall, Context, Graph, Map and Activity work on plain records; an administrator can add a package with <span className="mono">memi package apply</span>.</p>}
      {shown && !empty && (shown.packages.length || shown.views.some((view) => !view.package)
        ? <Discovery catalog={shown} active={active} selected={selected} choose={setChosen} />
        : <p className="notice" role="status">Nothing matches “{search}”.</p>)}
    </section>
    {id && <MemoryDetail id={id} href={memoryHref} closeHref={viewHref} />}
  </div>;
}
