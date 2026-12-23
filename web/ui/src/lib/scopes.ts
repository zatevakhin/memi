/**
 * Scope groups and selections. Scope names are opaque: the part before the first colon groups them for display
 * only, and only when several scopes with live records share it. A bare scope `p` is not a member of `p:`,
 * because the pattern `p:*` does not match it. The page sends patterns as they are and never expands one.
 */

export type ScopeRow = { scope: string; live: number };

/** `size` and `live` describe the whole group (what `p:*` selects), even when search narrows `members`. */
export type ScopeGroup<T extends ScopeRow> = { kind: 'group'; prefix: string; members: T[]; size: number; live: number };
export type ScopeEntry<T extends ScopeRow> = ScopeGroup<T> | { kind: 'scope'; row: T };
export type Grouped<T extends ScopeRow> = { entries: ScopeEntry<T>[]; folded: T[] };

/** The group of a scope (`fleet:` for `fleet:rig6`), or undefined for an ungrouped scope. */
export function groupOf(scope: string) {
  const colon = scope.indexOf(':');
  return colon < 0 ? undefined : scope.slice(0, colon + 1);
}

/** Server order: plain code-unit comparison, like `ORDER BY name`. */
const byName = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

/** Prefixes that several scopes with live records share; only these are shown as groups. */
function sharedPrefixes(rows: ScopeRow[]) {
  const seen = new Set<string>();
  const shared = new Set<string>();
  for (const row of rows) {
    const prefix = row.live > 0 ? groupOf(row.scope) : undefined;
    if (prefix === undefined) continue;
    if (seen.has(prefix)) shared.add(prefix);
    seen.add(prefix);
  }
  return shared;
}

/** Groups first, then single scopes, each by name. Scopes without live records go to `folded`. */
export function groupScopes<T extends ScopeRow>(rows: T[]): Grouped<T> {
  const sorted = [...rows].sort((a, b) => byName(a.scope, b.scope));
  const shared = sharedPrefixes(rows);
  const groups = new Map<string, ScopeGroup<T>>();
  const single: ScopeEntry<T>[] = [];
  const folded: T[] = [];
  for (const row of sorted) {
    if (row.live <= 0) { folded.push(row); continue; }
    const prefix = groupOf(row.scope);
    if (prefix === undefined || !shared.has(prefix)) { single.push({ kind: 'scope', row }); continue; }
    let group = groups.get(prefix);
    if (!group) groups.set(prefix, group = { kind: 'group', prefix, members: [], size: 0, live: 0 });
    group.members.push(row);
    group.size += 1;
    group.live += row.live;
  }
  const grouped = [...groups.values()].sort((a, b) => byName(a.prefix, b.prefix));
  return { entries: [...grouped, ...single], folded };
}

/**
 * Case-insensitive substring search over scope names. Groups keep only their matching members and are dropped
 * when none match; their `size` and `live` stay those of the whole group, because choosing the group still
 * selects `p:*`. Folded scopes that match are returned too (the picker shows them unfolded).
 */
export function searchScopes<T extends ScopeRow>(grouped: Grouped<T>, query: string): Grouped<T> {
  const needle = query.trim().toLowerCase();
  if (!needle) return grouped;
  const matches = (row: T) => row.scope.toLowerCase().includes(needle);
  const entries: ScopeEntry<T>[] = [];
  for (const entry of grouped.entries) {
    if (entry.kind === 'scope') {
      if (matches(entry.row)) entries.push(entry);
      continue;
    }
    const members = entry.members.filter(matches);
    if (members.length) entries.push({ ...entry, members });
  }
  return { entries, folded: grouped.folded.filter(matches) };
}

/** Live memories over every listed scope. */
export const totalLive = (rows: ScopeRow[]) => rows.reduce((sum, row) => sum + Math.max(row.live, 0), 0);

// Single mode: one value, a scope name, a group pattern `p:*`, or `*`.

const ALL = '*';
const groupPattern = (prefix: string) => `${prefix}*`;

// Multi mode: everything, whole groups and single names.

export type Selection = { all: boolean; groups: string[]; scopes: string[] };
export const noSelection: Selection = { all: false, groups: [], scopes: [] };

/** Every listed scope of a group, including those without live memories, since `p:*` matches them too. */
const membersOf = (rows: ScopeRow[], prefix: string) => rows.filter((row) => groupOf(row.scope) === prefix).map((row) => row.scope);

/** Every listed scope expressed as whole groups and ungrouped names; the starting point when `All` is narrowed. */
function everything(rows: ScopeRow[]): Selection {
  const shared = sharedPrefixes(rows);
  const groups = [...shared].sort(byName);
  const scopes = rows.map((row) => row.scope).filter((scope) => !shared.has(groupOf(scope) ?? '')).sort(byName);
  return { all: false, groups, scopes };
}

export const isChecked = (selection: Selection, scope: string) => {
  const prefix = groupOf(scope);
  return selection.all || (prefix !== undefined && selection.groups.includes(prefix)) || selection.scopes.includes(scope);
};

/** `all` when the group pattern (or `*`) is selected, `some` when some members are, otherwise `none`. */
export function groupState(selection: Selection, prefix: string, rows: ScopeRow[]): 'all' | 'some' | 'none' {
  if (selection.all || selection.groups.includes(prefix)) return 'all';
  return membersOf(rows, prefix).some((scope) => selection.scopes.includes(scope)) ? 'some' : 'none';
}

export const selectAll = (on: boolean): Selection => (on ? { all: true, groups: [], scopes: [] } : noSelection);

export function toggleGroup(selection: Selection, prefix: string, on: boolean, rows: ScopeRow[]): Selection {
  const base = selection.all ? everything(rows) : selection;
  const members = membersOf(rows, prefix);
  const scopes = base.scopes.filter((scope) => !members.includes(scope));
  const groups = base.groups.filter((group) => group !== prefix);
  return { all: false, groups: on ? [...groups, prefix].sort(byName) : groups, scopes };
}

/** Checks or unchecks one scope. Unchecking a member of a selected group (or of `All`) sends the remaining names. */
export function toggleScope(selection: Selection, scope: string, on: boolean, rows: ScopeRow[]): Selection {
  if (on) {
    if (isChecked(selection, scope)) return selection;
    return { ...selection, scopes: [...selection.scopes, scope].sort(byName) };
  }
  const base = selection.all ? everything(rows) : selection;
  const prefix = groupOf(scope);
  if (prefix !== undefined && base.groups.includes(prefix)) {
    const remaining = membersOf(rows, prefix).filter((name) => name !== scope);
    return {
      all: false, groups: base.groups.filter((group) => group !== prefix),
      scopes: [...base.scopes, ...remaining].sort(byName),
    };
  }
  return { ...base, scopes: base.scopes.filter((name) => name !== scope) };
}

/** The scope arguments to send: `*`, `p:*` per selected group and exact names otherwise; empty means omit. */
export function selectionPatterns(selection: Selection): string[] {
  if (selection.all) return [ALL];
  return [...selection.groups.map(groupPattern), ...selection.scopes];
}

export function selectionLabel(selection: Selection) {
  if (selection.all) return 'All scopes';
  const patterns = selectionPatterns(selection);
  return patterns.length ? patterns.join(', ') : 'Default scopes';
}
