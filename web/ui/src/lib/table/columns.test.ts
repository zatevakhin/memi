import { describe, expect, it } from 'vitest';
import type { Memory, TypeDef, ViewDef } from '../types';
import { arranged, cellOf, columnsOf, fitting, isTitle, sentences, shared, titleNeeds } from './columns';
import { parametersOf } from './views.svelte';

const record = (fields: Record<string, unknown>, issues: object[] = []) => ({ fields, validation: { issues } } as unknown as Memory);
const type = { name: 'glim', fields: { size: { type: 'integer' }, lit: { type: 'boolean' }, who: { type: 'entity', required: true }, about: { type: 'string' } } } as unknown as TypeDef;

describe('cells', () => {
  it('tell missing and rejected values from false and zero', () => {
    const one = record({ size: 0, lit: false }, [{ code: 'missing_required', field: 'who' }, { code: 'invalid', field: 'about', rejected: 'x' }]);
    expect(cellOf(one, 'size')).toEqual({ says: 'value', value: 0 });
    expect(cellOf(one, 'lit')).toEqual({ says: 'value', value: false });
    expect(cellOf(one, 'who')).toEqual({ says: 'missing' });
    expect(cellOf(one, 'about')).toEqual({ says: 'rejected', value: 'x' });
    expect(cellOf(one, 'else')).toEqual({ says: 'nothing' });
  });
});

describe('columns', () => {
  const rows = Array.from({ length: 10 }, () => record({ who: 'person:ada', about: 'a long sentence '.repeat(8), size: 1 }));

  it('put required and mostly filled fields first and long texts last', () => {
    expect(arranged(['about', 'lit', 'size', 'who'], rows, type)).toEqual(['who', 'size', 'lit', 'about']);
  });

  it('share spare room among those that cut their texts', () => {
    const [who, about] = columnsOf(['who', 'about'], rows, type);
    expect(who.needs).toBe(who.width);
    expect([about.width, about.needs]).toEqual([320, 900]);
    expect(shared([who, about], 200, 0)).toEqual([who.width, 520]);
    expect(shared([who, about], 2000, 0)).toEqual([who.width, about.needs]);
    // The titles want as much as the text: each gets half.
    expect(shared([who, about], 200, about.needs - about.width)[1]).toBe(420);
    expect(shared([who, about], -50, 100)).toEqual([who.width, 320]);
    expect(titleNeeds([])).toBe(24);
  });

  it('are shown as far as they fit, at least one', () => {
    const columns = [100, 100, 100].map((width) => ({ name: '', width, needs: width }));
    expect([fitting(columns, 1000), fitting(columns, 250), fitting(columns, 10)]).toEqual([3, 2, 1]);
  });

  it('leave out the field the title is made of', () => {
    expect(isTitle(record({ about: 'Seal the vat' }), 'about', 'Seal the vat')).toBe(true);
    expect(isTitle(record({ about: `${'x'.repeat(30)} and more` }), 'about', `${'x'.repeat(30)}\u2026`)).toBe(true);
    expect(isTitle(record({}), 'about', 'Seal the vat')).toBe(false);
  });
});

describe('views', () => {
  it('are called by the first sentence of their description', () => {
    expect(sentences('What is open? Ask it daily.')).toEqual({ first: 'What is open?', rest: 'Ask it daily.' });
    expect(sentences('Version 2.5 of it, e.g. this.')).toEqual({ first: 'Version 2.5 of it, e.g. this', rest: '' });
  });

  it('send every parameter, defaults included, and name what is missing', () => {
    const view = { parameters: { who: { type: 'entity' }, lit: { type: 'boolean', default: false }, most: { type: 'integer' } } } as unknown as ViewDef;
    expect(parametersOf(view, { most: { value: 0 } })).toEqual({ values: { lit: false, most: 0 }, missing: [['who', { type: 'entity' }]] });
    expect(parametersOf(view, { who: { value: '' }, lit: { value: true }, most: { value: 1 } }).missing.map(([name]) => name)).toEqual(['who']);
  });
});
