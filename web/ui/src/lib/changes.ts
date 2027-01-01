import { keyName, type Title } from './title';
import type { ActivityEntity, ActivityRecord, Change, Named } from './types';

/** One line of "what happened": everything a set of events did to one record, entity or definition. */
export type Line = {
  key: string;
  /** The last event of the line. */
  time: string; seq: number;
  scope: string | null;
  record?: ActivityRecord;
  entity?: ActivityEntity;
  /** The record this one replaced. */
  replaced?: ActivityRecord;
  /** Names what has neither: a package, a view, a scope, an import. */
  name?: string;
  what: string;
};

type Draft = Omit<Line, 'what'> & { created: boolean; replaces: boolean; changed: number; linked: number; word?: string };

const times = (count: number) => (count === 1 ? '' : count === 2 ? ' twice' : ` ${count} times`);

function describe(draft: Draft): string {
  const state = draft.record?.state;
  // A state other than live says more than how the record got there.
  if (state && state !== 'live') return state;
  if (draft.replaces) return 'replaced';
  if (draft.created) return 'new';
  if (draft.word) return draft.word;
  if (draft.changed) return `changed${times(draft.changed)}`;
  return draft.linked ? 'linked' : 'changed';
}

export const CLEANED = 'forgotten by type';
/** A step in which memi forgot records because their type says so. It can have a hundred, of which some are described. */
export const isCleanup = ({ kind, data }: Change) => kind === 'memory.forgotten' && data.reason === 'type_cleanup';

/**
 * One line per record, newest first, with the record as its latest event describes it. A replaced record is
 * part of its replacement's line. `events` are oldest first.
 */
export function linesOf(events: Change[]): Line[] {
  const drafts = new Map<string, Draft>();
  const records = new Map<string, ActivityRecord>();
  const entities = new Map<string, ActivityEntity>();
  for (const event of events) {
    for (const record of event.records) records.set(record.id, record);
    for (const entity of event.entities ?? []) entities.set(entity.id, entity);
  }
  const touch = (key: string, event: Change, more: Partial<Draft> = {}) => {
    const draft: Draft = drafts.get(key) ?? { key, time: event.time, seq: event.seq, scope: event.scope, created: false, replaces: false, changed: 0, linked: 0 };
    Object.assign(draft, { time: event.time, seq: event.seq }, more);
    // Kept in the order of the last event.
    drafts.delete(key);
    drafts.set(key, draft);
    return draft;
  };
  for (const event of events) {
    const [subject, verb = ''] = event.kind.split('.');
    if (event.kind === 'memory.superseded' && records.has(event.ids[1])) {
      const [old, next] = event.ids;
      touch(next, event, { replaces: true, replaced: drafts.get(old)?.replaced ?? records.get(old) });
      drafts.delete(old);
    } else if (isCleanup(event) && event.ids.length > 1) {
      touch(`cleanup:${event.seq}`, event, { name: `${event.ids.length.toLocaleString('en-US')} records`, word: CLEANED });
    } else if (subject === 'memory' || subject === 'insight') {
      const gone = event.ids.filter((id) => !records.has(id));
      for (const id of event.ids) {
        if (!records.has(id)) continue;
        if (verb === 'created') touch(id, event, { created: true });
        else if (verb === 'updated') touch(id, event).changed += 1;
        else touch(id, event, { word: verb === 'superseded' ? 'replaced' : verb });
      }
      if (gone.length && verb === 'purged') touch(`purged:${event.seq}`, event, { name: gone.length === 1 ? 'A record' : `${gone.length} records`, word: 'deleted for good' });
    } else if (subject === 'link') {
      const id = event.ids.find((end) => records.has(end)) ?? event.ids.find((end) => entities.has(end));
      if (id) touch(id, event).linked += 1;
    } else if (subject === 'entity') {
      for (const id of event.ids) if (entities.has(id)) touch(id, event).changed += 1;
    } else if (subject === 'import') {
      touch(`import:${event.seq}`, event, { name: `${event.ids.length.toLocaleString('en-US')} ${event.ids.length === 1 ? 'record' : 'records'}`, word: 'imported' });
    } else {
      const { name, word } = definitionOf(event);
      touch(name, event, { name, word });
    }
  }
  return [...drafts.values()].reverse().map((draft) => {
    const record = records.get(draft.key);
    const line: Line = {
      key: draft.key, time: draft.time, seq: draft.seq, scope: record?.scope ?? draft.scope,
      record, entity: entities.get(draft.key), name: draft.name, what: describe({ ...draft, record }),
    };
    if (draft.replaced) line.replaced = draft.replaced;
    return line;
  });
}

/** What a line is about, in one line of text. */
export const lineTitle = (line: Line, title: (record: Named) => Title): Title =>
  (line.record ? title(line.record) : { title: line.entity ? line.entity.name || keyName(line.entity.key) : line.name ?? '', rest: '' });

export type Group = { key: string; by: 'scope' | 'type' | 'other'; name: string; lines: Line[] };

/** Up to this many lines need no groups. */
export const FLAT = 12;

const past: Record<string, string> = { apply: 'applied', bind: 'bound', unbind: 'unbound', save: 'saved', remove: 'removed' };
/** What a package, view or scope event is about. */
export function definitionOf(event: Change) {
  const [subject, verb = ''] = event.kind.split('.');
  const own = [event.data.package, event.data.name].find((name) => typeof name === 'string') as string | undefined;
  const action = event.data.action;
  const name = `${subject[0].toUpperCase()}${subject.slice(1)} ${own ?? event.scope ?? ''}`.trim();
  return { own, name, word: typeof action === 'string' ? past[action] ?? action : verb.replace('updated', 'changed') };
}

const byName = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

/**
 * Lines by scope, because the scope says what somebody worked on. In a store with one scope that says nothing,
 * so there the type (or the kind of untyped records) groups. A single line needs no group and stays a line.
 * Groups and lines stand in one order, by their newest change. Short lists are not grouped: `null`.
 */
export function groupLines(lines: Line[]): (Group | Line)[] | null {
  if (lines.length <= FLAT) return null;
  const scopes = new Set(lines.map((line) => line.scope).filter((scope) => scope !== null));
  const groups = new Map<string, Group>();
  for (const line of lines) {
    const type = line.record ? line.record.type ?? line.record.kind : undefined;
    const [by, name] = scopes.size > 1
      ? line.scope !== null ? ['scope' as const, line.scope] : ['other' as const, 'Definitions']
      : type !== undefined ? ['type' as const, type] : ['other' as const, line.entity ? 'Entities' : 'Definitions'];
    const key = `${by}:${name}`;
    const group = groups.get(key) ?? { key, by, name, lines: [] };
    group.lines.push(line);
    groups.set(key, group);
  }
  // `lines` are newest first, so the first line of a group is its newest, and the groups came in that order.
  return [...groups.values()].map((group) => (group.lines.length > 1 ? group : group.lines[0]));
}

/** `12 new, 3 changed`: what happened in a group, most first. */
export function tally(lines: Line[]): string {
  const counts = new Map<string, number>();
  for (const { what } of lines) {
    const word = what.startsWith('changed') ? 'changed' : what;
    counts.set(word, (counts.get(word) ?? 0) + 1);
  }
  return [...counts].sort((a, b) => b[1] - a[1] || byName(a[0], b[0])).map(([word, count]) => `${count} ${word}`).join(', ');
}
