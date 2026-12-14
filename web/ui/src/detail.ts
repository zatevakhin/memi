import type { Link, Memory, MemoryDetails } from './memories';

/**
 * Whether the summary is the one memi derives from the text (`default_summary` in src/model.rs: the
 * first 200 characters, plus `…` when the text is longer). The read API does not return
 * `summary_defaulted`, so the detail compares; a written summary equal to that prefix says nothing new.
 */
export function summaryIsDerived(summary: string, text: string | undefined, rendered?: string | null) {
  const derives = (source: string | null | undefined) => {
    if (source === undefined || source === null) return false;
    const chars = Array.from(source);
    return summary === chars.slice(0, 200).join('') + (chars.length > 200 ? '\u2026' : '');
  };
  // A typed record's default summary comes from its rendering (fields, then the authored text).
  return derives(text) || derives(rendered);
}

export type RelationGroup = { key: string; label: string; ids: string[] };

const reserved: [relation: string, incoming: boolean, label: string][] = [
  ['supersedes', false, 'Supersedes'],
  ['supersedes', true, 'Superseded by'],
  ['derived_from', false, 'Derived from'],
  ['derived_from', true, 'Derived into'],
];

/**
 * Links grouped by relation and direction: the reserved relations first in a fixed order, then every
 * other relation by its stored name, outgoing as `relation` and incoming as `relation (incoming)`.
 */
export function relationGroups(links: { incoming: Link[]; outgoing: Link[] }): RelationGroup[] {
  const groups = new Map<string, RelationGroup>();
  const add = (link: Link, incoming: boolean) => {
    const key = `${incoming ? 'in' : 'out'}:${link.relation}`;
    const known = reserved.find(([relation, direction]) => relation === link.relation && direction === incoming);
    const group = groups.get(key) ?? { key, label: known ? known[2] : incoming ? `${link.relation} (incoming)` : link.relation, ids: [] };
    const id = incoming ? link.from : link.to;
    if (!group.ids.includes(id)) group.ids.push(id);
    groups.set(key, group);
  };
  links.outgoing.forEach((link) => add(link, false));
  links.incoming.forEach((link) => add(link, true));
  const first = reserved.map(([relation, incoming]) => groups.get(`${incoming ? 'in' : 'out'}:${relation}`)).filter((group) => group !== undefined);
  const custom = [...groups.values()].filter((group) => !first.includes(group))
    .sort((a, b) => a.label < b.label ? -1 : a.label > b.label ? 1 : 0);
  return [...first, ...custom];
}

/** Every linked and near-duplicate ID, sorted, for the one no-touch `get` that names them. */
export const relatedIds = (data: Pick<MemoryDetails, 'links' | 'near_duplicates' | 'derived_relations'>) => [...new Set([
  ...(data.derived_relations ?? []).flatMap((relation) => relation.supported_by),
  ...data.links.outgoing.map((item) => item.to), ...data.links.incoming.map((item) => item.from),
  ...(data.near_duplicates ?? []).map((item) => item.id),
])].sort();

export type MetadataRow = { key: string; value: string; json: boolean };

/** Top-level metadata keys in the order received: strings and numbers as text, anything else as indented JSON. */
export function metadataRows(metadata: unknown): MetadataRow[] {
  if (metadata === null || typeof metadata !== 'object' || Array.isArray(metadata)) {
    return metadata == null ? [] : [{ key: '(value)', value: JSON.stringify(metadata, null, 2), json: true }];
  }
  return Object.entries(metadata).map(([key, value]) => typeof value === 'string' || typeof value === 'number'
    ? { key, value: String(value), json: false }
    : { key, value: JSON.stringify(value, null, 2), json: true });
}

/** Items shown before `Show N more` in a link group. */
export const GROUP_LIMIT = 5;

export const day = (time: string) => time.slice(0, 10);

const compared: [keyof Memory, string][] = [
  ['summary', 'summary'], ['text', 'text'], ['kind', 'kind'], ['state', 'state'], ['status_reason', 'state reason'],
  ['importance', 'importance'], ['pinned', 'pinned'], ['topics', 'topics'], ['entities', 'entities'],
  ['connections', 'connections'], ['source', 'source'], ['metadata', 'metadata'], ['expires_at', 'expires'],
  ['type', 'type'],
];

const shown = (key: keyof Memory, value: unknown) => {
  if (value === null || value === undefined) return 'none';
  if (key === 'importance' && typeof value === 'number') return value.toFixed(2);
  if (Array.isArray(value)) return value.join(', ') || 'none';
  if (typeof value === 'object') return JSON.stringify(value);
  return String(value);
};

/** Fields that differ between a saved version and the version that replaced it, as `[label, before, after]`. */
export function changedFields(before: Memory, after: Memory): [string, string, string][] {
  const changes = compared
    .filter(([key]) => JSON.stringify(before[key]) !== JSON.stringify(after[key]))
    .map(([key, label]): [string, string, string] => [label, key === 'text' ? 'changed' : shown(key, before[key]), key === 'text' ? '' : shown(key, after[key])]);
  // Typed values are shown field by field, in the order the type declares them (the server's order).
  const names = [...new Set([...Object.keys(before.fields ?? {}), ...Object.keys(after.fields ?? {})])];
  const typed = names
    .filter((name) => JSON.stringify(before.fields?.[name]) !== JSON.stringify(after.fields?.[name]))
    .map((name): [string, string, string] => [`field ${name}`, shownField(before.fields?.[name]), shownField(after.fields?.[name])]);
  return [...changes, ...typed];
}

const shownField = (value: unknown) => value === undefined || value === null ? 'none' : typeof value === 'string' ? value : JSON.stringify(value);

/** What a recorded change reason claims. It is the recorder's report, not a finding about either statement. */
export const changeReasonText = (reason: string) => `reported ${reason}`;

const supportReasons: Record<string, string> = {
  unavailable: 'no longer a live record, so it cannot back the insight',
  unknown_baseline: 'the version the insight was derived from is unknown',
  evidence_edited: 'changed after the insight was derived',
  affected_insight: 'is itself an insight that needs review',
  cycle: 'derives from this insight in a cycle',
};

/** Why a source of an insight cannot back it as captured; undefined when it can, and the code itself if new. */
export const sourceReason = (reason: string | undefined) => reason === undefined ? undefined : supportReasons[reason] ?? reason;

export const supportText = (support: string) => support === 'needs_review' ? 'needs review' : support;
export const supportTone = (support: string) => support === 'supported' ? 'ok' : support === 'unsupported' ? 'bad' : 'warn';
