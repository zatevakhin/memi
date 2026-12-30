import { describe, expect, it } from 'vitest';
import {
  groupOf, groupScopes, groupState, isChecked, noSelection, scopeRequest, searchScopes, selectAll, selectionLabel, selectionPatterns,
  toggleGroup, toggleScope, totalLive, type ScopeRow,
} from './scopes';

const rows: ScopeRow[] = [
  { scope: 'work', live: 10 },
  { scope: 'fleet:node2', live: 12 },
  { scope: 'project:old', live: 0 },
  { scope: 'fleet', live: 21 },
  { scope: 'fleet:node1', live: 18 },
  { scope: 'global', live: 13 },
  { scope: 'project:memi', live: 40 },
  { scope: 'project:web', live: 3 },
  { scope: 'inbox', live: 0 },
  { scope: 'fleet:rig6', live: 7 },
];

describe('scope grouping', () => {
  it('groups by the prefix before the first colon and sums live counts', () => {
    expect(groupOf('fleet:rig6:gpu')).toBe('fleet:');
    expect(groupOf('fleet')).toBeUndefined();
    const { entries } = groupScopes(rows);
    expect(entries.map((entry) => entry.kind === 'group' ? entry.prefix : entry.row.scope))
      .toEqual(['fleet:', 'project:', 'fleet', 'global', 'work']);
    const fleet = entries[0];
    expect(fleet.kind === 'group' && fleet.members.map((row) => row.scope)).toEqual(['fleet:node1', 'fleet:node2', 'fleet:rig6']);
    expect(fleet.kind === 'group' && fleet.live).toBe(37);
    expect(totalLive(rows)).toBe(124);
  });

  it('keeps a bare scope out of the group of the same name', () => {
    const { entries } = groupScopes(rows);
    const fleet = entries.find((entry) => entry.kind === 'group' && entry.prefix === 'fleet:');
    expect(fleet?.kind === 'group' && fleet.members.some((row) => row.scope === 'fleet')).toBe(false);
    expect(entries.some((entry) => entry.kind === 'scope' && entry.row.scope === 'fleet')).toBe(true);
  });

  it('folds scopes without live memories into one list', () => {
    const { entries, folded } = groupScopes(rows);
    expect(folded.map((row) => row.scope)).toEqual(['inbox', 'project:old']);
    const project = entries.find((entry) => entry.kind === 'group' && entry.prefix === 'project:');
    expect(project?.kind === 'group' && project.members.map((row) => row.scope)).toEqual(['project:memi', 'project:web']);
  });

  it('shows no group for a prefix only one scope has', () => {
    const lone: ScopeRow[] = [{ scope: 'fleet:node1', live: 2 }, { scope: 'fleet:gone', live: 0 }, { scope: 'plain', live: 1 }];
    expect(groupScopes(lone).entries).toEqual([
      { kind: 'scope', row: { scope: 'fleet:node1', live: 2 } }, { kind: 'scope', row: { scope: 'plain', live: 1 } },
    ]);
    expect(scopeRequest(toggleScope(selectAll(true), 'plain', false, lone))).toEqual({ scopes: ['*'], exclude_scopes: ['plain'] });
  });

  it('search keeps matching scopes with their group and matches folded scopes', () => {
    const grouped = groupScopes(rows);
    const found = searchScopes(grouped, 'DE2');
    // The group still stands for `fleet:*`: its size and live count are those of the whole group.
    expect(found.entries).toEqual([{ kind: 'group', prefix: 'fleet:', members: [{ scope: 'fleet:node2', live: 12 }], size: 3, live: 37 }]);
    expect(found.folded).toEqual([]);
    expect(searchScopes(grouped, 'old').folded).toEqual([{ scope: 'project:old', live: 0 }]);
    expect(searchScopes(grouped, 'old').entries).toEqual([]);
    expect(searchScopes(grouped, ' fleet').entries.map((entry) => entry.kind === 'group' ? entry.prefix : entry.row.scope))
      .toEqual(['fleet:', 'fleet']);
    expect(searchScopes(grouped, '  ')).toBe(grouped);
  });
});

describe('selection to patterns', () => {
  it('sends nothing, all, a group pattern or exact names', () => {
    expect(selectionPatterns(noSelection)).toEqual([]);
    expect(selectionLabel(noSelection)).toBe('Default scopes');
    expect(selectionPatterns(selectAll(true))).toEqual(['*']);
    expect(selectionLabel(selectAll(true))).toBe('All scopes');
    let selection = toggleScope(noSelection, 'fleet:rig6', true, rows);
    selection = toggleScope(selection, 'global', true, rows);
    expect(selectionPatterns(selection)).toEqual(['fleet:rig6', 'global']);
    selection = toggleGroup(selection, 'fleet:', true, rows);
    // A broad selector does not erase the deliberate exact choice.
    expect(selectionPatterns(selection)).toEqual(['fleet:*', 'fleet:rig6', 'global']);
    expect(selectionLabel(selection)).toBe('fleet:*, fleet:rig6, global');
    expect(isChecked(selection, 'fleet:node2')).toBe(true);
    expect(isChecked(selection, 'fleet')).toBe(false);
    expect(groupState(selection, 'fleet:', rows)).toBe('all');
    expect(selectionPatterns(toggleGroup(selection, 'fleet:', false, rows))).toEqual(['global']);
  });

  it('unchecking a member keeps the pattern and sends an exclusion', () => {
    const selection = toggleScope(toggleGroup(toggleScope(noSelection, 'global', true, rows), 'fleet:', true, rows), 'fleet:node2', false, rows);
    expect(scopeRequest(selection)).toEqual({ scopes: ['fleet:*', 'global'], exclude_scopes: ['fleet:node2'] });
    expect(groupState(selection, 'fleet:', rows)).toBe('some');
    expect(scopeRequest(toggleScope(selection, 'fleet:node2', true, rows))).toEqual({ scopes: ['fleet:*', 'global'] });
  });

  it('narrowing All does not opt in to an omitted sibling', () => {
    const mixed = [...rows, { scope: 'fleet:sealed', privacy: 'confidential' } as const];
    const selection = toggleScope(selectAll(true), 'fleet:rig6', false, mixed);
    expect(scopeRequest(selection)).toEqual({ scopes: ['*'], exclude_scopes: ['fleet:rig6'] });
    expect(isChecked(selection, 'fleet:sealed', false)).toBe(false);
    const exact = toggleScope(selection, 'fleet:sealed', true, mixed);
    expect(scopeRequest(exact)).toEqual({ scopes: ['*', 'fleet:sealed'], exclude_scopes: ['fleet:rig6'] });
    expect(selectionLabel(exact)).toBe('All + fleet:sealed except fleet:rig6');
  });
});
