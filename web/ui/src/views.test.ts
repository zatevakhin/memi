import { describe, expect, it } from 'vitest';
import { ApiFailure } from './api';
import {
  acceptsText, catalogOf, cellOf, checkParameter, checkParameters, classify, derivedRendering, displayColumns, issueSummary,
  kindNames, pageType, queryRequest, searchCatalog,
} from './views';

const catalog = catalogOf({
  packages: [
    { name: 'core', description: 'Built in', version: 1, bindings: [], entities: 0, relations: 0, kinds: 6, types: 0, views: 0 },
    { name: 'commitments', description: 'Promises and obligations', version: 1, bindings: ['promises:*'], entities: 0, relations: 0, kinds: 1, types: 1, views: 1 },
  ],
  types: [{ name: 'commitment', package: 'commitments', kind: 'commitment', description: 'An obligation', behavior: 'record', fields: {} }],
  kinds: [{ name: 'commitment', package: 'commitments', description: 'An agreed responsibility' }],
  views: [{
    name: 'commitments.by-person', package: 'commitments', scope: null, revision: 3, description: 'Open promises to this person',
    parameters: { person: { type: 'entity', accepts: ['person', 'agent', 'org'] } }, columns: ['status', 'due'],
  }],
});

describe('catalog', () => {
  it('fills the lists the server leaves out', () => {
    expect(catalogOf({})).toEqual({ packages: [], types: [], kinds: [], views: [] });
  });

  it('searches names and descriptions and keeps the package of a match', () => {
    const found = searchCatalog(catalog, 'PROMISES');
    expect(found.packages.map((pkg) => pkg.name)).toEqual(['commitments']);
    expect(found.views).toHaveLength(1);
    expect(searchCatalog(catalog, 'agreed').kinds).toHaveLength(1);
    expect(searchCatalog(catalog, 'nothing like it')).toEqual({ packages: [], types: [], kinds: [], views: [] });
    expect(searchCatalog(catalog, '  ')).toBe(catalog);
  });

  it('shows everything a package defines when the package itself matches', () => {
    const found = searchCatalog(catalog, 'obligations');
    expect(found.packages.map((pkg) => pkg.name)).toEqual(['commitments']);
    expect(found.types.map((type) => type.name)).toEqual(['commitment']);
    expect(found.kinds.map((kind) => kind.name)).toEqual(['commitment']);
    expect(found.views.map((view) => view.name)).toEqual(['commitments.by-person']);
  });

  it('lists kinds from the catalog after the built-in ones, once', () => {
    expect(kindNames(['note', 'fact'], catalog, ['fact', 'odd'])).toEqual(['note', 'fact', 'commitment', 'odd']);
  });
});

describe('parameters', () => {
  it('accepts what the type says and does not guess', () => {
    expect(checkParameter({ type: 'integer' }, '42')).toEqual({ ok: true, value: 42 });
    expect(checkParameter({ type: 'integer' }, '4.2').ok).toBe(false);
    expect(checkParameter({ type: 'number' }, '-0.5')).toEqual({ ok: true, value: -0.5 });
    expect(checkParameter({ type: 'number' }, 'abc').ok).toBe(false);
    expect(checkParameter({ type: 'boolean' }, 'false')).toEqual({ ok: true, value: false });
    expect(checkParameter({ type: 'boolean' }, 'no').ok).toBe(false);
    expect(checkParameter({ type: 'date' }, '2027-02-28')).toEqual({ ok: true, value: '2027-02-28' });
    expect(checkParameter({ type: 'date' }, '2027-02-30').ok).toBe(false);
    expect(checkParameter({ type: 'date' }, '2027-1-1').ok).toBe(false);
    expect(checkParameter({ type: 'datetime' }, '2027-01-08T09:30:00Z').ok).toBe(true);
    expect(checkParameter({ type: 'datetime' }, '2027-01-08').ok).toBe(false);
    expect(checkParameter({ type: 'enum', values: ['open', 'done'] }, 'open').ok).toBe(true);
    expect(checkParameter({ type: 'enum', values: ['open', 'done'] }, 'later')).toEqual({ ok: false, error: 'Choose open or done' });
    expect(checkParameter({ type: 'string' }, '  ')).toEqual({ ok: false, error: 'Required' });
  });

  it('sends an entity as typed, key or alias, and leaves resolving to the server', () => {
    expect(checkParameter({ type: 'entity', accepts: ['person'] }, ' person:alex ')).toEqual({ ok: true, value: 'person:alex' });
    expect(checkParameter({ type: 'entity', accepts: ['person'] }, 'Alex')).toEqual({ ok: true, value: 'Alex' });
    expect(acceptsText({ type: 'entity', accepts: ['person', 'agent', 'org'] })).toBe('an entity: person, agent or org');
  });

  it('checks every parameter of a view', () => {
    const view = catalog.views[0];
    expect(checkParameters(view, {})).toEqual({ values: {}, errors: { person: 'Required' }, valid: false });
    expect(checkParameters(view, { person: 'person:alex' })).toEqual({ values: { person: 'person:alex' }, errors: {}, valid: true });
  });

  it('builds the memory_query arguments without a cursor', () => {
    expect(queryRequest('commitments.by-person', 'personal', { person: 'person:alex' }))
      .toEqual({ scopes: ['personal'], view: 'commitments.by-person', parameters: { person: 'person:alex' } });
    expect(queryRequest('local.open', 'personal', {})).toEqual({ scopes: ['personal'], view: 'local.open' });
  });
});

