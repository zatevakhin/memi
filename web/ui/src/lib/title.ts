import type { FieldDef, Memory, Named, TypeDef } from './types';

/**
 * The one rule for what a record is called, on every page.
 *
 * A summary somebody wrote is the title. Without one the engine stores its rendering of the record
 * (`name: … status: …`), which is no title. Then the type's definition decides: the first required text
 * field, else the fields that identify the record, else the authored text, else the first field that says
 * something. What the title leaves out is the quiet rest of the line.
 */
export type Title = { title: string; rest: string };

const LIMIT = 200;

/** `default_summary` in src/model.rs: the first 200 characters, `…` when there are more. */
export function cut(text: string) {
  const characters = Array.from(text.slice(0, 2 * LIMIT + 2));
  return characters.length > LIMIT ? `${characters.slice(0, LIMIT).join('')}\u2026` : text;
}

/**
 * Whether an automatic summary was shortened to a limit of its type. Such a summary is the title: what the
 * page makes of the fields would be longer than the type allows.
 */
function limited(summary: string, type?: TypeDef) {
  const { warn_above = LIMIT + 1, refuse_above = LIMIT + 1 } = type?.limits?.summary ?? {};
  const most = Math.min(warn_above, refuse_above);
  return most <= LIMIT && summary.endsWith('\u2026') && Array.from(summary).length <= most;
}

/** A line of a note without the marks of a Markdown heading, list or quote. */
const plain = (line: string) => line.replace(/^\s*(#{1,6}|[-*+>]|\d+[.)])\s+/, '').replace(/\s+/g, ' ').trim();

function lines(text: string): Title {
  const all = text.split('\n').map(plain).filter(Boolean);
  return { title: all[0] ?? '', rest: all.slice(1).join(' ') };
}

/** Whether each record of a type stands for one entity of this entity type: the engine then keeps one per scope. */
export function identifies(type: TypeDef | undefined, entity: string) {
  const field = type?.identity?.length === 1 ? type.fields[type.identity[0]] : undefined;
  return field?.type === 'entity' && (!field.accepts?.length || field.accepts.includes(entity));
}

/** The part of `person:alex` that says who. */
export const keyName = (key: string) => key.slice(key.indexOf(':') + 1) || key;

const two = (part: number) => String(part).padStart(2, '0');
/** The reader's own time, as `2030-01-02T09:30`. */
export const localTime = (time: Date) => `${time.getFullYear()}-${two(time.getMonth() + 1)}-${two(time.getDate())}T${two(time.getHours())}:${two(time.getMinutes())}`;

/** A date-time in the reader's zone. Exactly midnight UTC is how a plain date is stored, and stays that date. */
function momentText(value: string) {
  const time = new Date(value);
  // What the engine did not accept is shown as it was written.
  if (!/^\d{4}-\d\d-\d\dT/.test(value) || Number.isNaN(time.getTime())) return value;
  return time.getTime() % 86_400_000 === 0 ? time.toISOString().slice(0, 10) : localTime(time).replace('T', ' ');
}

/** A field value in a line of text. */
export function valueText(value: unknown, field?: FieldDef): string {
  if (value === null || value === undefined) return '';
  if (typeof value === 'boolean') return value ? 'yes' : 'no';
  if (typeof value !== 'string') return typeof value === 'object' ? JSON.stringify(value) : String(value);
  if (field?.type === 'entity') return keyName(value);
  if (field?.type === 'datetime') return momentText(value);
  return value;
}

/** Names of entities by key, as far as somebody has read them. */
export type Called = Map<string, string | null>;
const calledText = (value: unknown, field?: FieldDef, called?: Called) => (field?.type === 'entity' && called?.get(String(value))) || valueText(value, field);

/** The fields of a record in one quiet line, without what the title or the page says already. */
export function factsOf(record: Pick<Memory, 'fields'>, title: string, type?: TypeDef, without?: string, called?: Called): string {
  return Object.keys(type?.fields ?? record.fields).filter((name) => without === undefined || record.fields[name] !== without)
    .map((name) => [name, calledText(record.fields[name], type?.fields[name], called).replace(/\s+/g, ' ')] as const)
    .filter(([, value]) => value && value.length <= 80 && !title.includes(value)).map(([name, value]) => `${name} ${value}`).join(' \u00b7 ');
}

/** The part of a full record the title rule reads. Its summary is automatic when it is the start of its text. */
export function named(memory: Pick<Memory, 'summary' | 'type' | 'fields' | 'text' | 'rendered_text'>): Named {
  const automatic = memory.type && memory.summary === cut(memory.rendered_text ?? memory.text ?? '');
  if (!automatic) return { summary: memory.summary, type: memory.type };
  const fields = Object.fromEntries(Object.entries(memory.fields).map(([name, value]) => [name, typeof value === 'string' ? cut(value) : value]));
  return { summary: memory.summary, type: memory.type, fields, text: memory.text ? cut(memory.text) : undefined };
}

/** `called` names the entities in the quiet rest; the title is the same on every page, whether it knows names or not. */
export function titleOf(record: Named, type?: TypeDef, called?: Called): Title {
  if (!record.fields || limited(record.summary, type)) return lines(record.summary);
  const { fields } = record;
  const text = (name: string) => plain(valueText(fields[name], type?.fields[name]).split('\n').find((line) => line.trim()) ?? '');
  const filled = Object.keys(type?.fields ?? fields).filter((name) => text(name));
  const is = (name: string, kind: string) => (type ? type.fields[name]?.type === kind : kind === 'string' && typeof fields[name] === 'string');
  const required = filled.find((name) => is(name, 'string') && type?.fields[name].required);
  const identity = (type?.identity ?? []).filter((name) => text(name));
  const authored = lines(record.text ?? '');

  let title = '';
  let used: string[] = [];
  let rest = [authored.title, authored.rest].filter(Boolean).join(' ');
  if (required) used = [required];
  else if (identity.length) used = identity;
  else if (authored.title) { title = authored.title; rest = authored.rest; }
  else {
    const entities = filled.filter((name) => is(name, 'entity') && type?.fields[name].required);
    const chosen = filled.find((name) => is(name, 'string'));
    used = chosen ? [chosen] : entities.length ? entities : filled.slice(0, 1);
  }
  // Often the text says the same as the field: then only what follows is news.
  if (used.length && cut(authored.title) === text(used[0])) rest = authored.rest;
  title ||= used.map(text).join(' \u00b7 ') || type?.name || record.type || '';
  const facts = filled.filter((name) => !used.includes(name)).map((name) => `${name} ${type?.fields[name]?.type === 'entity' ? calledText(fields[name], type.fields[name], called) : text(name)}`);
  return { title, rest: [...facts, rest].filter(Boolean).join(' \u00b7 ') };
}
