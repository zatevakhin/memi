/**
 * The addresses of the pages. They follow `#`, so they never reach the server, and they name what is open,
 * never what somebody typed.
 */

/**
 * One part of an address. `%` escapes do not survive the router, which decodes the first address of a tab
 * but not later ones, so everything outside `A-Z a-z 0-9 - _ . ! ' ( ) * :` is written `~XX` per UTF-8 byte.
 */
export const part = (text: string) => encodeURIComponent(text).replace(/~/g, '~7E').replace(/%3A/g, ':').replace(/%/g, '~');

export function unpart(text: string) {
  try { return decodeURIComponent(text.replace(/~/g, '%')); } catch { return text; }
}

/** What a list of records on the Search page is limited to. */
export type ListBy = 'type' | 'kind' | 'entity' | 'topic' | 'scope' | 'state' | 'check';
/** The groups the Graph opens with. */
export type GroupSort = 'type' | 'kind' | 'entity-type' | 'topic' | 'scope';

export type DefinitionSort = 'kind' | 'type' | 'entity' | 'relation' | 'view' | 'operation';

export const pages = [
  { name: 'Home', path: '/' },
  { name: 'Search', path: '/search' },
  { name: 'Views', path: '/views' },
  { name: 'Graph', path: '/graph' },
  { name: 'Map', path: '/map' },
  { name: 'Context', path: '/context' },
  { name: 'Activity', path: '/activity' },
] as const;

export const to = {
  home: '#/',
  search: '#/search',
  list: (by: ListBy, name: string) => `#/search/${by}/${part(name)}`,
  views: '#/views',
  /** Views of a scope may share their name, so those say which scope. */
  view: (view: { name: string; scope?: string | null }) => `#/views/${part(view.name)}${view.scope ? `/${part(view.scope)}` : ''}`,
  table: (type: string) => `#/views/type/${part(type)}`,
  entity: (key: string) => `#/entity/${part(key)}`,
  packages: '#/reference',
  /** A package, or one of its definitions. */
  reference: (pkg: string, sort?: DefinitionSort, name?: string) => `#/reference/${part(pkg)}${sort && name ? `/${sort}/${part(name)}` : ''}`,
  graph: '#/graph',
  graphOf: (mode: 'topics' | 'scopes') => `#/graph/${mode}`,
  group: (sort: GroupSort, name: string) => `#/graph/${sort}/${part(name)}`,
  node: (sort: 'record' | 'entity', id: string) => `#/graph/${sort}/${part(id)}`,
};

/** Splits `#/graph/type/x?record=id` into the page's own address and what the panel shows: a record, or with `?server` the server. */
export function readAddress(hash: string): { path: string; record: string | null; server: boolean } {
  const [path, query = ''] = hash.replace(/^#/, '').split('?');
  const panel = new URLSearchParams(query);
  return { path: path || '/', record: panel.get('record'), server: panel.has('server') && !panel.has('record') };
}

export const withRecord = (path: string, record: string | null) => `#${path}${record ? `?record=${part(record)}` : ''}`;
export const withServer = (path: string) => `#${path}?server`;
