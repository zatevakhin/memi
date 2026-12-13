import { describe, expect, it } from 'vitest';
import { changedFields, metadataRows, relatedIds, relationGroups, summaryIsDerived } from './detail';
import type { Link, Memory } from './memories';

const link = (from: string, to: string, relation: string): Link => ({ from, to, relation, created_at: '2026-11-20T10:00:00Z' });

describe('relation groups', () => {
  it('puts reserved relations first with direction labels, then custom relations by stored name', () => {
    const groups = relationGroups({
      outgoing: [
        link('m', 'z', 'split_from'), link('m', 'a', 'derived_from'), link('m', 'b', 'derived_from'),
        link('m', 'o', 'supersedes'), link('m', 'c', 'contradicts'),
      ],
      incoming: [link('i', 'm', 'derived_from'), link('n', 'm', 'supersedes'), link('d', 'm', 'depends_on'), link('s', 'm', 'split_from')],
    });
    expect(groups.map((group) => [group.label, group.ids])).toEqual([
      ['Supersedes', ['o']], ['Superseded by', ['n']], ['Derived from', ['a', 'b']], ['Derived into', ['i']],
      ['contradicts', ['c']], ['depends_on (incoming)', ['d']], ['split_from', ['z']], ['split_from (incoming)', ['s']],
    ]);
  });

  it('labels a custom relation exactly as stored and omits empty groups', () => {
    expect(relationGroups({ outgoing: [link('m', 'x', 'Supersedes_v2')], incoming: [] }).map((group) => group.label))
      .toEqual(['Supersedes_v2']);
    expect(relationGroups({ outgoing: [], incoming: [] })).toEqual([]);
  });

  it('reads linked and near-duplicate IDs in one sorted batch without repeats', () => {
    expect(relatedIds({
      links: { outgoing: [link('m', 'b', 'derived_from')], incoming: [link('a', 'm', 'supersedes'), link('b', 'm', 'split_from')] },
      near_duplicates: [{ id: 'c', similarity: 0.97 }, { id: 'a', similarity: 0.95 }],
    })).toEqual(['a', 'b', 'c']);
  });
});

describe('defaulted summary', () => {
  it('hides a summary derived from the text and shows a written one', () => {
    expect(summaryIsDerived('Short text.', 'Short text.')).toBe(true);
    const long = 'x'.repeat(199) + '\u00e9' + 'tail';
    expect(summaryIsDerived(`${'x'.repeat(199)}\u00e9\u2026`, long)).toBe(true);
    expect(summaryIsDerived('Rig6 host notes, part 1', 'Rig6 host notes, part 1: GPU, driver and inference server setup.')).toBe(false);
    expect(summaryIsDerived('Anything', undefined)).toBe(false);
  });

  it('counts characters, not UTF-16 units, like the server', () => {
    const text = '\u{1F600}'.repeat(201);
    expect(summaryIsDerived(`${'\u{1F600}'.repeat(200)}\u2026`, text)).toBe(true);
  });
});

describe('metadata values', () => {
  it('keeps key order, shows strings and numbers as text and other values as indented JSON', () => {
    expect(metadataRows({ original_path: 'notes/fleet/rig6/rig6-53.md', attempts: 3, review: { by: 'alex', hosts: ['rig6'] }, tags: ['#gpu'], reviewed: false, none: null }))
      .toEqual([
        { key: 'original_path', value: 'notes/fleet/rig6/rig6-53.md', json: false },
        { key: 'attempts', value: '3', json: false },
        { key: 'review', value: '{\n  "by": "alex",\n  "hosts": [\n    "rig6"\n  ]\n}', json: true },
        { key: 'tags', value: '[\n  "#gpu"\n]', json: true },
        { key: 'reviewed', value: 'false', json: true },
        { key: 'none', value: 'null', json: true },
      ]);
  });

  it('has no rows for empty or absent metadata', () => {
    expect(metadataRows({})).toEqual([]);
    expect(metadataRows(null)).toEqual([]);
  });
});

describe('version changes', () => {
  it('lists the fields a newer version changed', () => {
    const before = { importance: 0.8, pinned: true, topics: ['gpu'], text: 'a', summary: 'a', metadata: {} } as unknown as Memory;
    const after = { ...before, importance: 0.85, topics: ['gpu', 'cuda'], text: 'b', summary: 'b' } as Memory;
    expect(changedFields(before, after)).toEqual([
      ['summary', 'a', 'b'], ['text', 'changed', ''], ['importance', '0.80', '0.85'], ['topics', 'gpu', 'gpu, cuda'],
    ]);
  });
});

import { changeReasonText, sourceReason, supportText, supportTone } from './detail';

describe('evidence wording', () => {
  it('words a reason as reported and names why a source cannot back an insight', () => {
    expect(changeReasonText('correction')).toBe('reported correction');
    expect(sourceReason(undefined)).toBeUndefined();
    expect(sourceReason('evidence_edited')).toBe('changed after the insight was derived');
    expect(sourceReason('something_new')).toBe('something_new');
    expect(supportText('needs_review')).toBe('needs review');
    expect([supportTone('supported'), supportTone('needs_review'), supportTone('unsupported')]).toEqual(['ok', 'warn', 'bad']);
  });
});
