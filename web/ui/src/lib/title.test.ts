import { describe, expect, it } from 'vitest';
import { cut, factsOf, named, titleOf, valueText } from './title';
import type { FieldDef, TypeDef } from './types';

const type = (fields: Record<string, FieldDef>, identity?: string[]): TypeDef =>
  ({ name: 'glim', package: 'p', kind: 'k', description: '', behavior: 'current', fields, identity });
const auto = (fields: Record<string, unknown>, text?: string) => ({ summary: 'a: b', type: 'glim', fields, text });

describe('titles', () => {
  it('keep a summary somebody wrote', () => {
    expect(titleOf({ summary: '# Heading\nand more', type: 'glim' })).toEqual({ title: 'Heading', rest: 'and more' });
  });

  it('use the first required text field and leave the rest quiet', () => {
    const def = type({ level: { type: 'enum', required: true }, note: { type: 'string' }, what: { type: 'string', required: true } });
    expect(titleOf(auto({ level: 'low', note: 'n', what: 'Seal the vat' }), def)).toEqual({ title: 'Seal the vat', rest: 'level low · note n' });
  });

  it('use what identifies the record when no text is required', () => {
    const def = type({ who: { type: 'entity', required: true }, on: { type: 'boolean' } }, ['who']);
    expect(titleOf(auto({ who: 'person:alex', on: false }), def)).toEqual({ title: 'alex', rest: 'on no' });
  });

  it('fall back to the text, then to any field, then to the type', () => {
    const def = type({ size: { type: 'integer' } });
    expect(titleOf(auto({ size: 0 }, 'First line\nsecond'), def)).toEqual({ title: 'First line', rest: 'size 0 · second' });
    expect(titleOf(auto({ size: 0 }), def).title).toBe('0');
    expect(titleOf(auto({}), def).title).toBe('glim');
    expect(titleOf(auto({})).title).toBe('glim');
  });

  it('are the same from a full record as from the short reads', () => {
    const def = type({ what: { type: 'string', required: true } });
    const text = `what: ${'x'.repeat(300)}`;
    const full = { summary: cut(text), type: 'glim', fields: { what: 'x'.repeat(300) }, text: undefined, rendered_text: text };
    expect(titleOf(named(full), def).title).toBe(cut('x'.repeat(300)));
    expect(named({ ...full, summary: 'Own words' }).fields).toBeUndefined();
  });

  it('are an automatic summary when the type shortened it, and the fields when it did not', () => {
    const limited = (limits: TypeDef['limits']) => ({ ...type({ what: { type: 'string', required: true } }), limits });
    const short = { ...auto({ what: 'Seal the large vat' }), summary: 'what: Sea\u2026' };
    expect(titleOf(short, limited({ summary: { warn_above: 10, refuse_above: 80 } })).title).toBe('what: Sea\u2026');
    expect(titleOf(short, limited({ summary: { refuse_above: 5 } })).title).toBe('Seal the large vat');
    expect(titleOf(short, limited({ fields: { what: { warn_above: 10 } } })).title).toBe('Seal the large vat');
    expect(titleOf({ ...short, summary: 'what: Seal' }, limited({ summary: { warn_above: 10 } })).title).toBe('Seal the large vat');
    // From a full record too: it is no longer the start of the rendering at its usual length.
    expect(named({ ...short, fields: short.fields, rendered_text: 'what: Seal the large vat' }).fields).toBeUndefined();
  });

  it('show date-times in the time of the reader, and midnight UTC as the date it stands for', () => {
    const zone = process.env.TZ;
    const at = (value: string) => valueText(value, { type: 'datetime' });
    try {
      process.env.TZ = 'America/New_York';
      expect([at('2030-01-02T00:00:00.000Z'), at('2030-01-02T03:30:00.000Z')]).toEqual(['2030-01-02', '2030-01-01 22:30']);
      process.env.TZ = 'Asia/Kolkata';
      expect([at('2030-01-02T00:00:00.000Z'), at('2030-01-01T18:30:00.000Z')]).toEqual(['2030-01-02', '2030-01-02 00:00']);
      expect([at('soon 5'), at('2030-99-01T00:00')]).toEqual(['soon 5', '2030-99-01T00:00']);
    } finally { if (zone === undefined) delete process.env.TZ; else process.env.TZ = zone; }
  });

  it('name entities in the quiet rest once their names are known', () => {
    const def = type({ what: { type: 'string', required: true }, who: { type: 'entity' }, by: { type: 'entity' } });
    const called = new Map([['person:a1', 'Ada'], ['person:b2', null]]);
    const fields = { what: 'Seal the vat', who: 'person:a1', by: 'person:b2' };
    expect(titleOf(auto(fields), def, called)).toEqual({ title: 'Seal the vat', rest: 'who Ada \u00b7 by b2' });
    expect(titleOf(auto(fields), def).rest).toBe('who a1 \u00b7 by b2');
    expect(factsOf({ fields }, 'Seal the vat', def, undefined, called)).toBe('who Ada \u00b7 by b2');
    expect(factsOf({ fields }, 'Seal the vat', def, 'person:a1', called)).toBe('by b2');
  });
});
