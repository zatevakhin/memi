import type { FieldDef, ViewDef } from '../types';
import { PAGE } from '../search/searches.svelte';
import { selectAll, type Selection } from '../scopes';

export type Given = { value: unknown; /** The name of an entity. */ called?: string };

/** What a view was asked with. It lives in this tab's memory only. */
export class Asked {
  given = $state.raw<Record<string, Given>>({});
  scopes = $state.raw<Selection>(selectAll(true));
  shown = $state(PAGE);
}

const idOf = (view: { name: string; scope?: string | null }) => `${view.name} ${view.scope ?? ''}`;
const all = new Map<string, Asked>();

export function askedOf(view: { name: string; scope?: string | null }): Asked {
  const known = all.get(idOf(view));
  if (known) return known;
  const asked = new Asked();
  all.set(idOf(view), asked);
  return asked;
}

/** Fills in one parameter before going to the view. */
export function fillIn(view: ViewDef, name: string, given: Given) {
  const asked = askedOf(view);
  asked.given = { ...asked.given, [name]: given };
  asked.shown = PAGE;
}

/** The value of each parameter. The server wants every one, defaults included. */
export function parametersOf(view: Pick<ViewDef, 'parameters'>, given: Record<string, Given>): { values: Record<string, unknown>; missing: [string, FieldDef][] } {
  const values: Record<string, unknown> = {};
  const missing: [string, FieldDef][] = [];
  for (const [name, def] of Object.entries(view.parameters)) {
    const value = given[name]?.value ?? def.default;
    if (value === undefined || value === '') missing.push([name, def]); else values[name] = value;
  }
  return { values, missing };
}

/** The parameters that take an entity of this type. */
export const takes = (view: ViewDef, type: string) => Object.entries(view.parameters)
  .filter(([, def]) => def.type === 'entity' && (!def.accepts?.length || def.accepts.includes(type))).map(([name]) => name);
