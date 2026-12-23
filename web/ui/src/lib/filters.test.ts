import { describe, expect, it } from 'vitest';
import { activeOf, conditionsOf, fieldsInUse, filterText, noFilters, notCurrent, requestOf, withField, type Filters } from './filters';
import type { TypeDef } from './types';

const type = { name: 'glim', package: 'p', kind: 'k', description: '', behavior: 'record', fields: {
  level: { type: 'enum', values: ['low', 'high'] }, on: { type: 'date' }, at: { type: 'datetime' }, size: { type: 'integer' },
  who: { type: 'entity', required: true }, lit: { type: 'boolean' },
} } as TypeDef;

it('names the states that are not current in one order, without zeros', () => {
  expect(notCurrent({ forgotten: 4, live: 9, odd: 1, superseded: 3, inactive: 0, expired: 12 }).map(({ text }) => text)).toEqual(['12 expired', '3 superseded', '4 forgotten', '1 odd']);
  expect(notCurrent({ live: 2, expired: 0 })).toEqual([]);
});

describe('filters', () => {
  it('become the conditions of a query, by the type of each field', () => {
    expect(conditionsOf({ level: { any: ['low', 'high'] }, on: { from: '2030-01-02', to: '2030-01-05' }, size: { from: '0' }, who: { is: 'person:ada', called: 'Ada' }, lit: { is: false } }, type)).toEqual([
      { field: 'level', op: 'in', value: ['low', 'high'] },
      { field: 'on', op: 'gte', value: '2030-01-02' }, { field: 'on', op: 'lte', value: '2030-01-05' },
      { field: 'size', op: 'gte', value: 0 }, { field: 'who', op: 'eq', value: 'person:ada' }, { field: 'lit', op: 'eq', value: false },
    ]);
    expect(conditionsOf({ size: { missing: true } }, type)).toEqual([{ field: 'size', op: 'exists', value: false }]);
  });

  it('take a day of a moment from its start to the start of the next', () => {
    const [from, to] = conditionsOf({ at: { from: '2030-01-31', to: '2030-01-31' } }, type);
    expect([from.op, to.op]).toEqual(['gte', 'lt']);
    expect(Date.parse(to.value as string) - Date.parse(from.value as string)).toBe(86_400_000);
  });

  it('send conditions only with a type', () => {
    const fields = { size: { from: '1' } };
    expect(requestOf({ fields, kind: 'note', topic: 't', entity: { key: 'person:ada' } }, type)).toEqual({ kind: 'note', topics: ['t'], entities: ['person:ada'] });
    expect(requestOf({ fields, type: 'glim' }, type)).toEqual({ type: 'glim', where: [{ field: 'size', op: 'gte', value: 1 }] });
  });

  it('are each named and removed alone, but a type takes its fields along', () => {
    const filters: Filters = { check: 'incomplete', type: 'glim', state: 'live', entity: { key: 'person:ada' }, fields: { size: { from: '1', to: '2' }, lit: { is: true } } };
    const active = activeOf(filters, type);
    expect(active.map(({ label, value }) => `${label} ${value}`)).toEqual(['Check Incomplete', 'Type glim', 'size 1 to 2', 'lit yes', 'About ada']);
    expect(active[2].without).toEqual({ ...filters, fields: { lit: { is: true } } });
    expect(active[1].without).toEqual({ ...filters, type: undefined, fields: {} });
  });

  it('go when nothing is chosen any more', () => {
    const one = withField(noFilters, 'size', { from: '1' });
    expect(withField(one, 'size', { from: undefined, to: undefined })).toEqual(noFilters);
    expect(withField(withField(noFilters, 'level', { any: ['low'] }), 'level', { any: [] })).toEqual(noFilters);
    expect(withField(noFilters, 'lit', { is: false }).fields).toEqual({ lit: { is: false } });
  });

  it('are offered for fields with a value and for required ones', () => {
    expect(fieldsInUse(type, { size: 3, lit: 0 })).toEqual(['size', 'who']);
    expect([filterText({ to: '4' }), filterText({ from: '4', to: '4' }), filterText({ missing: true })]).toEqual(['up to 4', '4', 'not set']);
  });
});
