import { describe, expect, it } from 'vitest';
import {
  groupOf, groupScopes, groupState, isChecked, noSelection, searchScopes, selectAll, selectionLabel, selectionPatterns,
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
    // Narrowing everything names such scopes instead of sending a pattern no group stands for.
    expect(selectionPatterns(toggleScope(selectAll(true), 'plain', false, lone))).toEqual(['fleet:gone', 'fleet:node1']);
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
    // The group pattern replaces its members; they show as checked and are not sent separately.
    expect(selectionPatterns(selection)).toEqual(['fleet:*', 'global']);
    expect(selectionLabel(selection)).toBe('fleet:*, global');
    expect(isChecked(selection, 'fleet:node2')).toBe(true);
    expect(isChecked(selection, 'fleet')).toBe(false);
    expect(groupState(selection, 'fleet:', rows)).toBe('all');
    expect(selectionPatterns(toggleGroup(selection, 'fleet:', false, rows))).toEqual(['global']);
  });

  it('unchecking a member of a selected group sends the remaining names', () => {
    const selection = toggleScope(toggleGroup(toggleScope(noSelection, 'global', true, rows), 'fleet:', true, rows), 'fleet:node2', false, rows);
    expect(selectionPatterns(selection)).toEqual(['fleet:node1', 'fleet:rig6', 'global']);
    expect(groupState(selection, 'fleet:', rows)).toBe('some');
    // Checking every remaining member again does not turn into the pattern by itself.
    expect(selectionPatterns(toggleScope(selection, 'fleet:node2', true, rows))).toEqual(['fleet:node1', 'fleet:node2', 'fleet:rig6', 'global']);
  });

  it('remaining names include group members without live memories, which the pattern also matched', () => {
    const selection = toggleScope(toggleGroup(noSelection, 'project:', true, rows), 'project:memi', false, rows);
    expect(selectionPatterns(selection)).toEqual(['project:old', 'project:web']);
  });

  it('narrowing all sends the other groups as patterns and the remaining names', () => {
    expect(selectionPatterns(toggleScope(selectAll(true), 'fleet:rig6', false, rows)))
      .toEqual(['project:*', 'fleet', 'fleet:node1', 'fleet:node2', 'global', 'inbox', 'work']);
    expect(selectionPatterns(toggleGroup(selectAll(true), 'project:', false, rows)))
      .toEqual(['fleet:*', 'fleet', 'global', 'inbox', 'work']);
    expect(selectionPatterns(toggleScope(selectAll(true), 'fleet', false, rows)))
      .toEqual(['fleet:*', 'project:*', 'global', 'inbox', 'work']);
  });
});
