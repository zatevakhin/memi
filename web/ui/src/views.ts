import { ApiFailure } from './api';
import { summaryIsDerived } from './detail';
import type { ListedMemory } from './memories';

/**
 * The Views page's pure logic. Everything it knows about packages, types and views comes from the passive
 * `catalog`; a view is run by the server through `query`. Nothing here evaluates a definition.
 */

export type FieldType = 'string' | 'integer' | 'number' | 'boolean' | 'enum' | 'date' | 'datetime' | 'entity';
export type FieldDef = {
  type: FieldType; description?: string; required?: boolean; default?: unknown; values?: string[]; accepts?: string[];
};
export type PackageEntry = {
  name: string; description: string; version: number; bindings: string[];
  entities: number; relations: number; kinds: number; types: number; views: number;
};
export type TypeEntry = {
  name: string; package: string; kind: string; description: string; behavior: string;
  fields: Record<string, FieldDef>; identity?: string[]; on_match?: string;
};
export type KindEntry = { name: string; package: string; description: string };
/** `package` is the owner of a package view and null for a local view, which belongs to `scope`. */
export type ViewEntry = {
  name: string; package: string | null; scope: string | null; revision: number; description: string;
  parameters: Record<string, FieldDef>; columns: string[];
};
export type Catalog = { packages: PackageEntry[]; types: TypeEntry[]; kinds: KindEntry[]; views: ViewEntry[] };

/** The server leaves empty lists out. */
export function catalogOf(raw: Partial<Catalog>): Catalog {
  return {
    packages: raw.packages ?? [], types: raw.types ?? [], kinds: raw.kinds ?? [],
    views: (raw.views ?? []).map((view) => ({ ...view, parameters: view.parameters ?? {}, columns: view.columns ?? [] })),
  };
}

/** The catalog request that also lists kinds: an empty search matches everything, a plain one omits kinds. */
export const discoveryRequest = { search: '' };

const matches = (needle: string, ...texts: (string | undefined)[]) => texts.some((text) => text?.toLowerCase().includes(needle));

/** Case-insensitive search over the names and descriptions the user can see; nothing is queried. */
export function searchCatalog(catalog: Catalog, search: string): Catalog {
  const needle = search.trim().toLowerCase();
  if (!needle) return catalog;
  // A package that matches by its own name or description is shown with everything it defines.
  const whole = new Set(catalog.packages.filter((pkg) => matches(needle, pkg.name, pkg.description)).map((pkg) => pkg.name));
  const types = catalog.types.filter((type) => whole.has(type.package) || matches(needle, type.name, type.description, type.kind, type.package));
  const kinds = catalog.kinds.filter((kind) => whole.has(kind.package) || matches(needle, kind.name, kind.description, kind.package));
  const views = catalog.views.filter((view) => (view.package !== null && whole.has(view.package))
    || matches(needle, view.name, view.description, view.package ?? 'local', view.scope ?? undefined));
  const packages = catalog.packages.filter((pkg) => matches(needle, pkg.name, pkg.description)
    || types.some((type) => type.package === pkg.name) || kinds.some((kind) => kind.package === pkg.name)
    || views.some((view) => view.package === pkg.name));
  return { packages, types, kinds, views };
}

/** Kind names for filters: the fallback, the catalog's and the ones in use, in a stable order with no repeats. */
export function kindNames(fallback: readonly string[], catalog?: Catalog, present: string[] = []) {
  return [...new Set([...fallback, ...(catalog?.kinds.map((kind) => kind.name) ?? []), ...present])];
}

/** `person`, `agent` or `org`. */
export function alternatives(values: string[]) {
  if (values.length < 2) return values.join('');
  return `${values.slice(0, -1).join(', ')} or ${values[values.length - 1]}`;
}

/** What a field accepts, in words: the type and its allowed values or entity types. */
export function acceptsText(field: FieldDef) {
  switch (field.type) {
    case 'enum': return `one of ${alternatives(field.values ?? [])}`;
    case 'entity': return field.accepts?.length ? `an entity: ${alternatives(field.accepts)}` : 'an entity';
    case 'date': return 'a date, YYYY-MM-DD';
    case 'datetime': return 'a timestamp, e.g. 2027-01-08T09:30:00Z';
    case 'integer': return 'a whole number';
    case 'number': return 'a number';
    case 'boolean': return 'true or false';
    default: return 'text';
  }
}

const validDate = (text: string) => {
  const match = text.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  if (!match) return false;
  const [year, month, day] = match.slice(1).map(Number);
  const date = new Date(Date.UTC(year, month - 1, day));
  return date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day;
};

export type Checked = { ok: true; value: unknown } | { ok: false; error: string };

/**
 * Checks one typed parameter without guessing: the text is sent as it was understood or refused. Entities are
 * sent as typed (a key or an alias); the server resolves them and reports what it cannot.
 */