describe('failures', () => {
  it('tells an unavailable view, an expired cursor and a rejected parameter apart', () => {
    expect(classify(new ApiFailure('view `x` not found', 'not_found')).kind).toBe('unavailable');
    expect(classify(new ApiFailure('the cursor belongs to a different query', 'invalid_argument')).kind).toBe('cursor');
    expect(classify(new ApiFailure('person is not a valid entity', 'invalid_argument')).kind).toBe('rejected');
    expect(classify(new ApiFailure('no', 'permission_denied')).kind).toBe('denied');
    expect(classify(new Error('offline')).kind).toBe('other');
  });
});

describe('cells', () => {
  const memory = {
    fields: { status: 'open', count: 0, urgent: false },
    validation: { status: 'incomplete' as const, issues: [
      { field: 'beneficiary', code: 'missing_required', reason: 'a value is required' },
      { field: 'due', code: 'invalid_value', reason: 'not a date', rejected: 'soon' },
    ] },
  };

  it('keeps zero and false as values and tells missing from rejected', () => {
    expect(cellOf(memory, 'count')).toEqual({ text: '0', tone: 'value' });
    expect(cellOf(memory, 'urgent')).toEqual({ text: 'false', tone: 'value' });
    expect(cellOf(memory, 'owner')).toEqual({ text: 'Missing', tone: 'missing' });
    expect(cellOf(memory, 'beneficiary').tone).toBe('rejected');
    expect(cellOf(memory, 'due')).toEqual({ text: 'Rejected', tone: 'rejected', title: 'not a date (soon)' });
  });

  it('summarises the open issues', () => {
    expect(issueSummary(memory)).toBe('beneficiary missing, due rejected');
    expect(issueSummary({ validation: { status: 'complete' } })).toBe('');
  });

  it('chooses columns: response, view, then declared fields', () => {
    const type = { name: 't', package: 'p', kind: 'k', description: '', behavior: 'record', fields: { a: { type: 'string' as const }, b: { type: 'string' as const } } };
    expect(displayColumns(['x'], catalog.views[0], type)).toEqual(['x']);
    expect(displayColumns(undefined, catalog.views[0], type)).toEqual(['status', 'due']);
    expect(displayColumns(undefined, { columns: [] }, type)).toEqual(['a', 'b']);
    expect(displayColumns(undefined, undefined, undefined)).toEqual([]);
  });

  it('falls back to the declared fields of the one type a page shares', () => {
    expect(pageType([{ type: 'commitment' }, { type: 'commitment' }], catalog.types)?.name).toBe('commitment');
    expect(pageType([{ type: 'commitment' }, { type: null }], catalog.types)).toBeUndefined();
    expect(pageType([{ type: 'unknown' }], catalog.types)).toBeUndefined();
    expect(pageType([], catalog.types)).toBeUndefined();
  });

  it('leaves the authored text out of the derived rendering', () => {
    expect(derivedRendering('capacity: 128\n\nRack 4 note', 'Rack 4 note')).toBe('capacity: 128');
    expect(derivedRendering('capacity: 128', '')).toBe('capacity: 128');
    expect(derivedRendering(null, 'x')).toBe('');
  });
});
