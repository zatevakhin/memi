import { duration } from '../lifetime';
import { valueText } from '../title';
import type { Limit, TypeDef } from '../types';

/** One setting of a type: its key in the package file, its value and what that does. */
export type Row = { key: string; value: string; about: string };

const or = (values: string[]) => (values.length > 1 ? `${values.slice(0, -1).join(', ')} or ${values.at(-1)}` : values[0] ?? '');
const characters = (count: number) => `${count} ${count === 1 ? 'character' : 'characters'}`;
const limitSays = ({ warn_above: warn, refuse_above: refuse }: Limit) =>
  [warn === undefined ? '' : `warns above ${characters(warn)}`, refuse === undefined ? '' : `refuses above ${characters(refuse)}`].filter(Boolean).join(', ');

/** The settings a type has. Those it leaves out are not there, so nothing looks configured that is not. */
export function settingsOf({ expire, forget, limits, embed }: Pick<TypeDef, 'expire' | 'forget' | 'limits' | 'embed'>): Row[] {
  const rows: Row[] = [];
  const add = (key: string, value: string, about: string) => { rows.push({ key, value, about }); };
  if (expire) {
    add('expire.after', duration(expire.after), 'From the last change of a record until it expires and leaves ordinary search');
    const when = Object.entries(expire.when ?? {}).map(([field, value]) => `${field} is ${or([value].flat().map((one) => valueText(one)))}`);
    if (when.length) add('expire.when', when.join(', and '), `Only records with ${when.length > 1 ? 'all of these values' : 'this value'} expire`);
  }
  if (forget?.after) add('forget.after', duration(forget.after), 'From expiry until the record is forgotten. It can be restored');
  if (forget?.only_if_linked) add('forget.only_if_linked', 'yes', 'Only while a live record without an end points to it');
  if (forget?.drop_embedding) add('forget.drop_embedding', 'yes', embed === false ? 'Nothing to drop, because the type is never embedded' : 'Records are embedded. When one is forgotten, its embedding is dropped');
  if (limits?.summary) add('limits.summary', limitSays(limits.summary), 'The summary that every record has');
  for (const [field, limit] of Object.entries(limits?.fields ?? {})) add(`limits.fields.${field}`, limitSays(limit), `The field ${field}`);
  if (embed === false) add('embed', 'no', 'Never embedded: search finds these records by words, not by meaning, and the Map leaves them out');
  return rows;
}
