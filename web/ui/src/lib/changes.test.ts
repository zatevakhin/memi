import { describe, expect, it } from 'vitest';
import { FLAT, groupLines, linesOf, tally, type Group } from './changes';
import type { ActivityRecord, Change } from './types';

let seq = 0;
const record = (id: string, more: Partial<ActivityRecord> = {}): ActivityRecord =>
  ({ id, summary: `About ${id}`, scope: 'home', kind: 'note', type: null, state: 'live', ...more });
const change = (kind: string, records: ActivityRecord[], more: Partial<Change> = {}): Change => {
  seq += 1;
  return { seq, time: new Date(Date.UTC(2030, 0, 1, 0, seq)).toISOString(), kind, scope: records[0]?.scope ?? null, ids: records.map((r) => r.id), data: {}, records, undescribed: 0, ...more };
};

describe('changes', () => {
  it('make one line per record, newest first, with its latest summary', () => {
    const lines = linesOf([
      change('memory.created', [record('a', { summary: 'old' })]),
      change('memory.updated', [record('b')]),
      change('memory.updated', [record('a')]),
      change('memory.updated', [record('a', { summary: 'now' })]),
    ]);
    expect(lines.map((line) => [line.key, line.what, line.record?.summary])).toEqual([['a', 'new', 'now'], ['b', 'changed', 'About b']]);
    expect(linesOf([change('memory.updated', [record('b')]), change('memory.updated', [record('b')])])[0].what).toBe('changed twice');
  });

  it('show a replaced record on the line of its replacement', () => {
    const lines = linesOf([
      change('memory.created', [record('new')]),
      change('memory.superseded', [record('old', { state: 'superseded' }), record('new')]),
    ]);
    expect(lines).toHaveLength(1);
    expect(lines[0]).toMatchObject({ key: 'new', what: 'replaced', replaced: { id: 'old' } });
  });

  it('count a clean-up step once instead of listing the part of it that is described', () => {
    const ids = Array.from({ length: 100 }, (_, n) => `r${n}`);
    const gone = ids.slice(0, 20).map((id) => record(id, { state: 'forgotten' }));
    const data = { state: 'forgotten', reason: 'type_cleanup', count: 100 };
    const lines = linesOf([change('memory.created', [gone[0]]), change('memory.forgotten', gone, { ids, undescribed: 80, data }), change('memory.forgotten', [record('z', { state: 'forgotten' })], { data })]);
    expect(lines.map((line) => [line.name ?? line.key, line.what])).toEqual([['z', 'forgotten'], ['100 records', 'forgotten by type'], ['r0', 'forgotten']]);
  });

  it('say what happened to records that are gone and to definitions', () => {
    const lines = linesOf([
      change('memory.forgotten', [record('a', { state: 'forgotten' })]),
      change('memory.purged', [], { ids: ['x', 'y'], scope: 'home' }),
      change('package.changed', [], { data: { package: 'glim', action: 'apply' } }),
    ]);
    expect(lines.map((line) => [line.name ?? line.key, line.what])).toEqual([['Package glim', 'applied'], ['2 records', 'deleted for good'], ['a', 'forgotten']]);
  });

  it('are grouped by scope, or by type in a store with one scope', () => {
    const many = (scope: (n: number) => string, type: (n: number) => string | null) =>
      linesOf(Array.from({ length: FLAT + 8 }, (_, n) => change('memory.created', [record(`r${n}`, { scope: scope(n), type: type(n) })])));
    const scoped = groupLines(many((n) => (n % 4 ? 'b' : 'a'), () => null)) as Group[];
    expect(scoped.map((group) => [group.by, group.name, group.lines.length])).toEqual([['scope', 'b', 15], ['scope', 'a', 5]]);
    const typed = groupLines(many(() => 'home', (n) => (n % 4 ? 'glim' : null))) as Group[];
    expect(typed.map((group) => [group.by, group.name, group.lines.length])).toEqual([['type', 'glim', 15], ['type', 'note', 5]]);
    expect(groupLines(many(() => 'home', () => null).slice(0, FLAT))).toBeNull();
    expect(tally(scoped[0].lines)).toBe('15 new');
    expect(groupLines(many((n) => (n ? 'b' : 'a'), () => null))!.map((row) => row.key)).toEqual(['scope:b', 'r0']);
  });
});
