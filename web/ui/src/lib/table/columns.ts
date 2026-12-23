import { valueText } from '../title';
import type { FieldDef, Memory, TypeDef } from '../types';

export type Column = { name: string; def?: FieldDef; /** In pixels, from what the first rows hold. */ width: number; /** What it would take to show nine of ten values in one line. */ needs: number };

const issueOf = (record: Memory, name: string) => record.validation.issues?.find((issue) => issue.field === name);

/** What a cell shows: a value, that there is none, or that a required one is missing or was not accepted. */
export type Cell = { says: 'value'; value: unknown } | { says: 'nothing' } | { says: 'missing' } | { says: 'rejected'; value: string };
export function cellOf(record: Memory, name: string, def?: FieldDef): Cell {
  const issue = issueOf(record, name);
  if (issue && issue.code !== 'missing_required' && issue.rejected !== undefined) return { says: 'rejected', value: valueText(issue.rejected, def) };
  if (issue) return { says: 'missing' };
  const value = record.fields[name];
  return value === undefined || value === null ? { says: 'nothing' } : { says: 'value', value };
}

const LONG = 60;
const lengthOf = (records: Memory[], name: string, def?: FieldDef) => {
  const lengths = records.map((record) => valueText(record.fields[name] ?? issueOf(record, name)?.rejected, def).length).filter(Boolean).sort((a, b) => a - b);
  return lengths[Math.floor(lengths.length * 0.9)] ?? 0;
};

const MOST = 900;
/** Wide enough for nine of ten values, within what a table can spare; and what they would take. */
function widthOf(records: Memory[], name: string, def?: FieldDef) {
  const text = !def || def.type === 'string';
  const wrong = records.some((record) => issueOf(record, name));
  const needed = Math.max(lengthOf(records, name, def) * 7 + (wrong ? 46 : 24), wrong ? 120 : 0, Math.min(name.length, 18) * 7.4 + 40);
  const width = Math.round(Math.min(text ? 320 : 220, Math.max(76, needed)));
  return { width, needs: Math.round(Math.min(MOST, Math.max(width, needed))) };
}

/** The columns a view asks for, in its order. */
export const columnsOf = (columns: string[], records: Memory[], type?: TypeDef): Column[] =>
  columns.map((name) => ({ name, def: type?.fields[name], ...widthOf(records, name, type?.fields[name]) }));

/** What the titles would take in one line. */
export const titleNeeds = (titles: string[]) => {
  const lengths = titles.map((title) => title.length).sort((a, b) => a - b);
  return Math.min(MOST, (lengths[Math.floor(lengths.length * 0.9)] ?? 0) * 7.4 + 24);
};

/** The widths when room is left: shared among the columns that cut their texts, the first one included. */
export function shared(columns: Column[], spare: number, first: number): number[] {
  const wants = columns.map((column) => column.needs - column.width);
  const all = wants.reduce((sum, want) => sum + want, Math.max(0, first));
  const part = spare > 0 && all > 0 ? Math.min(1, spare / all) : 0;
  return columns.map((column, at) => column.width + Math.floor(wants[at] * part));
}

/** Fields in the order they help: required and mostly filled ones first, long texts last. */
export function arranged(names: string[], records: Memory[], type?: TypeDef, used?: Record<string, number>): string[] {
  const filled = (name: string) => used?.[name] ?? records.filter((record) => record.fields[name] !== undefined).length;
  const rank = (name: string) => (lengthOf(records, name, type?.fields[name]) > LONG ? 2 : type?.fields[name]?.required ? 0 : 1);
  return names.map((name, at) => ({ name, at })).sort((a, b) => rank(a.name) - rank(b.name) || filled(b.name) - filled(a.name) || a.at - b.at).map(({ name }) => name);
}

/** Whether a value is what the record is called by; a title is one line and may be cut. */
export function isTitle(record: Memory, name: string, title: string, def?: FieldDef): boolean {
  const value = valueText(record.fields[name], def).trim();
  return value === title || (title.endsWith('\u2026') && value.startsWith(title.slice(0, -1)));
}

/** How many columns fit beside the first one. At least one does. */
export function fitting(columns: Column[], room: number): number {
  let used = 0;
  const at = columns.findIndex((column) => (used += column.width) > room);
  return at < 0 ? columns.length : Math.max(1, at);
}

/** The first sentence of a description, and the rest of it. */
export function sentences(text: string): { first: string; rest: string } {
  const found = /^(.+?)([.?!])\s+(?=\p{Lu})(.*)$/su.exec(text.trim());
  const [first, rest] = found ? [found[1] + found[2], found[3]] : [text.trim(), ''];
  return { first: first.replace(/(?<!\.)\.$/, ''), rest };
}