export function checkParameter(field: FieldDef, input: string): Checked {
  const text = input.trim();
  if (!text) return { ok: false, error: 'Required' };
  switch (field.type) {
    case 'integer':
      return /^-?\d+$/.test(text) && Number.isSafeInteger(Number(text)) ? { ok: true, value: Number(text) } : { ok: false, error: 'Enter a whole number' };
    case 'number':
      return /^-?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?$/.test(text) && Number.isFinite(Number(text)) ? { ok: true, value: Number(text) } : { ok: false, error: 'Enter a number' };
    case 'boolean':
      return text === 'true' || text === 'false' ? { ok: true, value: text === 'true' } : { ok: false, error: 'Choose true or false' };
    case 'enum':
      return (field.values ?? []).includes(text) ? { ok: true, value: text } : { ok: false, error: `Choose ${alternatives(field.values ?? [])}` };
    case 'date':
      return validDate(text) ? { ok: true, value: text } : { ok: false, error: 'Enter a calendar date as YYYY-MM-DD' };
    case 'datetime':
      return /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[-+]\d{2}:\d{2})$/.test(text) && validDate(text.slice(0, 10)) && !Number.isNaN(Date.parse(text))
        ? { ok: true, value: text } : { ok: false, error: 'Enter a timestamp such as 2027-01-08T09:30:00Z' };
    default:
      return { ok: true, value: text };
  }
}

/** Checks every parameter of a view: the values to send, or an error per parameter name. */
export function checkParameters(view: Pick<ViewEntry, 'parameters'>, inputs: Record<string, string>) {
  const values: Record<string, unknown> = {};
  const errors: Record<string, string> = {};
  for (const [name, field] of Object.entries(view.parameters)) {
    const checked = checkParameter(field, inputs[name] ?? '');
    if (checked.ok) values[name] = checked.value; else errors[name] = checked.error;
  }
  return { values, errors, valid: Object.keys(errors).length === 0 };
}

/** The `memory_query` arguments that reproduce a run. The cursor and transport state are left out. */
export function queryRequest(view: string, scope: string, parameters: Record<string, unknown>) {
  return { scopes: [scope], view, ...(Object.keys(parameters).length ? { parameters } : {}) };
}

export const requestJson = (request: object) => JSON.stringify(request, null, 2);

/** What the user must be told when a run fails; an empty result is not a failure and has no kind here. */
export type Failure = { kind: 'unavailable' | 'cursor' | 'rejected' | 'denied' | 'other'; message: string };

export function classify(error: unknown): Failure {
  const message = error instanceof Error ? error.message : String(error);
  const code = error instanceof ApiFailure ? error.code : undefined;
  if (code === 'not_found') return { kind: 'unavailable', message };
  if (code === 'permission_denied') return { kind: 'denied', message };
  if (code === 'invalid_argument') return /cursor/i.test(message) ? { kind: 'cursor', message } : { kind: 'rejected', message };
  return { kind: 'other', message };
}

/**
 * The columns of a result: those the response names, else the view's, else the declared fields of the
 * record's type, in declared order. Never a field the type does not declare.
 */
export function displayColumns(responseColumns: string[] | undefined, view: Pick<ViewEntry, 'columns'> | undefined, type: TypeEntry | undefined) {
  if (responseColumns?.length) return responseColumns;
  if (view?.columns.length) return view.columns;
  return type ? Object.keys(type.fields) : [];
}

/** The declared type shared by every row of a page, if there is exactly one; a mixed page has none. */
export function pageType(items: Pick<ListedMemory, 'type'>[], types: TypeEntry[]) {
  const name = items[0]?.type;
  if (!name || items.some((item) => item.type !== name)) return undefined;
  return types.find((type) => type.name === name);
}

export type Cell = { text: string; tone: 'value' | 'missing' | 'rejected'; title?: string };

/** `false` and `0` are values; a missing field is `Missing`; an issue on the field shows `Rejected`. */
export function cellOf(memory: Pick<ListedMemory, 'fields' | 'validation'>, field: string): Cell {
  const issue = memory.validation?.issues?.find((item) => item.field === field);
  if (issue) {
    const rejected = issue.rejected === undefined ? '' : ` (${typeof issue.rejected === 'string' ? issue.rejected : JSON.stringify(issue.rejected)})`;
    return { text: issue.code === 'missing_required' ? 'Missing, required' : 'Rejected', tone: 'rejected', title: `${issue.reason}${rejected}` };
  }
  const value = memory.fields?.[field];
  if (value === undefined || value === null) return { text: 'Missing', tone: 'missing' };
  return { text: typeof value === 'string' ? value : JSON.stringify(value), tone: 'value' };
}

/** The fields part of a typed record's rendering: the rendered text without the authored text it ends with. */
export function derivedRendering(rendered: string | null | undefined, text: string | undefined) {
  if (!rendered) return '';
  const authored = (text ?? '').trim();
  const derived = authored && rendered.endsWith(authored) ? rendered.slice(0, rendered.length - authored.length) : rendered;
  return derived.trim();
}

/** `due missing, status rejected`: the open issues of an incomplete record. */
export function issueSummary(memory: Pick<ListedMemory, 'validation'>) {
  const issues = memory.validation?.issues ?? [];
  return issues.map((issue) => `${issue.field} ${issue.code === 'missing_required' ? 'missing' : 'rejected'}`).join(', ');
}

/** A local view runs in its own scope; a package view runs where the user picked. */
export const runScope = (view: ViewEntry, picked: string) => view.scope ?? picked;

/**
 * The line that names a record in a table. A typed record's default summary is its fields followed by its text;
 * its fields have their own columns, so its authored text names it, and its summary stays when someone wrote one.
 */
export function recordTitle(memory: Pick<ListedMemory, 'id' | 'type' | 'summary' | 'text' | 'rendered_text'>) {
  const text = memory.text?.trim();
  if (memory.type && text && summaryIsDerived(memory.summary, memory.text, memory.rendered_text)) return text;
  return memory.summary || memory.id;
}
