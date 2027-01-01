import { CLEANED, definitionOf, isCleanup } from '../changes';
import { keyName, type Title } from '../title';
import type { ActivityEntity, ActivityRecord, Change, Named } from '../types';

type Subject = { record?: ActivityRecord; entity?: ActivityEntity };
/** One event as a line. */
export type Event = Subject & {
  seq: number; time: string; scope: string | null;
  what: string;
  /** Names what is neither one record nor one entity. */
  name?: string;
  /** What the event ties the subject to, after `tie`. */
  tie?: string; other?: Subject;
  /** What the event itself says, such as an error. */
  detail?: string;
  /** The definition it is about. */
  definition?: { sort: 'package' | 'view'; name: string };
  /** The state in which several records are now; a list has them. */
  state?: string;
};

/** What the page can be limited to, and the engine's own kinds of event behind each. */
export const happenings: { value: string; title: string; kinds: string[] }[] = [
  { value: 'new', title: 'New', kinds: ['memory.created', 'insight.created'] },
  { value: 'changed', title: 'Changed', kinds: ['memory.updated'] },
  { value: 'replaced', title: 'Replaced', kinds: ['memory.superseded'] },
  { value: 'invalidated', title: 'Invalidated', kinds: ['memory.invalidated'] },
  { value: 'forgotten', title: 'Forgotten', kinds: ['memory.forgotten'] },
  { value: 'restored', title: 'Restored', kinds: ['memory.restored'] },
  { value: 'deleted', title: 'Deleted for good', kinds: ['memory.purged'] },
  { value: 'linked', title: 'Linked', kinds: ['link.added', 'link.removed'] },
  { value: 'imported', title: 'Imported', kinds: ['import.completed'] },
  { value: 'entities', title: 'Entities', kinds: ['entity.changed'] },
  { value: 'definitions', title: 'Definitions', kinds: ['package.changed', 'view.changed', 'scope.updated'] },
];

const words: Record<string, string> = {
  'memory.created': 'new', 'memory.updated': 'changed', 'memory.superseded': 'replaced', 'memory.purged': 'deleted for good', 'memory.near_duplicate': 'compared',
  'link.added': 'linked', 'link.removed': 'link removed', 'import.completed': 'imported', 'insight.created': 'concluded',
  'embedding.completed': 'embedded', 'embedding.failed': 'not embedded', 'embedding.reindexed': 'embedding anew',
};
const records = (count: number) => (count === 1 ? 'A record' : `${count.toLocaleString('en-US')} records`);

/** Newest first. `events` are oldest first, and each record is shown as its latest event describes it. */
export function happened(events: Change[]): Event[] {
  const now = new Map<string, Subject>();
  for (const event of events) {
    for (const record of event.records) now.set(record.id, { record });
    for (const entity of event.entities ?? []) now.set(entity.id, { entity });
  }
  return events.map((event) => {
    const { seq, time, scope, kind, ids, data } = event;
    const [subject, verb = ''] = kind.split('.');
    const line: Event = { seq, time, scope, what: words[kind] ?? verb.replace(/_/g, ' ') };
    const of = (id: string | undefined): Subject => (id && now.get(id)) || {};
    if (['package', 'view', 'scope'].includes(subject)) {
      const { name, own, word } = definitionOf(event);
      return { ...line, name, what: word, ...(own && subject !== 'scope' ? { definition: { sort: subject as 'package' | 'view', name: own } } : {}) };
    }
    if (kind === 'memory.superseded') return { ...line, ...of(ids[1]), ...(now.has(ids[1]) ? {} : { name: records(1) }), tie: 'instead of', other: of(ids[0]) };
    if (subject === 'link' || kind === 'memory.near_duplicate') {
      const tie = subject === 'link' ? String(data.relation ?? '').replace(/_/g, ' ') : 'nearly the same as';
      return { ...line, ...of(ids[0]), ...(now.has(ids[0]) ? {} : { name: subject === 'link' ? 'Something hidden or deleted' : records(1) }), tie, other: of(ids[1]) };
    }
    const error = data.error as { message?: string } | undefined;
    const sources = Array.isArray(data.derived_from) ? data.derived_from.length : 0;
    if (error?.message) line.detail = error.message;
    if (sources) line.detail = `from ${sources} ${sources === 1 ? 'record' : 'records'}`;
    if (isCleanup(event)) {
      line.what = CLEANED;
      if (ids.length > 1) line.state = 'forgotten';
    }
    if (kind === 'embedding.reindexed') return { ...line, name: records(Number(data.queued ?? 0)) };
    if (ids.length === 1 && now.has(ids[0])) return { ...line, ...of(ids[0]) };
    return { ...line, name: subject === 'entity' ? 'An entity' : records(ids.length) };
  }).reverse();
}

export const titleOfSubject = ({ record, entity }: Subject, title: (record: Named) => Title): Title | undefined =>
  (record ? title(record) : entity ? { title: entity.name || keyName(entity.key), rest: '' } : undefined);

/** Lines of one day in the reader's zone, in the order they came. */
export function days<T extends { time: string }>(lines: T[]): { day: string; lines: T[] }[] {
  const found: { day: string; lines: T[] }[] = [];
  for (const line of lines) {
    const at = new Date(line.time);
    const day = `${at.getFullYear()}-${at.getMonth()}-${at.getDate()}`;
    if (found.at(-1)?.day !== day) found.push({ day, lines: [] });
    found.at(-1)!.lines.push(line);
  }
  return found;
}
