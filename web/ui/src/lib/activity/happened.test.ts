import { describe, expect, it } from 'vitest';
import type { ActivityRecord, Change } from '../types';
import { days, happened } from './happened';

const record = (id: string, more: Partial<ActivityRecord> = {}): ActivityRecord => ({ id, summary: `About ${id}`, scope: 'home', kind: 'note', type: null, state: 'live', ...more });
let seq = 0;
const event = (kind: string, more: Partial<Change> = {}): Change => ({ seq: ++seq, time: `2030-01-01T12:00:${String(seq % 60).padStart(2, '0')}Z`, kind, scope: 'home', ids: (more.records ?? []).map((one) => one.id), data: {}, records: [], undescribed: 0, ...more });

describe('what happened', () => {
  it('is one line per event, newest first, with the record as it is now', () => {
    const lines = happened([event('memory.created', { records: [record('a', { summary: 'old' })] }), event('memory.updated', { records: [record('a', { summary: 'now' })] })]);
    expect(lines.map((line) => [line.what, line.record?.summary])).toEqual([['changed', 'now'], ['new', 'now']]);
  });

  it('names the other side of a replacement, a link and a near-duplicate', () => {
    const [near, link, replaced] = happened([
      event('memory.superseded', { records: [record('old'), record('new')] }),
      event('link.added', { ids: ['a', 'e'], records: [record('a')], entities: [{ id: 'e', key: 'person:ada', name: 'Ada' }], data: { relation: 'reports_to' } }),
      event('memory.near_duplicate', { records: [record('a'), record('b')], data: { similarity: 0.9 } }),
    ]);
    expect([replaced.record?.id, replaced.what, replaced.tie, replaced.other?.record?.id]).toEqual(['new', 'replaced', 'instead of', 'old']);
    expect([link.record?.id, link.tie, link.other?.entity?.name]).toEqual(['a', 'reports to', 'Ada']);
    expect([near.tie, near.other?.record?.id]).toEqual(['nearly the same as', 'b']);
  });

  it('counts an import as one line and names what has no record', () => {
    const ids = Array.from({ length: 1000 }, (_, n) => `r${n}`);
    const lines = happened([
      event('import.completed', { ids, records: ids.slice(0, 20).map((id) => record(id)), undescribed: 980 }),
      event('memory.purged', { ids: ['gone'] }),
      event('package.changed', { scope: null, data: { package: 'glim', action: 'apply', version: 1 } }),
      event('embedding.failed', { records: [record('a')], data: { error: { message: 'no answer' } } }),
    ]);
    expect(lines.map((line) => [line.name, line.what])).toEqual([[undefined, 'not embedded'], ['Package glim', 'applied'], ['A record', 'deleted for good'], ['1,000 records', 'imported']]);
    expect(lines[0].detail).toBe('no answer');
    expect(lines[1].definition).toEqual({ sort: 'package', name: 'glim' });
  });

  it('tells an automatic clean-up from what somebody forgot, with its visible count', () => {
    const ids = Array.from({ length: 37 }, (_, n) => `r${n}`);
    const data = { state: 'forgotten', reason: 'type_cleanup' };
    const [one, many, manual] = happened([
      event('memory.forgotten', { records: [record('a')], data: { state: 'forgotten' } }),
      event('memory.forgotten', { ids, records: ids.slice(0, 20).map((id) => record(id)), undescribed: 17, data }),
      event('memory.forgotten', { records: [record('b')], data }),
    ]);
    expect([many.name, many.what, many.state, many.record]).toEqual(['37 records', 'forgotten by type', 'forgotten', undefined]);
    expect([one.record?.id, one.what, one.state]).toEqual(['b', 'forgotten by type', undefined]);
    expect([manual.record?.id, manual.what]).toEqual(['a', 'forgotten']);
  });

  it('is grouped by day', () => {
    const at = (day: number, hour: number) => ({ time: new Date(2030, 0, day, hour).toISOString() });
    expect(days([at(2, 1), at(1, 23), at(1, 0)]).map((day) => day.lines.length)).toEqual([1, 2]);
  });
});
